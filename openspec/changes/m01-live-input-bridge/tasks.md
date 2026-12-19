# Tasks

> The checked absolute-tablet tasks below record work and tests completed before
> the relative-pointer change. They are historical implementation evidence, not
> the current output contract. Task 5.3 remains incomplete until target hardware
> validation is actually performed.

## 1. Session and input protocol

- [x] 1.1 Define typed pairing, authorization, pen-sample, sequence, and contact-state messages; verify serialization and state-transition unit tests cover valid strokes, duplicate/stale samples, invalid values, and expiry.
- [x] 1.2 Implement bounded frame/rate/queue validation and disconnect/idle reset policy; verify boundary tests at 4 KiB, 240 samples/s with burst 32, queue capacity 64, and one-second active-contact timeout.

## 2. Historical absolute tablet output

- [x] 2.1 Historical: extracted a production virtual-tablet driver from the behavior established by `m00-uinput-probe`; verified axis/button capabilities and normalized coordinate/pressure/tilt mappings with unit tests. Superseded by relative-pointer output.
- [x] 2.2 Historical: added explicit tablet release/reset and write-error handling; verified contact-up and zero pressure on interruption and injected write failure. Current relative-pointer button release is covered by `relative-pencil-pointer`.

## 3. Secure server and pairing

- [x] 3.1 Implement CLI configuration for bind address, HTTP origin, and pairing lifetime; verify invalid origin configuration fails before opening a network listener.
- [x] 3.2 Implement HTTP page/pairing and WebSocket authorization with exact Origin validation, one-time pairing, one active controller, and in-memory short-lived credentials; verify wrong origin/code, reuse, expiry, missing authorization, and occupied-session denial tests.
- [x] 3.3 Historical: connected authorized input to the absolute tablet driver and verified ordered tablet events and transport-fault contact release. The relative-pointer replacement is covered by `relative-pencil-pointer`.

## 4. iPad client

- [x] 4.1 Add a minimal product page served from the configured HTTP origin, separate from the M00 diagnostic; verify static assets are served with expected security headers and do not persist credentials.
- [x] 4.2 Historical: implemented pairing and pen-only Pointer Event capture with ordered normalized samples. The current relative-delta client contract is covered by `relative-pencil-pointer`.

## 5. Integration and target validation

- [x] 5.1 Document plaintext diagnostic limitations, least-privilege `/dev/uinput` prerequisites, launch/shutdown, and pairing in `README.md`; verify every documented command matches the CLI and no step changes system permissions.
- [x] 5.2 Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-features`, and `cargo build --release`; record actual outcomes without marking unrun checks passed.
- [ ] 5.3 Run an iPad Safari-to-Linux relative-pointer drag over HTTP and inspect relative evdev/libinput events plus the target drawing surface; record versions, method, measured results, faults, and any blocked checks in `docs/evidence/m01/`, without claiming calibration or unmeasured latency.
- [x] 5.4 Verify negative live cases (untrusted origin, bad pairing, a second client, disconnect during contact, and server shutdown); record observed denials and contact reset in M01 evidence.

## Workflow follow-up

- Archive this change only after implementation and required validation are reviewed and every hardware-dependent result is recorded honestly.
