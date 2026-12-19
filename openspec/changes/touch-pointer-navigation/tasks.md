# Tasks

## 1. Ordered Buttonless Host Input

- [x] 1.1 Add a distinct bounded touch-navigation wire message carrying session, sequence, and relative deltas; verify serialization, malformed-value rejection, and shared stale/duplicate sequence handling with unit tests.
- [x] 1.2 Route accepted touch-navigation samples through the existing authorized bounded input queue and shared rate limiter; verify unauthorized, mismatched-session, stale, oversized, and over-rate samples emit no movement.
- [x] 1.3 Extend the relative pointer driver/input worker to emit relative movement while idle without button events, and suppress touch movement during active Pencil contact without changing contact state; verify event-sink tests for idle motion, no button transition, and Pencil-contact preservation.

## 2. Touch Gesture Arbitration

- [x] 2.1 Implement browser touch gesture tracking with an 8 CSS-pixel Euclidean activation threshold, one-finger-only movement, and buttonless deltas; verify browser contract tests for tap, sub-threshold motion, threshold crossing, continued motion, and bounded deltas.
- [x] 2.2 Cancel and suppress touch gestures on a second touch or overlapping Pencil contact until all participating touches end; verify tests for both arrival orders, `pointerup`, `pointercancel`, and a fresh gesture after cancellation, while confirming existing Pencil down/move/up samples remain unchanged.
- [x] 2.3 Update the page and README guidance to distinguish Pencil drag-to-draw from touch-to-move, document the dead zone and no-click behavior, and retain the plaintext warning; verify documented commands and run `node web/test-app.mjs`.

## 3. Integration and Validation

- [x] 3.1 Run `mise x rust@1.98.1 -- cargo fmt --all -- --check`, `mise x rust@1.98.1 -- cargo clippy --all-targets --all-features -- -D warnings`, `mise x rust@1.98.1 -- cargo test --all-features`, `mise x rust@1.98.1 -- cargo build --release`, `node web/test-app.mjs`, and `openspec validate "touch-pointer-navigation" --strict`; record every actual result.
- [x] 3.2 Exercise the production uinput/libinput path with authorized test input and verify touch motion moves the pointer without button events, Pencil contact still produces drag events, and overlapping touch motion does not move or release the Pencil drag; record host results and limitations in `docs/evidence/`.
- [x] 3.3 Complete the iPad mini 6 / Apple Pencil 2 Safari trial with touch navigation enabled; verify tap filtering, the 8 CSS-pixel dead zone, one-finger movement, multi-touch cancellation, Pencil overlap, and unchanged Pencil drawing, and record device/browser/host details in `docs/evidence/`. PASS recorded from the user's explicit confirmation; detailed scenario results and device/browser settings were not supplied.
