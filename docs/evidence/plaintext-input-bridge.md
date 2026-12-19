# Plaintext Input Bridge Validation

## Goal

Verify the product server provides HTTP/WS transport,
retains pairing and input protections, and labels the transport as diagnostic
only. Record separately whether the target iPad Safari path was exercised.

## Environment

- Evidence date: 2026-12-19
- Host: Linux x86_64 development environment
- Rust: `rustc 1.98.1` through mise
- Target iPad mini 6 / Apple Pencil 2: not available to this test session

## Automated method and results

Commands:

```sh
mise x rust@1.98.1 -- cargo fmt --all -- --check
mise x rust@1.98.1 -- cargo clippy --all-targets --all-features -- -D warnings
mise x rust@1.98.1 -- cargo test --all-features
mise x rust@1.98.1 -- cargo build --release
node web/test-app.mjs
```

Final result: **PASS** for all five commands. The first formatting check found
formatting differences; `cargo fmt --all` was run, after which the required
check passed. The full test run passed 34 library tests, 16 uinput research
probe tests, and 12 WebSocket research harness tests.

- **Plain HTTP/WS product integration: PASS (automated, synthetic sink).** The
  loopback test pairs through the pairing route, authorizes over `ws://`, sends
  a pen sample, observes tablet events, and verifies contact/pressure reset on
  disconnect.
- **Plain HTTP listener: PASS (automated).** The loopback server accepts the
  intended HTTP/WS path and rejects non-HTTP protocol data. No transport-crypto
  dependencies or encrypted-client features remain in the product graph.
- **Authorization and input boundaries: PASS (automated).** Tests cover wrong
  or missing Origin, invalid/reused/expired pairing, occupied session,
  malformed and oversized frames, sequence/rate/queue boundaries, disconnect,
  idle timeout, and shutdown reset.
- **Browser client: PASS (browserless synthetic contract).** Tests verify
  plaintext HTTP/WS pairing despite an insecure context, ordered pen sample
  forwarding, mouse/touch rejection, visible diagnostic warnings, and the
  unsupported-Pointer-Events status. This does not emulate iPad Safari.
- **CLI and run instructions: PASS (inspection).** CLI help accepts HTTP origin
  configuration without extra transport material; README examples use HTTP and warn
  that credentials and samples are observable and modifiable in transit.

## Target validation status

- **Preliminary iPad → Linux drawing trial: USER-REPORTED, INCOMPLETE.** The user
  reported successful pairing and visible strokes in Excalidraw, with scale/
  proportion mismatch and a consistent offset. This is not yet a verified
  acceptance result: device/software versions, iPad orientation, Excalidraw
  window geometry, and a reproducible method were not recorded.
- **Independent evdev/libinput trace: NOT CAPTURED.** The event-monitor process
  produced an empty output file, so event-level coordinates could not be
  compared with the reported strokes.
- **Full target validation: INCOMPLETE.** The Linux display was observed at
  3840×2160 pixels with scale 2 (1920×1080 logical). The iPad orientation and
  exact Safari/iPadOS versions remain unrecorded. The production tablet event
  path and target drawing surface still need a repeatable check.
- **Network interception and active-tampering behavior: NOT RUN.** The transport
  is intentionally plaintext; pairing and Origin checks do not protect
  credentials or input from a network observer or active attacker.

## Conclusion

The code and automated tests now use HTTP/WS and
preserve the tested authorization, bounded-input, and reset behavior. This is
an **unencrypted diagnostic prototype**, not a production-safe transport. The
end-to-end path has a preliminary user-reported success, but positioning and
independent event-level validation remain unresolved.
