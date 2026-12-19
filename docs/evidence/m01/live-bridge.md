# M01 — Previous live input bridge validation

## Goal

Record automated evidence from an earlier implementation of the integrated
browser-to-virtual-tablet path. These results are historical and do not replace
validation of the current diagnostic implementation.

## Environment

- Evidence date: 2026-12-19
- Host: Omarchy 4.6.1, Linux `7.3.6-17-omarchy`, x86_64
- User: `al` (uid 1000, not root)
- Rust: `rustc 1.98.1`, installed through mise
- `/dev/uinput`: read/write access was available to the current seat; no
  permission or system configuration was changed
- Target device: iPad mini 6 + Apple Pencil 2 from M00. The live M01 path was
  **not run** on this device.

## Automated method and results

Commands:

```sh
mise x rust@1.98.1 -- cargo fmt --all -- --check
mise x rust@1.98.1 -- cargo clippy --all-targets --all-features -- -D warnings
mise x rust@1.98.1 -- cargo test --all-features
mise x rust@1.98.1 -- cargo build --release
node web/test-app.mjs
node --check web/app.js
```

All recorded commands passed for the earlier source state. The test run reported
35 library tests, 16 research uinput-probe tests, and 12 research WebSocket
harness tests.

- **Loopback event mapping: PASS (synthetic sink).** The integration test sent
  one pen sample and observed ordered `BTN_TOOL_PEN`, X/Y, pressure, tilt, and
  `BTN_TOUCH` events at a recording event sink.
- **Origin and authorization denials: PASS (automated).** Handler and WebSocket
  tests rejected missing or wrong Origin, invalid pairing code, and a
  non-authorization first WebSocket message. Pairing-state tests covered expiry,
  reuse, five failed guesses, and a second controller.
- **Disconnect, idle timeout, and shutdown reset: PASS (synthetic sink).**
  Tests observed contact-up and zero pressure after disconnect, a one-second
  stale-contact timeout, and worker shutdown.
- **Boundaries: PASS (unit tests).** JSON frame limit 4 KiB, 240 samples/s with
  burst 32, queue capacity 64, sequence/session validation, numeric ranges, and
  normalized tablet-axis mappings were covered.
- **Browser client: PASS (browserless synthetic contract).** Pen down/move/up
  were ordered and normalized; mouse/touch were ignored; reconnect required
  authorization; credentials were not placed in URLs, persistent storage, or
  console output. This did not emulate Safari.

The loopback integration used a recording sink, not `/dev/uinput`. Pairing state
was seeded directly for its integration test; pairing was separately verified
at the router/handler level.

## Target validation status

- **iPad Safari → Linux production server: NOT RUN.** The live path was not
  exercised on the target device.
- **Production `TabletDriver` against live evdev/libinput: NOT RUN.** M00
  verified a separate research probe through uinput, evdev, libinput, and
  Hyprland; that result does not substitute for testing this driver.
- **Drawing application response, physical pressure/tilt, and Wi-Fi latency:
  NOT RUN.** No calibration, application, or end-to-end latency claim is made.

## Conclusion

The earlier source state passed automated protocol, denial, reset, and
browser-contract checks. The current implementation has separate, current
validation in [`../plaintext-input-bridge.md`](../plaintext-input-bridge.md).
No root execution or permission change was made.
