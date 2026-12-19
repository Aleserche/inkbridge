//! Production uinput relative-pointer output.

use std::io;

use evdev::uinput::VirtualDevice;
use evdev::{
    AttributeSet, BusType, InputEvent, InputId, KeyCode, KeyEvent, PropType, RelativeAxisCode,
    RelativeAxisEvent,
};

use crate::protocol::MAX_RELATIVE_DELTA;

const DEVICE_NAME: &str = "InkBridge relative pointer";
const VENDOR_ID: u16 = 0x1209;
const PRODUCT_ID: u16 = 0x0001;
const VERSION_ID: u16 = 0x0001;

/// One validated movement in browser CSS-pixel units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSample {
    pub dx: f64,
    pub dy: f64,
}

impl PointerSample {
    pub fn new(dx: f64, dy: f64) -> io::Result<Self> {
        if !valid_delta(dx) || !valid_delta(dy) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "pointer delta is non-finite or outside the allowed range",
            ));
        }
        Ok(Self { dx, dy })
    }
}

fn valid_delta(value: f64) -> bool {
    value.is_finite() && (-MAX_RELATIVE_DELTA..=MAX_RELATIVE_DELTA).contains(&value)
}

/// Sink for complete evdev frames. `VirtualDevice::emit` appends SYN_REPORT.
pub trait EventSink: Send {
    fn emit(&mut self, events: &[InputEvent]) -> io::Result<()>;
}

impl EventSink for VirtualDevice {
    fn emit(&mut self, events: &[InputEvent]) -> io::Result<()> {
        VirtualDevice::emit(self, events)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    Contact,
    Disabled,
}

/// Stateful relative pointer writer with explicit primary-button transitions.
pub struct PointerDriver<S: EventSink> {
    sink: S,
    state: State,
    remainder_x: f64,
    remainder_y: f64,
}

impl PointerDriver<VirtualDevice> {
    /// Create the virtual pointer using the current user's existing uinput
    /// access. This function never changes permissions or elevates privileges.
    pub fn open() -> io::Result<Self> {
        let device = build_device()?;
        Ok(Self::new(device))
    }
}

impl<S: EventSink> PointerDriver<S> {
    pub fn new(sink: S) -> Self {
        Self {
            sink,
            state: State::Idle,
            remainder_x: 0.0,
            remainder_y: 0.0,
        }
    }

    pub fn is_in_contact(&self) -> bool {
        self.state == State::Contact
    }

    pub fn begin(&mut self) -> io::Result<()> {
        if self.state != State::Idle {
            return Err(invalid_state("begin contact"));
        }
        self.emit(vec![key_event(KeyCode::BTN_LEFT, 1)])?;
        self.remainder_x = 0.0;
        self.remainder_y = 0.0;
        self.state = State::Contact;
        Ok(())
    }

    pub fn move_by(&mut self, sample: PointerSample) -> io::Result<()> {
        if self.state != State::Contact {
            return Err(invalid_state("move pointer"));
        }

        self.emit_movement(sample)
    }

    /// Move the pointer without changing button state while no Pencil contact is active.
    pub fn move_idle(&mut self, sample: PointerSample) -> io::Result<()> {
        if self.state != State::Idle {
            return Err(invalid_state("move pointer without contact"));
        }

        self.emit_movement(sample)
    }

    fn emit_movement(&mut self, sample: PointerSample) -> io::Result<()> {
        let total_x = self.remainder_x + sample.dx;
        let total_y = self.remainder_y + sample.dy;
        let move_x = total_x.trunc() as i32;
        let move_y = total_y.trunc() as i32;
        self.remainder_x = total_x - f64::from(move_x);
        self.remainder_y = total_y - f64::from(move_y);

        let mut events = Vec::with_capacity(2);
        if move_x != 0 {
            events.push(relative_event(RelativeAxisCode::REL_X, move_x));
        }
        if move_y != 0 {
            events.push(relative_event(RelativeAxisCode::REL_Y, move_y));
        }
        if !events.is_empty() {
            self.emit(events)?;
        }
        Ok(())
    }

