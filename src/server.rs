//! Plaintext HTTP and WebSocket server for diagnostic use only.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::SinkExt;
use tokio::sync::{Mutex, mpsc, oneshot, watch};
use tokio::time::sleep;

use crate::auth::{AuthError, PairingManager};
use crate::config::{HttpOrigin, ServerConfig};
use crate::guard::{ContactWatchdog, MAX_FRAME_BYTES, SampleRateLimiter, input_queue, parse_frame};
use crate::protocol::{
    ClientMessage, ContactState, InputState, PairingRequest, ServerMessage, SessionId, TouchMove,
};
use crate::tablet::{EventSink, PointerDriver, PointerSample};

const CODE_PATH: &str = "/app.js";
const STYLE_PATH: &str = "/style.css";
const WS_PATH: &str = "/ws";
const PAIR_PATH: &str = "/api/pair";
const MAX_WEBSOCKET_FRAME_BYTES: usize = MAX_FRAME_BYTES;
const SERVER_STOP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct AppState {
    origin: HttpOrigin,
    pairing: Arc<Mutex<PairingManager>>,
    input_tx: mpsc::Sender<InputCommand>,
}

enum InputCommand {
    BeginSession {
        id: SessionId,
        credential_lifetime: Duration,
        abort: watch::Sender<bool>,
        reply: oneshot::Sender<bool>,
    },
    Sample(crate::protocol::PenSample),
    TouchMove(TouchMove),
    EndSession(SessionId),
    Shutdown,
}

struct InputSession {
    id: SessionId,
    state: InputState,
    credential_expires_at: Instant,
    watchdog: ContactWatchdog,
    abort: watch::Sender<bool>,
}

pub async fn run(
    config: ServerConfig,
    pointer: PointerDriver<evdev::uinput::VirtualDevice>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (pairing, code) = PairingManager::generate(config.pairing_lifetime)?;
    println!(
        "InkBridge pairing code (expires in {} seconds): {code}",
        config.pairing_lifetime.as_secs()
    );

    let (input_tx, input_rx) = input_queue::<InputCommand>();
    let input_task = tokio::spawn(input_loop(input_rx, pointer));
    let state = AppState {
        origin: config.origin.clone(),
        pairing: Arc::new(Mutex::new(pairing)),
        input_tx: input_tx.clone(),
    };
    let app = router(state);

    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let server = async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    };
    tokio::pin!(server);
    tokio::select! {
        result = &mut server => result?,
        () = shutdown_signal() => {
            eprintln!("InkBridge: graceful shutdown requested");
            let _ = shutdown_tx.send(());
            match tokio::time::timeout(SERVER_STOP_TIMEOUT, &mut server).await {
                Ok(result) => result?,
                Err(_) => eprintln!("InkBridge: HTTP server did not stop in time"),
            }
        }
    }

    let _ = input_tx.send(InputCommand::Shutdown).await;
    if tokio::time::timeout(SERVER_STOP_TIMEOUT, input_task)
        .await
        .is_err()
    {
        eprintln!("InkBridge: input worker did not stop in time");
    }
    Ok(())
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route(CODE_PATH, get(script))
        .route(STYLE_PATH, get(stylesheet))
        .route(PAIR_PATH, post(pair))
        .route(WS_PATH, get(websocket))
        .layer(DefaultBodyLimit::max(MAX_FRAME_BYTES))
        .with_state(state)
}

async fn index() -> Response {
    secure_response(
        StatusCode::OK,
        "text/html; charset=utf-8",
        include_str!("../web/index.html"),
    )
}

async fn script() -> Response {
    secure_response(
        StatusCode::OK,
        "text/javascript; charset=utf-8",
        include_str!("../web/app.js"),
    )
}

async fn stylesheet() -> Response {
    secure_response(
        StatusCode::OK,
        "text/css; charset=utf-8",
        include_str!("../web/style.css"),
    )
}

