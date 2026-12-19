//! Typed wire messages and pure validation state for the InkBridge protocol.
//!
//! Remote input is untrusted. Domain values are validated when constructed and
//! again when deserialized, so an invalid wire message cannot enter the input
//! state machine.

use std::fmt;

use serde::de::{self, Deserializer};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};

const MAX_SECRET_LEN: usize = 256;
const MAX_SESSION_ID_LEN: usize = 128;
pub const MAX_RELATIVE_DELTA: f64 = 512.0;

/// Validation errors for protocol domain values and lifetimes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    EmptyValue,
    InvalidCharacter,
    TooLong { max: usize },
    NonFiniteNumber,
    OutOfRange,
    LifetimeOverflow,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyValue => write!(f, "value must not be empty"),
            Self::InvalidCharacter => write!(f, "value contains an invalid character"),
            Self::TooLong { max } => write!(f, "value exceeds maximum length of {max}"),
            Self::NonFiniteNumber => write!(f, "number must be finite"),
            Self::OutOfRange => write!(f, "number is out of range"),
            Self::LifetimeOverflow => write!(f, "lifetime overflows timestamp range"),
        }
    }
}

impl std::error::Error for ProtocolError {}

fn validate_secret(value: &str) -> Result<(), ProtocolError> {
    if value.is_empty() {
        return Err(ProtocolError::EmptyValue);
    }
    if value.len() > MAX_SECRET_LEN {
        return Err(ProtocolError::TooLong {
            max: MAX_SECRET_LEN,
        });
    }
    if !value.bytes().all(|byte| (b'!'..=b'~').contains(&byte)) {
        return Err(ProtocolError::InvalidCharacter);
    }
    Ok(())
}

fn validate_session_id(value: &str) -> Result<(), ProtocolError> {
    if value.is_empty() {
        return Err(ProtocolError::EmptyValue);
    }
    if value.len() > MAX_SESSION_ID_LEN {
        return Err(ProtocolError::TooLong {
            max: MAX_SESSION_ID_LEN,
        });
    }
    if !value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(ProtocolError::InvalidCharacter);
    }
    Ok(())
}

/// Short-lived, single-use pairing code. The value is omitted from `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingCode(String);

impl PairingCode {
    pub fn new(value: String) -> Result<Self, ProtocolError> {
        validate_secret(&value)?;
        Ok(Self(value))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairingCode([REDACTED])")
    }
}

impl Serialize for PairingCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for PairingCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(de::Error::custom)
    }
}

/// Short-lived session credential. The value is omitted from `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    pub fn new(value: String) -> Result<Self, ProtocolError> {
        validate_secret(&value)?;
        Ok(Self(value))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credential([REDACTED])")
    }
}

impl Serialize for Credential {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Credential {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(de::Error::custom)
    }
}

/// Opaque identifier assigned by the server to one authorized control session.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(String);

impl SessionId {
    pub fn new(value: String) -> Result<Self, ProtocolError> {
        validate_session_id(&value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for SessionId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for SessionId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(de::Error::custom)
    }
}

/// Monotonically increasing sample sequence number within a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sequence(u64);

impl Sequence {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl Serialize for Sequence {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.0)
    }
}

impl<'de> Deserialize<'de> for Sequence {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u64::deserialize(deserializer).map(Self)
    }
}

/// Finite relative pointer movement in CSS pixels, bounded per sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelativeDelta(f64);

impl RelativeDelta {
    pub fn new(value: f64) -> Result<Self, ProtocolError> {
        if !value.is_finite() {
            return Err(ProtocolError::NonFiniteNumber);
        }
        if !(-MAX_RELATIVE_DELTA..=MAX_RELATIVE_DELTA).contains(&value) {
            return Err(ProtocolError::OutOfRange);
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> f64 {
        self.0
    }
}

impl Serialize for RelativeDelta {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.0)
    }
}

impl<'de> Deserialize<'de> for RelativeDelta {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(deserializer)?;
        Self::new(value).map_err(de::Error::custom)
    }
}

/// Explicit proximity/contact lifecycle, independent of reported pressure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactState {
    /// Pen is outside digitizer proximity.
    OutOfRange,
    /// Pen is within proximity but not touching the surface.
    Hover,
    /// Pen is touching the drawing surface.
    Contact,
}

