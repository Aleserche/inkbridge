# Relative Pencil Pointer Validation

## Goal

Verify the relative-pointer implementation and its automated safety and lifecycle contracts. Keep host-level and target-device validation distinct from automated results.

## Environment

- Evidence date: 2026-12-19
- Host: Linux x86_64 development workstation
- Rust: `rustc 1.98.1` through mise
- Target iPad mini 6 / Apple Pencil 2: not exercised for this change

## Automated method and results

Commands:

```sh
mise x rust@1.98.1 -- cargo fmt --all -- --check
mise x rust@1.98.1 -- cargo clippy --all-targets --all-features -- -D warnings
mise x rust@1.98.1 -- cargo test --all-features
mise x rust@1.98.1 -- cargo build --release
node web/test-app.mjs
```

Results: **PASS** for all five commands. The Rust test command passed 34
library tests, 16 M00 uinput probe tests, and 12 M00 WebSocket harness tests
(62 total). The browserless contract test verifies pen-only forwarding, zero
movement on initial contact and lift, signed movement deltas, and a fresh
baseline after re-contact. It does not emulate iPad Safari or physical Pencil
behavior.

Focused implementation tests verify finite bounded deltas, positive and
negative relative axes, equal-axis movement, fractional-delta accumulation,
primary-button transitions, and reset behavior. The loopback WebSocket
integration test verifies that an initial contact produces only a button press,
subsequent deltas produce relative X/Y events, and disconnect releases the
button.

## Host and target validation

- **Live uinput capabilities and libinput event classification: PASS (host-only).**
  With the release server bound only to `127.0.0.1:8080`, an authorized local
  test client sent contact, movement, and release samples. `libinput list-devices`
  classified `InkBridge relative pointer` as `Capabilities: pointer`; the
  sysfs capability masks for `/dev/input/event22` were `rel=3`, `abs=0`, with
  the key capability including `BTN_LEFT`. `libinput debug-events --device
  /dev/input/event22` reported `BTN_LEFT pressed`, `POINTER_MOTION` of
  `(+8, -5)` from the submitted fractional `(8.5, -5.25)` delta, and
  `BTN_LEFT released`. The monitor was stopped by its 8-second timeout after
  capturing the events. This verifies the production uinput/libinput path on
  the host, not physical Pencil behavior or application drawing.
- **iPad Safari to Linux drawing trial in relative mode: NOT RUN.** The earlier
  user trial and captured libinput stream exercised the superseded absolute
  tablet mode, not this relative-pointer implementation.
- **Network interception and active tampering: NOT RUN.** The diagnostic
  HTTP/WebSocket transport is plaintext; authorization and Origin checks do
  not provide confidentiality or integrity.

## Conclusion

The implementation passes automated checks for relative deltas, button/contact
lifecycle, bounded input, and browser-contract behavior. The live uinput,
libinput/compositor, and target iPad/Safari drawing path remain unverified; this
is not a hardware-validated release.
