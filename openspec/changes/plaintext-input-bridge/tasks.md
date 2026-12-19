# Tasks

## 1. Plaintext server and configuration

- [x] 1.1 Replace the old secure-origin and CLI configuration with an exact HTTP origin; verify unit tests accept valid HTTP origins and reject malformed origins.
- [x] 1.2 Serve the page, pairing API, and WebSocket over plain HTTP/WS; verify a loopback integration test pairs and emits ordered tablet events and rejects non-HTTP protocol data.

## 2. Browser client and operator guidance

- [x] 2.1 Remove the secure-context gate, use `ws://`, and show diagnostic-only plaintext and unsupported-pen-input status; verify browser contract tests cover pairing, pen event forwarding, and visible warning/error states.
- [x] 2.2 Update CLI usage and README launch/safety instructions to use HTTP and explicitly warn about exposed credentials and untrusted networks; verify documented commands match CLI parsing and safety caveats are present.

## 3. Dependencies and validation

- [x] 3.1 Remove unused transport-security dependencies and refresh `Cargo.lock`; verify the product dependency graph contains no transport-crypto crates and research-only dependencies remain scoped to their existing target.
- [x] 3.2 Preserve authorization and fault protections over HTTP/WS; verify tests cover wrong Origin, bad/reused/expired pairing, occupied session, malformed/oversized/over-rate input, disconnect, and shutdown contact release.
- [x] 3.3 Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-features`, `cargo build --release`, and `node web/test-app.mjs`; record actual outcomes without marking unrun checks passed.
- [x] 3.4 Test HTTP access and Apple Pencil Pointer Events in iPad Safari against Linux when target hardware is available; record versions, observations, and limitations in `docs/evidence/`, using `BLOCKED` or `NOT RUN` with reasons when unavailable.

## Workflow follow-up

- Archive this change only after implementation and required validation are reviewed and every hardware-dependent result is recorded honestly.