impl ContactState {
    pub const fn in_proximity(self) -> bool {
        !matches!(self, Self::OutOfRange)
    }

    pub const fn in_contact(self) -> bool {
        matches!(self, Self::Contact)
    }
}

/// One validated pen sample carrying session, ordering, relative motion, and lifecycle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PenSample {
    session_id: SessionId,
    sequence: Sequence,
    dx: RelativeDelta,
    dy: RelativeDelta,
    contact: ContactState,
}

impl PenSample {
    pub fn new(
        session_id: SessionId,
        sequence: Sequence,
        dx: RelativeDelta,
        dy: RelativeDelta,
        contact: ContactState,
    ) -> Self {
        Self {
            session_id,
            sequence,
            dx,
            dy,
            contact,
        }
    }

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub const fn sequence(&self) -> Sequence {
        self.sequence
    }

    pub const fn dx(&self) -> RelativeDelta {
        self.dx
    }

    pub const fn dy(&self) -> RelativeDelta {
        self.dy
    }

    pub const fn contact(&self) -> ContactState {
        self.contact
    }
}

/// One validated buttonless touch-navigation movement sample.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TouchMove {
    session_id: SessionId,
    sequence: Sequence,
    dx: RelativeDelta,
    dy: RelativeDelta,
}

impl TouchMove {
    pub fn new(
        session_id: SessionId,
        sequence: Sequence,
        dx: RelativeDelta,
        dy: RelativeDelta,
    ) -> Self {
        Self {
            session_id,
            sequence,
            dx,
            dy,
        }
    }

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub const fn sequence(&self) -> Sequence {
        self.sequence
    }

    pub const fn dx(&self) -> RelativeDelta {
        self.dx
    }

    pub const fn dy(&self) -> RelativeDelta {
        self.dy
    }
}

/// Browser request to exchange a short-lived pairing code for a credential.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairingRequest {
    pub code: PairingCode,
}

/// Server response carrying a short-lived session credential.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairingResponse {
    pub credential: Credential,
    pub expires_in_ms: u64,
}

/// First control-channel messages sent by the browser.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Authorize { credential: Credential },
    PenSample { sample: PenSample },
    TouchMove { sample: TouchMove },
}

/// Server control-channel messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Authorized {
        session_id: SessionId,
        expires_in_ms: u64,
    },
}

/// Monotonic millisecond deadline used by pure expiry state transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lifetime {
    expires_at_ms: u64,
}

impl Lifetime {
    pub const fn at(expires_at_ms: u64) -> Self {
        Self { expires_at_ms }
    }

    pub fn from_now(now_ms: u64, duration_ms: u64) -> Result<Self, ProtocolError> {
        let expires_at_ms = now_ms
            .checked_add(duration_ms)
            .ok_or(ProtocolError::LifetimeOverflow)?;
        Ok(Self { expires_at_ms })
    }

    pub const fn expires_at_ms(self) -> u64 {
        self.expires_at_ms
    }

    pub const fn is_expired(self, now_ms: u64) -> bool {
        now_ms >= self.expires_at_ms
    }

    pub const fn remaining_ms(self, now_ms: u64) -> u64 {
        self.expires_at_ms.saturating_sub(now_ms)
    }
}

/// A short-lived pairing code held by the server until it expires.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingTicket {
    code: PairingCode,
    lifetime: Lifetime,
}

impl PairingTicket {
    pub const fn new(code: PairingCode, lifetime: Lifetime) -> Self {
        Self { code, lifetime }
    }

    pub fn code(&self) -> &PairingCode {
        &self.code
    }

    pub const fn lifetime(&self) -> Lifetime {
        self.lifetime
    }

    pub const fn is_expired(&self, now_ms: u64) -> bool {
        self.lifetime.is_expired(now_ms)
    }

    pub const fn remaining_ms(&self, now_ms: u64) -> u64 {
        self.lifetime.remaining_ms(now_ms)
    }
}

/// A short-lived credential grant issued by pairing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CredentialGrant {
    credential: Credential,
    lifetime: Lifetime,
}

impl CredentialGrant {
    pub const fn new(credential: Credential, lifetime: Lifetime) -> Self {
        Self {
            credential,
            lifetime,
        }
    }

    pub fn credential(&self) -> &Credential {
        &self.credential
    }

