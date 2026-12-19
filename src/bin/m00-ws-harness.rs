//! M00 R04 WebSocket transport research harness (tasks 4.1 and 4.2).
//!
//! RESEARCH-ONLY PLAINTEXT LOOPBACK HARNESS. This binary is isolated from the
//! product path (`src/main.rs`). It listens only on `127.0.0.1` with an
//! ephemeral port and uses plaintext `ws://`. It implements no pairing,
//! authentication, authorization, Origin policy, or production protocol, and
//! must not be treated as production-safe.
//!
//! It measures JSON WebSocket message behavior on loopback: server-ingress
//! event rate, server processing time, client-measured request/response RTT,
//! jitter of those samples, bounded queue occupancy, and deterministic fault
//! scenarios. It never estimates one-way or end-to-end latency.
//!
//! Timing labels:
//! - RTT: one host monotonic clock from just before the client writes an
//!   `event` frame until the matching `ack` frame is received. It includes
//!   client handling, loopback transport, server inbound queueing, server
//!   processing, and server outbound queueing. It is not a one-way or
//!   end-to-end pen-to-application latency.
//! - Server processing: server monotonic time from dequeueing an event in
//!   the worker until its state update and acknowledgement are constructed.
//!   It excludes both queues, socket I/O, and client handling.
//! - Jitter: mean absolute difference between consecutive samples of the
//!   stated timing series, in microseconds.

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message as AxumMessage, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message as ClientWsMessage;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const BIND_IP: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const WS_PATH: &str = "/ws";
const MAX_MESSAGE_BYTES: usize = 4096;
const MAX_SESSION_ID_LEN: usize = 64;
const MAX_RETIRED_SESSIONS: usize = 1024;
const MAX_CAPACITY: usize = 1024;
const DEFAULT_INBOUND_CAPACITY: usize = 32;
const DEFAULT_OUTBOUND_CAPACITY: usize = 16;
const DEFAULT_BASELINE_EVENTS: usize = 300;
const MAX_BASELINE_EVENTS: usize = 10_000;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const SETTLE_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(2);

const RESEARCH_LABEL: &str = "RESEARCH-ONLY plaintext WebSocket on loopback (127.0.0.1). No authentication, \
     authorization, Origin protection, or production protocol; not production-safe.";

#[derive(Debug)]
enum HarnessError {
    Io(String),
    Client(String),
    Json(String),
    Server(String),
    Protocol(String),
    InvalidConfig(String),
    Timeout(&'static str),
}

impl fmt::Display for HarnessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message)
            | Self::Client(message)
            | Self::Json(message)
            | Self::Server(message)
            | Self::Protocol(message)
            | Self::InvalidConfig(message) => f.write_str(message),
            Self::Timeout(what) => write!(f, "timed out after {IO_TIMEOUT:?} waiting for {what}"),
        }
    }
}

impl std::error::Error for HarnessError {}

impl From<io::Error> for HarnessError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<serde_json::Error> for HarnessError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error.to_string())
    }
}

// ---------------------------------------------------------------------------
// JSON protocol: every event envelope carries session_id, seq, and event.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
enum InputEvent {
    #[serde(rename = "contact_down")]
    Down {
        x: i32,
        y: i32,
        pressure: u16,
        tilt_x: i16,
        tilt_y: i16,
    },
    #[serde(rename = "contact_move")]
    Move {
        x: i32,
        y: i32,
        pressure: u16,
        tilt_x: i16,
        tilt_y: i16,
    },
    #[serde(rename = "contact_up")]
    Up,
}

impl InputEvent {
    fn contact_down(x: i32, y: i32, pressure: u16) -> Self {
        Self::Down {
            x,
            y,
            pressure,
            tilt_x: 0,
            tilt_y: 0,
        }
    }