    pub fn end(&mut self) -> io::Result<()> {
        if self.state != State::Contact {
            return Err(invalid_state("end contact"));
        }
        self.emit(release_events())?;
        self.remainder_x = 0.0;
        self.remainder_y = 0.0;
        self.state = State::Idle;
        Ok(())
    }

    /// Force the primary button to its released state after interruption.
    pub fn reset(&mut self) -> io::Result<()> {
        match self.sink.emit(&release_events()) {
            Ok(()) => {
                self.state = State::Idle;
                self.remainder_x = 0.0;
                self.remainder_y = 0.0;
                Ok(())
            }
            Err(error) => {
                self.state = State::Disabled;
                Err(error)
            }
        }
    }

    fn emit(&mut self, events: Vec<InputEvent>) -> io::Result<()> {
        if let Err(error) = self.sink.emit(&events) {
            self.state = State::Disabled;
            return Err(error);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn sink(&self) -> &S {
        &self.sink
    }
}

impl<S: EventSink> Drop for PointerDriver<S> {
    fn drop(&mut self) {
        if self.state != State::Idle {
            let _ = self.reset();
        }
    }
}

fn release_events() -> Vec<InputEvent> {
    vec![key_event(KeyCode::BTN_LEFT, 0)]
}

fn invalid_state(action: &'static str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("cannot {action} in current pointer state"),
    )
}

fn key_event(code: KeyCode, value: i32) -> InputEvent {
    KeyEvent::new(code, value).into()
}

fn relative_event(code: RelativeAxisCode, value: i32) -> InputEvent {
    RelativeAxisEvent::new(code, value).into()
}

fn build_device() -> io::Result<VirtualDevice> {
    let mut keys = AttributeSet::<KeyCode>::new();
    keys.insert(KeyCode::BTN_LEFT);

    let mut properties = AttributeSet::<PropType>::new();
    properties.insert(PropType::POINTER);

    VirtualDevice::builder()?
        .name(DEVICE_NAME)
        .input_id(InputId::new(
            BusType::BUS_VIRTUAL,
            VENDOR_ID,
            PRODUCT_ID,
            VERSION_ID,
        ))
        .with_keys(&keys)?
        .with_relative_axes(&AttributeSet::from_iter([
            RelativeAxisCode::REL_X,
            RelativeAxisCode::REL_Y,
        ]))?
        .with_properties(&properties)?
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct RecordingSink {
        frames: Vec<Vec<InputEvent>>,
        fail_next: bool,
    }

    impl EventSink for RecordingSink {
        fn emit(&mut self, events: &[InputEvent]) -> io::Result<()> {
            if self.fail_next {
                self.fail_next = false;
                return Err(io::Error::other("injected event write failure"));
            }
            self.frames.push(events.to_vec());
            Ok(())
        }
    }

    #[test]
    fn rejects_non_finite_and_out_of_range_samples() {
        for (dx, dy) in [
            (f64::NAN, 0.0),
            (0.0, f64::INFINITY),
            (-512.1, 0.0),
            (0.0, 512.1),
        ] {
            assert_eq!(
                PointerSample::new(dx, dy).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    fn emits_equal_relative_axis_units_and_button_transitions() {
        let mut driver = PointerDriver::new(RecordingSink::default());
        driver.begin().unwrap();
        driver
            .move_by(PointerSample::new(12.0, 12.0).unwrap())
            .unwrap();
        driver.end().unwrap();

        let frames = &driver.sink().frames;
        assert_eq!(frames.len(), 3);
        assert!(matches!(
            frames[0][0].destructure(),
            evdev::EventSummary::Key(_, KeyCode::BTN_LEFT, 1)
        ));
        assert!(matches!(
            frames[1][0].destructure(),
            evdev::EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, 12)
        ));
        assert!(matches!(
            frames[1][1].destructure(),
            evdev::EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, 12)
        ));
        assert!(matches!(
            frames[2][0].destructure(),
            evdev::EventSummary::Key(_, KeyCode::BTN_LEFT, 0)
        ));
        assert!(!driver.is_in_contact());
    }

    #[test]
    fn fractional_movement_accumulates_and_signed_axes_are_preserved() {
        let mut driver = PointerDriver::new(RecordingSink::default());
        driver.begin().unwrap();
        driver
            .move_by(PointerSample::new(0.6, -0.6).unwrap())
            .unwrap();
        assert_eq!(driver.sink().frames.len(), 1);
        driver
            .move_by(PointerSample::new(0.6, -0.6).unwrap())
            .unwrap();

        let frame = driver.sink().frames.last().unwrap();
        assert!(matches!(
            frame[0].destructure(),
            evdev::EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, 1)
        ));
        assert!(matches!(
            frame[1].destructure(),
            evdev::EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, -1)
        ));
    }

