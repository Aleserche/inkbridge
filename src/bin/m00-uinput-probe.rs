//! R02 research-only virtual graphics tablet probe for M00.
//!
//! This binary is isolated from the product code path (`src/main.rs`). It
//! registers a virtual graphics tablet through Linux `uinput` using the
//! `evdev` crate and optionally emits a deterministic diagnostic sequence.
//!
//! Advertised device capabilities (probe-defined virtual geometry):
//!
//! - `ABS_X`: 0..=32767, resolution 100 units/mm
//! - `ABS_Y`: 0..=32767, resolution 100 units/mm
//! - `ABS_PRESSURE`: 0..=8191, resolution 0 (dimensionless)
//! - `ABS_TILT_X`: -64..=63, resolution 0
//! - `ABS_TILT_Y`: -64..=63, resolution 0
//! - Keys: `BTN_TOOL_PEN`, `BTN_TOUCH`
//! - Property candidate: `INPUT_PROP_POINTER` (not direct-touch)
//!
//! Every event batch is committed by `evdev::VirtualDevice::emit`, which
//! appends `EV_SYN` / `SYN_REPORT` with value 0.
//!
//! `SIGINT` and `SIGTERM` are handled cooperatively: the handler only sets a
//! flag, which is checked between sequence steps and during inter-step delays.
//! When the sequence is interrupted, any active contact and tool proximity are
//! explicitly reset (`BTN_TOUCH=0`, `ABS_PRESSURE=0`, `BTN_TOOL_PEN=0`) before
//! the virtual device is dropped.
//!
//! The probe never changes system permissions. If `/dev/uinput` is not
//! accessible it exits with an actionable diagnostic error.

use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AbsoluteAxisEvent, AttributeSet, BusType, EventSummary, InputEvent,
    InputId, KeyCode, KeyEvent, PropType, UinputAbsSetup,
};
use std::env;
use std::fmt;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

const UINPUT_PATH: &str = "/dev/uinput";
const DEVICE_NAME: &str = "InkBridge M00 virtual tablet";
const VENDOR_ID: u16 = 0x1209;
const PRODUCT_ID: u16 = 0x0001;
const VERSION_ID: u16 = 0x0001;

const X_MIN: i32 = 0;
const X_MAX: i32 = 32_767;
const Y_MIN: i32 = 0;
const Y_MAX: i32 = 32_767;
const PRESSURE_MIN: i32 = 0;
const PRESSURE_MAX: i32 = 8_191;
const TILT_MIN: i32 = -64;
const TILT_MAX: i32 = 63;

const X_RESOLUTION: i32 = 100;
const Y_RESOLUTION: i32 = 100;
const PRESSURE_RESOLUTION: i32 = 0;
const TILT_RESOLUTION: i32 = 0;

const DEFAULT_DELAY_MS: u64 = 50;
const MAX_DELAY_MS: u64 = 60_000;

/// Upper bound on a single sleep chunk so termination is observed promptly
/// even with a long `--delay-ms`.
const STOP_POLL_INTERVAL: Duration = Duration::from_millis(25);
const RESET_LABEL: &str = "termination-reset";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PenState {
    OutOfRange,
    InRangeIdle,
    Contact,
    Reset,
}

impl fmt::Display for PenState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange => f.write_str("out-of-range"),
            Self::InRangeIdle => f.write_str("in-range-idle"),
            Self::Contact => f.write_str("contact"),
            Self::Reset => f.write_str("reset"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct PenSample {
    x: i32,
    y: i32,
    pressure: i32,
    tilt_x: i32,
    tilt_y: i32,
}

impl PenSample {
    const fn new(x: i32, y: i32, pressure: i32, tilt_x: i32, tilt_y: i32) -> Self {
        Self {
            x,
            y,
            pressure,
            tilt_x,
            tilt_y,
        }
    }

    fn validate(&self) -> Result<(), ProbeError> {
        check_range("x", self.x, X_MIN, X_MAX)?;
        check_range("y", self.y, Y_MIN, Y_MAX)?;
        check_range("pressure", self.pressure, PRESSURE_MIN, PRESSURE_MAX)?;
        check_range("tilt_x", self.tilt_x, TILT_MIN, TILT_MAX)?;
        check_range("tilt_y", self.tilt_y, TILT_MIN, TILT_MAX)?;
        Ok(())
    }
}

#[derive(Debug)]
enum ProbeError {
    UinputOpen {
        error: io::Error,
    },
    UinputSetup {
        action: &'static str,
        error: io::Error,
    },
    Output {
        error: io::Error,
    },
    InvalidTransition {
        action: &'static str,
        state: PenState,
    },
    OutOfBounds {
        field: &'static str,
        value: i32,
        min: i32,
        max: i32,
    },
    SignalSetup {
        error: io::Error,
    },
    Interrupted,
    Usage(String),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UinputOpen { error } => match error.kind() {
                io::ErrorKind::PermissionDenied => write!(
                    f,
                    "cannot open {UINPUT_PATH}: permission denied ({error}). \
                     The probe will not change system permissions. Ask an operator to grant \
                     least-privilege uinput access (for example an approved udev rule or input \
                     group), then retry."
                ),
                io::ErrorKind::NotFound => write!(
                    f,
                    "cannot open {UINPUT_PATH}: device node not found ({error}). \
                     Check that the kernel uinput module is loaded."
                ),
                _ => write!(f, "cannot open {UINPUT_PATH}: {error}"),
            },
            Self::UinputSetup { action, error } => {
                write!(f, "uinput setup failed while trying to {action}: {error}")
            }
            Self::Output { error } => write!(f, "failed to write probe output: {error}"),
            Self::InvalidTransition { action, state } => {
                write!(
                    f,
                    "invalid pen transition: cannot {action} while in state {state}"
                )
            }
            Self::OutOfBounds {
                field,
                value,
                min,
                max,
            } => write!(f, "{field}={value} is outside valid range {min}..={max}"),
            Self::SignalSetup { error } => {
                write!(f, "failed to install termination signal handler: {error}")
            }
            Self::Interrupted => write!(f, "terminated by signal during the diagnostic sequence"),
            Self::Usage(message) => write!(f, "{message}"),
        }
    }
}