fn secure_response(status: StatusCode, content_type: &'static str, body: &'static str) -> Response {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self' ws:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
        ),
    );
    response
}

async fn pair(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<PairingRequest>,
) -> Response {
    if !valid_origin(&headers, &state.origin) {
        return (StatusCode::FORBIDDEN, "origin rejected").into_response();
    }

    let mut pairing = state.pairing.lock().await;
    match pairing.pair(&request.code, Instant::now()) {
        Ok(response) => (StatusCode::OK, Json(response)).into_response(),
        Err(error) => auth_response(error),
    }
}

async fn websocket(
    State(state): State<AppState>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Response {
    if !valid_origin(&headers, &state.origin) {
        return (StatusCode::FORBIDDEN, "origin rejected").into_response();
    }

    websocket
        .max_message_size(MAX_WEBSOCKET_FRAME_BYTES)
        .max_frame_size(MAX_WEBSOCKET_FRAME_BYTES)
        .on_upgrade(move |socket| handle_socket(socket, state))
}

fn valid_origin(headers: &HeaderMap, expected: &HttpOrigin) -> bool {
    headers
        .get(axum::http::header::ORIGIN)
        .is_some_and(|origin| expected.matches(origin))
}

fn auth_response(error: AuthError) -> Response {
    let status = match error {
        AuthError::SessionOccupied => StatusCode::CONFLICT,
        AuthError::InvalidPairingCode
        | AuthError::PairingExpired
        | AuthError::PairingLocked
        | AuthError::CredentialExpired
        | AuthError::InvalidCredential
        | AuthError::InvalidSession => StatusCode::UNAUTHORIZED,
    };
    (status, error.to_string()).into_response()
}

async fn handle_socket(mut socket: WebSocket, state: AppState) {
    let Some(Ok(Message::Text(text))) = tokio::time::timeout(Duration::from_secs(5), socket.recv())
        .await
        .ok()
        .flatten()
    else {
        let _ = socket.send(Message::Close(None)).await;
        return;
    };

    let message = match parse_frame::<ClientMessage>(text.as_bytes()) {
        Ok(message) => message,
        Err(_) => {
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
    };
    let ClientMessage::Authorize { credential } = message else {
        let _ = socket.send(Message::Close(None)).await;
        return;
    };

    let (session_id, credential_lifetime) = {
        let mut pairing = state.pairing.lock().await;
        match pairing.authorize(&credential, Instant::now()) {
            Ok(authorization) => authorization,
            Err(error) => {
                let _ = socket.send(Message::Close(None)).await;
                if matches!(error, AuthError::SessionOccupied) {
                    return;
                }
                return;
            }
        }
    };

    let (abort_tx, mut abort_rx) = watch::channel(false);
    let (reply_tx, reply_rx) = oneshot::channel();
    if state
        .input_tx
        .send(InputCommand::BeginSession {
            id: session_id.clone(),
            credential_lifetime,
            abort: abort_tx,
            reply: reply_tx,
        })
        .await
        .is_err()
        || !matches!(reply_rx.await, Ok(true))
    {
        state.pairing.lock().await.disconnect(&session_id);
        let _ = socket.send(Message::Close(None)).await;
        return;
    }

    let authorized = ServerMessage::Authorized {
        session_id: session_id.clone(),
        expires_in_ms: u64::try_from(credential_lifetime.as_millis()).unwrap_or(u64::MAX),
    };
    let Ok(authorized) = serde_json::to_string(&authorized) else {
        let _ = state
            .input_tx
            .send(InputCommand::EndSession(session_id.clone()))
            .await;
        state.pairing.lock().await.disconnect(&session_id);
        let _ = socket.send(Message::Close(None)).await;
        return;
    };
    if socket.send(Message::Text(authorized.into())).await.is_err() {
        let _ = state
            .input_tx
            .send(InputCommand::EndSession(session_id.clone()))
            .await;
        state.pairing.lock().await.disconnect(&session_id);
        return;
    }

    let mut limiter = SampleRateLimiter::new(Duration::ZERO);
    let started = Instant::now();
    loop {
        tokio::select! {
            changed = abort_rx.changed() => {
                if changed.is_err() || *abort_rx.borrow() {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
            incoming = socket.recv() => {
                let Some(Ok(Message::Text(text))) = incoming else {
                    break;
                };
                let Ok(message) = parse_frame::<ClientMessage>(text.as_bytes()) else {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                };
                let (sample_session, command) = match message {
                    ClientMessage::PenSample { sample } => {
                        (sample.session_id().clone(), InputCommand::Sample(sample))
                    }
                    ClientMessage::TouchMove { sample } => {
                        (sample.session_id().clone(), InputCommand::TouchMove(sample))
                    }
                    ClientMessage::Authorize { .. } => {
                        let _ = socket.send(Message::Close(None)).await;
                        break;
                    }
                };

                if sample_session != session_id
                    || !limiter.allow_at(started.elapsed())
                    || state.input_tx.try_send(command).is_err()
                {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
            }
        }
    }

    let _ = state
        .input_tx
        .send(InputCommand::EndSession(session_id.clone()))
        .await;
    state.pairing.lock().await.disconnect(&session_id);
    let _ = socket.close().await;
}

async fn input_loop<S: EventSink + 'static>(
    mut receiver: mpsc::Receiver<InputCommand>,
    mut pointer: PointerDriver<S>,
) {
    let clock = Instant::now();
    let mut session: Option<InputSession> = None;
    loop {
        let next_deadline = session.as_ref().map(|active| {
            let credential_deadline = active.credential_expires_at;
            let contact_deadline = active
                .watchdog
                .deadline()
                .map(|deadline| clock + deadline)
                .unwrap_or(credential_deadline);
            credential_deadline.min(contact_deadline)
        });

        let command = if let Some(deadline) = next_deadline {
            tokio::select! {
                command = receiver.recv() => command,
                () = sleep(deadline.saturating_duration_since(Instant::now())) => {
                    if let Some(active) = session.take() {
                        let _ = pointer.reset();
                        let _ = active.abort.send(true);
                    }
                    continue;
                }
            }
        } else {
            receiver.recv().await
        };

        let Some(command) = command else {
            let _ = pointer.reset();
            break;
        };

        match command {
            InputCommand::BeginSession {
                id,
                credential_lifetime,
                abort,
                reply,
            } => {
                let accepted = session.is_none();
                if accepted {
                    session = Some(InputSession {
                        id: id.clone(),
                        state: InputState::new(id),
                        credential_expires_at: Instant::now() + credential_lifetime,
                        watchdog: ContactWatchdog::new(),
                        abort,
                    });
                }
                let _ = reply.send(accepted);
            }
            InputCommand::Sample(sample) => {
                let Some(active) = session.as_mut() else {
                    continue;
                };
                if active.id != *sample.session_id() {
                    continue;
                }
                let Ok(accepted) = active.state.apply(&sample) else {
                    let _ = pointer.reset();
                    let _ = active.abort.send(true);
                    session = None;
                    continue;
                };
                let output = match (accepted.previous_contact, accepted.contact) {
                    (previous, ContactState::Contact) if !previous.in_contact() => pointer.begin(),
                    (ContactState::Contact, ContactState::Contact) => {
                        PointerSample::new(sample.dx().get(), sample.dy().get())
                            .and_then(|sample| pointer.move_by(sample))
                    }
                    (ContactState::Contact, _) => pointer.end(),
                    _ => Ok(()),
                };
                if output.is_err() {
                    eprintln!("InkBridge: relative pointer output failed; closing control session");
                    let _ = pointer.reset();
                    let _ = active.abort.send(true);
                    session = None;
                    continue;
                }

                let now = clock.elapsed();
                if accepted.contact.in_contact() {
                    if accepted.previous_contact.in_contact() {
                        active.watchdog.refresh(now);
                    } else {
                        active.watchdog.start(now);
                    }
                } else {
                    active.watchdog.stop();
                }
            }
            InputCommand::TouchMove(sample) => {
                let Some(active) = session.as_mut() else {
                    continue;
                };
                if active.id != *sample.session_id() {
                    continue;
                }
                if active.state.apply_touch_move(&sample).is_err() {
                    let _ = pointer.reset();
                    let _ = active.abort.send(true);
                    session = None;
                    continue;
                }
                if active.state.contact().in_contact() {
                    continue;
                }
                let output = PointerSample::new(sample.dx().get(), sample.dy().get())
                    .and_then(|sample| pointer.move_idle(sample));
                if output.is_err() {
                    eprintln!("InkBridge: relative pointer output failed; closing control session");
                    let _ = pointer.reset();
                    let _ = active.abort.send(true);
                    session = None;
                }
            }
            InputCommand::EndSession(id) => {
                if session.as_ref().is_some_and(|active| active.id == id) {
                    let _ = pointer.reset();
                    session = None;
                }
            }
            InputCommand::Shutdown => {
                let _ = pointer.reset();
                break;
            }
        }
    }
}

#[cfg(unix)]
async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};

    let Ok(mut terminate) = signal(SignalKind::terminate()) else {
        let _ = tokio::signal::ctrl_c().await;
        return;
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}

#[cfg(not(unix))]
async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::protocol::{PairingCode, PairingResponse};
    use axum::body::to_bytes;
    use axum::http::Request;
    use evdev::{EventSummary, InputEvent, KeyCode, RelativeAxisCode};
    use futures_util::{SinkExt, StreamExt};
    use std::io;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::Notify;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::{Message as ClientFrame, http::HeaderValue};
    use tower::ServiceExt;

    fn test_state() -> AppState {
        let now = Instant::now();
        let pairing = PairingManager::new(
            PairingCode::new("12345678".to_owned()).unwrap(),
            now,
            Duration::from_secs(120),
            Duration::from_secs(300),
        );
        let (input_tx, _input_rx) = input_queue::<InputCommand>();
        AppState {
            origin: HttpOrigin::parse("http://inkbridge.test:8443").unwrap(),
            pairing: Arc::new(Mutex::new(pairing)),
            input_tx,
        }
    }

    #[tokio::test]
    async fn product_assets_have_restrictive_security_and_cache_headers() {
        let app = router(test_state());
        let response = app
            .clone()
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[CONTENT_TYPE], "text/html; charset=utf-8");
        assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
        assert_eq!(response.headers()[X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(response.headers()[REFERRER_POLICY], "no-referrer");
        assert!(
            response.headers()[CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .contains("object-src 'none'")
        );
        let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        let page = std::str::from_utf8(&body).unwrap();
        assert!(page.contains("/app.js"));
        assert!(page.contains("/style.css"));

        for (path, expected_type) in [
            (CODE_PATH, "text/javascript; charset=utf-8"),
            (STYLE_PATH, "text/css; charset=utf-8"),
        ] {
            let response = app
                .clone()
                .oneshot(Request::get(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()[CONTENT_TYPE], expected_type);
            assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
            let body = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
            let asset = std::str::from_utf8(&body).unwrap();
            assert!(!asset.contains("localStorage"));
            assert!(!asset.contains("sessionStorage"));
        }
    }

    #[tokio::test]
    async fn pairing_route_rejects_missing_or_wrong_origin() {
        for origin in [None, Some("http://attacker.test")] {
            let mut request = Request::post(PAIR_PATH)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"code":"12345678"}"#))
                .unwrap();
            if let Some(origin) = origin {
                request.headers_mut().insert(
                    axum::http::header::ORIGIN,
                    HeaderValue::from_str(origin).unwrap(),
                );
            }
            let response = router(test_state()).oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }

    #[tokio::test]
    async fn valid_origin_with_invalid_pairing_code_is_denied() {
        let request = Request::post(PAIR_PATH)
            .header(CONTENT_TYPE, "application/json")
            .header(axum::http::header::ORIGIN, "http://inkbridge.test:8443")
            .body(Body::from(r#"{"code":"00000000"}"#))
            .unwrap();
        let response = router(test_state()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn origin_comparison_is_exact_and_requires_the_header() {
        let expected = HttpOrigin::parse("http://inkbridge.test:8443").unwrap();
        assert!(valid_origin(
            &HeaderMap::from_iter([(
                axum::http::header::ORIGIN,
                HeaderValue::from_static("http://inkbridge.test:8443")
            )]),
            &expected
        ));
        assert!(!valid_origin(
            &HeaderMap::from_iter([(
                axum::http::header::ORIGIN,
                HeaderValue::from_static("http://inkbridge.test:8444")
            )]),
            &expected
        ));
        assert!(!valid_origin(&HeaderMap::new(), &expected));
    }

    #[tokio::test]
    async fn websocket_rejects_untrusted_origin_and_missing_authorization() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = router(test_state());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let mut untrusted = format!("ws://{address}{WS_PATH}")
            .into_client_request()
            .unwrap();
        untrusted.headers_mut().insert(
            axum::http::header::ORIGIN,
            HeaderValue::from_static("http://attacker.test"),
        );
        assert!(tokio_tungstenite::connect_async(untrusted).await.is_err());

        let mut request = format!("ws://{address}{WS_PATH}")
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            axum::http::header::ORIGIN,
            HeaderValue::from_static("http://inkbridge.test:8443"),
        );
        let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        socket
            .send(ClientFrame::Text(
                r#"{"type":"touch_move","sample":{"session_id":"session-1","sequence":1,"dx":5.0,"dy":-5.0}}"#.into(),
            ))
            .await
            .unwrap();
        let close = tokio::time::timeout(Duration::from_secs(1), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(matches!(close, ClientFrame::Close(_)));
        server.abort();
    }

    #[derive(Clone, Default)]
    struct TestSink {
        frames: Arc<StdMutex<Vec<Vec<InputEvent>>>>,
        notify: Arc<Notify>,
    }

    impl EventSink for TestSink {
        fn emit(&mut self, events: &[InputEvent]) -> io::Result<()> {
            self.frames.lock().unwrap().push(events.to_vec());
            self.notify.notify_one();
            Ok(())
        }
    }

    async fn wait_for_frames(sink: &TestSink, count: usize) {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if sink.frames.lock().unwrap().len() >= count {
                    return;
                }
                sink.notify.notified().await;
            }
        })
        .await
        .expect("pointer events should arrive");
    }

    #[tokio::test]
    async fn loopback_plaintext_websocket_emits_pen_frames_and_resets_on_disconnect() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let origin = format!("http://127.0.0.1:{}", address.port());
        let state = test_state();
        let (input_tx, input_rx) = input_queue::<InputCommand>();
        let sink = TestSink::default();
        let input_task = tokio::spawn(input_loop(input_rx, PointerDriver::new(sink.clone())));
        let app = router(AppState {
            origin: HttpOrigin::parse(&origin).unwrap(),
            input_tx: input_tx.clone(),
            ..state
        });
        let pairing_response = app
            .clone()
            .oneshot(
                Request::post(PAIR_PATH)
                    .header(CONTENT_TYPE, "application/json")
                    .header(axum::http::header::ORIGIN, &origin)
                    .body(Body::from(r#"{"code":"12345678"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pairing_response.status(), StatusCode::OK);
        let response: PairingResponse = serde_json::from_slice(
            &to_bytes(pairing_response.into_body(), MAX_FRAME_BYTES)
                .await
                .unwrap(),
        )
        .unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let mut binary_probe = tokio::net::TcpStream::connect(address).await.unwrap();
        binary_probe.write_all(&[0xff, 0x00, 0x00]).await.unwrap();
        let mut probe_response = [0_u8; 32];
        let probe_result = tokio::time::timeout(
            Duration::from_secs(1),
            binary_probe.read(&mut probe_response),
        )
        .await;
        if let Ok(Ok(bytes_read)) = probe_result {
            assert!(
                bytes_read == 0 || probe_response[..bytes_read].starts_with(b"HTTP/"),
                "server must reject non-HTTP protocol data"
            );
        }
        assert!(sink.frames.lock().unwrap().is_empty());

        let mut request = format!("ws://127.0.0.1:{}{WS_PATH}", address.port())
            .into_client_request()
            .unwrap();
        request.headers_mut().insert(
            axum::http::header::ORIGIN,
            HeaderValue::from_str(&origin).unwrap(),
        );
        let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        socket
            .send(ClientFrame::Text(
                serde_json::to_string(&ClientMessage::Authorize {
                    credential: response.credential,
                })
                .unwrap()
                .into(),
            ))
            .await
            .unwrap();
        let Some(Ok(ClientFrame::Text(authorized))) = socket.next().await else {
            panic!("server should authorize the paired client");
        };
        let authorized: ServerMessage = serde_json::from_str(&authorized).unwrap();
        let ServerMessage::Authorized { session_id, .. } = authorized;

        let touch = touch_move_sample(session_id.clone(), 1, 8.0, -5.0);
        socket
            .send(ClientFrame::Text(
                serde_json::to_string(&ClientMessage::TouchMove { sample: touch })
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();
        wait_for_frames(&sink, 1).await;
        let touch_frame = sink.frames.lock().unwrap()[0].clone();
        assert!(matches!(
            touch_frame[0].destructure(),
            EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, 8)
        ));
        assert!(matches!(
            touch_frame[1].destructure(),
            EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, -5)
        ));

        let sample = crate::protocol::PenSample::new(
            session_id.clone(),
            crate::protocol::Sequence::new(2),
            crate::protocol::RelativeDelta::new(50.0).unwrap(),
            crate::protocol::RelativeDelta::new(25.0).unwrap(),
            ContactState::Contact,
        );
        socket
            .send(ClientFrame::Text(
                serde_json::to_string(&ClientMessage::PenSample { sample })
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();
        wait_for_frames(&sink, 2).await;

        let first_frame = sink.frames.lock().unwrap()[1].clone();
        assert!(matches!(
            first_frame[0].destructure(),
            EventSummary::Key(_, KeyCode::BTN_LEFT, 1)
        ));
        assert_eq!(
            first_frame.len(),
            1,
            "first contact sample is baseline-only"
        );

        let moved = crate::protocol::PenSample::new(
            session_id.clone(),
            crate::protocol::Sequence::new(3),
            crate::protocol::RelativeDelta::new(50.0).unwrap(),
            crate::protocol::RelativeDelta::new(25.0).unwrap(),
            ContactState::Contact,
        );
        socket
            .send(ClientFrame::Text(
                serde_json::to_string(&ClientMessage::PenSample { sample: moved })
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();
        wait_for_frames(&sink, 3).await;
        let movement_frame = sink.frames.lock().unwrap()[2].clone();
        assert!(matches!(
            movement_frame[0].destructure(),
            EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, 50)
        ));
        assert!(matches!(
            movement_frame[1].destructure(),
            EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, 25)
        ));

        let overlapping_touch = touch_move_sample(session_id.clone(), 4, 30.0, 20.0);
        socket
            .send(ClientFrame::Text(
                serde_json::to_string(&ClientMessage::TouchMove {
                    sample: overlapping_touch,
                })
                .unwrap()
                .into(),
            ))
            .await
            .unwrap();
        let pen_up = crate::protocol::PenSample::new(
            session_id.clone(),
            crate::protocol::Sequence::new(5),
            crate::protocol::RelativeDelta::new(0.0).unwrap(),
            crate::protocol::RelativeDelta::new(0.0).unwrap(),
            ContactState::OutOfRange,
        );
        socket
            .send(ClientFrame::Text(
                serde_json::to_string(&ClientMessage::PenSample { sample: pen_up })
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();
        wait_for_frames(&sink, 4).await;
        {
            let after_contact = sink.frames.lock().unwrap();
            assert_eq!(
                after_contact.len(),
                4,
                "overlapping touch must emit no frame"
            );
            assert!(matches!(
                after_contact[3][0].destructure(),
                EventSummary::Key(_, KeyCode::BTN_LEFT, 0)
            ));
        }

        let wrong_session = touch_move_sample(
            SessionId::new("other-session".to_owned()).unwrap(),
            6,
            100.0,
            100.0,
        );
        socket
            .send(ClientFrame::Text(
                serde_json::to_string(&ClientMessage::TouchMove {
                    sample: wrong_session,
                })
                .unwrap()
                .into(),
            ))
            .await
            .unwrap();
        let close = tokio::time::timeout(Duration::from_secs(1), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(matches!(close, ClientFrame::Close(_)));
        wait_for_frames(&sink, 5).await;
        let reset_frame = sink.frames.lock().unwrap()[4].clone();
        assert!(matches!(
            reset_frame[0].destructure(),
            EventSummary::Key(_, KeyCode::BTN_LEFT, 0)
        ));

        server.abort();
        let _ = input_tx.send(InputCommand::Shutdown).await;
        input_task.await.unwrap();
    }

    fn contact_sample(session_id: SessionId, sequence: u64) -> crate::protocol::PenSample {
        crate::protocol::PenSample::new(
            session_id,
            crate::protocol::Sequence::new(sequence),
            crate::protocol::RelativeDelta::new(0.0).unwrap(),
            crate::protocol::RelativeDelta::new(0.0).unwrap(),
            ContactState::Contact,
        )
    }

    fn touch_move_sample(session_id: SessionId, sequence: u64, dx: f64, dy: f64) -> TouchMove {
        TouchMove::new(
            session_id,
            crate::protocol::Sequence::new(sequence),
            crate::protocol::RelativeDelta::new(dx).unwrap(),
            crate::protocol::RelativeDelta::new(dy).unwrap(),
        )
    }

    #[tokio::test]
    async fn touch_moves_while_idle_without_buttons_and_is_suppressed_during_pen_contact() {
        let sink = TestSink::default();
        let (input_tx, input_rx) = input_queue::<InputCommand>();
        let worker = tokio::spawn(input_loop(input_rx, PointerDriver::new(sink.clone())));
        let id = SessionId::new("touch-test".to_owned()).unwrap();
        let (abort, _abort_rx) = watch::channel(false);
        let (reply, result) = oneshot::channel();
        input_tx
            .send(InputCommand::BeginSession {
                id: id.clone(),
                credential_lifetime: Duration::from_secs(60),
                abort,
                reply,
            })
            .await
            .unwrap();
        assert!(result.await.unwrap());

        input_tx
            .send(InputCommand::TouchMove(touch_move_sample(
                id.clone(),
                1,
                8.0,
                -5.0,
            )))
            .await
            .unwrap();
        wait_for_frames(&sink, 1).await;
        {
            let frames = sink.frames.lock().unwrap();
            assert_eq!(frames[0].len(), 2);
            assert!(matches!(
                frames[0][0].destructure(),
                EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, 8)
            ));
            assert!(matches!(
                frames[0][1].destructure(),
                EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, -5)
            ));
            assert!(!frames.iter().flatten().any(|event| matches!(
                event.destructure(),
                EventSummary::Key(_, KeyCode::BTN_LEFT, _)
            )));
        }

        input_tx
            .send(InputCommand::Sample(contact_sample(id.clone(), 2)))
            .await
            .unwrap();
        wait_for_frames(&sink, 2).await;
        input_tx
            .send(InputCommand::TouchMove(touch_move_sample(
                id.clone(),
                3,
                30.0,
                20.0,
            )))
            .await
            .unwrap();
        let pen_move = crate::protocol::PenSample::new(
            id.clone(),
            crate::protocol::Sequence::new(4),
            crate::protocol::RelativeDelta::new(3.0).unwrap(),
            crate::protocol::RelativeDelta::new(2.0).unwrap(),
            ContactState::Contact,
        );
        input_tx.send(InputCommand::Sample(pen_move)).await.unwrap();
        wait_for_frames(&sink, 3).await;
        {
            let frames = sink.frames.lock().unwrap();
            assert_eq!(frames.len(), 3, "overlapping touch must emit no frame");
            assert!(matches!(
                frames[1][0].destructure(),
                EventSummary::Key(_, KeyCode::BTN_LEFT, 1)
            ));
            assert!(matches!(
                frames[2][0].destructure(),
                EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, 3)
            ));
            assert!(matches!(
                frames[2][1].destructure(),
                EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, 2)
            ));
        }

        input_tx.send(InputCommand::Shutdown).await.unwrap();
        worker.await.unwrap();
        let frames = sink.frames.lock().unwrap();
        assert!(matches!(
            frames[3][0].destructure(),
            EventSummary::Key(_, KeyCode::BTN_LEFT, 0)
        ));
    }

    #[tokio::test]
    async fn input_worker_releases_contact_on_shutdown() {
        let sink = TestSink::default();
        let (input_tx, input_rx) = input_queue::<InputCommand>();
        let worker = tokio::spawn(input_loop(input_rx, PointerDriver::new(sink.clone())));
        let id = SessionId::new("shutdown-test".to_owned()).unwrap();
        let (abort, _abort_rx) = watch::channel(false);
        let (reply, result) = oneshot::channel();
        input_tx
            .send(InputCommand::BeginSession {
                id: id.clone(),
                credential_lifetime: Duration::from_secs(60),
                abort,
                reply,
            })
            .await
            .unwrap();
        assert!(result.await.unwrap());
        input_tx
            .send(InputCommand::Sample(contact_sample(id, 1)))
            .await
            .unwrap();
        wait_for_frames(&sink, 1).await;

        input_tx.send(InputCommand::Shutdown).await.unwrap();
        worker.await.unwrap();
        let frames = sink.frames.lock().unwrap();
        assert_eq!(frames.len(), 2);
        assert!(matches!(
            frames[1][0].destructure(),
            EventSummary::Key(_, KeyCode::BTN_LEFT, 0)
        ));
    }

    #[tokio::test]
    async fn input_worker_releases_stale_contact_and_closes_session() {
        let sink = TestSink::default();
        let (input_tx, input_rx) = input_queue::<InputCommand>();
        let worker = tokio::spawn(input_loop(input_rx, PointerDriver::new(sink.clone())));
        let id = SessionId::new("timeout-test".to_owned()).unwrap();
        let (abort, mut abort_rx) = watch::channel(false);
        let (reply, result) = oneshot::channel();
        input_tx
            .send(InputCommand::BeginSession {
                id: id.clone(),
                credential_lifetime: Duration::from_secs(60),
                abort,
                reply,
            })
            .await
            .unwrap();
        assert!(result.await.unwrap());
        input_tx
            .send(InputCommand::Sample(contact_sample(id, 1)))
            .await
            .unwrap();
        wait_for_frames(&sink, 1).await;
        tokio::time::timeout(Duration::from_secs(2), abort_rx.changed())
            .await
            .unwrap()
            .unwrap();
        assert!(*abort_rx.borrow());
        wait_for_frames(&sink, 2).await;

        input_tx.send(InputCommand::Shutdown).await.unwrap();
        worker.await.unwrap();
    }
}
