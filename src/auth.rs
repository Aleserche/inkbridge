//! In-memory single-use pairing and controller authorization.

use std::fs::File;
use std::io::{self, Read};
use std::time::{Duration, Instant};

use crate::protocol::{Credential, PairingCode, PairingResponse, ProtocolError, SessionId};

const PAIRING_ATTEMPT_LIMIT: u8 = 5;
pub const DEFAULT_CREDENTIAL_LIFETIME: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthError {
    PairingExpired,
    InvalidPairingCode,
    PairingLocked,
    CredentialExpired,
    InvalidCredential,
    SessionOccupied,
    InvalidSession,
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PairingExpired => formatter.write_str("pairing code expired"),
            Self::InvalidPairingCode => formatter.write_str("invalid pairing code"),
            Self::PairingLocked => formatter.write_str("pairing attempts exhausted"),
            Self::CredentialExpired => formatter.write_str("session credential expired"),
            Self::InvalidCredential => formatter.write_str("invalid session credential"),
            Self::SessionOccupied => formatter.write_str("a controller is already connected"),
            Self::InvalidSession => formatter.write_str("control session is no longer active"),
        }
    }
}

impl std::error::Error for AuthError {}

#[derive(Debug)]
pub enum PairingInitError {
    Random(io::Error),
    InvalidCode(ProtocolError),
}

impl std::fmt::Display for PairingInitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Random(error) => write!(formatter, "secure random generation failed: {error}"),
            Self::InvalidCode(error) => {
                write!(formatter, "generated pairing code was invalid: {error}")
            }
        }
    }
}

impl std::error::Error for PairingInitError {}

#[derive(Debug)]
struct ActiveSession {
    id: SessionId,
    expires_at: Instant,
}

/// Process-local pairing state. There is no persistence or credential logging.
#[derive(Debug)]
pub struct PairingManager {
    pairing_code: Option<PairingCode>,
    pairing_expires_at: Instant,
    pairing_attempts: u8,
    pairing_locked: bool,
    credential: Option<(Credential, Instant)>,
    active_session: Option<ActiveSession>,
    pairing_lifetime: Duration,
    credential_lifetime: Duration,
}

impl PairingManager {
    pub fn generate(pairing_lifetime: Duration) -> Result<(Self, String), PairingInitError> {
        let code = generate_pairing_code()?;
        let display_code = code.expose().to_owned();
        Ok((
            Self::new(
                code,
                Instant::now(),
                pairing_lifetime,
                DEFAULT_CREDENTIAL_LIFETIME,
            ),
            display_code,
        ))
    }

    pub fn new(
        pairing_code: PairingCode,
        now: Instant,
        pairing_lifetime: Duration,
        credential_lifetime: Duration,
    ) -> Self {
        Self {
            pairing_code: Some(pairing_code),
            pairing_expires_at: now + pairing_lifetime,
            pairing_attempts: 0,
            pairing_locked: false,
            credential: None,
            active_session: None,
            pairing_lifetime,
            credential_lifetime,
        }
    }

    pub fn pair(
        &mut self,
        supplied: &PairingCode,
        now: Instant,
    ) -> Result<PairingResponse, AuthError> {
        if self.pairing_locked {
            return Err(AuthError::PairingLocked);
        }
        if now >= self.pairing_expires_at || self.pairing_code.is_none() {
            return Err(AuthError::PairingExpired);
        }

        let expected = self
            .pairing_code
            .as_ref()
            .expect("checked pairing code presence");
        if !constant_time_eq(expected.expose().as_bytes(), supplied.expose().as_bytes()) {
            self.pairing_attempts = self.pairing_attempts.saturating_add(1);
            if self.pairing_attempts >= PAIRING_ATTEMPT_LIMIT {
                self.pairing_locked = true;
                self.pairing_code = None;
            }
            return Err(AuthError::InvalidPairingCode);
        }

        self.pairing_code = None;
        let credential = generate_credential().map_err(|_| AuthError::InvalidCredential)?;
        let expires_at = now + self.credential_lifetime;
        self.credential = Some((credential.clone(), expires_at));
        Ok(PairingResponse {
            credential,
            expires_in_ms: duration_ms(self.credential_lifetime),
        })
    }

    pub fn authorize(
        &mut self,
        supplied: &Credential,
        now: Instant,
    ) -> Result<(SessionId, Duration), AuthError> {
        if let Some(active) = &self.active_session {
            if now < active.expires_at {
                return Err(AuthError::SessionOccupied);
            }
            self.active_session = None;
            self.credential = None;
        }

        let Some((expected, expires_at)) = self.credential.as_ref() else {
            return Err(AuthError::InvalidCredential);
        };
        if now >= *expires_at {
            self.credential = None;
            return Err(AuthError::CredentialExpired);
        }
        if !constant_time_eq(expected.expose().as_bytes(), supplied.expose().as_bytes()) {
            return Err(AuthError::InvalidCredential);
        }
        let expires_at = *expires_at;

        let session_id =
            SessionId::new(random_hex::<16>().map_err(|_| AuthError::InvalidCredential)?)
                .map_err(|_| AuthError::InvalidCredential)?;
        let remaining = expires_at.saturating_duration_since(now);
        self.credential = None;
        self.active_session = Some(ActiveSession {
            id: session_id.clone(),
            expires_at,
        });
        Ok((session_id, remaining))
    }