fn output_error(error: io::Error) -> ProbeError {
    ProbeError::Output { error }
}

fn check_range(field: &'static str, value: i32, min: i32, max: i32) -> Result<(), ProbeError> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(ProbeError::OutOfBounds {
            field,
            value,
            min,
            max,
        })
    }
}

/// Shared termination state.
///
/// The signal handler only performs lock-free atomic stores here; all device
/// I/O and logging happens on the main thread between sequence steps.
#[derive(Debug, Default)]
struct StopState {
    requested: AtomicBool,
    signal: AtomicI32,
}

#[derive(Debug, Clone, Default)]
struct StopFlag(Arc<StopState>);

impl StopFlag {
    fn new() -> Self {
        Self::default()
    }

    /// Record a termination request. Async-signal-safe: atomic stores only.
    fn request(&self, signal: i32) {
        self.0.signal.store(signal, Ordering::SeqCst);
        self.0.requested.store(true, Ordering::SeqCst);
    }

    fn is_requested(&self) -> bool {
        self.0.requested.load(Ordering::SeqCst)
    }

    fn signal(&self) -> i32 {
        self.0.signal.load(Ordering::SeqCst)
    }
}

static STOP_FLAG: OnceLock<StopFlag> = OnceLock::new();

fn stop_flag() -> &'static StopFlag {
    STOP_FLAG.get_or_init(StopFlag::new)
}

extern "C" fn handle_termination_signal(signal: libc::c_int) {
    if let Some(stop) = STOP_FLAG.get() {
        stop.request(signal);
    }
}

/// Install cooperative handlers for `SIGINT` and `SIGTERM`.
fn install_termination_handler() -> Result<(), ProbeError> {
    // Initialize the shared flag before a handler can observe it.
    let _ = stop_flag();
    // SAFETY: `action` is fully initialized before use, and the handler only
    // performs lock-free atomic stores, which is async-signal-safe.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handle_termination_signal as *const () as usize;
        libc::sigemptyset(&mut action.sa_mask);
        action.sa_flags = libc::SA_RESTART;
        for signal in [libc::SIGINT, libc::SIGTERM] {
            if libc::sigaction(signal, &action, std::ptr::null_mut()) == -1 {
                return Err(ProbeError::SignalSetup {
                    error: io::Error::last_os_error(),
                });
            }
        }
    }
    Ok(())
}

fn signal_name(signal: i32) -> &'static str {
    match signal {
        libc::SIGINT => "SIGINT",
        libc::SIGTERM => "SIGTERM",
        0 => "termination request",
        _ => "termination signal",
    }
}

fn signal_exit_code(signal: i32) -> u8 {
    match u8::try_from(signal) {
        Ok(signal @ 1..=127) => 128 + signal,
        _ => 1,
    }
}

/// Sleep for `delay` unless termination is requested first.
///
/// Sleeps in bounded chunks so a long delay does not postpone cleanup. Returns
/// `false` if termination was requested.
fn sleep_unless_stopped(stop: &StopFlag, delay: Duration) -> bool {
    let mut remaining = delay;
    while !remaining.is_zero() {
        if stop.is_requested() {
            return false;
        }
        let chunk = remaining.min(STOP_POLL_INTERVAL);
        thread::sleep(chunk);
        remaining = remaining.saturating_sub(chunk);
    }
    !stop.is_requested()
}

fn key_event(code: KeyCode, value: i32) -> InputEvent {
    KeyEvent::new(code, value).into()
}

fn abs_event(code: AbsoluteAxisCode, value: i32) -> InputEvent {
    AbsoluteAxisEvent::new(code, value).into()
}

fn sample_axes(sample: &PenSample) -> Vec<InputEvent> {
    vec![
        abs_event(AbsoluteAxisCode::ABS_X, sample.x),
        abs_event(AbsoluteAxisCode::ABS_Y, sample.y),
        abs_event(AbsoluteAxisCode::ABS_PRESSURE, sample.pressure),
        abs_event(AbsoluteAxisCode::ABS_TILT_X, sample.tilt_x),
        abs_event(AbsoluteAxisCode::ABS_TILT_Y, sample.tilt_y),
    ]
}

