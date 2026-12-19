# Proposal

## Why

InkBridge has validated Apple Pencil Pointer Events on the target iPad and synthetic tablet input through Linux, but it still has no application that connects those paths. The owner has approved moving from feasibility work to forwarding live pen events, so a first usable diagnostic bridge should join Safari, an authorized WebSocket session, and the existing Linux uinput path without exposing an unauthenticated network input injector.

## What Changes

- Add the first runnable InkBridge server and iPad browser client for a single live pen session.
- Pair the iPad with the server, use HTTP/WebSocket on an isolated diagnostic network, and reject untrusted origins and malformed, oversized, excessive, or stale input.
- Convert validated pen movement deltas and contact lifecycle into Linux relative-pointer and primary-button events; release button and device resources on disconnect, shutdown, or failure.
- Provide explicit server address configuration and clear diagnostics for missing uinput access; do not elevate privileges or change host permissions.
- Validate the real iPad-to-Linux path, including denial and disconnect cases. Treat Wi-Fi latency and application results as measured outcomes, not assumptions.
- Keep finger navigation, multiple concurrent clients, packaging/installation, calibration UX, and support claims outside this first vertical slice.

## Capabilities

### New Capabilities

- `secure-pairing`: establish one explicitly authorized iPad control session, with origin checks, bounded session lifetime, and clear disclosure of plaintext transport.
- `pen-input-bridge`: capture and validate pen movement deltas in the browser, transport them to Linux, and emit relative-pointer events with safe button-release behavior.

### Modified Capabilities

None.

## Impact

- `src/main.rs`, new production modules under `src/`, the existing research-only `src/bin/m00-*` tools, and a product browser client separate from `spikes/m00/browser-input/`.
- Cargo dependencies/configuration for HTTP/WebSocket serving and command-line configuration, selected during design.
- Linux `/dev/uinput` access is required at runtime and remains operator-managed; the server will not run as root or alter permissions.
- New operational documentation and evidence under `docs/`; M00 research artifacts remain historical and are not silently reclassified.
