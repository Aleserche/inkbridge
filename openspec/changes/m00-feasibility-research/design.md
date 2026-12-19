# Design

## Context

InkBridge is a greenfield single-crate Rust project targeting an iPad mini 6 with Apple Pencil 2, Safari, a Linux workstation, and a local Wi-Fi network. The intended MVP architecture is:

```text
iPad / Safari (Pointer Events, vanilla frontend assets embedded in the binary)
    -> WebSocket
Rust application (validation, session state machine, coordinate mapping, bounded queues)
    -> evdev / uinput
Linux virtual graphics tablet -> libinput -> Wayland/X11 -> applications
```

The preferred Rust stack (Tokio, Axum, evdev, Serde, Clap, tracing, thiserror) is a candidate, not a validated assumption. M00 exists to measure the uncertain links before those choices, protocol details, and UX are committed. The target iPad mini 6 has no Apple Pencil hover, and property existence in a browser API is not evidence of meaningful values.

## Goals / Non-Goals

**Goals:**
- Produce reproducible, sanitized evidence for R01-R04 with explicit `PASS`, `FAIL`, `BLOCKED`, or `NOT RUN` classifications.
- Keep research tooling isolated from production paths so negative findings can change the architecture cheaply.
- Establish the M00 acceptance gate and the record format that later milestones will reuse.

**Non-Goals:**
- Implementing M01-M04 production behavior: full protocol, authorization/pairing, coordinate mapping UX, packaging, or privileged installation.
- Modifying Excalidraw, Krita, browser settings, kernel modules, udev rules, or `/dev/uinput` permissions without explicit approval.
- Choosing binary transport, pressure curves, or navigation gestures before measurements justify them.
- Claiming any experiment result in planning artifacts; outcomes are recorded only after execution.

## Decisions

### Architecture scope: product direction vs M00 boundary

**Product architecture under evaluation (not yet implemented):**
- One Cargo crate producing one executable with embedded vanilla frontend assets; no workspace, microservices, database, or frontend framework.
- Input path: Safari Pointer Events -> JSON WebSocket protocol -> strict validation and explicit pen/session state machine -> coordinate mapping -> virtual tablet via `uinput`.
- The long-lived server runs without root. Access to `/dev/uinput` is a least-privilege deployment concern (for example a narrow udev rule or operator-managed access), never `chmod 666`.
- Security boundary applies before any production input handling: pairing and expiring credentials, authenticated WebSocket, Origin checks, bounded message size and rate, bounded queues, one active control session, immediate disconnect, no keyboard-event injection, and no secrets in logs.
- Research transport is plaintext and acceptable only in clearly isolated diagnostic use; it does not protect against network observers.

**M00 scope:** research tools live apart from future production modules:
- `spikes/m00/browser-input/`: self-contained R01 diagnostic HTML/JS, no framework or build step, visualizing and exporting pointer samples. A minimal research-only static server (Rust spike or local static server) exposes it over HTTP; PWA checks are run separately.
- `src/bin/m00-uinput-probe.rs` (name finalized during implementation): R02 Rust probe using `evdev` `uinput`, with explicit state and cleanup.
- `docs/evidence/m00/`: compact evidence records and summary. Temporary raw logs or captures remain untracked; sanitized excerpts and exact reproduction commands may be committed.
- ADRs under `docs/adr/` only after findings justify a consequential decision.

### R01: measure real values, not API presence

The diagnostic page records every pointer event type and tracks min, max, distinct-value counts, and sample sequences for pressure, tilt, angles, pointer type/id, capture, and coalesced events. A property is labeled meaningful support only when it changes during physical pen interaction. Separate controls/tests cover pen-only, pen plus finger, focus loss, visibility change, and PWA installability. Exports are downloadable JSON containing environment/user-agent, timestamped samples, summaries, and anomaly notes so the operator can attach compact evidence. Safari/WebKit limitations are recorded as findings rather than patched around speculatively.

### R02: explicit pen state and deterministic diagnostics

The probe models pen state explicitly (out of range, in range idle, contact, error/reset) instead of equating contact with non-zero pressure. It advertises absolute X/Y, pressure, tilt X/Y, pen/touch tool buttons, and `SYN_REPORT`, with documented axis ranges and resolution, then emits a repeatable scripted sequence. Cleanup releases any active contact and destroys the device on normal exit, signal, and error paths; `Drop` alone is not trusted for signal exit. External verification uses `udevadm`, `evtest`, and `libinput debug-events`, then compositor-level checks. If access to `uinput` is missing, the probe reports it and exits; requesting an administrative permission change requires operator approval and otherwise yields `BLOCKED`.