/// Explicit proximity/contact state machine.
///
/// Contact is represented by `BTN_TOUCH` and the `Contact` state, not by a
/// non-zero pressure value. A contact sample with pressure 0 is valid.
#[derive(Debug)]
struct PenModel {
    state: PenState,
    sample: PenSample,
}

impl PenModel {
    fn new() -> Self {
        Self {
            state: PenState::OutOfRange,
            sample: PenSample::default(),
        }
    }

    fn state(&self) -> PenState {
        self.state
    }

    fn invalid(&self, action: &'static str) -> ProbeError {
        ProbeError::InvalidTransition {
            action,
            state: self.state,
        }
    }

    fn proximity_in(&mut self) -> Result<Vec<InputEvent>, ProbeError> {
        match self.state {
            PenState::OutOfRange | PenState::Reset => {
                self.state = PenState::InRangeIdle;
                self.sample = PenSample::default();
                Ok(vec![key_event(KeyCode::BTN_TOOL_PEN, 1)])
            }
            _ => Err(self.invalid("enter proximity")),
        }
    }

    fn hover(&mut self, x: i32, y: i32) -> Result<Vec<InputEvent>, ProbeError> {
        if self.state != PenState::InRangeIdle {
            return Err(self.invalid("move in hover"));
        }
        check_range("x", x, X_MIN, X_MAX)?;
        check_range("y", y, Y_MIN, Y_MAX)?;
        self.sample.x = x;
        self.sample.y = y;
        Ok(vec![
            abs_event(AbsoluteAxisCode::ABS_X, x),
            abs_event(AbsoluteAxisCode::ABS_Y, y),
        ])
    }

    fn contact(&mut self, sample: PenSample) -> Result<Vec<InputEvent>, ProbeError> {
        if self.state != PenState::InRangeIdle {
            return Err(self.invalid("start contact"));
        }
        sample.validate()?;
        self.sample = sample;
        self.state = PenState::Contact;
        let mut events = sample_axes(&sample);
        events.push(key_event(KeyCode::BTN_TOUCH, 1));
        Ok(events)
    }

    fn contact_move(&mut self, sample: PenSample) -> Result<Vec<InputEvent>, ProbeError> {
        if self.state != PenState::Contact {
            return Err(self.invalid("move while in contact"));
        }
        sample.validate()?;
        self.sample = sample;
        Ok(sample_axes(&sample))
    }

    fn release_contact(&mut self) -> Result<Vec<InputEvent>, ProbeError> {
        if self.state != PenState::Contact {
            return Err(self.invalid("release contact"));
        }
        self.state = PenState::InRangeIdle;
        self.sample.pressure = PRESSURE_MIN;
        Ok(vec![
            key_event(KeyCode::BTN_TOUCH, 0),
            abs_event(AbsoluteAxisCode::ABS_PRESSURE, PRESSURE_MIN),
        ])
    }

    fn proximity_out(&mut self) -> Result<Vec<InputEvent>, ProbeError> {
        if self.state != PenState::InRangeIdle {
            return Err(self.invalid("leave proximity"));
        }
        self.state = PenState::OutOfRange;
        self.sample = PenSample::default();
        Ok(vec![key_event(KeyCode::BTN_TOOL_PEN, 0)])
    }

