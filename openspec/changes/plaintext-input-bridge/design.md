# Design

## Context

The current product server requires extra transport configuration and the browser client blocks pairing outside a secure browser context. Pairing, exact Origin validation, bounded input processing, one-controller enforcement, and contact release are separate existing protections. See `proposal.md` and the capability specs for the desired behavior.

## Goals / Non-Goals

**Goals:**
- Remove transport configuration and unused transport-security dependencies from the product path.
- Preserve the existing authorization, input validation, and tablet lifecycle protections over HTTP/WS.
- Make plaintext limitations unmistakable and determine whether the target iPad Safari path can deliver pen input in this context.

**Non-Goals:**
- Make plaintext secure, add an alternate encrypted transport, or claim protection from LAN attackers.
- Change the isolated M00 research harness or rewrite earlier transport-specific evidence.
- Add calibration, pairing UX beyond the existing flow, or unrelated network hardening.

## Decisions

- **Use plain HTTP and WebSocket only.** Use the regular Axum/Tokio TCP listener path, configure an `http://` origin, and connect to `ws://` in the browser. Remove obsolete transport setup options and dependencies. Do not add another transport mode.
- **Retain pairing and Origin checks as authorization controls, not encryption.** Keep the one-time code, in-memory credential, one active controller, exact configured Origin comparison, message bounds, rate limits, and release behavior. Explicitly state that an observer or active network attacker can capture or alter plaintext pairing and input traffic; these checks do not make an untrusted network acceptable.
- **Surface diagnostic status in both UI and operator documentation.** The page and CLI/readme must disclose plaintext operation and discourage shared/untrusted networks. Do not present pairing as protection against network interception.
- **Treat browser support as an empirical gate.** Keep event forwarding tied to actual pen Pointer Events and report when required input is unavailable. Run a real iPad Safari check if hardware is available; record `BLOCKED` or `NOT RUN` with the reason rather than infer success from synthetic tests.
- **Preserve evidence provenance.** Update current run instructions and automated transport tests, while keeping earlier records distinct from validation of the current implementation.

## Risks / Trade-offs

- [A network peer can read or modify the pairing code, credential, and pen samples] → Mark the service diagnostic-only, warn in the UI and README, and do not claim it is suitable for untrusted networks.
- [Safari may restrict required APIs or Pencil events on an HTTP page] → Verify on the target iPad and report the exact limitation; do not claim end-to-end functionality without that test.
- [An obsolete transport dependency or setup instruction remains] → Search source, docs, tests, and dependency manifests, distinguishing external links from product configuration.
- [Origin checks may be misunderstood as network protection] → Document that an attacker able to observe/alter plaintext can bypass the security expectations of the flow.

## Migration Plan

1. Remove obsolete transport configuration and switch the listener, origin, browser pairing guard, and WebSocket scheme to HTTP/WS.
2. Update loopback integration and browser contract tests; verify the expected HTTP/WS path and rejection of other transport data.
3. Remove unused transport dependencies and refresh the lockfile; update current CLI help and run instructions with diagnostic-only warnings.
4. Run required Rust/Node quality checks and, if target hardware is available, test HTTP access and Pencil events in iPad Safari; document any blocked or failed behavior.
5. Roll back by stopping the process. No host trust settings or system permissions are installed or modified.