### R03: separate support at each layer

The compatibility procedure records each layer independently: kernel device registration, udev classification, libinput recognition, compositor/Wayland or X11 delivery, Linux browser Pointer Events, and final application behavior. A Linux browser test page reports `pointerType`, pressure, and tilt directly. Excalidraw is checked for observable pressure use rather than assumed from generic tablet support, and a second application such as Krita is tested if available. Mouse fallback at any layer is a failed pen-semantics check, not a pass.

### R04: JSON-first transport with honest timing

The transport harness uses JSON messages first and measures incoming event rate, server processing latency, jitter, bounded-queue/backpressure behavior, slow-consumer behavior, disconnect during active contact, reconnect, and queued-event policy. Tests include loopback baseline and real Wi-Fi from the iPad/browser where possible. Timing reports separate round-trip time, server-side processing latency, and any one-way estimate. One-way latency is reported only with the clock-synchronization method and error bounds; otherwise it is explicitly unmeasured. Binary encoding is evaluated only if JSON shows a measured limitation. Protocol/backpressure findings feed the eventual protocol spec; no production protocol is frozen here.

### Evidence plan and acceptance gate

Each research area gets a record under `docs/evidence/m00/` with: goal, date and revision, environment and versions, launch commands, methodology, expected vs observed outcomes, limitations, conclusion, and per-criterion status. Allowed statuses are `PASS` (executed and met), `FAIL` (executed and contradicted), `BLOCKED` (prerequisite missing, e.g. uinput permission or hardware not available), and `NOT RUN` (not yet attempted). Hardware-dependent checks are never marked `PASS` by inference.

M00 acceptance requires:
1. Every R01-R04 criterion in the spec has an evidence-backed status and reproduction details; unexecuted criteria stay `NOT RUN`/`BLOCKED`.
2. Known hardware and browser limitations, Linux environment compatibility, and unresolved technical risks are listed.
3. A summary maps results to M00 exit criteria and gives a proceed, adapt, or stop recommendation with linked ADRs for consequential decisions.
4. Any unverified criterion is clearly called out as an open blocker; M00 is not declared complete while required evidence is missing or fabricated.

No numeric latency, event-rate, or pressure thresholds are invented in advance. Measured distributions and observed usability inform any threshold adopted as a decision record before the relevant milestone.

## Risks / Trade-offs

- Safari exposes incomplete or Safari-specific pen properties -> probe measures actual values and records gaps; design adapts before M02.
- No hardware hover on iPad mini 6 -> navigation without drawing remains an open UX problem for M03; M00 records interaction limitations instead of emulating hover.
- `uinput` capability/axis configuration may be misclassified by libinput or the compositor -> iterate capabilities using external diagnostic tools and keep device setup isolated in the probe.
- Excalidraw may not use pen pressure even when the browser reports it -> R03 tests application behavior separately and records `FAIL` at the app layer without weakening browser results.
- Clock offsets make one-way latency meaningless -> report RTT and processing latency separately, require documented synchronization for any one-way figure.
- Wi-Fi jitter, slow consumers, or disconnect during contact can expose queue design flaws -> R04 fault scenarios are explicitly exercised with bounded queues; no claim without measurements.
- Missing `uinput` permissions or unavailable iPad/Linux GUI may block tests -> mark `BLOCKED`, state the prerequisite, and continue independent spikes; do not change system configuration without approval.
- Research code could leak into production -> keep spikes in research locations and do not add production modules or dependencies until findings justify them.

## Migration Plan

1. Create the R01 diagnostic page and R02 probe, then run locally reachable checks (browser on Linux, uinput if permitted).
2. Run R01 on the target iPad and R02/R03 through the Linux stack using the evidence records.
3. Run R04 over loopback and Wi-Fi, then write the M00 summary and ADRs.
4. Stop and reassess architecture on any `FAIL` affecting core feasibility; otherwise proceed to M01 only after the exit gate is satisfied and reviewed.
5. Rollback for M00 is removal of isolated spike assets, evidence, and the unarchived change; no production state exists to migrate.