    /// Force a safe release of contact and tool proximity for error cleanup.
    fn reset(&mut self) -> Vec<InputEvent> {
        self.state = PenState::Reset;
        self.sample = PenSample::default();
        vec![
            key_event(KeyCode::BTN_TOUCH, 0),
            abs_event(AbsoluteAxisCode::ABS_PRESSURE, PRESSURE_MIN),
            key_event(KeyCode::BTN_TOOL_PEN, 0),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticStep {
    ProximityIn,
    Hover { x: i32, y: i32 },
    Contact(PenSample),
    Move(PenSample),
    ReleaseContact,
    ProximityOut,
}

impl DiagnosticStep {
    fn label(&self) -> &'static str {
        match self {
            Self::ProximityIn => "proximity-in",
            Self::Hover { .. } => "hover-move",
            Self::Contact(_) => "contact-down",
            Self::Move(_) => "contact-move",
            Self::ReleaseContact => "contact-up",
            Self::ProximityOut => "proximity-out",
        }
    }

    fn apply(&self, model: &mut PenModel) -> Result<Vec<InputEvent>, ProbeError> {
        match self {
            Self::ProximityIn => model.proximity_in(),
            Self::Hover { x, y } => model.hover(*x, *y),
            Self::Contact(sample) => model.contact(*sample),
            Self::Move(sample) => model.contact_move(*sample),
            Self::ReleaseContact => model.release_contact(),
            Self::ProximityOut => model.proximity_out(),
        }
    }
}

/// Deterministic sequence: proximity in, hover, contact with varying position,
/// pressure, and tilt, contact release, hover, and proximity out.
const DIAGNOSTIC_STEPS: &[DiagnosticStep] = &[
    DiagnosticStep::ProximityIn,
    DiagnosticStep::Hover { x: 4096, y: 3072 },
    DiagnosticStep::Contact(PenSample::new(4096, 3072, 1024, 0, 0)),
    DiagnosticStep::Move(PenSample::new(8192, 6144, 4096, 24, -16)),
    DiagnosticStep::Move(PenSample::new(12288, 9216, 8191, -32, 28)),
    DiagnosticStep::Move(PenSample::new(16384, 12288, 2048, 12, -8)),
    DiagnosticStep::ReleaseContact,
    DiagnosticStep::Hover { x: 20480, y: 15360 },
    DiagnosticStep::ProximityOut,
];

fn axis_setup(code: AbsoluteAxisCode, min: i32, max: i32, resolution: i32) -> UinputAbsSetup {
    UinputAbsSetup::new(code, AbsInfo::new(0, min, max, 0, 0, resolution))
}

fn pen_axes() -> [UinputAbsSetup; 5] {
    [
        axis_setup(AbsoluteAxisCode::ABS_X, X_MIN, X_MAX, X_RESOLUTION),
        axis_setup(AbsoluteAxisCode::ABS_Y, Y_MIN, Y_MAX, Y_RESOLUTION),
        axis_setup(
            AbsoluteAxisCode::ABS_PRESSURE,
            PRESSURE_MIN,
            PRESSURE_MAX,
            PRESSURE_RESOLUTION,
        ),
        axis_setup(
            AbsoluteAxisCode::ABS_TILT_X,
            TILT_MIN,
            TILT_MAX,
            TILT_RESOLUTION,
        ),
        axis_setup(
            AbsoluteAxisCode::ABS_TILT_Y,
            TILT_MIN,
            TILT_MAX,
            TILT_RESOLUTION,
        ),
    ]
}

fn build_device() -> Result<VirtualDevice, ProbeError> {
    let mut builder = VirtualDevice::builder().map_err(|error| ProbeError::UinputOpen { error })?;
    builder = builder.name(DEVICE_NAME).input_id(InputId::new(
        BusType::BUS_VIRTUAL,
        VENDOR_ID,
        PRODUCT_ID,
        VERSION_ID,
    ));

    let mut keys = AttributeSet::<KeyCode>::new();
    keys.insert(KeyCode::BTN_TOOL_PEN);
    keys.insert(KeyCode::BTN_TOUCH);
    builder = builder
        .with_keys(&keys)
        .map_err(|error| ProbeError::UinputSetup {
            action: "set BTN_TOOL_PEN and BTN_TOUCH capabilities",
            error,
        })?;

    let mut properties = AttributeSet::<PropType>::new();
    // A graphics tablet controls a pointer indirectly; DIRECT denotes devices
    // such as touchscreens where the input surface maps directly to the display.
    properties.insert(PropType::POINTER);
    builder = builder
        .with_properties(&properties)
        .map_err(|error| ProbeError::UinputSetup {
            action: "set INPUT_PROP_POINTER capability",
            error,
        })?;

    for axis in pen_axes() {
        builder = builder
            .with_absolute_axis(&axis)
            .map_err(|error| ProbeError::UinputSetup {
                action: "configure absolute pen axis",
                error,
            })?;
    }

    builder.build().map_err(|error| ProbeError::UinputSetup {
        action: "create virtual uinput device",
        error,
    })
}

fn describe_event(event: &InputEvent) -> String {
    match (*event).destructure() {
        EventSummary::Key(_, code, value) => format!("KEY   {code:?} = {value}"),
        EventSummary::AbsoluteAxis(_, code, value) => format!("ABS   {code:?} = {value}"),
        EventSummary::Synchronization(_, code, value) => format!("SYN   {code:?} = {value}"),
        _ => format!(
            "EVENT type={:?} code={} value={}",
            event.event_type(),
            event.code(),
            event.value()
        ),
    }
}

fn format_report(label: &str, events: &[InputEvent]) -> String {
    let mut output = format!("step: {label}\n");
    for event in events {
        output.push_str(&format!("  {}\n", describe_event(event)));
    }
    output.push_str("  SYN   SYN_REPORT = 0 (appended by evdev on emit)\n");
    output
}

fn run_sequence<F>(model: &mut PenModel, stop: &StopFlag, mut report: F) -> Result<(), ProbeError>
where
    F: FnMut(&str, &[InputEvent]) -> Result<(), ProbeError>,
{
    for step in DIAGNOSTIC_STEPS {
        if stop.is_requested() {
            return Err(ProbeError::Interrupted);
        }
        let events = step.apply(model)?;
        report(step.label(), &events)?;
    }
    Ok(())
}

/// Run the sequence and force an explicit pen reset when it stops early.
///
/// Interruption always emits the reset batch (harmless release events even on
/// a fresh device); other errors reset only when the model left the
/// out-of-range state. The original error is preserved even if the reset
/// report itself fails.
fn run_sequence_with_reset<F>(
    model: &mut PenModel,
    stop: &StopFlag,
    mut report: F,
) -> Result<(), ProbeError>
where
    F: FnMut(&str, &[InputEvent]) -> Result<(), ProbeError>,
{
    let result = run_sequence(model, stop, &mut report);
    if let Err(error) = &result {
        let interrupted = matches!(error, ProbeError::Interrupted);
        if interrupted || model.state() != PenState::OutOfRange {
            let events = model.reset();
            let _ = report(RESET_LABEL, &events);
        }
    }
    result
}

fn dry_run() -> Result<(), ProbeError> {
    let mut model = PenModel::new();
    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "R02 dry run: deterministic sequence, no uinput access"
    )
    .map_err(output_error)?;
    run_sequence(&mut model, &StopFlag::new(), |label, events| {
        write!(stdout, "{}", format_report(label, events)).map_err(output_error)
    })?;
    writeln!(stdout, "final state: {}", model.state()).map_err(output_error)?;
    stdout.flush().map_err(output_error)
}

fn report_device(device: &mut VirtualDevice) -> Result<(), ProbeError> {
    let syspath = device
        .get_syspath()
        .map_err(|error| ProbeError::UinputSetup {
            action: "read created uinput device syspath",
            error,
        })?;
    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "created virtual device syspath: {}",
        syspath.display()
    )
    .map_err(output_error)?;

