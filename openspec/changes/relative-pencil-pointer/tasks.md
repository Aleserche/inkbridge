# Tasks

## 1. Browser and Relative-Sample Contract

- [x] 1.1 Replace normalized surface coordinates in `web/app.js` with bounded CSS-pixel deltas; establish a baseline on pen down, advance it on captured moves, and send no motion on initial contact or pointer up/cancel. Verify with browser-contract tests that first contact and lift/re-contact never create a jump and non-pen pointers remain ignored.
- [x] 1.2 Replace normalized X/Y fields in the Rust sample protocol with finite, bounded relative deltas while preserving session ID, sequence, and contact state. Verify serialization, valid negative/positive deltas, zero deltas, non-finite/out-of-range rejection, stale sequences, and the existing frame/rate/queue bounds.

## 2. Relative Linux Pointer Output

- [x] 2.1 Replace the absolute tablet uinput capabilities with relative X/Y and primary-button capabilities; implement contact press, relative movement, release, and fractional-delta accumulation with equal-axis sensitivity. Verify emitted frames and advertised capabilities with focused unit tests, including fractional accumulation and both movement directions.
- [x] 2.2 Update the input worker to apply validated deltas and release the primary button on pen-up, pointer cancellation, malformed/output failure, disconnect, session/contact expiry, and shutdown. Verify each lifecycle path with recording-sink tests and confirm rejected samples emit no movement.
- [x] 2.3 Update README and user-facing run guidance to explain relative cursor movement, drag-to-draw, the loss of pressure/tilt, host pointer acceleration, and the unencrypted diagnostic transport. Verify the documented behavior matches the spec and current commands.
- [x] 2.4 Reconcile only the conflicting absolute-tablet contract in `openspec/changes/m01-live-input-bridge/`; preserve unrelated incomplete research and hardware tasks. Verify M01 no longer presents absolute tablet output as the planned final behavior and does not mark unrun checks complete.

## 3. Integration and Target Validation

- [x] 3.1 Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-features`, `cargo build --release`, and `node web/test-app.mjs`; record the actual result of every command.
- [x] 3.2 Inspect the live uinput device and `libinput debug-events` output to verify relative X/Y motion, button press/release, and absence of absolute tablet, pressure, and tilt axes; record results in evidence.
- [ ] 3.3 Repeat the real iPad mini 6 / Apple Pencil 2 Safari trial in Excalidraw or another pointer-based drawing application. Record iPadOS/Safari versions, iPad orientation, host compositor/display settings, normal drawing, and lift/re-contact behavior; leave this task NOT RUN unless the hardware check is actually performed.

## Workflow follow-up

- Archive this change only after implementation, applicable automated checks, and review are complete; preserve any hardware-dependent validation as NOT RUN if it was not executed.
