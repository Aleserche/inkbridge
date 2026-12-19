# Tasks

## 1. R01 Browser input diagnostic

- [ ] 1.1 Create the self-contained research diagnostic page under `spikes/m00/browser-input/` that visualizes `pointerdown`, `pointermove`, `pointerup`, and `pointercancel` with pointer type/id, pressure, tilt, angles, capture, and coalesced-event counts; verify it loads without a frontend build step and updates live in a desktop browser.
- [x] 1.2 Add per-property sample statistics that mark a capability as meaningful only when values vary during interaction, plus anomaly notes and JSON export; verify a synthetic session exports valid JSON containing environment, samples, summaries, and anomalies.
- [x] 1.3 Add diagnostic scenarios for concurrent pen and finger streams, pointer capture, focus/visibility loss, and missing `pointerup`; verify simulated events produce separate labeled streams and record cancellation or missing-up transitions.
- [x] 1.4 Document a research-only serving procedure for HTTP and PWA installability checks; verify the HTTP instructions work from the Linux host and identify plaintext transport as research-only.
- [x] 1.5 Execute R01 on the target iPad mini 6 with Apple Pencil 2 and record `docs/evidence/m00/r01-browser-input.md` with environment, commands, observed samples, limitations, and statuses; verify every listed capability has an observed classification and no unsupported property is marked supported.

## 2. R02 Linux virtual tablet probe

- [x] 2.1 Implement the Rust `uinput` probe binary with absolute X/Y, pressure, tilt X/Y, pen/touch tool buttons, `SYN_REPORT`, documented axis ranges/resolution, and an explicit pen contact/proximity state model; verify it compiles, passes formatting/linting, and reports the created device node when access is available.
- [x] 2.2 Add the deterministic diagnostic sequence and explicit missing-permission error path; verify the sequence is repeatable and a no-access run exits with a diagnostic error without modifying system permissions.
- [x] 2.3 Exercise shutdown, termination, and error cleanup during active contact; verify the contact is released, events stop, and the virtual device is removed.
- [x] 2.4 Observe the probe with `udevadm`, `evtest`, `libinput debug-events`, and the available compositor using the documented commands; record `docs/evidence/m00/r02-linux-virtual-tablet.md` with observed capabilities, classification, lifecycle, limitations, and statuses (or `BLOCKED` with the missing prerequisite).

## 3. R03 Application compatibility

- [x] 3.1 Create a Linux browser test page that reports `pointerType`, pressure, and tilt from the probe path; verify it renders the received values and clearly identifies mouse fallback.
- [x] 3.2 Run the chain `uinput -> evdev -> libinput -> compositor/X11 -> browser -> Pointer Events -> Excalidraw`, testing Excalidraw pressure usage separately and a second application such as Krita when available; record per-layer outcomes in `docs/evidence/m00/r03-application-compatibility.md` with distinct kernel, subsystem, browser, and application statuses.
- [x] 3.3 Record environment versions, tested applications, untested hardware-dependent cases, and limitations in the R03 evidence; verify no layer is marked passing without its own observation.

## 4. R04 WebSocket transport

- [x] 4.1 Build a JSON-first WebSocket transport harness that measures incoming event rate, server processing latency, jitter, RTT, backpressure, slow-consumer behavior, disconnect during contact, reconnection, and queued-event handling; verify loopback runs output those metrics and enforce bounded queues.
- [x] 4.2 Add tests or scripted fault scenarios for disconnect while contact is active, reconnect, stale-event isolation, and slow consumers; verify each scenario reports the observed reset and queue policy without claiming unmeasured one-way latency.
- [ ] 4.3 Document and run loopback plus Wi-Fi measurements, state the clock-synchronization limits for any one-way figure, and record `docs/evidence/m00/r04-network-transport.md` with measured distributions, limitations, binary-protocol justification (or its absence), and statuses.

## 5. M00 Exit Review

- [ ] 5.1 Audit all R01-R04 evidence records against the spec; verify every criterion has an allowed status, required fields, reproduction commands, sanitized content, and no fabricated or inferred `PASS`.
- [ ] 5.2 Write `docs/evidence/m00/summary.md` mapping exit criteria to evidence, listing limitations, technical risks, unresolved blockers, a proceed/adapt/stop recommendation, and any evidence-backed ADRs; verify each claim links to a record and consequential decisions have ADRs.
- [ ] 5.3 Review the change and evidence for security, scope, and untested assumptions; resolve or explicitly retain blockers before marking M00 complete.

## Workflow follow-up

- Archive this change only after the exit review confirms the required evidence is recorded and no mandatory acceptance criterion is misrepresented as verified.