    let mut nodes: Vec<PathBuf> = Vec::new();
    for attempt in 0..10 {
        nodes.clear();
        match device.enumerate_dev_nodes_blocking() {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(path) => nodes.push(path),
                        Err(error) => {
                            writeln!(stdout, "warning: failed to read device node entry: {error}")
                                .map_err(output_error)?;
                        }
                    }
                }
            }
            Err(error) => {
                writeln!(stdout, "warning: device node enumeration failed: {error}")
                    .map_err(output_error)?;
            }
        }
        if !nodes.is_empty() {
            break;
        }
        if attempt < 9 {
            thread::sleep(Duration::from_millis(50));
        }
    }

    if nodes.is_empty() {
        writeln!(
            stdout,
            "device node: not enumerated yet under /dev/input (syspath {})",
            syspath.display()
        )
        .map_err(output_error)?;
    } else {
        for node in nodes {
            writeln!(stdout, "device node: {}", node.display()).map_err(output_error)?;
        }
    }
    stdout.flush().map_err(output_error)
}

fn emit_sequence(
    device: &mut VirtualDevice,
    stop: &StopFlag,
    delay: Duration,
) -> Result<(), ProbeError> {
    let mut model = PenModel::new();
    run_sequence_with_reset(&mut model, stop, |label, events| {
        device
            .emit(events)
            .map_err(|error| ProbeError::UinputSetup {
                action: "emit event batch",
                error,
            })?;
        {
            let mut stdout = io::stdout().lock();
            write!(stdout, "{}", format_report(label, events)).map_err(output_error)?;
            stdout.flush().map_err(output_error)?;
        }
        if label != RESET_LABEL && !sleep_unless_stopped(stop, delay) {
            return Err(ProbeError::Interrupted);
        }
        Ok(())
    })
}

fn emit_mode(delay: Duration) -> Result<(), ProbeError> {
    install_termination_handler()?;
    let mut device = build_device()?;
    report_device(&mut device)?;
    emit_sequence(&mut device, stop_flag(), delay)?;
    writeln!(
        io::stdout().lock(),
        "diagnostic sequence complete; releasing virtual device"
    )
    .map_err(output_error)
}

fn help() -> Result<(), ProbeError> {
    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "\
m00-uinput-probe: R02 research-only virtual graphics tablet probe

Usage:
  m00-uinput-probe [--dry-run] [--delay-ms N]
  m00-uinput-probe --help

Options:
  --dry-run       Print the deterministic event sequence without opening /dev/uinput
  --delay-ms N    Delay between emitted reports in milliseconds (default {DEFAULT_DELAY_MS}, max {MAX_DELAY_MS})
  --help, -h      Show this help

Virtual device capabilities:
  name            {DEVICE_NAME}
  ABS_X           {X_MIN}..={X_MAX}, resolution {X_RESOLUTION} units/mm
  ABS_Y           {Y_MIN}..={Y_MAX}, resolution {Y_RESOLUTION} units/mm
  ABS_PRESSURE    {PRESSURE_MIN}..={PRESSURE_MAX}, resolution {PRESSURE_RESOLUTION} (dimensionless)
  ABS_TILT_X      {TILT_MIN}..={TILT_MAX}, resolution {TILT_RESOLUTION}
  ABS_TILT_Y      {TILT_MIN}..={TILT_MAX}, resolution {TILT_RESOLUTION}
  keys            BTN_TOOL_PEN, BTN_TOUCH
  property        INPUT_PROP_POINTER (candidate; classification still requires host observation)
  report commit   EV_SYN/SYN_REPORT appended by evdev::VirtualDevice::emit

The probe does not modify system permissions. Missing /dev/uinput access is
reported as an error and exits without injecting events."
    )
    .map_err(output_error)?;
    stdout.flush().map_err(output_error)
}

enum Mode {
    Emit { delay: Duration },
    DryRun,
    Help,
}

fn parse_args() -> Result<Mode, ProbeError> {
    let mut dry_run = false;
    let mut show_help = false;
    let mut delay_ms = DEFAULT_DELAY_MS;
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--help" | "-h" => show_help = true,
            "--delay-ms" => {
                let raw = args.next().ok_or_else(|| {
                    ProbeError::Usage("--delay-ms requires a millisecond value".to_owned())
                })?;
                delay_ms = raw
                    .parse::<u64>()
                    .map_err(|_| ProbeError::Usage(format!("invalid --delay-ms value: {raw}")))?;
                if delay_ms > MAX_DELAY_MS {
                    return Err(ProbeError::Usage(format!(
                        "--delay-ms {delay_ms} exceeds maximum {MAX_DELAY_MS}"
                    )));
                }
            }
            other => {
                return Err(ProbeError::Usage(format!(
                    "unknown argument: {other} (use --help)"
                )));
            }
        }
    }

    if show_help {
        Ok(Mode::Help)
    } else if dry_run {
        Ok(Mode::DryRun)
    } else {
        Ok(Mode::Emit {
            delay: Duration::from_millis(delay_ms),
        })
    }
}