    #[test]
    fn idle_movement_emits_relative_axes_without_button_events() {
        let mut driver = PointerDriver::new(RecordingSink::default());
        driver
            .move_idle(PointerSample::new(8.0, -5.0).unwrap())
            .unwrap();

        let frames = &driver.sink().frames;
        assert_eq!(frames.len(), 1);
        assert!(matches!(
            frames[0][0].destructure(),
            evdev::EventSummary::RelativeAxis(_, RelativeAxisCode::REL_X, 8)
        ));
        assert!(matches!(
            frames[0][1].destructure(),
            evdev::EventSummary::RelativeAxis(_, RelativeAxisCode::REL_Y, -5)
        ));
        assert!(!frames.iter().flatten().any(|event| matches!(
            event.destructure(),
            evdev::EventSummary::Key(_, KeyCode::BTN_LEFT, _)
        )));
        assert!(!driver.is_in_contact());
    }

    #[test]
    fn idle_movement_is_rejected_during_pencil_contact() {
        let mut driver = PointerDriver::new(RecordingSink::default());
        driver.begin().unwrap();
        let frame_count = driver.sink().frames.len();
        assert_eq!(
            driver
                .move_idle(PointerSample::new(4.0, 2.0).unwrap())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(driver.sink().frames.len(), frame_count);
        assert!(driver.is_in_contact());
    }

    #[test]
    fn rejects_invalid_contact_transitions() {
        let mut driver = PointerDriver::new(RecordingSink::default());
        assert_eq!(
            driver
                .move_by(PointerSample::new(1.0, 1.0).unwrap())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        driver.begin().unwrap();
        assert_eq!(
            driver.begin().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        driver.end().unwrap();
        assert_eq!(
            driver.end().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn reset_releases_button_and_clears_fractional_motion() {
        let mut driver = PointerDriver::new(RecordingSink::default());
        driver.begin().unwrap();
        driver
            .move_by(PointerSample::new(0.75, -0.75).unwrap())
            .unwrap();
        driver.reset().unwrap();
        driver.begin().unwrap();
        driver
            .move_by(PointerSample::new(0.5, -0.5).unwrap())
            .unwrap();

        let release = &driver.sink().frames[1];
        assert!(matches!(
            release[0].destructure(),
            evdev::EventSummary::Key(_, KeyCode::BTN_LEFT, 0)
        ));
        assert_eq!(driver.sink().frames.len(), 3);
    }

    #[test]
    fn write_error_disables_input_and_reset_can_retry_release() {
        let sink = RecordingSink {
            fail_next: true,
            ..RecordingSink::default()
        };
        let mut driver = PointerDriver::new(sink);

        assert!(driver.begin().is_err());
        assert!(driver.begin().is_err());
        driver.reset().unwrap();
        assert_eq!(driver.sink().frames.len(), 1);
        assert!(matches!(
            driver.sink().frames[0][0].destructure(),
            evdev::EventSummary::Key(_, KeyCode::BTN_LEFT, 0)
        ));
    }
}
