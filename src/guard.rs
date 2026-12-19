//! Bounded parsing, event rate limiting, and stale-contact detection.

use std::time::Duration;

use serde::de::DeserializeOwned;
use tokio::sync::mpsc;

pub const MAX_FRAME_BYTES: usize = 4 * 1024;
pub const MAX_SAMPLES_PER_SECOND: f64 = 240.0;
pub const SAMPLE_BURST: f64 = 32.0;
pub const INPUT_QUEUE_CAPACITY: usize = 64;
pub const CONTACT_IDLE_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub enum FrameError {
    TooLarge,
    InvalidJson(serde_json::Error),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(formatter, "input frame exceeds {MAX_FRAME_BYTES} bytes"),
            Self::InvalidJson(_) => write!(formatter, "input frame is not valid protocol JSON"),
        }
    }
}

impl std::error::Error for FrameError {}

/// Check a frame's byte bound before allocating a decoded protocol value.
pub fn parse_frame<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, FrameError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(FrameError::InvalidJson)
}

/// A token bucket with a 32-sample burst and 240 samples/second refill rate.
#[derive(Clone, Debug)]
pub struct SampleRateLimiter {
    tokens: f64,
    last_update: Duration,
}

impl SampleRateLimiter {
    pub fn new(now: Duration) -> Self {
        Self {
            tokens: SAMPLE_BURST,
            last_update: now,
        }
    }

    pub fn allow_at(&mut self, now: Duration) -> bool {
        let elapsed = now.saturating_sub(self.last_update).as_secs_f64();
        self.tokens = (self.tokens + elapsed * MAX_SAMPLES_PER_SECOND).min(SAMPLE_BURST);
        self.last_update = self.last_update.max(now);
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

pub fn input_queue<T>() -> (mpsc::Sender<T>, mpsc::Receiver<T>) {
    mpsc::channel(INPUT_QUEUE_CAPACITY)
}

/// Tracks the last valid sample during contact. The owner must call `expired`
/// from its timer loop and reset the tablet if it returns true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactWatchdog {
    last_sample: Option<Duration>,
}

impl ContactWatchdog {
    pub const fn new() -> Self {
        Self { last_sample: None }
    }

    pub fn start(&mut self, now: Duration) {
        self.last_sample = Some(now);
    }

    pub fn refresh(&mut self, now: Duration) {
        if let Some(last_sample) = &mut self.last_sample {
            *last_sample = (*last_sample).max(now);
        }
    }

    pub fn stop(&mut self) {
        self.last_sample = None;
    }

    pub fn expired(&self, now: Duration) -> bool {
        self.last_sample
            .is_some_and(|last| now.saturating_sub(last) >= CONTACT_IDLE_TIMEOUT)
    }

    pub fn deadline(&self) -> Option<Duration> {
        self.last_sample
            .and_then(|last| last.checked_add(CONTACT_IDLE_TIMEOUT))
    }

    pub const fn is_active(&self) -> bool {
        self.last_sample.is_some()
    }
}

impl Default for ContactWatchdog {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ContactState, PenSample, RelativeDelta, Sequence, SessionId};

    fn sample() -> PenSample {
        PenSample::new(
            SessionId::new("session-a".to_owned()).unwrap(),
            Sequence::new(1),
            RelativeDelta::new(0.0).unwrap(),
            RelativeDelta::new(0.0).unwrap(),
            ContactState::Contact,
        )
    }

    #[test]
    fn rejects_oversized_frames_before_deserialization() {
        let too_large = vec![b' '; MAX_FRAME_BYTES + 1];
        assert!(matches!(
            parse_frame::<serde_json::Value>(&too_large),
            Err(FrameError::TooLarge)
        ));

        let valid = br#"{"sequence":1}"#;
        assert!(parse_frame::<serde_json::Value>(valid).is_ok());
        assert!(matches!(
            parse_frame::<serde_json::Value>(b"{"),
            Err(FrameError::InvalidJson(_))
        ));
    }

    #[test]
    fn token_bucket_enforces_burst_and_refill_rate() {
        let start = Duration::ZERO;
        let mut limiter = SampleRateLimiter::new(start);
        for _ in 0..SAMPLE_BURST as usize {
            assert!(limiter.allow_at(start));
        }
        assert!(!limiter.allow_at(start));
        assert!(limiter.allow_at(Duration::from_millis(5)));
        assert!(!limiter.allow_at(Duration::from_millis(5)));
        assert!(limiter.allow_at(Duration::from_millis(10)));
    }

    #[tokio::test]
    async fn input_queue_is_bounded_and_reports_full() {
        let (sender, _receiver) = input_queue();
        for _ in 0..INPUT_QUEUE_CAPACITY {
            sender.try_send(sample()).unwrap();
        }
        assert!(matches!(
            sender.try_send(sample()),
            Err(mpsc::error::TrySendError::Full(_))
        ));
        assert_eq!(sender.capacity(), 0);
    }

    #[test]
    fn watchdog_releases_only_after_one_second_without_a_sample() {
        let mut watchdog = ContactWatchdog::new();
        watchdog.start(Duration::from_secs(4));
        assert!(!watchdog.expired(Duration::from_millis(4_999)));
        assert!(watchdog.expired(Duration::from_secs(5)));
        watchdog.refresh(Duration::from_millis(4_500));
        assert!(!watchdog.expired(Duration::from_millis(5_499)));
        watchdog.stop();
        assert!(!watchdog.expired(Duration::from_secs(30)));
        assert!(!watchdog.is_active());
    }
}
