# Proposal

## Why

The current bridge has additional transport setup despite being an early prototype. Remove that setup dependency so the bridge can be tried on an isolated diagnostic network. The resulting mode is explicitly unencrypted and is not safe for untrusted networks or production use.

## What Changes

- **BREAKING** Remove transport setup options and related libraries from the product server; serve the page and pairing API over HTTP and input over WebSocket (`ws://`) only.
- Retain short-lived out-of-band pairing, exact Origin checks, one active controller, bounded input handling, and contact reset behavior, while documenting that these controls do not protect plaintext traffic from network observers or attackers.
- Clearly label the product page, CLI help, and run instructions as an unencrypted diagnostic prototype; warn against use on shared or untrusted networks.
- Verify the iPad Safari Pointer Events behavior over HTTP. Record limitations honestly; do not claim the iPad workflow works if Safari requires a secure context.
- Keep earlier research records as historical records of what was actually tested; do not present those results as validation of the current transport.

## Capabilities

### New Capabilities
- `pen-input-bridge`: Serve and exercise the pen-input bridge using HTTP and WebSocket, with explicit diagnostic-only limitations.
- `pairing-authorization`: Retain pairing and session authorization over the plaintext transport while stating its limits against network interception.

### Modified Capabilities

## Impact

Affected areas include `src/config.rs`, `src/main.rs`, `src/server.rs`, integration and browser tests, `Cargo.toml`/`Cargo.lock`, `web/`, and `README.md`. Unused transport dependencies and setup options are removed.