    fn contact_move(index: usize) -> Self {
        let i = i32::try_from(index % 32_768).unwrap_or(0);
        Self::Move {
            x: (i * 37) % 32_768,
            y: (i * 53) % 32_768,
            pressure: u16::try_from(512 + (index % 7_680)).unwrap_or(8_191),
            tilt_x: i16::try_from((index % 127) as i32 - 63).unwrap_or(0),
            tilt_y: i16::try_from((index % 127) as i32 - 63).unwrap_or(0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    Hello {
        session_id: String,
    },
    Event {
        session_id: String,
        seq: u64,
        event: InputEvent,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RejectReason {
    StaleSession,
    StaleSeq,
    InvalidContactTransition,
    SessionInUse,
    InvalidSessionId,
    AlreadyGreeted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerMessage {
    HelloAck {
        session_id: String,
        accepted: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<RejectReason>,
    },
    Ack {
        session_id: String,
        seq: u64,
        accepted: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<RejectReason>,
        server_processing_ns: u64,
        contact_active: bool,
    },
    ProtocolError {
        reason: String,
    },
}

// ---------------------------------------------------------------------------
// Server configuration, bounded queues, and observable state.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct ServerConfig {
    inbound_capacity: usize,
    outbound_capacity: usize,
}

impl ServerConfig {
    fn new(inbound_capacity: usize, outbound_capacity: usize) -> Result<Self, HarnessError> {
        for (name, value) in [
            ("inbound", inbound_capacity),
            ("outbound", outbound_capacity),
        ] {
            if !(1..=MAX_CAPACITY).contains(&value) {
                return Err(HarnessError::InvalidConfig(format!(
                    "{name} queue capacity {value} must be in 1..={MAX_CAPACITY}"
                )));
            }
        }
        Ok(Self {
            inbound_capacity,
            outbound_capacity,
        })
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            inbound_capacity: DEFAULT_INBOUND_CAPACITY,
            outbound_capacity: DEFAULT_OUTBOUND_CAPACITY,
        }
    }
}

/// Controllable server outbound gate used to make the slow-consumer scenario
/// deterministic. It pauses the server writer before socket writes; this is a
/// harness hook, not a network emulator.
#[derive(Clone)]
struct OutboundGate {
    paused: Arc<watch::Sender<bool>>,
}

impl OutboundGate {
    fn new() -> Self {
        let (paused, _) = watch::channel(false);
        Self {
            paused: Arc::new(paused),
        }
    }

    fn pause(&self) {
        self.paused.send_replace(true);
    }

    fn resume(&self) {
        self.paused.send_replace(false);
    }

    async fn wait_open(&self) {
        let mut receiver = self.paused.subscribe();
        if receiver.wait_for(|paused| !*paused).await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

#[derive(Debug, Clone)]
struct ActiveSession {
    conn_id: u64,
    session_id: String,
    last_seq: Option<u64>,
    contact_active: bool,
}

#[derive(Debug, Default)]
struct RetiredSessions {
    ids: HashSet<String>,
    order: VecDeque<String>,
}

impl RetiredSessions {
    fn insert(&mut self, session_id: String) {
        if self.ids.insert(session_id.clone()) {
            self.order.push_back(session_id);
        }
        while self.order.len() > MAX_RETIRED_SESSIONS {
            if let Some(oldest) = self.order.pop_front() {
                self.ids.remove(&oldest);
            }
        }
    }

    fn contains(&self, session_id: &str) -> bool {
        self.ids.contains(session_id)
    }
}

#[derive(Debug, Default)]
struct Hub {
    active: Option<ActiveSession>,
    retired: RetiredSessions,
    connections_opened: u64,
    connections_closed: u64,
    hellos_accepted: u64,
    hellos_rejected: u64,
    events_received: u64,
    events_processed: u64,
    events_accepted: u64,
    events_rejected: u64,
    stale_session_rejections: u64,
    stale_seq_rejections: u64,
    invalid_transition_rejections: u64,
    contact_downs_accepted: u64,
    contact_moves_accepted: u64,
    contact_ups_accepted: u64,
    contact_resets_on_disconnect: u64,
    first_event_received: Option<Instant>,
    last_event_received: Option<Instant>,
    inbound_max_depth: u64,
    inbound_backpressure_waits: u64,
    outbound_max_depth: u64,
    outbound_critical_enqueued: u64,
    outbound_noncritical_enqueued: u64,
    outbound_noncritical_dropped: u64,
    outbound_critical_full_waits: u64,
    outbound_delivered: u64,
}

struct ServerShared {
    config: ServerConfig,
    gate: OutboundGate,
    hub: Mutex<Hub>,
    next_conn_id: AtomicU64,
    writers_holding: AtomicUsize,
}

impl ServerShared {
    fn new(config: ServerConfig) -> Self {
        Self {
            config,
            gate: OutboundGate::new(),
            hub: Mutex::new(Hub::default()),
            next_conn_id: AtomicU64::new(1),
            writers_holding: AtomicUsize::new(0),
        }
    }

    fn lock_hub(&self) -> MutexGuard<'_, Hub> {
        self.hub
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn snapshot(&self) -> ServerSnapshot {
        let hub = self.lock_hub();
        let (span_ns, events_per_s, span_ms) =
            match (hub.first_event_received, hub.last_event_received) {
                (Some(first), Some(last)) if hub.events_received >= 2 => {
                    let span_ns = last.duration_since(first).as_nanos();
                    let rate = (span_ns > 0).then(|| {
                        (hub.events_received - 1) as f64 * 1_000_000_000.0 / span_ns as f64
                    });
                    (Some(span_ns), rate, Some(span_ns as f64 / 1_000_000.0))
                }
                _ => (None, None, None),
            };
        let contact_active = hub
            .active
            .as_ref()
            .is_some_and(|active| active.contact_active);
        ServerSnapshot {
            active_session_id: hub.active.as_ref().map(|active| active.session_id.clone()),
            contact_active,
            inbound_capacity: self.config.inbound_capacity,
            outbound_capacity: self.config.outbound_capacity,
            writers_holding: self.writers_holding.load(Ordering::SeqCst),
            connections_opened: hub.connections_opened,
            connections_closed: hub.connections_closed,
            hellos_accepted: hub.hellos_accepted,
            hellos_rejected: hub.hellos_rejected,
            events_received: hub.events_received,
            events_processed: hub.events_processed,
            events_accepted: hub.events_accepted,
            events_rejected: hub.events_rejected,
            stale_session_rejections: hub.stale_session_rejections,
            stale_seq_rejections: hub.stale_seq_rejections,
            invalid_transition_rejections: hub.invalid_transition_rejections,
            contact_downs_accepted: hub.contact_downs_accepted,
            contact_moves_accepted: hub.contact_moves_accepted,
            contact_ups_accepted: hub.contact_ups_accepted,
            contact_resets_on_disconnect: hub.contact_resets_on_disconnect,
            retired_sessions: hub.retired.ids.len(),
            incoming_events: hub.events_received,
            incoming_span_ns: span_ns,
            incoming_span_ms: span_ms,
            incoming_events_per_s: events_per_s,
            inbound_max_depth: hub.inbound_max_depth,
            inbound_backpressure_waits: hub.inbound_backpressure_waits,
            outbound_max_depth: hub.outbound_max_depth,
            outbound_critical_enqueued: hub.outbound_critical_enqueued,
            outbound_noncritical_enqueued: hub.outbound_noncritical_enqueued,
            outbound_noncritical_dropped: hub.outbound_noncritical_dropped,
            outbound_critical_full_waits: hub.outbound_critical_full_waits,
            outbound_delivered: hub.outbound_delivered,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct ServerSnapshot {
    active_session_id: Option<String>,
    contact_active: bool,
    inbound_capacity: usize,
    outbound_capacity: usize,
    writers_holding: usize,
    connections_opened: u64,
    connections_closed: u64,
    hellos_accepted: u64,
    hellos_rejected: u64,
    events_received: u64,
    events_processed: u64,
    events_accepted: u64,
    events_rejected: u64,
    stale_session_rejections: u64,
    stale_seq_rejections: u64,
    invalid_transition_rejections: u64,
    contact_downs_accepted: u64,
    contact_moves_accepted: u64,
    contact_ups_accepted: u64,
    contact_resets_on_disconnect: u64,
    retired_sessions: usize,
    incoming_events: u64,
    incoming_span_ns: Option<u128>,
    incoming_span_ms: Option<f64>,
    incoming_events_per_s: Option<f64>,
    inbound_max_depth: u64,
    inbound_backpressure_waits: u64,
    outbound_max_depth: u64,
    outbound_critical_enqueued: u64,
    outbound_noncritical_enqueued: u64,
    outbound_noncritical_dropped: u64,
    outbound_critical_full_waits: u64,
    outbound_delivered: u64,
}

// ---------------------------------------------------------------------------
// Bounded queue plumbing and the single-owner session worker.
// ---------------------------------------------------------------------------

struct OutboundFrame {
    text: String,
}

struct InboundItem {
    conn_id: u64,
    session_id: String,
    seq: u64,
    event: InputEvent,
    outbound: mpsc::Sender<OutboundFrame>,
}

struct WriterHoldingGuard {
    shared: Arc<ServerShared>,
}

impl WriterHoldingGuard {
    fn new(shared: Arc<ServerShared>) -> Self {
        shared.writers_holding.fetch_add(1, Ordering::SeqCst);
        Self { shared }
    }
}

impl Drop for WriterHoldingGuard {
    fn drop(&mut self) {
        self.shared.writers_holding.fetch_sub(1, Ordering::SeqCst);
    }
}

fn valid_session_id(session_id: &str) -> bool {
    !session_id.is_empty()
        && session_id.len() <= MAX_SESSION_ID_LEN
        && session_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

async fn enqueue_critical(
    shared: &Arc<ServerShared>,
    sender: &mpsc::Sender<OutboundFrame>,
    text: String,
) -> bool {
    let frame = OutboundFrame { text };
    match sender.try_send(frame) {
        Ok(()) => {
            record_outbound_enqueued(shared, sender.capacity(), true);
            true
        }
        Err(mpsc::error::TrySendError::Full(frame)) => {
            shared.lock_hub().outbound_critical_full_waits += 1;
            match sender.send(frame).await {
                Ok(()) => {
                    record_outbound_enqueued(shared, sender.capacity(), true);
                    true
                }
                Err(_) => false,
            }
        }
        Err(mpsc::error::TrySendError::Closed(_)) => false,
    }
}

fn enqueue_noncritical(
    shared: &Arc<ServerShared>,
    sender: &mpsc::Sender<OutboundFrame>,
    text: String,
) {
    match sender.try_send(OutboundFrame { text }) {
        Ok(()) => record_outbound_enqueued(shared, sender.capacity(), false),
        Err(mpsc::error::TrySendError::Full(_)) => {
            shared.lock_hub().outbound_noncritical_dropped += 1;
        }
        Err(mpsc::error::TrySendError::Closed(_)) => {}
    }
}

fn record_outbound_enqueued(shared: &Arc<ServerShared>, remaining_capacity: usize, critical: bool) {
    let depth = shared
        .config
        .outbound_capacity
        .saturating_sub(remaining_capacity) as u64;
    let mut hub = shared.lock_hub();
    if critical {
        hub.outbound_critical_enqueued += 1;
    } else {
        hub.outbound_noncritical_enqueued += 1;
    }
    hub.outbound_max_depth = hub.outbound_max_depth.max(depth);
}

fn record_inbound_depth(shared: &Arc<ServerShared>, remaining_capacity: usize) {
    let depth = shared
        .config
        .inbound_capacity
        .saturating_sub(remaining_capacity) as u64;
    let mut hub = shared.lock_hub();
    hub.inbound_max_depth = hub.inbound_max_depth.max(depth);
}

/// Reader-side backpressure: wait for inbound capacity; never drop or exceed
/// the configured bound.
async fn enqueue_inbound(
    shared: &Arc<ServerShared>,
    sender: &mpsc::Sender<InboundItem>,
    item: InboundItem,
) {
    match sender.try_send(item) {
        Ok(()) => record_inbound_depth(shared, sender.capacity()),
        Err(mpsc::error::TrySendError::Full(item)) => {
            shared.lock_hub().inbound_backpressure_waits += 1;
            if sender.send(item).await.is_ok() {
                record_inbound_depth(shared, sender.capacity());
            }
        }
        Err(mpsc::error::TrySendError::Closed(_)) => {}
    }
}

fn apply_to_active(
    active: &mut ActiveSession,
    seq: u64,
    event: &InputEvent,
) -> Result<(), RejectReason> {
    if active.last_seq.is_some_and(|last| seq <= last) {
        return Err(RejectReason::StaleSeq);
    }
    let allowed = match event {
        InputEvent::Down { .. } => {
            if active.contact_active {
                false
            } else {
                active.contact_active = true;
                true
            }
        }
        InputEvent::Move { .. } => active.contact_active,
        InputEvent::Up => {
            if active.contact_active {
                active.contact_active = false;
                true
            } else {
                false
            }
        }
    };
    if !allowed {
        return Err(RejectReason::InvalidContactTransition);
    }
    active.last_seq = Some(seq);
    Ok(())
}

struct EventOutcome {
    session_id: String,
    seq: u64,
    accepted: bool,
    reason: Option<RejectReason>,
    contact_active: bool,
    critical: bool,
}

/// Single-owner session logic. A stale session, stale connection, or stale
/// sequence is rejected before any contact state is read or mutated.
fn apply_event(shared: &Arc<ServerShared>, item: &InboundItem) -> EventOutcome {
    let mut hub = shared.lock_hub();
    hub.events_processed += 1;
    let active_matches = hub.active.as_ref().is_some_and(|active| {
        active.conn_id == item.conn_id && active.session_id == item.session_id
    });
    if !active_matches {
        hub.stale_session_rejections += 1;
        hub.events_rejected += 1;
        return EventOutcome {
            session_id: item.session_id.clone(),
            seq: item.seq,
            accepted: false,
            reason: Some(RejectReason::StaleSession),
            contact_active: hub
                .active
                .as_ref()
                .is_some_and(|active| active.contact_active),
            critical: true,
        };
    }

    let (result, contact_active) = {
        let active = hub.active.as_mut().expect("active session checked above");
        let result = apply_to_active(active, item.seq, &item.event);
        (result, active.contact_active)
    };

    let (accepted, reason, critical) = match result {
        Ok(()) => {
            hub.events_accepted += 1;
            match item.event {
                InputEvent::Down { .. } => hub.contact_downs_accepted += 1,
                InputEvent::Move { .. } => hub.contact_moves_accepted += 1,
                InputEvent::Up => hub.contact_ups_accepted += 1,
            }
            let critical = !matches!(item.event, InputEvent::Move { .. });
            (true, None, critical)
        }
        Err(reason) => {
            hub.events_rejected += 1;
            match reason {
                RejectReason::StaleSeq => hub.stale_seq_rejections += 1,
                RejectReason::InvalidContactTransition => hub.invalid_transition_rejections += 1,
                _ => {}
            }
            (false, Some(reason), true)
        }
    };

    EventOutcome {
        session_id: item.session_id.clone(),
        seq: item.seq,
        accepted,
        reason,
        contact_active,
        critical,
    }
}

fn hello_ack_text(
    session_id: &str,
    accepted: bool,
    reason: Option<RejectReason>,
) -> Option<String> {
    serde_json::to_string(&ServerMessage::HelloAck {
        session_id: session_id.to_owned(),
        accepted,
        reason,
    })
    .ok()
}

/// Attempts to greet a connection. Only one active session is permitted.
fn try_greet(
    shared: &Arc<ServerShared>,
    conn_id: u64,
    session_id: &str,
) -> (bool, Option<RejectReason>) {
    let mut hub = shared.lock_hub();
    let reason = if !valid_session_id(session_id) {
        Some(RejectReason::InvalidSessionId)
    } else if hub.active.is_some() {
        Some(RejectReason::SessionInUse)
    } else if hub.retired.contains(session_id) {
        Some(RejectReason::StaleSession)
    } else {
        hub.active = Some(ActiveSession {
            conn_id,
            session_id: session_id.to_owned(),
            last_seq: None,
            contact_active: false,
        });
        hub.hellos_accepted += 1;
        return (true, None);
    };
    hub.hellos_rejected += 1;
    (false, reason)
}

/// Disconnect cleanup: release an active contact and retire the session ID.
/// A connection that has already been superseded cannot clear a newer session.
fn on_connection_closed(shared: &Arc<ServerShared>, conn_id: u64) {
    let mut hub = shared.lock_hub();
    hub.connections_closed += 1;
    let is_active = hub
        .active
        .as_ref()
        .is_some_and(|active| active.conn_id == conn_id);
    if !is_active {
        return;
    }
    if let Some(active) = hub.active.take() {
        if active.contact_active {
            hub.contact_resets_on_disconnect += 1;
        }
        hub.retired.insert(active.session_id);
    }
}

async fn send_protocol_error(
    shared: &Arc<ServerShared>,
    sender: &mpsc::Sender<OutboundFrame>,
    reason: &str,
) {
    if let Ok(text) = serde_json::to_string(&ServerMessage::ProtocolError {
        reason: reason.to_owned(),
    }) {
        enqueue_critical(shared, sender, text).await;
    }
}

async fn worker_loop(shared: Arc<ServerShared>, mut inbound: mpsc::Receiver<InboundItem>) {
    while let Some(item) = inbound.recv().await {
        let started = Instant::now();
        let outcome = apply_event(&shared, &item);
        let processing_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let ack = ServerMessage::Ack {
            session_id: outcome.session_id,
            seq: outcome.seq,
            accepted: outcome.accepted,
            reason: outcome.reason,
            server_processing_ns: processing_ns,
            contact_active: outcome.contact_active,
        };
        let Ok(text) = serde_json::to_string(&ack) else {
            continue;
        };
        if outcome.critical {
            enqueue_critical(&shared, &item.outbound, text).await;
        } else {
            enqueue_noncritical(&shared, &item.outbound, text);
        }
    }
}

async fn connection_loop(socket: WebSocket, state: AppState) {
    let shared = state.shared;
    let conn_id = shared.next_conn_id.fetch_add(1, Ordering::SeqCst);
    shared.lock_hub().connections_opened += 1;

    let (mut sink, mut stream) = socket.split();
    let (outbound_tx, mut outbound_rx) =
        mpsc::channel::<OutboundFrame>(shared.config.outbound_capacity);
    let writer_shared = shared.clone();
    let writer_gate = shared.gate.clone();
    let writer = tokio::spawn(async move {
        while let Some(frame) = outbound_rx.recv().await {
            let holding = WriterHoldingGuard::new(writer_shared.clone());
            writer_gate.wait_open().await;
            drop(holding);
            if sink
                .send(AxumMessage::Text(frame.text.into()))
                .await
                .is_err()
            {
                break;
            }
            writer_shared.lock_hub().outbound_delivered += 1;
        }
    });

    let mut greeted = false;
    loop {
        let frame = match timeout(IO_TIMEOUT, stream.next()).await {
            Err(_) => break,
            Ok(None) => break,
            Ok(Some(Err(_))) => break,
            Ok(Some(Ok(frame))) => frame,
        };
        let text = match frame {
            AxumMessage::Text(text) => text,
            AxumMessage::Binary(_) => {
                send_protocol_error(&shared, &outbound_tx, "binary_not_supported").await;
                continue;
            }
            AxumMessage::Close(_) => break,
            AxumMessage::Ping(_) | AxumMessage::Pong(_) => continue,
        };
        let message = match serde_json::from_str::<ClientMessage>(text.as_str()) {
            Ok(message) => message,
            Err(_) => {
                send_protocol_error(&shared, &outbound_tx, "invalid_json").await;
                continue;
            }
        };
        match message {
            ClientMessage::Hello { session_id } => {
                let (accepted, reason) = if greeted {
                    let mut hub = shared.lock_hub();
                    hub.hellos_rejected += 1;
                    (false, Some(RejectReason::AlreadyGreeted))
                } else {
                    let result = try_greet(&shared, conn_id, &session_id);
                    if result.0 {
                        greeted = true;
                    }
                    result
                };
                if let Some(text) = hello_ack_text(&session_id, accepted, reason) {
                    enqueue_critical(&shared, &outbound_tx, text).await;
                }
            }
            ClientMessage::Event {
                session_id,
                seq,
                event,
            } => {
                if !greeted {
                    send_protocol_error(&shared, &outbound_tx, "hello_required").await;
                    continue;
                }
                {
                    let mut hub = shared.lock_hub();
                    let now = Instant::now();
                    hub.events_received += 1;
                    hub.first_event_received.get_or_insert(now);
                    hub.last_event_received = Some(now);
                }
                let item = InboundItem {
                    conn_id,
                    session_id,
                    seq,
                    event,
                    outbound: outbound_tx.clone(),
                };
                enqueue_inbound(&shared, &state.inbound, item).await;
            }
        }
    }

    on_connection_closed(&shared, conn_id);
    writer.abort();
    let _ = writer.await;
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| connection_loop(socket, state))
}

#[derive(Clone)]
struct AppState {
    shared: Arc<ServerShared>,
    inbound: mpsc::Sender<InboundItem>,
}

struct RunningServer {
    addr: SocketAddr,
    shared: Arc<ServerShared>,
    shutdown: Option<oneshot::Sender<()>>,
    server_task: Option<JoinHandle<Result<(), String>>>,
    worker_task: Option<JoinHandle<()>>,
}

impl RunningServer {
    async fn start(config: ServerConfig) -> Result<Self, HarnessError> {
        let listener = TcpListener::bind(SocketAddr::new(BIND_IP, 0)).await?;
        let addr = listener.local_addr()?;
        if !addr.ip().is_loopback() {
            return Err(HarnessError::Server(format!(
                "refusing non-loopback listener address {addr}"
            )));
        }
        let shared = Arc::new(ServerShared::new(config));
        let (inbound_tx, inbound_rx) = mpsc::channel::<InboundItem>(config.inbound_capacity);
        let worker_task = tokio::spawn(worker_loop(shared.clone(), inbound_rx));
        let state = AppState {
            shared: shared.clone(),
            inbound: inbound_tx,
        };
        let app = Router::new()
            .route(WS_PATH, get(ws_handler))
            .with_state(state);
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let server_task = tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await
                .map_err(|error| error.to_string())
        });
        Ok(Self {
            addr,
            shared,
            shutdown: Some(shutdown_tx),
            server_task: Some(server_task),
            worker_task: Some(worker_task),
        })
    }

    fn url(&self) -> String {
        format!("ws://{}{}", self.addr, WS_PATH)
    }

    fn shared(&self) -> &Arc<ServerShared> {
        &self.shared
    }

    async fn shutdown(mut self) -> Result<(), HarnessError> {
        if let Some(sender) = self.shutdown.take() {
            let _ = sender.send(());
        }
        let mut failure = None;
        if let Some(mut task) = self.server_task.take() {
            match timeout(Duration::from_secs(2), &mut task).await {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(message))) => failure = Some(HarnessError::Server(message)),
                Ok(Err(error)) => {
                    failure = Some(HarnessError::Server(format!("server task failed: {error}")));
                }
                Err(_) => {
                    task.abort();
                    let _ = task.await;
                }
            }
        }
        if let Some(worker) = self.worker_task.take() {
            worker.abort();
            let _ = worker.await;
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        if let Some(sender) = self.shutdown.take() {
            let _ = sender.send(());
        }
        if let Some(task) = self.server_task.take() {
            task.abort();
        }
        if let Some(worker) = self.worker_task.take() {
            worker.abort();
        }
    }
}

// ---------------------------------------------------------------------------
// Reports and timing summaries.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
struct Labels {
    research_only_plaintext: bool,
    scope: &'static str,
    rtt: &'static str,
    server_processing: &'static str,
    jitter: &'static str,
    rate: &'static str,
    queue_policy: &'static str,
    counters: &'static str,
    slow_consumer_control: &'static str,
    one_way_latency: &'static str,
    end_to_end_latency: &'static str,
}

impl Labels {
    fn research_only() -> Self {
        Self {
            research_only_plaintext: true,
            scope: RESEARCH_LABEL,
            rtt: "Client-measured request/response round-trip time on one loopback host: from just before the client serializes/writes an event frame until the matching ack is received. Includes client encode, loopback transport, server inbound queueing, server processing, and server outbound queueing. Not one-way latency and not end-to-end pen-to-application latency.",
            server_processing: "Server worker monotonic time from dequeueing one event through session/sequence/contact validation and state update until its ack is constructed. Excludes inbound queueing, outbound queueing, socket I/O, and client handling.",
            jitter: "Mean absolute difference between consecutive samples of the stated timing series, in microseconds; reported for both RTT and server processing time. It is not packet delay variation from a network capture.",
            rate: "Server-ingress event-envelope rate: (events_received - 1) / (last receive instant - first receive instant), using server monotonic time. Scripted loopback event rates are not Wi-Fi or production throughput.",
            queue_policy: "Tokio mpsc bounded queues. Inbound events wait for capacity. Outbound accepted contact-move acks are dropped when the outbound queue is full; contact transitions, rejected events, hello, and protocol responses wait for capacity. The writer may hold at most one dequeued frame outside the bounded channel.",
            counters: "Queue and outbound delivery counters cover every server frame for the server lifetime, including HelloAck (so outbound_delivered includes the initial hello acknowledgement). Each scenario uses a fresh server.",
            slow_consumer_control: "Deterministic controllable slow consumer: the harness pauses the server outbound writer before socket writes, so no frames are consumed while paused. This tests the bounded application queue and drop policy, not OS/TCP buffer sizing or Wi-Fi behavior.",
            one_way_latency: "NOT MEASURED: no clock-synchronization method or error bounds are used; RTT is not reported as one-way latency.",
            end_to_end_latency: "NOT MEASURED: this loopback harness has no browser, uinput, compositor, or application path.",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct IncomingRate {
    events_received: u64,
    span_ms: Option<f64>,
    events_per_s: Option<f64>,
    method: &'static str,
}

impl IncomingRate {
    fn from_snapshot(snapshot: &ServerSnapshot) -> Self {
        Self {
            events_received: snapshot.events_received,
            span_ms: snapshot.incoming_span_ms,
            events_per_s: snapshot.incoming_events_per_s,
            method: "server monotonic first-to-last Event receive span: (events_received - 1) / span_s; no rate when fewer than two events or zero span",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct TimingSummary {
    samples: usize,
    min_us: f64,
    mean_us: f64,
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    max_us: f64,
    jitter_mean_abs_successive_diff_us: Option<f64>,
    percentile_method: &'static str,
}

fn summarize_ns(samples: &[u64]) -> Option<TimingSummary> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let ns_to_us = |value: u64| value as f64 / 1_000.0;
    let percentile = |p: usize| -> f64 {
        let rank = (p * sorted.len()).div_ceil(100).saturating_sub(1);
        ns_to_us(sorted[rank.min(sorted.len() - 1)])
    };
    let sum: u128 = samples.iter().map(|value| u128::from(*value)).sum();
    let mean_us = (sum as f64 / samples.len() as f64) / 1_000.0;
    let jitter_mean_abs_successive_diff_us = if samples.len() >= 2 {
        let diffs: u128 = samples
            .windows(2)
            .map(|pair| u128::from(pair[0].abs_diff(pair[1])))
            .sum();
        Some((diffs as f64 / (samples.len() - 1) as f64) / 1_000.0)
    } else {
        None
    };
    Some(TimingSummary {
        samples: samples.len(),
        min_us: ns_to_us(sorted[0]),
        mean_us,
        p50_us: percentile(50),
        p95_us: percentile(95),
        p99_us: percentile(99),
        max_us: ns_to_us(sorted[sorted.len() - 1]),
        jitter_mean_abs_successive_diff_us,
        percentile_method: "nearest-rank",
    })
}

#[derive(Debug, Clone, Serialize)]
struct QueueReport {
    inbound_capacity: usize,
    inbound_max_depth: u64,
    inbound_backpressure_waits: u64,
    outbound_capacity: usize,
    outbound_max_depth: u64,
    outbound_critical_enqueued: u64,
    outbound_noncritical_enqueued: u64,
    outbound_noncritical_dropped: u64,
    outbound_critical_full_waits: u64,
    outbound_delivered: u64,
}

impl QueueReport {
    fn from_snapshot(snapshot: &ServerSnapshot) -> Self {
        Self {
            inbound_capacity: snapshot.inbound_capacity,
            inbound_max_depth: snapshot.inbound_max_depth,
            inbound_backpressure_waits: snapshot.inbound_backpressure_waits,
            outbound_capacity: snapshot.outbound_capacity,
            outbound_max_depth: snapshot.outbound_max_depth,
            outbound_critical_enqueued: snapshot.outbound_critical_enqueued,
            outbound_noncritical_enqueued: snapshot.outbound_noncritical_enqueued,
            outbound_noncritical_dropped: snapshot.outbound_noncritical_dropped,
            outbound_critical_full_waits: snapshot.outbound_critical_full_waits,
            outbound_delivered: snapshot.outbound_delivered,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct BaselineReport {
    events_sent: usize,
    events_accepted: u64,
    events_rejected: u64,
    contact_down_acks: u64,
    contact_move_acks: u64,
    contact_up_acks: u64,
    incoming_rate: IncomingRate,
    server_processing: TimingSummary,
    rtt: TimingSummary,
    queues: QueueReport,
    server_contact_active_after_events: bool,
}

#[derive(Debug, Clone, Serialize)]
struct SlowConsumerReport {
    outbound_capacity: usize,
    burst_moves: usize,
    delivered_total_acks: usize,
    delivered_contact_down_acks: u64,
    delivered_contact_up_acks: u64,
    delivered_move_acks: u64,
    dropped_move_acks: u64,
    critical_full_waits: u64,
    queue_full_before_resume: bool,
    server_contact_released_before_resume: bool,
    critical_transitions_preserved: bool,
    queues: QueueReport,
    rtt_note: &'static str,
}

#[derive(Debug, Clone, Serialize)]
struct DisconnectReconnectReport {
    old_session: String,
    new_session: String,
    contact_active_before_disconnect: bool,
    server_observed_contact_reset: bool,
    reset_reason: &'static str,
    active_contact_after_disconnect: bool,
    reconnect_accepted: bool,
    new_session_first_seq: u64,
    new_session_events_accepted: u64,
    server_contact_resets_on_disconnect: u64,
    final_active_session_after_cleanup: Option<String>,
    queues: QueueReport,
}

#[derive(Debug, Clone, Serialize)]
struct StaleSessionReport {
    old_session: String,
    new_session: String,
    disconnect_reset_observed: bool,
    reconnect_accepted: bool,
    duplicate_seq_rejected: bool,
    stale_events_sent: usize,
    stale_session_rejections_observed: u64,
    new_session_contact_preserved_during_stale_events: bool,
    stale_events_ack_contact_active: bool,
    new_session_valid_up_accepted: bool,
    stale_session_hello_rejected: bool,
    final_active_session_after_cleanup: Option<String>,
    server_stale_session_rejections: u64,
    server_stale_seq_rejections: u64,
    server_contact_resets_on_disconnect: u64,
    queues: QueueReport,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "scenario", rename_all = "snake_case")]
enum ScenarioReport {
    LoopbackBaseline(BaselineReport),
    SlowConsumer(SlowConsumerReport),
    DisconnectReconnect(DisconnectReconnectReport),
    StaleSession(StaleSessionReport),
}

#[derive(Debug, Clone, Serialize)]
struct HarnessReport {
    harness: &'static str,
    labels: Labels,
    scenarios: Vec<ScenarioReport>,
}

// ---------------------------------------------------------------------------
// Loopback client helpers.
// ---------------------------------------------------------------------------

type ClientSocket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

struct HarnessClient {
    socket: ClientSocket,
    session_id: String,
}

#[derive(Debug, Clone)]
struct AckFields {
    session_id: String,
    seq: u64,
    accepted: bool,
    reason: Option<RejectReason>,
    server_processing_ns: u64,
    contact_active: bool,
}

async fn open_raw_client(server: &RunningServer) -> Result<ClientSocket, HarnessError> {
    let (socket, _response) = timeout(IO_TIMEOUT, connect_async(server.url().as_str()))
        .await
        .map_err(|_| HarnessError::Timeout("client WebSocket connect"))?
        .map_err(|error| HarnessError::Client(format!("connect failed: {error}")))?;
    Ok(socket)
}

async fn send_client_message(
    socket: &mut ClientSocket,
    message: &ClientMessage,
) -> Result<(), HarnessError> {
    let text = serde_json::to_string(message)?;
    timeout(IO_TIMEOUT, socket.send(ClientWsMessage::Text(text.into())))
        .await
        .map_err(|_| HarnessError::Timeout("client WebSocket write"))?
        .map_err(|error| HarnessError::Client(format!("write failed: {error}")))
}

async fn read_server_message(socket: &mut ClientSocket) -> Result<ServerMessage, HarnessError> {
    loop {
        let next = timeout(IO_TIMEOUT, socket.next())
            .await
            .map_err(|_| HarnessError::Timeout("server WebSocket frame"))?
            .ok_or_else(|| {
                HarnessError::Protocol("connection ended before a server message".to_owned())
            })?
            .map_err(|error| HarnessError::Client(format!("read failed: {error}")))?;
        match next {
            ClientWsMessage::Text(text) => return Ok(serde_json::from_str(text.as_str())?),
            ClientWsMessage::Close(frame) => {
                return Err(HarnessError::Protocol(format!(
                    "server closed WebSocket while a message was expected: {frame:?}"
                )));
            }
            _ => {}
        }
    }
}

fn into_ack(message: ServerMessage) -> Result<AckFields, HarnessError> {
    match message {
        ServerMessage::Ack {
            session_id,
            seq,
            accepted,
            reason,
            server_processing_ns,
            contact_active,
        } => Ok(AckFields {
            session_id,
            seq,
            accepted,
            reason,
            server_processing_ns,
            contact_active,
        }),
        other => Err(HarnessError::Protocol(format!(
            "expected ack, received {other:?}"
        ))),
    }
}

async fn send_event(
    socket: &mut ClientSocket,
    session_id: &str,
    seq: u64,
    event: InputEvent,
) -> Result<(), HarnessError> {
    send_client_message(
        socket,
        &ClientMessage::Event {
            session_id: session_id.to_owned(),
            seq,
            event,
        },
    )
    .await
}

async fn send_event_and_ack(
    socket: &mut ClientSocket,
    session_id: &str,
    seq: u64,
    event: InputEvent,
) -> Result<AckFields, HarnessError> {
    send_event(socket, session_id, seq, event).await?;
    into_ack(read_server_message(socket).await?)
}

async fn open_session(
    server: &RunningServer,
    session_id: &str,
) -> Result<HarnessClient, HarnessError> {
    let mut socket = open_raw_client(server).await?;
    send_client_message(
        &mut socket,
        &ClientMessage::Hello {
            session_id: session_id.to_owned(),
        },
    )
    .await?;
    match read_server_message(&mut socket).await? {
        ServerMessage::HelloAck {
            session_id: echoed,
            accepted: true,
            reason: None,
        } if echoed == session_id => Ok(HarnessClient {
            socket,
            session_id: session_id.to_owned(),
        }),
        other => Err(HarnessError::Protocol(format!(
            "session {session_id} was not accepted: {other:?}"
        ))),
    }
}

impl HarnessClient {
    fn session_id(&self) -> &str {
        &self.session_id
    }

    async fn event_and_ack(
        &mut self,
        seq: u64,
        event: InputEvent,
    ) -> Result<AckFields, HarnessError> {
        send_event_and_ack(&mut self.socket, &self.session_id, seq, event).await
    }

    async fn close(mut self) {
        let _ = timeout(IO_TIMEOUT, self.socket.close(None)).await;
    }
}

async fn wait_until<F>(
    shared: &Arc<ServerShared>,
    what: &str,
    mut condition: F,
) -> Result<ServerSnapshot, HarnessError>
where
    F: FnMut(&ServerSnapshot) -> bool,
{
    let deadline = tokio::time::Instant::now() + SETTLE_TIMEOUT;
    loop {
        let snapshot = shared.snapshot();
        if condition(&snapshot) {
            return Ok(snapshot);
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(HarnessError::Protocol(format!(
                "timed out after {SETTLE_TIMEOUT:?} waiting for {what}; last snapshot: {snapshot:?}"
            )));
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

async fn wait_for_all_connections_closed(
    shared: &Arc<ServerShared>,
) -> Result<ServerSnapshot, HarnessError> {
    wait_until(
        shared,
        "all WebSocket connections to close and clean up",
        |snapshot| {
            snapshot.connections_closed == snapshot.connections_opened
                && snapshot.active_session_id.is_none()
        },
    )
    .await
}

fn require_accepted_ack(
    ack: &AckFields,
    session_id: &str,
    seq: u64,
    expected_contact_active: bool,
) -> Result<(), HarnessError> {
    if ack.accepted
        && ack.reason.is_none()
        && ack.session_id == session_id
        && ack.seq == seq
        && ack.contact_active == expected_contact_active
    {
        Ok(())
    } else {
        Err(HarnessError::Protocol(format!(
            "unexpected ack for session {session_id} seq {seq}: {ack:?}"
        )))
    }
}

// ---------------------------------------------------------------------------
// Scenarios.
// ---------------------------------------------------------------------------

async fn run_baseline(config: ServerConfig, events: usize) -> Result<ScenarioReport, HarnessError> {
    if !(2..=MAX_BASELINE_EVENTS).contains(&events) {
        return Err(HarnessError::InvalidConfig(format!(
            "baseline events {events} must be in 2..={MAX_BASELINE_EVENTS} (contact_down + contact_up minimum)"
        )));
    }
    let server = RunningServer::start(config).await?;
    let result = baseline_inner(&server, events).await;
    let shutdown = server.shutdown().await;
    match (result, shutdown) {
        (Ok(report), Ok(())) => Ok(ScenarioReport::LoopbackBaseline(report)),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

async fn baseline_inner(
    server: &RunningServer,
    total_events: usize,
) -> Result<BaselineReport, HarnessError> {
    let mut client = open_session(server, "loopback-baseline").await?;
    let session_id = client.session_id().to_owned();
    let mut rtt_ns = Vec::with_capacity(total_events);
    let mut processing_ns = Vec::with_capacity(total_events);
    let mut contact_down_acks = 0_u64;
    let mut contact_move_acks = 0_u64;
    let mut contact_up_acks = 0_u64;

    for seq in 0..total_events {
        let (event, expected_contact) = if seq == 0 {
            (InputEvent::contact_down(4096, 3072, 1024), true)
        } else if seq == total_events - 1 {
            (InputEvent::Up, false)
        } else {
            (InputEvent::contact_move(seq - 1), true)
        };
        let started = Instant::now();
        let ack = client.event_and_ack(seq as u64, event).await?;
        rtt_ns.push(u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX));
        require_accepted_ack(&ack, &session_id, seq as u64, expected_contact)?;
        processing_ns.push(ack.server_processing_ns);
        if seq == 0 {
            contact_down_acks += 1;
        } else if seq == total_events - 1 {
            contact_up_acks += 1;
        } else {
            contact_move_acks += 1;
        }
    }

    let snapshot = wait_until(
        server.shared(),
        "baseline acks to be counted as delivered",
        |s| {
            s.events_processed == total_events as u64
                && s.outbound_delivered == (total_events + 1) as u64
        },
    )
    .await?;
    client.close().await;
    wait_for_all_connections_closed(server.shared()).await?;

    let server_processing = summarize_ns(&processing_ns).ok_or_else(|| {
        HarnessError::Protocol("baseline produced no processing samples".to_owned())
    })?;
    let rtt = summarize_ns(&rtt_ns)
        .ok_or_else(|| HarnessError::Protocol("baseline produced no RTT samples".to_owned()))?;
    Ok(BaselineReport {
        events_sent: total_events,
        events_accepted: snapshot.events_accepted,
        events_rejected: snapshot.events_rejected,
        contact_down_acks,
        contact_move_acks,
        contact_up_acks,
        incoming_rate: IncomingRate::from_snapshot(&snapshot),
        server_processing,
        rtt,
        queues: QueueReport::from_snapshot(&snapshot),
        server_contact_active_after_events: snapshot.contact_active,
    })
}

async fn run_slow_consumer(config: ServerConfig) -> Result<ScenarioReport, HarnessError> {
    let server = RunningServer::start(config).await?;
    let result = slow_consumer_inner(&server, config).await;
    let shutdown = server.shutdown().await;
    match (result, shutdown) {
        (Ok(report), Ok(())) => Ok(ScenarioReport::SlowConsumer(report)),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

async fn slow_consumer_inner(
    server: &RunningServer,
    config: ServerConfig,
) -> Result<SlowConsumerReport, HarnessError> {
    let capacity = config.outbound_capacity;
    let burst_moves = capacity * 4;
    let up_seq = (burst_moves + 1) as u64;
    let mut client = open_session(server, "slow-consumer").await?;
    let session_id = client.session_id().to_owned();
    let shared = server.shared();

    // Pause before sending contact_down, then wait until its critical ack has
    // been dequeued by the writer and is held at the gate. This makes the
    // starting occupancy deterministic.
    shared.gate.pause();
    send_event(
        &mut client.socket,
        &session_id,
        0,
        InputEvent::contact_down(1024, 2048, 512),
    )
    .await?;
    wait_until(
        shared,
        "contact_down ack to be held by paused writer",
        |s| {
            s.writers_holding == 1
                && s.events_processed == 1
                && s.events_accepted == 1
                && s.contact_active
                && s.outbound_critical_enqueued == 2
                && s.outbound_delivered == 1
        },
    )
    .await?;

    for seq in 1..=burst_moves as u64 {
        send_event(
            &mut client.socket,
            &session_id,
            seq,
            InputEvent::contact_move(seq as usize),
        )
        .await?;
    }
    send_event(&mut client.socket, &session_id, up_seq, InputEvent::Up).await?;

    let before_resume = wait_until(
        shared,
        "outbound queue saturation with contact_up waiting",
        |s| {
            s.events_processed == (burst_moves + 2) as u64
                && s.contact_ups_accepted == 1
                && !s.contact_active
                && s.outbound_noncritical_dropped == (burst_moves - capacity) as u64
                && s.outbound_noncritical_enqueued == capacity as u64
                && s.outbound_max_depth == capacity as u64
                && s.outbound_critical_full_waits == 1
                && s.writers_holding == 1
        },
    )
    .await?;
    let queue_full_before_resume = before_resume.outbound_max_depth == capacity as u64
        && before_resume.outbound_noncritical_dropped > 0;
    let server_contact_released_before_resume =
        !before_resume.contact_active && before_resume.contact_ups_accepted == 1;

    shared.gate.resume();
    let mut delivered_total_acks = 0_usize;
    let mut delivered_contact_down_acks = 0_u64;
    let mut delivered_contact_up_acks = 0_u64;
    let mut delivered_move_acks = 0_u64;
    loop {
        let ack = into_ack(read_server_message(&mut client.socket).await?)?;
        delivered_total_acks += 1;
        if ack.seq == 0 {
            require_accepted_ack(&ack, &session_id, 0, true)?;
            delivered_contact_down_acks += 1;
        } else if ack.seq == up_seq {
            require_accepted_ack(&ack, &session_id, up_seq, false)?;
            delivered_contact_up_acks += 1;
            break;
        } else {
            require_accepted_ack(&ack, &session_id, ack.seq, true)?;
            delivered_move_acks += 1;
        }
        if delivered_total_acks > capacity + 2 {
            return Err(HarnessError::Protocol(
                "slow-consumer scenario received more acks than can be preserved".to_owned(),
            ));
        }
    }
    let expected_delivered = (capacity + 3) as u64;
    let after_resume = wait_until(shared, "paused writer to drain preserved acks", |s| {
        s.outbound_delivered == expected_delivered
            && s.outbound_critical_enqueued == 3
            && s.writers_holding == 0
    })
    .await?;
    client.close().await;
    wait_for_all_connections_closed(shared).await?;

    let critical_transitions_preserved = delivered_contact_down_acks == 1
        && delivered_contact_up_acks == 1
        && after_resume.contact_downs_accepted == 1
        && after_resume.contact_ups_accepted == 1
        && delivered_move_acks == capacity as u64
        && after_resume.outbound_noncritical_dropped == (burst_moves - capacity) as u64;

    Ok(SlowConsumerReport {
        outbound_capacity: capacity,
        burst_moves,
        delivered_total_acks,
        delivered_contact_down_acks,
        delivered_contact_up_acks,
        delivered_move_acks,
        dropped_move_acks: after_resume.outbound_noncritical_dropped,
        critical_full_waits: after_resume.outbound_critical_full_waits,
        queue_full_before_resume,
        server_contact_released_before_resume,
        critical_transitions_preserved,
        queues: QueueReport::from_snapshot(&after_resume),
        rtt_note: "NOT MEASURED in this scenario: outbound delivery was intentionally paused; only delivery and drop counts are reported.",
    })
}

async fn run_disconnect_reconnect(config: ServerConfig) -> Result<ScenarioReport, HarnessError> {
    let server = RunningServer::start(config).await?;
    let result = disconnect_reconnect_inner(&server).await;
    let shutdown = server.shutdown().await;
    match (result, shutdown) {
        (Ok(report), Ok(())) => Ok(ScenarioReport::DisconnectReconnect(report)),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

async fn disconnect_reconnect_inner(
    server: &RunningServer,
) -> Result<DisconnectReconnectReport, HarnessError> {
    let old_session = "reconnect-old";
    let new_session = "reconnect-new";
    let shared = server.shared();
    let mut old_client = open_session(server, old_session).await?;
    let down = old_client
        .event_and_ack(0, InputEvent::contact_down(1024, 2048, 512))
        .await?;
    require_accepted_ack(&down, old_session, 0, true)?;
    let moved = old_client
        .event_and_ack(1, InputEvent::contact_move(1))
        .await?;
    require_accepted_ack(&moved, old_session, 1, true)?;
    let before_disconnect = wait_until(shared, "old session acks to be delivered", |s| {
        s.outbound_delivered == 3 && s.contact_active
    })
    .await?;

    // Abrupt transport loss during active contact: no WebSocket Close frame.
    drop(old_client);
    let after_disconnect = wait_until(shared, "active-contact disconnect cleanup", |s| {
        s.active_session_id.is_none()
            && !s.contact_active
            && s.connections_closed == s.connections_opened
            && s.contact_resets_on_disconnect >= 1
    })
    .await?;
    let server_observed_contact_reset = after_disconnect.contact_resets_on_disconnect
        == before_disconnect.contact_resets_on_disconnect + 1
        && !after_disconnect.contact_active;

    let mut new_client = open_session(server, new_session).await?;
    let reconnected = shared.snapshot();
    let reconnect_accepted = reconnected.active_session_id.as_deref() == Some(new_session);
    let new_down = new_client
        .event_and_ack(0, InputEvent::contact_down(8192, 6144, 2048))
        .await?;
    require_accepted_ack(&new_down, new_session, 0, true)?;
    let new_move = new_client
        .event_and_ack(1, InputEvent::contact_move(2))
        .await?;
    require_accepted_ack(&new_move, new_session, 1, true)?;
    let new_up = new_client.event_and_ack(2, InputEvent::Up).await?;
    require_accepted_ack(&new_up, new_session, 2, false)?;
    let new_session_events_accepted = [new_down.accepted, new_move.accepted, new_up.accepted]
        .into_iter()
        .filter(|accepted| *accepted)
        .count() as u64;
    new_client.close().await;
    let final_snapshot = wait_for_all_connections_closed(shared).await?;

    Ok(DisconnectReconnectReport {
        old_session: old_session.to_owned(),
        new_session: new_session.to_owned(),
        contact_active_before_disconnect: before_disconnect.contact_active,
        server_observed_contact_reset,
        reset_reason: if server_observed_contact_reset {
            "disconnect"
        } else {
            "not_observed"
        },
        active_contact_after_disconnect: after_disconnect.contact_active,
        reconnect_accepted,
        new_session_first_seq: 0,
        new_session_events_accepted,
        server_contact_resets_on_disconnect: final_snapshot.contact_resets_on_disconnect,
        final_active_session_after_cleanup: final_snapshot.active_session_id.clone(),
        queues: QueueReport::from_snapshot(&final_snapshot),
    })
}

async fn run_stale_session(config: ServerConfig) -> Result<ScenarioReport, HarnessError> {
    let server = RunningServer::start(config).await?;
    let result = stale_session_inner(&server).await;
    let shutdown = server.shutdown().await;
    match (result, shutdown) {
        (Ok(report), Ok(())) => Ok(ScenarioReport::StaleSession(report)),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

async fn stale_session_inner(server: &RunningServer) -> Result<StaleSessionReport, HarnessError> {
    let old_session = "stale-old";
    let new_session = "stale-new";
    let shared = server.shared();

    let mut old_client = open_session(server, old_session).await?;
    let old_down = old_client
        .event_and_ack(0, InputEvent::contact_down(1024, 2048, 512))
        .await?;
    require_accepted_ack(&old_down, old_session, 0, true)?;
    drop(old_client);
    let after_disconnect = wait_until(shared, "stale scenario disconnect cleanup", |s| {
        s.active_session_id.is_none()
            && !s.contact_active
            && s.connections_closed == s.connections_opened
            && s.contact_resets_on_disconnect >= 1
    })
    .await?;
    let disconnect_reset_observed =
        after_disconnect.contact_resets_on_disconnect == 1 && !after_disconnect.contact_active;

    let mut new_client = open_session(server, new_session).await?;
    let reconnected = shared.snapshot();
    let reconnect_accepted = reconnected.active_session_id.as_deref() == Some(new_session);
    let new_down = new_client
        .event_and_ack(0, InputEvent::contact_down(8192, 6144, 2048))
        .await?;
    require_accepted_ack(&new_down, new_session, 0, true)?;

    // A duplicated sequence number must not mutate the new session's contact.
    let duplicate = new_client
        .event_and_ack(0, InputEvent::contact_move(0))
        .await?;
    let duplicate_seq_rejected = !duplicate.accepted
        && duplicate.reason == Some(RejectReason::StaleSeq)
        && duplicate.session_id == new_session
        && duplicate.contact_active;

    // Messages claiming the retired session on the new connection must be
    // rejected as stale_session before reading or mutating contact state.
    let stale_events = [
        (2_u64, InputEvent::Up),
        (3_u64, InputEvent::contact_down(1, 1, 1)),
        (4_u64, InputEvent::contact_move(3)),
    ];
    let mut stale_session_rejections_observed = 0_u64;
    let mut stale_events_ack_contact_active = true;
    let mut preserved = true;
    for (seq, event) in stale_events {
        let ack = send_event_and_ack(&mut new_client.socket, old_session, seq, event).await?;
        if !ack.accepted
            && ack.reason == Some(RejectReason::StaleSession)
            && ack.session_id == old_session
            && ack.seq == seq
        {
            stale_session_rejections_observed += 1;
        } else {
            preserved = false;
        }
        if !ack.contact_active {
            stale_events_ack_contact_active = false;
            preserved = false;
        }
    }
    let during_stale = shared.snapshot();
    let new_session_contact_preserved_during_stale_events = preserved
        && during_stale.contact_active
        && during_stale.active_session_id.as_deref() == Some(new_session);

    // New-session seq 2 was not consumed by the rejected stale seq 2..4.
    let valid_up = new_client.event_and_ack(2, InputEvent::Up).await?;
    require_accepted_ack(&valid_up, new_session, 2, false)?;
    new_client.close().await;
    wait_for_all_connections_closed(shared).await?;

    // A retired session ID cannot be claimed on a fresh connection.
    let mut third = open_raw_client(server).await?;
    send_client_message(
        &mut third,
        &ClientMessage::Hello {
            session_id: old_session.to_owned(),
        },
    )
    .await?;
    let stale_hello_rejected = matches!(
        read_server_message(&mut third).await?,
        ServerMessage::HelloAck {
            accepted: false,
            reason: Some(RejectReason::StaleSession),
            ..
        }
    );
    let _ = timeout(IO_TIMEOUT, third.close(None)).await;
    let final_snapshot = wait_for_all_connections_closed(shared).await?;

    Ok(StaleSessionReport {
        old_session: old_session.to_owned(),
        new_session: new_session.to_owned(),
        disconnect_reset_observed,
        reconnect_accepted,
        duplicate_seq_rejected,
        stale_events_sent: 3,
        stale_session_rejections_observed,
        new_session_contact_preserved_during_stale_events,
        stale_events_ack_contact_active,
        new_session_valid_up_accepted: true,
        stale_session_hello_rejected: stale_hello_rejected,
        final_active_session_after_cleanup: final_snapshot.active_session_id.clone(),
        server_stale_session_rejections: final_snapshot.stale_session_rejections,
        server_stale_seq_rejections: final_snapshot.stale_seq_rejections,
        server_contact_resets_on_disconnect: final_snapshot.contact_resets_on_disconnect,
        queues: QueueReport::from_snapshot(&final_snapshot),
    })
}

// ---------------------------------------------------------------------------
// Command line interface.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliScenario {
    All,
    Baseline,
    SlowConsumer,
    DisconnectReconnect,
    StaleSession,
}

#[derive(Debug, Clone)]
struct Cli {
    scenario: CliScenario,
    json: bool,
    baseline_events: usize,
    config: ServerConfig,
}

enum ParseOutcome {
    Run(Cli),
    Help,
}

const HELP_TEXT: &str = "\
m00-ws-harness: M00 R04 research-only JSON WebSocket transport harness

RESEARCH-ONLY PLAINTEXT LOOPBACK. Binds only to 127.0.0.1 on an ephemeral port
and uses ws:// without authentication, authorization, or Origin checks.
No production path or protocol is provided. Do not expose it on a network.

Usage:
  m00-ws-harness [SCENARIO] [OPTIONS]
  m00-ws-harness --help

Scenarios (each starts a fresh loopback server):
  all                  Run every scenario (default)
  baseline             Sequential event/ack loopback baseline with RTT/rate/jitter
  slow-consumer        Pause server outbound writer, saturate bounded queue, resume
  disconnect-reconnect Drop transport during active contact, then reconnect anew
  stale-session        Reject old-session events/seq/Hello against a new session

Options:
  --events N              Baseline event count, including contact_down and contact_up (default 300, range 2..=10000)
  --inbound-capacity N    Bounded server inbound queue capacity (default 32, range 1..=1024)
  --outbound-capacity N   Bounded server outbound queue capacity (default 16, range 1..=1024)
  --json                  Print one JSON report to stdout; otherwise print a labeled header and pretty JSON
  --help, -h              Show this help

Timing labels:
  RTT is a client-measured request/response round trip on loopback, including
  queueing, server processing, and socket I/O. It is NOT one-way latency and
  NOT end-to-end pen-to-application latency.
  Server processing time excludes queueing and socket I/O.
  Jitter is the mean absolute difference between consecutive samples of the
  stated series. One-way and end-to-end latency are NOT MEASURED.
";

impl Cli {
    fn parse_from<I>(args: I) -> Result<ParseOutcome, String>
    where
        I: IntoIterator<Item = String>,
    {
        let mut scenario = CliScenario::All;
        let mut scenario_set = false;
        let mut json = false;
        let mut baseline_events = DEFAULT_BASELINE_EVENTS;
        let mut inbound_capacity = DEFAULT_INBOUND_CAPACITY;
        let mut outbound_capacity = DEFAULT_OUTBOUND_CAPACITY;
        let mut args = args.into_iter();

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--help" | "-h" => return Ok(ParseOutcome::Help),
                "--json" => json = true,
                "--events" => {
                    baseline_events = parse_usize("--events", args.next())?;
                }
                "--inbound-capacity" => {
                    inbound_capacity = parse_usize("--inbound-capacity", args.next())?;
                }
                "--outbound-capacity" => {
                    outbound_capacity = parse_usize("--outbound-capacity", args.next())?;
                }
                other if other.starts_with('-') => {
                    return Err(format!("unknown option: {other} (use --help)"));
                }
                other => {
                    if scenario_set {
                        return Err(format!(
                            "unexpected extra scenario argument: {other} (use --help)"
                        ));
                    }
                    scenario = match other {
                        "all" => CliScenario::All,
                        "baseline" => CliScenario::Baseline,
                        "slow-consumer" => CliScenario::SlowConsumer,
                        "disconnect-reconnect" => CliScenario::DisconnectReconnect,
                        "stale-session" => CliScenario::StaleSession,
                        _ => return Err(format!("unknown scenario: {other} (use --help)")),
                    };
                    scenario_set = true;
                }
            }
        }

        if !(2..=MAX_BASELINE_EVENTS).contains(&baseline_events) {
            return Err(format!(
                "--events {baseline_events} must be in 2..={MAX_BASELINE_EVENTS}"
            ));
        }
        let config = ServerConfig::new(inbound_capacity, outbound_capacity)
            .map_err(|error| error.to_string())?;
        Ok(ParseOutcome::Run(Cli {
            scenario,
            json,
            baseline_events,
            config,
        }))
    }
}

fn parse_usize(option: &str, raw: Option<String>) -> Result<usize, String> {
    let raw = raw.ok_or_else(|| format!("{option} requires a value"))?;
    raw.parse::<usize>()
        .map_err(|_| format!("invalid {option} value: {raw}"))
}

async fn execute_scenarios(cli: &Cli) -> Result<HarnessReport, HarnessError> {
    let mut scenarios = Vec::new();
    if matches!(cli.scenario, CliScenario::All | CliScenario::Baseline) {
        scenarios.push(run_baseline(cli.config, cli.baseline_events).await?);
    }
    if matches!(cli.scenario, CliScenario::All | CliScenario::SlowConsumer) {
        scenarios.push(run_slow_consumer(cli.config).await?);
    }
    if matches!(
        cli.scenario,
        CliScenario::All | CliScenario::DisconnectReconnect
    ) {
        scenarios.push(run_disconnect_reconnect(cli.config).await?);
    }
    if matches!(cli.scenario, CliScenario::All | CliScenario::StaleSession) {
        scenarios.push(run_stale_session(cli.config).await?);
    }
    Ok(HarnessReport {
        harness: "m00-ws-harness",
        labels: Labels::research_only(),
        scenarios,
    })
}

fn print_report(report: &HarnessReport, json_only: bool) -> Result<(), HarnessError> {
    if json_only {
        println!("{}", serde_json::to_string_pretty(report)?);
        return Ok(());
    }
    println!("{RESEARCH_LABEL}");
    println!("one-way latency: {}", report.labels.one_way_latency);
    println!("end-to-end latency: {}", report.labels.end_to_end_latency);
    println!("RTT scope: {}", report.labels.rtt);
    println!("queue policy: {}", report.labels.queue_policy);
    println!("counter scope: {}", report.labels.counters);
    for scenario in &report.scenarios {
        println!();
        println!("== {} ==", scenario_name(scenario));
        println!("{}", serde_json::to_string_pretty(scenario)?);
    }
    Ok(())
}

fn scenario_name(scenario: &ScenarioReport) -> &'static str {
    match scenario {
        ScenarioReport::LoopbackBaseline(_) => "loopback_baseline",
        ScenarioReport::SlowConsumer(_) => "slow_consumer",
        ScenarioReport::DisconnectReconnect(_) => "disconnect_reconnect",
        ScenarioReport::StaleSession(_) => "stale_session",
    }
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let cli = match Cli::parse_from(args) {
        Ok(ParseOutcome::Help) => {
            println!("{HELP_TEXT}");
            return std::process::ExitCode::SUCCESS;
        }
        Ok(ParseOutcome::Run(cli)) => cli,
        Err(message) => {
            eprintln!("m00-ws-harness: {message}\n\n{HELP_TEXT}");
            return std::process::ExitCode::from(2);
        }
    };
    match execute_scenarios(&cli).await {
        Ok(report) => match print_report(&report, cli.json) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("m00-ws-harness: error: {error}");
                std::process::ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("m00-ws-harness: error: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config(inbound_capacity: usize, outbound_capacity: usize) -> ServerConfig {
        ServerConfig::new(inbound_capacity, outbound_capacity).expect("valid test capacities")
    }

    #[test]
    fn protocol_json_carries_session_seq_event_and_contact_state() {
        let message = ClientMessage::Event {
            session_id: "session-a".to_owned(),
            seq: 7,
            event: InputEvent::contact_down(10, 20, 30),
        };
        let value = serde_json::to_value(&message).expect("serialize event");
        assert_eq!(value["type"], "event");
        assert_eq!(value["session_id"], "session-a");
        assert_eq!(value["seq"], 7);
        assert_eq!(value["event"]["kind"], "contact_down");
        assert_eq!(value["event"]["x"], 10);
        assert_eq!(value["event"]["y"], 20);
        assert_eq!(value["event"]["pressure"], 30);

        let ack = ServerMessage::Ack {
            session_id: "session-a".to_owned(),
            seq: 7,
            accepted: true,
            reason: None,
            server_processing_ns: 1234,
            contact_active: true,
        };
        let value = serde_json::to_value(&ack).expect("serialize ack");
        assert_eq!(value["type"], "ack");
        assert_eq!(value["session_id"], "session-a");
        assert_eq!(value["seq"], 7);
        assert_eq!(value["accepted"], true);
        assert_eq!(value["server_processing_ns"], 1234);
        assert_eq!(value["contact_active"], true);
        assert!(value.get("reason").is_none());

        let stale = ServerMessage::Ack {
            session_id: "old".to_owned(),
            seq: 9,
            accepted: false,
            reason: Some(RejectReason::StaleSession),
            server_processing_ns: 12,
            contact_active: false,
        };
        let value = serde_json::to_value(&stale).expect("serialize rejected ack");
        assert_eq!(value["accepted"], false);
        assert_eq!(value["reason"], "stale_session");
        assert_eq!(value["contact_active"], false);
    }

    #[test]
    fn timing_summary_uses_documented_units_percentiles_and_jitter() {
        let summary = summarize_ns(&[1_000, 3_000, 2_000]).expect("samples");
        assert_eq!(summary.samples, 3);
        assert!((summary.min_us - 1.0).abs() < 1e-9);
        assert!((summary.mean_us - 2.0).abs() < 1e-9);
        assert!((summary.p50_us - 2.0).abs() < 1e-9);
        assert!((summary.p95_us - 3.0).abs() < 1e-9);
        assert!((summary.p99_us - 3.0).abs() < 1e-9);
        assert!((summary.max_us - 3.0).abs() < 1e-9);
        assert!(
            (summary
                .jitter_mean_abs_successive_diff_us
                .expect("two or more samples")
                - 1.5)
                .abs()
                < 1e-9
        );
        assert_eq!(summary.percentile_method, "nearest-rank");

        let single = summarize_ns(&[500]).expect("single sample");
        assert_eq!(single.jitter_mean_abs_successive_diff_us, None);
        assert!(summarize_ns(&[]).is_none());
    }

    #[test]
    fn config_rejects_unbounded_or_zero_queues_and_reports_plaintext_labels() {
        for (inbound, outbound) in [(0, 1), (1, 0), (MAX_CAPACITY + 1, 1), (1, MAX_CAPACITY + 1)] {
            assert!(ServerConfig::new(inbound, outbound).is_err());
        }
        let labels = Labels::research_only();
        assert!(labels.research_only_plaintext);
        assert!(labels.scope.contains("RESEARCH-ONLY"));
        assert!(labels.scope.contains("plaintext"));
        assert!(labels.scope.contains("127.0.0.1"));
        assert!(labels.one_way_latency.contains("NOT MEASURED"));
        assert!(labels.end_to_end_latency.contains("NOT MEASURED"));
        assert!(labels.rtt.contains("round-trip"));
        assert!(labels.rtt.contains("Not one-way"));
        assert!(labels.counters.contains("HelloAck"));
        assert!(labels.slow_consumer_control.contains("not OS/TCP"));
    }

    #[tokio::test]
    async fn server_binds_loopback_ephemeral_port_only() {
        let server = RunningServer::start(test_config(2, 2))
            .await
            .expect("server starts");
        assert!(server.addr.ip().is_loopback());
        assert_eq!(server.addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_ne!(server.addr.port(), 0);
        assert_eq!(server.url(), format!("ws://{}{}", server.addr, WS_PATH));
        assert!(server.url().starts_with("ws://127.0.0.1:"));
        server.shutdown().await.expect("server shuts down");
    }

    #[tokio::test]
    async fn loopback_baseline_reports_rate_processing_rtt_jitter_and_bounded_queues() {
        let config = test_config(8, 4);
        let report = run_baseline(config, 40).await.expect("baseline runs");
        let ScenarioReport::LoopbackBaseline(baseline) = report else {
            panic!("expected baseline report");
        };
        assert_eq!(baseline.events_sent, 40);
        assert_eq!(baseline.events_accepted, 40);
        assert_eq!(baseline.events_rejected, 0);
        assert_eq!(baseline.contact_down_acks, 1);
        assert_eq!(baseline.contact_move_acks, 38);
        assert_eq!(baseline.contact_up_acks, 1);
        assert!(!baseline.server_contact_active_after_events);

        assert_eq!(baseline.server_processing.samples, 40);
        assert_eq!(baseline.rtt.samples, 40);
        for series in [&baseline.server_processing, &baseline.rtt] {
            assert!(series.min_us >= 0.0);
            assert!(series.min_us <= series.p50_us);
            assert!(series.p50_us <= series.p95_us);
            assert!(series.p95_us <= series.p99_us);
            assert!(series.p99_us <= series.max_us);
            assert!(series.mean_us.is_finite() && series.mean_us >= 0.0);
            let jitter = series
                .jitter_mean_abs_successive_diff_us
                .expect("jitter sample");
            assert!(jitter.is_finite() && jitter >= 0.0);
        }

        let rate = &baseline.incoming_rate;
        assert_eq!(rate.events_received, 40);
        let events_per_s = rate.events_per_s.expect("incoming event rate");
        assert!(events_per_s.is_finite() && events_per_s > 0.0);
        assert!(rate.span_ms.expect("span") > 0.0);

        let queues = &baseline.queues;
        assert_eq!(queues.inbound_capacity, 8);
        assert_eq!(queues.outbound_capacity, 4);
        assert!(queues.inbound_max_depth <= 8);
        assert!(queues.outbound_max_depth <= 4);
        assert_eq!(queues.outbound_noncritical_dropped, 0);
        assert_eq!(queues.outbound_critical_full_waits, 0);
        assert_eq!(queues.outbound_noncritical_enqueued, 38);
        assert_eq!(queues.outbound_critical_enqueued, 3);
        assert_eq!(queues.outbound_delivered, 41);
    }

    #[tokio::test]
    async fn slow_consumer_is_deterministic_and_preserves_contact_transitions() {
        let config = test_config(8, 4);
        let mut signatures = Vec::new();
        for _ in 0..2 {
            let report = run_slow_consumer(config).await.expect("slow consumer runs");
            let ScenarioReport::SlowConsumer(slow) = report else {
                panic!("expected slow consumer report");
            };
            assert_eq!(slow.outbound_capacity, 4);
            assert_eq!(slow.burst_moves, 16);
            assert_eq!(slow.delivered_total_acks, 6);
            assert_eq!(slow.delivered_contact_down_acks, 1);
            assert_eq!(slow.delivered_contact_up_acks, 1);
            assert_eq!(slow.delivered_move_acks, 4);
            assert_eq!(slow.dropped_move_acks, 12);
            assert_eq!(slow.critical_full_waits, 1);
            assert!(slow.queue_full_before_resume);
            assert!(slow.server_contact_released_before_resume);
            assert!(slow.critical_transitions_preserved);
            assert!(slow.rtt_note.contains("NOT MEASURED"));

            let queues = &slow.queues;
            assert_eq!(queues.inbound_capacity, 8);
            assert_eq!(queues.outbound_capacity, 4);
            assert!(queues.inbound_max_depth <= 8);
            assert_eq!(queues.outbound_max_depth, 4);
            assert!(queues.outbound_max_depth <= queues.outbound_capacity as u64);
            assert_eq!(queues.outbound_noncritical_enqueued, 4);
            assert_eq!(queues.outbound_noncritical_dropped, 12);
            assert_eq!(queues.outbound_critical_enqueued, 3);
            assert_eq!(queues.outbound_critical_full_waits, 1);
            assert_eq!(queues.outbound_delivered, 7);

            signatures.push((
                slow.burst_moves,
                slow.delivered_total_acks,
                slow.delivered_contact_down_acks,
                slow.delivered_contact_up_acks,
                slow.delivered_move_acks,
                slow.dropped_move_acks,
                slow.critical_full_waits,
                queues.outbound_max_depth,
                queues.outbound_delivered,
            ));
        }
        assert_eq!(signatures[0], signatures[1]);
    }

    #[tokio::test]
    async fn disconnect_during_contact_resets_state_and_reconnect_starts_cleanly() {
        let report = run_disconnect_reconnect(test_config(8, 8))
            .await
            .expect("disconnect scenario runs");
        let ScenarioReport::DisconnectReconnect(report) = report else {
            panic!("expected disconnect report");
        };
        assert_eq!(report.old_session, "reconnect-old");
        assert_eq!(report.new_session, "reconnect-new");
        assert!(report.contact_active_before_disconnect);
        assert!(report.server_observed_contact_reset);
        assert_eq!(report.reset_reason, "disconnect");
        assert!(!report.active_contact_after_disconnect);
        assert!(report.reconnect_accepted);
        assert_eq!(report.new_session_first_seq, 0);
        assert_eq!(report.new_session_events_accepted, 3);
        assert_eq!(report.server_contact_resets_on_disconnect, 1);
        assert_eq!(report.final_active_session_after_cleanup, None);
        assert_eq!(report.queues.outbound_noncritical_dropped, 0);
        assert!(report.queues.inbound_max_depth <= 8);
        assert!(report.queues.outbound_max_depth <= 8);
    }

    #[tokio::test]
    async fn stale_events_duplicate_seq_and_retired_session_hello_are_isolated() {
        let report = run_stale_session(test_config(8, 8))
            .await
            .expect("stale scenario runs");
        let ScenarioReport::StaleSession(report) = report else {
            panic!("expected stale session report");
        };
        assert_eq!(report.old_session, "stale-old");
        assert_eq!(report.new_session, "stale-new");
        assert!(report.disconnect_reset_observed);
        assert!(report.reconnect_accepted);
        assert!(report.duplicate_seq_rejected);
        assert_eq!(report.stale_events_sent, 3);
        assert_eq!(report.stale_session_rejections_observed, 3);
        assert!(report.new_session_contact_preserved_during_stale_events);
        assert!(report.stale_events_ack_contact_active);
        assert!(report.new_session_valid_up_accepted);
        assert!(report.stale_session_hello_rejected);
        assert_eq!(report.final_active_session_after_cleanup, None);
        assert_eq!(report.server_stale_session_rejections, 3);
        assert_eq!(report.server_stale_seq_rejections, 1);
        assert_eq!(report.server_contact_resets_on_disconnect, 1);
        assert_eq!(report.queues.outbound_noncritical_dropped, 0);
        assert!(report.queues.inbound_max_depth <= 8);
        assert!(report.queues.outbound_max_depth <= 8);
    }

    #[tokio::test]
    async fn second_session_is_rejected_while_first_session_is_active() {
        let server = RunningServer::start(test_config(4, 4))
            .await
            .expect("server starts");
        let shared = server.shared();
        let mut first = open_session(&server, "active-a")
            .await
            .expect("first session");
        let down = first
            .event_and_ack(0, InputEvent::contact_down(1, 2, 3))
            .await
            .expect("contact_down ack");
        require_accepted_ack(&down, "active-a", 0, true).expect("accepted down");

        let mut second = open_raw_client(&server).await.expect("second connection");
        send_client_message(
            &mut second,
            &ClientMessage::Hello {
                session_id: "active-b".to_owned(),
            },
        )
        .await
        .expect("send hello");
        let reply = read_server_message(&mut second).await.expect("hello reply");
        assert!(matches!(
            reply,
            ServerMessage::HelloAck {
                accepted: false,
                reason: Some(RejectReason::SessionInUse),
                ..
            }
        ));
        let snapshot = shared.snapshot();
        assert_eq!(snapshot.active_session_id.as_deref(), Some("active-a"));
        assert!(snapshot.contact_active);
        assert_eq!(snapshot.hellos_rejected, 1);
        assert_eq!(snapshot.events_accepted, 1);
        drop(second);

        let up = first
            .event_and_ack(1, InputEvent::Up)
            .await
            .expect("contact_up ack");
        require_accepted_ack(&up, "active-a", 1, false).expect("accepted up");
        first.close().await;
        let final_snapshot = wait_for_all_connections_closed(shared)
            .await
            .expect("all connections close");
        assert_eq!(final_snapshot.active_session_id, None);
        assert!(!final_snapshot.contact_active);
        assert_eq!(final_snapshot.contact_resets_on_disconnect, 0);
        assert_eq!(final_snapshot.retired_sessions, 1);
        server.shutdown().await.expect("server shuts down");
    }

    #[test]
    fn cli_parses_scenario_and_capacity_options() {
        let parsed = Cli::parse_from(
            [
                "baseline",
                "--json",
                "--events",
                "40",
                "--inbound-capacity",
                "2",
                "--outbound-capacity",
                "1",
            ]
            .map(String::from),
        )
        .expect("valid args");
        let ParseOutcome::Run(cli) = parsed else {
            panic!("expected run");
        };
        assert_eq!(cli.scenario, CliScenario::Baseline);
        assert!(cli.json);
        assert_eq!(cli.baseline_events, 40);
        assert_eq!(cli.config.inbound_capacity, 2);
        assert_eq!(cli.config.outbound_capacity, 1);
        assert!(matches!(
            Cli::parse_from(["--help"].map(String::from)).expect("help"),
            ParseOutcome::Help
        ));
        for args in [
            vec!["--events", "1"],
            vec!["--events", "10001"],
            vec!["--outbound-capacity", "0"],
            vec!["--inbound-capacity", "1025"],
            vec!["--inbound-capacity"],
            vec!["--unknown"],
            vec!["bogus"],
            vec!["baseline", "stale-session"],
        ] {
            assert!(
                Cli::parse_from(args.iter().map(|value| (*value).to_owned())).is_err(),
                "args should fail: {args:?}"
            );
        }
    }

    #[tokio::test]
    async fn all_cli_scenarios_execute_each_on_a_fresh_loopback_server() {
        let cli = match Cli::parse_from(
            [
                "all",
                "--events",
                "8",
                "--inbound-capacity",
                "4",
                "--outbound-capacity",
                "4",
            ]
            .map(String::from),
        )
        .expect("valid args")
        {
            ParseOutcome::Run(cli) => cli,
            ParseOutcome::Help => panic!("expected run"),
        };
        let report = execute_scenarios(&cli).await.expect("all scenarios run");
        assert_eq!(report.harness, "m00-ws-harness");
        assert!(report.labels.research_only_plaintext);
        let names = report
            .scenarios
            .iter()
            .map(scenario_name)
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![
                "loopback_baseline",
                "slow_consumer",
                "disconnect_reconnect",
                "stale_session"
            ]
        );
        let json = serde_json::to_value(&report).expect("report serializes");
        assert_eq!(json["labels"]["research_only_plaintext"], true);
        assert!(
            json["labels"]["one_way_latency"]
                .as_str()
                .expect("label")
                .contains("NOT MEASURED")
        );
        assert_eq!(json["scenarios"].as_array().expect("scenarios").len(), 4);
    }

    #[test]
    fn queued_old_connection_event_is_rejected_and_not_routed_to_new_connection() {
        let shared = Arc::new(ServerShared::new(test_config(4, 4)));
        let (old_outbound, mut old_rx) = mpsc::channel::<OutboundFrame>(4);
        let (new_outbound, mut new_rx) = mpsc::channel::<OutboundFrame>(4);

        assert_eq!(try_greet(&shared, 1, "old-session"), (true, None));
        let old_down = InboundItem {
            conn_id: 1,
            session_id: "old-session".to_owned(),
            seq: 0,
            event: InputEvent::contact_down(1, 2, 3),
            outbound: old_outbound.clone(),
        };
        let outcome = apply_event(&shared, &old_down);
        assert!(outcome.accepted);
        assert!(outcome.contact_active);
        assert!(shared.snapshot().contact_active);

        // The old connection drops while contact is active; its already-queued
        // follow-up event has not been processed by the worker yet.
        on_connection_closed(&shared, 1);
        let after_disconnect = shared.snapshot();
        assert_eq!(after_disconnect.active_session_id, None);
        assert!(!after_disconnect.contact_active);
        assert_eq!(after_disconnect.contact_resets_on_disconnect, 1);

        assert_eq!(try_greet(&shared, 2, "new-session"), (true, None));
        let new_down = InboundItem {
            conn_id: 2,
            session_id: "new-session".to_owned(),
            seq: 0,
            event: InputEvent::contact_down(8, 9, 10),
            outbound: new_outbound.clone(),
        };
        assert!(apply_event(&shared, &new_down).accepted);

        // This stale item was queued by the old connection. Even though its
        // seq is fresh and its event is ContactUp, it must not release the new
        // contact or deliver anything to the new connection's outbound queue.
        let stale_queued = InboundItem {
            conn_id: 1,
            session_id: "old-session".to_owned(),
            seq: 1,
            event: InputEvent::Up,
            outbound: old_outbound,
        };
        let outcome = apply_event(&shared, &stale_queued);
        assert!(!outcome.accepted);
        assert_eq!(outcome.reason, Some(RejectReason::StaleSession));
        assert!(outcome.critical);
        assert!(outcome.contact_active);
        assert!(old_rx.try_recv().is_err());
        assert!(new_rx.try_recv().is_err());

        let snapshot = shared.snapshot();
        assert_eq!(snapshot.active_session_id.as_deref(), Some("new-session"));
        assert!(snapshot.contact_active);
        assert_eq!(snapshot.events_accepted, 2);
        assert_eq!(snapshot.contact_ups_accepted, 0);
        assert_eq!(snapshot.stale_session_rejections, 1);
        assert_eq!(snapshot.retired_sessions, 1);

        let new_up = InboundItem {
            conn_id: 2,
            session_id: "new-session".to_owned(),
            seq: 1,
            event: InputEvent::Up,
            outbound: new_outbound,
        };
        let outcome = apply_event(&shared, &new_up);
        assert!(outcome.accepted);
        assert!(!outcome.contact_active);
    }
}
