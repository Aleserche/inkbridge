# Spec Delta

## Purpose

Defines how M00 feasibility probes collect, classify, and report evidence about iPad browser input, the Linux virtual-tablet path, application compatibility, and WebSocket transport before product architecture is committed.

## ADDED Requirements

### Requirement: Browser diagnostic page measures pointer input
The R01 diagnostic page SHALL capture and visualize `pointerdown`, `pointermove`, `pointerup`, and `pointercancel` with `pointerType`, `pointerId`, pressure, tilt, angle values, pointer capture, and coalesced events when available. Property presence alone MUST NOT be reported as meaningful support.

#### Scenario: Pen input produces samples
- **WHEN** the user draws with Apple Pencil on the diagnostic surface
- **THEN** the page displays live sample values and reports which properties produced varying, meaningful values

#### Scenario: Unsupported or placeholder property
- **WHEN** a property is absent or yields only constant or placeholder values during interaction
- **THEN** the diagnostic reports that capability as unsupported or not demonstrated rather than supported

#### Scenario: Pointer capture and coalesced events
- **WHEN** the pointer leaves the surface or the browser delivers coalesced move events
- **THEN** the diagnostic records whether capture was retained and how many coalesced events arrived per frame

### Requirement: Diagnostic page covers interaction conditions and export
The R01 diagnostic page SHALL exercise concurrent pen and finger input, focus loss or page backgrounding, HTTP origins, and PWA installation. It SHALL export recorded session data, including environment details, samples, summary counters, and observed anomalies, in a portable machine-readable format.

#### Scenario: Concurrent pen and finger
- **WHEN** a pen and one or more fingers touch the surface at the same time
- **THEN** the export preserves both pointer types and distinguishes which stream was used for drawing

#### Scenario: Focus or visibility loss
- **WHEN** the page loses focus or becomes hidden during contact
- **THEN** the diagnostic records the transition and any resulting `pointercancel` or missing `pointerup`

#### Scenario: Session export
- **WHEN** the user exports a diagnostic session
- **THEN** the browser downloads a file containing the session environment, recorded samples, summary counters, and observed anomalies

### Requirement: Virtual tablet probe registers and cleans up a device
The R02 Rust probe SHALL register a virtual graphics tablet with absolute X/Y, pressure, tilt, pen tool and touch buttons, and `SYN_REPORT` events. It SHALL maintain explicit contact and proximity state, reset active contacts on errors, and remove the device on normal exit and failure paths.

#### Scenario: Device registration
- **WHEN** the probe starts with sufficient `uinput` access
- **THEN** the kernel creates the device with the advertised capabilities and the probe reports its device node

#### Scenario: Shutdown during active contact
- **WHEN** the probe exits or receives a termination request while a pen contact is active
- **THEN** it releases the contact, stops reporting, and destroys the virtual device

#### Scenario: Missing uinput access
- **WHEN** the probe lacks permission to open `uinput`
- **THEN** it exits with a clear diagnostic error without attempting to change system permissions

### Requirement: Virtual tablet probe exposes deterministic diagnostics
The R02 probe SHALL provide deterministic diagnostic input covering known coordinates, pressure, tilt, contact, and proximity transitions so that kernel, udev, libinput, compositor, and application behavior can be observed independently.

#### Scenario: Deterministic event sequence
- **WHEN** an operator runs the probe's diagnostic sequence
- **THEN** it emits a documented, repeatable sequence including proximity in, contact, varying pressure and tilt, contact release, and proximity out

#### Scenario: External tool verification
- **WHEN** the probe emits the diagnostic sequence
- **THEN** an operator can compare the probe's intended events with observations from system tools such as `udevadm`, `evtest`, and `libinput debug-events`

### Requirement: Compatibility checks distinguish support layers
The R03 procedure SHALL verify events through `uinput`, evdev, libinput, the compositor or X11 server, a Linux browser's Pointer Events, and a target application. It SHALL record separate outcomes for kernel, graphical subsystem, browser, and application support.

