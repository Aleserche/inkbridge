# R02 — Linux virtual tablet evidence

## Goal

Register a tablet-shaped uinput device, inspect its kernel/udev/libinput
classification and events, and verify cleanup.

## Environment and versions

- Evidence date: 2026-12-19
- Omarchy Linux 4.6.1, kernel `7.3.6-17-omarchy`, x86_64, Wayland
- `udevadm` 262 is installed.
- `evtest` 1.36 and `libinput` / `libinput-tools` 1.32.0 are installed for
  this research run.
- `/dev/uinput`: character device, owner/group `root:root`; POSIX ACL grants
  current user `al` read/write access (`uaccess` seat tag). User is not in the
  `input` group and process is not root.
- Rust probe: `evdev 0.13.2` (M00 research binary)

## Commands and method

```sh
uname -a
cat /etc/os-release
udevadm --version
ls -l /dev/uinput
getfacl -p /dev/uinput
udevadm info --query=all --name=/dev/uinput
id
command -v evtest libinput
mise x rust@1.98.1 -- cargo run --bin m00-uinput-probe -- --dry-run
target/release/m00-uinput-probe --delay-ms 250
evtest /dev/input/event22
libinput debug-events --device /dev/input/event22
hyprctl devices
```

The current-seat ACL and udev metadata were inspected. The deterministic
dry-run printed the planned proximity/contact/pressure/tilt sequence without
opening `/dev/uinput`. After explicit operator confirmation, the real probe
was run with a 250 ms report delay while a Python `evdev` reader, `udevadm
monitor`, and `hyprctl devices` observed the temporary device.

## Outcomes

- Inspect host and uinput node: **PASS**
- Probe implementation, compile, unit tests, deterministic dry-run: **PASS**
  (dry-run executed twice and output was byte-identical; no real events emitted)
- Missing-permission diagnostic: **PASS** (tested in an isolated namespace
  against an inaccessible file mounted at the probe's uinput path; host
  permissions unchanged)
- Current user `/dev/uinput` access: **PASS** — `test -r` and `test -w` succeed;
  ACL grants user `al` access through the active-seat `uaccess` mechanism.
- Real probe registration: **PASS** — registered as
  `/sys/devices/virtual/input/input83`, `/dev/input/event22`; normal completion
  removed the event and mouse nodes.
- Kernel/udev classification: **PASS with mixed indicators** — udev set
  `ID_INPUT_TABLET=1`, but also `.INPUT_CLASS=mouse`; `ID_INPUT_WIDTH_MM` and
  `ID_INPUT_HEIGHT_MM` were both 327.
- evdev capabilities and event delivery: **PASS** — `evtest` and Python
  `evdev` reported
  `ABS_X/Y` 0..32767, pressure 0..8191, tilt X/Y -64..63, `BTN_TOOL_PEN`,
  `BTN_TOUCH`, and `SYN_REPORT`; 32 events were read, including position,
  pressure, tilt, contact-down, contact-up, and final tool release. `evtest`
  ended with “No such device” after expected probe teardown.
- libinput tablet path: **PASS** — `libinput debug-events --device` identified
  `cap:T` and emitted `TABLET_TOOL_PROXIMITY`, `TABLET_TOOL_TIP` down/up, and
  `TABLET_TOOL_AXIS` with normalized pressure values 0.12, 0.50, 1.00, and
  0.24, plus the emitted tilt values. It reported device removal at teardown.
- Hyprland compositor discovery: **PASS** — while registered, `hyprctl
  devices` listed `inkbridge-m00-virtual-tablet` under `Tablets`.
- SIGTERM during active contact: **PASS** — after `contact-down`, the probe
  handled SIGTERM cooperatively, emitted `BTN_TOUCH=0`,
  `ABS_PRESSURE=0`, and `BTN_TOOL_PEN=0`, then exited with status 143.
  Python `evdev` observed `BTN_TOUCH` values `[1, 0]` and pressure `[1024, 0]`;
  udev reported node removal and Hyprland no longer listed the device.
- Error cleanup during active contact: **PASS** — a test harness closed the
  probe's stdout immediately after `contact-down`, inducing a `Broken pipe`
  during the next report. Python `evdev` observed `BTN_TOUCH` `[1, 0]` and
  pressure `[1024, 4096, 0]`; the probe exited with the original output error,
  the node was removed, and Hyprland no longer listed the device. This tests a
  report/output failure, not a kernel `uinput` write failure.
- `evtest` and `libinput debug-events` captured the short-lived device. The
  listener processes ended when the probe removed the device; this expected
  teardown was observed in both event output and `DEVICE_REMOVED`.

## Limitations and conclusion

The implementation and deterministic model are validated, and the current
user has least-privilege uinput access via the active-seat ACL. This is not
evidence that every layer is classified identically: udev reports
`.INPUT_CLASS=mouse` alongside `ID_INPUT_TABLET=1`, while libinput reports a
tablet tool and Hyprland lists the device under `Tablets`. Normal completion,
SIGTERM, and report-output failure removed the device; SIGTERM and output
failure also emitted and delivered explicit contact/pressure reset events. A
kernel `uinput` write-error injection remains untested. The diagnostic
packages were installed with owner approval; no device permissions or
privileged configuration were changed. Do not use world-writable permissions.