    pub const fn lifetime(&self) -> Lifetime {
        self.lifetime
    }

    pub const fn is_expired(&self, now_ms: u64) -> bool {
        self.lifetime.is_expired(now_ms)
    }

    pub const fn remaining_ms(&self, now_ms: u64) -> u64 {
        self.lifetime.remaining_ms(now_ms)
    }
}

/// Result of applying one sample to an [`InputState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcceptedPen {
    pub sequence: Sequence,
    pub previous_contact: ContactState,
    pub contact: ContactState,
}

/// Why a pen sample was rejected before it could affect tablet state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputError {
    SessionMismatch {
        expected: SessionId,
        received: SessionId,
    },
    DuplicateSequence(Sequence),
    StaleSequence {
        last: Sequence,
        received: Sequence,
    },
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SessionMismatch { expected, received } => {
                write!(f, "sample session {received} does not match {expected}")
            }
            Self::DuplicateSequence(sequence) => {
                write!(f, "duplicate sequence {}", sequence.get())
            }
            Self::StaleSequence { last, received } => {
                write!(f, "stale sequence {} after {}", received.get(), last.get())
            }
        }
    }
}

impl std::error::Error for InputError {}

/// Pure per-session input state machine.
///
/// Rejected samples leave all state unchanged. Contact lifecycle comes only
/// from [`PenSample::contact`]; pressure never implies or clears contact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputState {
    session_id: SessionId,
    last_sequence: Option<Sequence>,
    contact: ContactState,
}

impl InputState {
    pub fn new(session_id: SessionId) -> Self {
        Self {
            session_id,
            last_sequence: None,
            contact: ContactState::OutOfRange,
        }
    }

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub const fn last_sequence(&self) -> Option<Sequence> {
        self.last_sequence
    }

    pub const fn contact(&self) -> ContactState {
        self.contact
    }

    pub fn apply(&mut self, sample: &PenSample) -> Result<AcceptedPen, InputError> {
        let sequence = sample.sequence();
        self.validate_and_advance(sample.session_id(), sequence)?;

        let previous_contact = self.contact;
        self.contact = sample.contact();

        Ok(AcceptedPen {
            sequence,
            previous_contact,
            contact: self.contact,
        })
    }

    /// Validate and advance shared session ordering without changing pen contact.
    pub fn apply_touch_move(&mut self, sample: &TouchMove) -> Result<(), InputError> {
        self.validate_and_advance(sample.session_id(), sample.sequence())
    }