fn run() -> Result<(), ProbeError> {
    match parse_args()? {
        Mode::Help => help(),
        Mode::DryRun => dry_run(),
        Mode::Emit { delay } => emit_mode(delay),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(ProbeError::Interrupted) => {
            let signal = stop_flag().signal();
            eprintln!(
                "m00-uinput-probe: {} received; emitted reset (BTN_TOUCH=0, ABS_PRESSURE=0, \
                 BTN_TOOL_PEN=0) and released the virtual device",
                signal_name(signal)
            );
            ExitCode::from(signal_exit_code(signal))
        }
        Err(error) => {
            eprintln!("m00-uinput-probe: error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evdev::EventType;

    type EventShape = (EventType, u16, i32);

    fn shape(events: &[InputEvent]) -> Vec<EventShape> {
        events
            .iter()
            .map(|event| (event.event_type(), event.code(), event.value()))
            .collect()
    }

    fn key_shape(code: KeyCode, value: i32) -> EventShape {
        (EventType::KEY, code.0, value)
    }

    fn abs_shape(code: AbsoluteAxisCode, value: i32) -> EventShape {
        (EventType::ABSOLUTE, code.0, value)
    }

    fn reset_shape() -> Vec<EventShape> {
        vec![
            key_shape(KeyCode::BTN_TOUCH, 0),
            abs_shape(AbsoluteAxisCode::ABS_PRESSURE, 0),
            key_shape(KeyCode::BTN_TOOL_PEN, 0),
        ]
    }

    #[test]
    fn deterministic_sequence_is_repeatable() -> Result<(), ProbeError> {
        let run_once = || {
            let mut model = PenModel::new();
            let mut events = Vec::new();
            run_sequence(&mut model, &StopFlag::new(), |_label, batch| {
                events.extend_from_slice(batch);
                Ok(())
            })?;
            Ok::<_, ProbeError>((shape(&events), model.state()))
        };

        let first = run_once()?;
        let second = run_once()?;
        assert_eq!(first, second);
        assert_eq!(first.1, PenState::OutOfRange);

        let key_events: Vec<EventShape> = first
            .0
            .iter()
            .copied()
            .filter(|(event_type, _, _)| *event_type == EventType::KEY)
            .collect();
        assert_eq!(
            key_events,
            vec![
                key_shape(KeyCode::BTN_TOOL_PEN, 1),
                key_shape(KeyCode::BTN_TOUCH, 1),
                key_shape(KeyCode::BTN_TOUCH, 0),
                key_shape(KeyCode::BTN_TOOL_PEN, 0),
            ]
        );

        let pressures: Vec<i32> = first
            .0
            .iter()
            .filter(|(event_type, code, _)| {
                *event_type == EventType::ABSOLUTE && *code == AbsoluteAxisCode::ABS_PRESSURE.0
            })
            .map(|(_, _, value)| *value)
            .collect();
        assert_eq!(pressures, vec![1024, 4096, 8191, 2048, 0]);

        let tilt_x: Vec<i32> = first
            .0
            .iter()
            .filter(|(event_type, code, _)| {
                *event_type == EventType::ABSOLUTE && *code == AbsoluteAxisCode::ABS_TILT_X.0
            })
            .map(|(_, _, value)| *value)
            .collect();
        assert_eq!(tilt_x, vec![0, 24, -32, 12]);

        let tilt_y: Vec<i32> = first
            .0
            .iter()
            .filter(|(event_type, code, _)| {
                *event_type == EventType::ABSOLUTE && *code == AbsoluteAxisCode::ABS_TILT_Y.0
            })
            .map(|(_, _, value)| *value)
            .collect();
        assert_eq!(tilt_y, vec![0, -16, 28, -8]);

        Ok(())
    }

    #[test]
    fn contact_event_shape_includes_axes_and_touch_button() -> Result<(), ProbeError> {
        let mut model = PenModel::new();
        assert_eq!(
            shape(&model.proximity_in()?),
            vec![key_shape(KeyCode::BTN_TOOL_PEN, 1)]
        );
        assert_eq!(model.state(), PenState::InRangeIdle);

        let contact = model.contact(PenSample::new(100, 200, 300, -4, 5))?;
        assert_eq!(
            shape(&contact),
            vec![
                abs_shape(AbsoluteAxisCode::ABS_X, 100),
                abs_shape(AbsoluteAxisCode::ABS_Y, 200),
                abs_shape(AbsoluteAxisCode::ABS_PRESSURE, 300),
                abs_shape(AbsoluteAxisCode::ABS_TILT_X, -4),
                abs_shape(AbsoluteAxisCode::ABS_TILT_Y, 5),
                key_shape(KeyCode::BTN_TOUCH, 1),
            ]
        );
        assert_eq!(model.state(), PenState::Contact);

        let release = model.release_contact()?;
        assert_eq!(
            shape(&release),
            vec![
                key_shape(KeyCode::BTN_TOUCH, 0),
                abs_shape(AbsoluteAxisCode::ABS_PRESSURE, 0),
            ]
        );
        assert_eq!(model.state(), PenState::InRangeIdle);
        Ok(())
    }

    #[test]
    fn contact_is_independent_of_pressure() -> Result<(), ProbeError> {
        let mut model = PenModel::new();
        model.proximity_in()?;
        let events = model.contact(PenSample::new(0, 0, 0, 0, 0))?;
        assert_eq!(model.state(), PenState::Contact);
        assert!(shape(&events).contains(&key_shape(KeyCode::BTN_TOUCH, 1)));
        Ok(())
    }

    #[test]
    fn invalid_transitions_are_rejected_without_state_change() -> Result<(), ProbeError> {
        let mut model = PenModel::new();
        let result = model.release_contact();
        assert!(matches!(
            result,
            Err(ProbeError::InvalidTransition {
                state: PenState::OutOfRange,
                ..
            })
        ));
        assert_eq!(model.state(), PenState::OutOfRange);

        model.proximity_in()?;
        let result = model.contact_move(PenSample::new(1, 2, 3, 0, 0));
        assert!(matches!(
            result,
            Err(ProbeError::InvalidTransition {
                state: PenState::InRangeIdle,
                ..
            })
        ));
        assert_eq!(model.state(), PenState::InRangeIdle);

        model.contact(PenSample::new(1, 2, 3, 0, 0))?;
        assert!(model.proximity_out().is_err());
        assert!(model.proximity_in().is_err());
        assert!(model.hover(1, 1).is_err());
        assert_eq!(model.state(), PenState::Contact);
        Ok(())
    }

    #[test]
    fn sample_bounds_are_validated() -> Result<(), ProbeError> {
        let mut model = PenModel::new();
        model.proximity_in()?;
        let result = model.contact(PenSample::new(X_MAX + 1, 0, 0, 0, 0));
        assert!(matches!(
            result,
            Err(ProbeError::OutOfBounds { field: "x", .. })
        ));
        let result = model.contact(PenSample::new(0, 0, PRESSURE_MAX + 1, 0, 0));
        assert!(matches!(
            result,
            Err(ProbeError::OutOfBounds {
                field: "pressure",
                ..
            })
        ));
        let result = model.contact(PenSample::new(0, 0, 0, TILT_MIN - 1, 0));
        assert!(matches!(
            result,
            Err(ProbeError::OutOfBounds {
                field: "tilt_x",
                ..
            })
        ));
        assert_eq!(model.state(), PenState::InRangeIdle);
        Ok(())
    }

    #[test]
    fn reset_releases_active_contact_and_allows_reentry() -> Result<(), ProbeError> {
        let mut model = PenModel::new();
        model.proximity_in()?;
        model.contact(PenSample::new(10, 20, 30, 1, 2))?;
        let reset = model.reset();
        assert_eq!(
            shape(&reset),
            vec![
                key_shape(KeyCode::BTN_TOUCH, 0),
                abs_shape(AbsoluteAxisCode::ABS_PRESSURE, 0),
                key_shape(KeyCode::BTN_TOOL_PEN, 0),
            ]
        );
        assert_eq!(model.state(), PenState::Reset);
        model.proximity_in()?;
        assert_eq!(model.state(), PenState::InRangeIdle);
        Ok(())
    }

    #[test]
    fn interruption_during_contact_emits_explicit_reset() {
        let stop = StopFlag::new();
        let mut model = PenModel::new();
        let mut batches: Vec<(String, Vec<EventShape>)> = Vec::new();

        let result = run_sequence_with_reset(&mut model, &stop, |label, events| {
            batches.push((label.to_owned(), shape(events)));
            if label == "contact-down" {
                stop.request(libc::SIGTERM);
            }
            Ok(())
        });

        assert!(matches!(result, Err(ProbeError::Interrupted)));
        assert_eq!(model.state(), PenState::Reset);
        assert_eq!(
            batches
                .iter()
                .map(|(label, _)| label.as_str())
                .collect::<Vec<_>>(),
            vec!["proximity-in", "hover-move", "contact-down", RESET_LABEL]
        );
        assert_eq!(
            batches.last().map(|(_, events)| events.clone()),
            Some(reset_shape())
        );
    }

    #[test]
    fn interruption_during_inter_step_delay_after_contact_emits_reset() {
        let stop = StopFlag::new();
        let mut model = PenModel::new();
        let mut batches: Vec<(String, Vec<EventShape>)> = Vec::new();

        let result = run_sequence_with_reset(&mut model, &stop, |label, events| {
            batches.push((label.to_owned(), shape(events)));
            if label == "contact-down" {
                stop.request(libc::SIGTERM);
                // Mirrors `emit_sequence` when the inter-step delay observes
                // the termination request and short-circuits.
                return Err(ProbeError::Interrupted);
            }
            Ok(())
        });

        assert!(matches!(result, Err(ProbeError::Interrupted)));
        assert_eq!(model.state(), PenState::Reset);
        assert_eq!(
            batches
                .iter()
                .map(|(label, _)| label.as_str())
                .collect::<Vec<_>>(),
            vec!["proximity-in", "hover-move", "contact-down", RESET_LABEL]
        );
        assert_eq!(
            batches.last().map(|(_, events)| events.clone()),
            Some(reset_shape())
        );
    }

    #[test]
    fn interruption_before_any_event_still_emits_reset() {
        let stop = StopFlag::new();
        stop.request(libc::SIGINT);
        let mut model = PenModel::new();
        let mut batches: Vec<(String, Vec<EventShape>)> = Vec::new();

        let result = run_sequence_with_reset(&mut model, &stop, |label, events| {
            batches.push((label.to_owned(), shape(events)));
            Ok(())
        });

        assert!(matches!(result, Err(ProbeError::Interrupted)));
        assert_eq!(model.state(), PenState::Reset);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].0, RESET_LABEL);
        assert_eq!(batches[0].1, reset_shape());
    }

    #[test]
    fn report_failure_during_contact_still_resets_active_state() {
        let stop = StopFlag::new();
        let mut model = PenModel::new();
        let mut reset_batches = Vec::new();

        let result = run_sequence_with_reset(&mut model, &stop, |label, events| {
            if label == "contact-down" {
                return Err(ProbeError::Output {
                    error: io::Error::other("simulated emit failure"),
                });
            }
            if label == RESET_LABEL {
                reset_batches.push(shape(events));
            }
            Ok(())
        });

        assert!(matches!(result, Err(ProbeError::Output { .. })));
        assert_eq!(model.state(), PenState::Reset);
        assert_eq!(reset_batches, vec![reset_shape()]);
    }

    #[test]
    fn completed_sequence_does_not_emit_reset() -> Result<(), ProbeError> {
        let stop = StopFlag::new();
        let mut model = PenModel::new();
        let mut labels = Vec::new();

        run_sequence_with_reset(&mut model, &stop, |label, _events| {
            labels.push(label.to_owned());
            Ok(())
        })?;

        assert_eq!(labels.len(), DIAGNOSTIC_STEPS.len());
        assert!(!labels.iter().any(|label| label == RESET_LABEL));
        assert_eq!(model.state(), PenState::OutOfRange);
        Ok(())
    }

    #[test]
    fn termination_short_circuits_inter_step_delay() {
        let stop = StopFlag::new();
        stop.request(libc::SIGINT);
        assert!(!sleep_unless_stopped(&stop, Duration::from_millis(10)));

        let stop = StopFlag::new();
        assert!(sleep_unless_stopped(&stop, Duration::from_millis(1)));
    }

    #[test]
    fn termination_signal_names_and_exit_codes_are_conventional() {
        assert_eq!(signal_name(libc::SIGINT), "SIGINT");
        assert_eq!(signal_name(libc::SIGTERM), "SIGTERM");
        assert_eq!(signal_exit_code(libc::SIGINT), 130);
        assert_eq!(signal_exit_code(libc::SIGTERM), 143);
        assert_eq!(signal_exit_code(0), 1);
    }

    #[test]
    fn axis_capabilities_match_documentation() {
        let axes = pen_axes();
        let expected = [
            (AbsoluteAxisCode::ABS_X, X_MIN, X_MAX, X_RESOLUTION),
            (AbsoluteAxisCode::ABS_Y, Y_MIN, Y_MAX, Y_RESOLUTION),
            (
                AbsoluteAxisCode::ABS_PRESSURE,
                PRESSURE_MIN,
                PRESSURE_MAX,
                PRESSURE_RESOLUTION,
            ),
            (
                AbsoluteAxisCode::ABS_TILT_X,
                TILT_MIN,
                TILT_MAX,
                TILT_RESOLUTION,
            ),
            (
                AbsoluteAxisCode::ABS_TILT_Y,
                TILT_MIN,
                TILT_MAX,
                TILT_RESOLUTION,
            ),
        ];
        assert_eq!(axes.len(), expected.len());
        for (axis, (code, min, max, resolution)) in axes.iter().zip(expected) {
            assert_eq!(axis.code(), code.0);
            let info = axis.absinfo();
            assert_eq!(info.minimum(), min);
            assert_eq!(info.maximum(), max);
            assert_eq!(info.resolution(), resolution);
            assert_eq!(info.fuzz(), 0);
            assert_eq!(info.flat(), 0);
        }
    }

    #[test]
    fn permission_error_is_actionable_and_preserves_permissions() {
        let error = ProbeError::UinputOpen {
            error: io::Error::from(io::ErrorKind::PermissionDenied),
        };
        let message = error.to_string();
        assert!(message.contains("/dev/uinput"));
        assert!(message.contains("permission denied"));
        assert!(message.contains("will not change system permissions"));
        assert!(message.contains("least-privilege"));
        assert!(!message.contains("chmod"));
    }

    #[test]
    fn reports_mark_syn_report_for_each_step() -> Result<(), ProbeError> {
        let mut model = PenModel::new();
        let mut output = String::new();
        run_sequence(&mut model, &StopFlag::new(), |label, events| {
            output.push_str(&format_report(label, events));
            Ok(())
        })?;
        assert_eq!(output.matches("SYN_REPORT").count(), DIAGNOSTIC_STEPS.len());
        assert!(output.contains("BTN_TOOL_PEN"));
        assert!(output.contains("BTN_TOUCH"));
        Ok(())
    }
}