#### Scenario: Browser receives pen semantics
- **WHEN** the probe emits pen events and a Linux browser page is focused over the tablet mapping
- **THEN** the page reports pen `pointerType` with pressure and tilt preserved, or the failed layer is recorded

#### Scenario: Mouse fallback detected
- **WHEN** a browser or compositor delivers tablet input only as mouse events
- **THEN** the result is recorded as not receiving pen semantics at that layer rather than as success

#### Scenario: Application-level verification
- **WHEN** input reaches Excalidraw and, if available, a second application such as Krita
- **THEN** each application records independently whether it draws with pressure and tilt, including whether Excalidraw actually uses pressure

### Requirement: WebSocket transport measurements are labeled and reproducible
The R04 harness SHALL measure incoming event rate, processing latency, jitter, backpressure, slow-connection behavior, disconnect during contact, reconnection, and queued-event handling using JSON messages first. It MUST NOT report round-trip time as end-to-end latency or one-way latency without documented clock-synchronization limits.

#### Scenario: Latency reporting
- **WHEN** the harness reports transport timing
- **THEN** it separates round-trip time, server processing time, and any clock-synchronized one-way estimate, each with method and limitations

#### Scenario: Disconnect and reconnect
- **WHEN** the connection drops while contact is active and later reconnects
- **THEN** the harness records the observed contact reset, reconnection outcome, and whether stale queued events were delivered in the new session

#### Scenario: Slow consumer and backpressure
- **WHEN** the receiver or network is slowed below the input event rate
- **THEN** the harness records queue growth or dropping behavior and whether bounded queues and critical contact transitions are preserved

#### Scenario: Binary encoding justification
- **WHEN** JSON transport meets measured requirements
- **THEN** binary encoding is not adopted without a measured need

### Requirement: Evidence records use truthful statuses
Each M00 criterion SHALL have an evidence record containing goal, environment and versions, commands, methodology, expected and observed outcomes, limitations, conclusion, and one status: `PASS`, `FAIL`, `BLOCKED`, or `NOT RUN`. Unperformed hardware-dependent checks MUST NOT be marked `PASS` or inferred from API presence.

#### Scenario: Unexecuted criterion
- **WHEN** a criterion has not been executed on the required hardware or environment
- **THEN** its status is `NOT RUN` or `BLOCKED` with the missing prerequisite stated

#### Scenario: Mismatched observation
- **WHEN** observed behavior contradicts the expected feasibility criterion
- **THEN** the record states `FAIL` with the observed evidence and its impact

#### Scenario: Sanitized reproducible evidence
- **WHEN** evidence is added to the repository
- **THEN** it includes reproducible commands and observations without secrets, credentials, or unnecessary device identifiers, and temporary raw captures are not committed

### Requirement: M00 security constraints
M00 tooling and experiments MUST NOT require running the server as root, changing `/dev/uinput` to world-writable, or making privileged system configuration changes without explicit approval. Plaintext HTTP or WebSocket probes MUST be labeled research-only and MUST NOT be represented as production-safe.

#### Scenario: Permission prerequisite missing
- **WHEN** a probe requires `uinput` or another privileged prerequisite that the operator has not approved
- **THEN** the criterion is recorded as `BLOCKED` and no system permission or configuration is changed

#### Scenario: Plaintext diagnostic transport
- **WHEN** R01 or R04 uses plaintext HTTP or WebSocket for research
- **THEN** the evidence and UI identify it as research-only and exclude production authorization claims

### Requirement: M00 exit review produces an evidence-backed decision
Before M01 starts, the M00 summary SHALL map R01-R04 results to the exit criteria, classify every criterion, list unresolved blockers and technical risks, and state a proceed, adapt, or stop recommendation linked to evidence and any resulting ADRs.

#### Scenario: Complete exit review
- **WHEN** all R01-R04 evidence records are available
- **THEN** the summary links each exit criterion to its recorded status and evidence and states the architecture decisions justified by those results

#### Scenario: Open blocker
- **WHEN** a required hardware, browser, or environment criterion remains unverified
- **THEN** the summary lists it as a blocker and does not claim full M00 feasibility for that criterion