    fn validate_and_advance(
        &mut self,
        session_id: &SessionId,
        sequence: Sequence,
    ) -> Result<(), InputError> {
        if session_id != &self.session_id {
            return Err(InputError::SessionMismatch {
                expected: self.session_id.clone(),
                received: session_id.clone(),
            });
        }
        if let Some(last) = self.last_sequence {
            if sequence == last {
                return Err(InputError::DuplicateSequence(sequence));
            }
            if sequence < last {
                return Err(InputError::StaleSequence {
                    last,
                    received: sequence,
                });
            }
        }

        self.last_sequence = Some(sequence);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session() -> SessionId {
        SessionId::new("session-1".to_owned()).unwrap()
    }

    fn delta(value: f64) -> RelativeDelta {
        RelativeDelta::new(value).unwrap()
    }

    fn sample(sequence: u64, contact: ContactState) -> PenSample {
        PenSample::new(
            session(),
            Sequence::new(sequence),
            delta(0.0),
            delta(0.0),
            contact,
        )
    }

    fn touch_move(sequence: u64, session_id: SessionId) -> TouchMove {
        TouchMove::new(session_id, Sequence::new(sequence), delta(1.5), delta(-2.5))
    }

    #[test]
    fn touch_move_round_trips_as_buttonless_bounded_delta_message() {
        let message = ClientMessage::TouchMove {
            sample: touch_move(7, session()),
        };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "touch_move",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 7,
                    "dx": 1.5,
                    "dy": -2.5
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<ClientMessage>(value).unwrap(),
            message
        );
        assert!(
            serde_json::from_value::<ClientMessage>(json!({
                "type": "touch_move",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 7,
                    "dx": 512.01,
                    "dy": 0.0
                }
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<ClientMessage>(json!({
                "type": "touch_move",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 7,
                    "dx": 0.0,
                    "dy": 0.0,
                    "contact": "contact"
                }
            }))
            .is_err()
        );
    }

    #[test]
    fn touch_move_and_pen_samples_share_session_sequence_without_touching_contact() {
        let mut state = InputState::new(session());
        state.apply(&sample(1, ContactState::Contact)).unwrap();
        assert_eq!(state.contact(), ContactState::Contact);
        state.apply_touch_move(&touch_move(2, session())).unwrap();
        assert_eq!(state.last_sequence(), Some(Sequence::new(2)));
        assert_eq!(state.contact(), ContactState::Contact);

        let duplicate = state
            .apply_touch_move(&touch_move(2, session()))
            .unwrap_err();
        assert_eq!(duplicate, InputError::DuplicateSequence(Sequence::new(2)));
        assert_eq!(state.last_sequence(), Some(Sequence::new(2)));
        assert_eq!(state.contact(), ContactState::Contact);

        let stale = state
            .apply_touch_move(&touch_move(1, session()))
            .unwrap_err();
        assert_eq!(
            stale,
            InputError::StaleSequence {
                last: Sequence::new(2),
                received: Sequence::new(1),
            }
        );
        let mismatch = state
            .apply_touch_move(&touch_move(
                3,
                SessionId::new("session-2".to_owned()).unwrap(),
            ))
            .unwrap_err();
        assert!(matches!(mismatch, InputError::SessionMismatch { .. }));
        assert_eq!(state.last_sequence(), Some(Sequence::new(2)));
        assert_eq!(state.contact(), ContactState::Contact);
    }

    #[test]
    fn pairing_and_authorization_messages_round_trip_without_leaking_secrets() {
        let request = PairingRequest {
            code: PairingCode::new("pair-code-123".to_owned()).unwrap(),
        };
        let request_json = serde_json::to_string(&request).unwrap();
        assert_eq!(
            request_json, r#"{"code":"pair-code-123"}"#,
            "wire field names stay stable"
        );
        assert_eq!(
            serde_json::from_str::<PairingRequest>(&request_json).unwrap(),
            request
        );

        let response = PairingResponse {
            credential: Credential::new("credential-456".to_owned()).unwrap(),
            expires_in_ms: 30_000,
        };
        let response_json = serde_json::to_string(&response).unwrap();
        assert_eq!(
            serde_json::from_str::<PairingResponse>(&response_json).unwrap(),
            response
        );
        assert!(!format!("{response:?}").contains("credential-456"));
        assert!(!format!("{:?}", request.code).contains("pair-code-123"));

        let authorize = ClientMessage::Authorize {
            credential: Credential::new("credential-456".to_owned()).unwrap(),
        };
        let authorize_json = serde_json::to_value(&authorize).unwrap();
        assert_eq!(
            authorize_json,
            json!({"type": "authorize", "credential": "credential-456"})
        );
        assert_eq!(
            serde_json::from_value::<ClientMessage>(authorize_json).unwrap(),
            authorize
        );

        let authorized = ServerMessage::Authorized {
            session_id: session(),
            expires_in_ms: 30_000,
        };
        let authorized_json = serde_json::to_value(&authorized).unwrap();
        assert_eq!(
            authorized_json,
            json!({
                "type": "authorized",
                "session_id": "session-1",
                "expires_in_ms": 30_000
            })
        );
        assert_eq!(
            serde_json::from_value::<ServerMessage>(authorized_json).unwrap(),
            authorized
        );
    }

    #[test]
    fn pen_sample_round_trips_with_explicit_lifecycle() {
        let sample = PenSample::new(
            session(),
            Sequence::new(7),
            delta(-12.5),
            delta(512.0),
            ContactState::Contact,
        );
        let message = ClientMessage::PenSample {
            sample: sample.clone(),
        };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "pen_sample",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 7,
                    "dx": -12.5,
                    "dy": 512.0,
                    "contact": "contact"
                }
            })
        );
        assert_eq!(
            serde_json::from_value::<ClientMessage>(value).unwrap(),
            message
        );
    }

    #[test]
    fn valid_stroke_advances_sequence_and_contact_state() {
        let mut state = InputState::new(session());
        assert_eq!(state.contact(), ContactState::OutOfRange);
        assert_eq!(state.last_sequence(), None);

        let hover = sample(1, ContactState::Hover);
        let down = sample(2, ContactState::Contact);
        let moved = sample(3, ContactState::Contact);
        let up = sample(4, ContactState::Hover);
        let out = sample(5, ContactState::OutOfRange);

        let transitions: Vec<_> = [hover, down, moved, up, out]
            .iter()
            .map(|sample| state.apply(sample).unwrap())
            .collect();

        assert_eq!(
            transitions,
            vec![
                AcceptedPen {
                    sequence: Sequence::new(1),
                    previous_contact: ContactState::OutOfRange,
                    contact: ContactState::Hover,
                },
                AcceptedPen {
                    sequence: Sequence::new(2),
                    previous_contact: ContactState::Hover,
                    contact: ContactState::Contact,
                },
                AcceptedPen {
                    sequence: Sequence::new(3),
                    previous_contact: ContactState::Contact,
                    contact: ContactState::Contact,
                },
                AcceptedPen {
                    sequence: Sequence::new(4),
                    previous_contact: ContactState::Contact,
                    contact: ContactState::Hover,
                },
                AcceptedPen {
                    sequence: Sequence::new(5),
                    previous_contact: ContactState::Hover,
                    contact: ContactState::OutOfRange,
                },
            ]
        );
        assert_eq!(state.last_sequence(), Some(Sequence::new(5)));
        assert_eq!(state.contact(), ContactState::OutOfRange);
    }

    #[test]
    fn contact_lifecycle_is_explicit() {
        let mut state = InputState::new(session());
        state.apply(&sample(1, ContactState::Hover)).unwrap();
        assert_eq!(state.contact(), ContactState::Hover);
        assert!(!state.contact().in_contact());
        assert!(state.contact().in_proximity());

        state.apply(&sample(2, ContactState::Contact)).unwrap();
        assert_eq!(state.contact(), ContactState::Contact);
        assert!(state.contact().in_contact());

        state.apply(&sample(3, ContactState::OutOfRange)).unwrap();
        assert_eq!(state.contact(), ContactState::OutOfRange);
        assert!(!state.contact().in_proximity());
    }

    #[test]
    fn duplicate_and_stale_sequences_are_rejected_without_state_change() {
        let mut state = InputState::new(session());
        state.apply(&sample(10, ContactState::Contact)).unwrap();
        let before = state.clone();

        let duplicate = state.apply(&sample(10, ContactState::Hover)).unwrap_err();
        assert_eq!(duplicate, InputError::DuplicateSequence(Sequence::new(10)));
        assert_eq!(state, before);

        let stale = state
            .apply(&sample(9, ContactState::OutOfRange))
            .unwrap_err();
        assert_eq!(
            stale,
            InputError::StaleSequence {
                last: Sequence::new(10),
                received: Sequence::new(9),
            }
        );
        assert_eq!(state, before);

        state.apply(&sample(11, ContactState::Hover)).unwrap();
        assert_eq!(state.last_sequence(), Some(Sequence::new(11)));
        assert_eq!(state.contact(), ContactState::Hover);
    }

    #[test]
    fn sample_from_another_session_is_rejected_without_state_change() {
        let mut state = InputState::new(session());
        state.apply(&sample(1, ContactState::Contact)).unwrap();
        let before = state.clone();

        let foreign = PenSample::new(
            SessionId::new("session-2".to_owned()).unwrap(),
            Sequence::new(2),
            delta(-1.0),
            delta(2.0),
            ContactState::Contact,
        );
        let error = state.apply(&foreign).unwrap_err();
        assert_eq!(
            error,
            InputError::SessionMismatch {
                expected: session(),
                received: SessionId::new("session-2".to_owned()).unwrap(),
            }
        );
        assert_eq!(state, before);
    }

    #[test]
    fn bounded_deltas_are_rejected_at_construction_and_deserialization() {
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                RelativeDelta::new(invalid).unwrap_err(),
                ProtocolError::NonFiniteNumber
            );
        }

        for invalid in [-512.001, 512.001] {
            assert_eq!(
                RelativeDelta::new(invalid).unwrap_err(),
                ProtocolError::OutOfRange
            );
        }
        assert_eq!(RelativeDelta::new(-512.0).unwrap().get(), -512.0);
        assert_eq!(RelativeDelta::new(0.0).unwrap().get(), 0.0);
        assert_eq!(RelativeDelta::new(512.0).unwrap().get(), 512.0);

        let invalid_wire = [
            json!({
                "type": "pen_sample",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 1,
                    "dx": 512.01,
                    "dy": 0.0,
                    "contact": "hover"
                }
            }),
            json!({
                "type": "pen_sample",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 1,
                    "dx": 0.0,
                    "dy": -512.01,
                    "contact": "hover"
                }
            }),
            json!({
                "type": "pen_sample",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 1,
                    "dy": 0.0,
                    "contact": "contact"
                }
            }),
            json!({
                "type": "pen_sample",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 1,
                    "dx": "1.0",
                    "dy": 0.0,
                    "contact": "contact"
                }
            }),
            json!({
                "type": "pen_sample",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 1,
                    "dx": 0.0,
                    "dy": 0.0,
                    "contact": "touching"
                }
            }),
            json!({
                "type": "pen_sample",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 1,
                    "dx": 0.0,
                    "dy": 0.0,
                    "contact": "contact",
                    "unexpected": 1
                }
            }),
            json!({
                "type": "pen_sample",
                "sample": {
                    "session_id": "session-1",
                    "sequence": 1,
                    "x": 0.5,
                    "y": 0.5,
                    "pressure": 0.5,
                    "tilt_x": 0.0,
                    "tilt_y": 0.0,
                    "contact": "contact"
                }
            }),
        ];

        for message in invalid_wire {
            assert!(
                serde_json::from_value::<ClientMessage>(message.clone()).is_err(),
                "expected rejection for {message}"
            );
        }
    }

    #[test]
    fn invalid_identifiers_and_secrets_are_rejected() {
        assert_eq!(
            PairingCode::new(String::new()).unwrap_err(),
            ProtocolError::EmptyValue
        );
        assert_eq!(
            Credential::new("bad secret".to_owned()).unwrap_err(),
            ProtocolError::InvalidCharacter
        );
        assert_eq!(
            Credential::new("x".repeat(MAX_SECRET_LEN + 1)).unwrap_err(),
            ProtocolError::TooLong {
                max: MAX_SECRET_LEN
            }
        );
        assert_eq!(
            SessionId::new("bad/session".to_owned()).unwrap_err(),
            ProtocolError::InvalidCharacter
        );
        assert_eq!(
            SessionId::new(String::new()).unwrap_err(),
            ProtocolError::EmptyValue
        );
        assert!(serde_json::from_str::<PairingRequest>(r#"{"code":""}"#).is_err());
        assert!(serde_json::from_str::<PairingRequest>(r#"{"code":"ok","extra":1}"#).is_err());
    }

    #[test]
    fn pairing_and_credential_lifetimes_expire_at_boundary() {
        let now = 1_000;
        let lifetime = Lifetime::from_now(now, 5_000).unwrap();
        assert_eq!(lifetime.expires_at_ms(), 6_000);
        assert_eq!(lifetime.remaining_ms(1_000), 5_000);
        assert!(!lifetime.is_expired(5_999));
        assert_eq!(lifetime.remaining_ms(5_999), 1);
        assert!(lifetime.is_expired(6_000));
        assert!(lifetime.is_expired(6_001));
        assert_eq!(lifetime.remaining_ms(6_001), 0);

        let ticket =
            PairingTicket::new(PairingCode::new("pair-code".to_owned()).unwrap(), lifetime);
        assert_eq!(ticket.code().expose(), "pair-code");
        assert!(!ticket.is_expired(5_999));
        assert!(ticket.is_expired(6_000));

        let grant =
            CredentialGrant::new(Credential::new("credential".to_owned()).unwrap(), lifetime);
        assert_eq!(grant.credential().expose(), "credential");
        assert!(!grant.is_expired(5_999));
        assert_eq!(grant.remaining_ms(5_999), 1);
        assert!(grant.is_expired(6_000));

        assert_eq!(
            Lifetime::from_now(u64::MAX - 10, 11).unwrap_err(),
            ProtocolError::LifetimeOverflow
        );
        assert_eq!(
            Lifetime::from_now(u64::MAX, 1).unwrap_err(),
            ProtocolError::LifetimeOverflow
        );
    }
}