    pub fn session_valid(&self, session_id: &SessionId, now: Instant) -> bool {
        self.active_session
            .as_ref()
            .is_some_and(|active| &active.id == session_id && now < active.expires_at)
    }

    pub fn disconnect(&mut self, session_id: &SessionId) -> bool {
        if self
            .active_session
            .as_ref()
            .is_some_and(|active| &active.id == session_id)
        {
            self.active_session = None;
            self.credential = None;
            true
        } else {
            false
        }
    }

    pub fn pairing_lifetime(&self) -> Duration {
        self.pairing_lifetime
    }
}

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn generate_pairing_code() -> Result<PairingCode, PairingInitError> {
    let mut random = [0_u8; 8];
    fill_random(&mut random).map_err(PairingInitError::Random)?;
    let number = u64::from_ne_bytes(random) % 100_000_000;
    PairingCode::new(format!("{number:08}")).map_err(PairingInitError::InvalidCode)
}

fn generate_credential() -> Result<Credential, io::Error> {
    Credential::new(random_hex::<32>()?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn random_hex<const N: usize>() -> Result<String, io::Error> {
    let mut bytes = [0_u8; N];
    fill_random(&mut bytes)?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(N * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    Ok(encoded)
}

fn fill_random(buffer: &mut [u8]) -> io::Result<()> {
    File::open("/dev/urandom")?.read_exact(buffer)
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    let max_len = left.len().max(right.len());
    for index in 0..max_len {
        let left_byte = left.get(index).copied().unwrap_or_default();
        let right_byte = right.get(index).copied().unwrap_or_default();
        difference |= usize::from(left_byte ^ right_byte);
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(value: &str) -> PairingCode {
        PairingCode::new(value.to_owned()).unwrap()
    }

    #[test]
    fn pairing_code_is_single_use_and_credential_authorizes_one_controller() {
        let now = Instant::now();
        let mut manager = PairingManager::new(
            code("12345678"),
            now,
            Duration::from_secs(120),
            Duration::from_secs(60),
        );
        let response = manager.pair(&code("12345678"), now).unwrap();
        assert_eq!(
            manager.pair(&code("12345678"), now),
            Err(AuthError::PairingExpired)
        );

        let (session, remaining) = manager.authorize(&response.credential, now).unwrap();
        assert_eq!(remaining, Duration::from_secs(60));
        assert!(manager.session_valid(&session, now));
        assert_eq!(
            manager.authorize(&response.credential, now),
            Err(AuthError::SessionOccupied)
        );
        assert!(manager.disconnect(&session));
        assert!(!manager.session_valid(&session, now));
        assert_eq!(
            manager.authorize(&response.credential, now),
            Err(AuthError::InvalidCredential)
        );
    }

    #[test]
    fn expired_pairing_and_credential_are_rejected() {
        let now = Instant::now();
        let mut pairing = PairingManager::new(
            code("12345678"),
            now,
            Duration::from_secs(10),
            Duration::from_secs(20),
        );
        assert_eq!(
            pairing.pair(&code("12345678"), now + Duration::from_secs(10)),
            Err(AuthError::PairingExpired)
        );

        let mut credentials = PairingManager::new(
            code("87654321"),
            now,
            Duration::from_secs(10),
            Duration::from_secs(20),
        );
        let response = credentials.pair(&code("87654321"), now).unwrap();
        assert_eq!(
            credentials.authorize(&response.credential, now + Duration::from_secs(20)),
            Err(AuthError::CredentialExpired)
        );
    }

    #[test]
    fn five_invalid_pairing_attempts_lock_the_code() {
        let now = Instant::now();
        let mut manager = PairingManager::new(
            code("12345678"),
            now,
            Duration::from_secs(60),
            Duration::from_secs(30),
        );
        for _ in 0..PAIRING_ATTEMPT_LIMIT {
            assert_eq!(
                manager.pair(&code("00000000"), now),
                Err(AuthError::InvalidPairingCode)
            );
        }
        assert_eq!(
            manager.pair(&code("12345678"), now),
            Err(AuthError::PairingLocked)
        );
    }

    #[test]
    fn generated_secrets_are_well_formed_and_redacted() {
        let (manager, shown_code) = PairingManager::generate(Duration::from_secs(120)).unwrap();
        assert_eq!(shown_code.len(), 8);
        assert!(shown_code.bytes().all(|byte| byte.is_ascii_digit()));
        assert!(!format!("{manager:?}").contains(&shown_code));
    }
}
