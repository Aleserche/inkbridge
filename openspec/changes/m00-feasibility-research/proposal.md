# Proposal

## Why

InkBridge aims to turn an iPad mini 6 with Apple Pencil 2 into a wireless graphics tablet for Linux, but several links in the chain are unproven: Safari Pointer Events fidelity, `uinput` tablet classification and lifecycle, end-to-end pen semantics through the Linux input stack, and WebSocket behavior under real Wi-Fi conditions. Committing to a production architecture before measuring these unknowns risks building on capabilities the target hardware or software does not actually provide.

## What Changes

- Add M00 compatibility spikes R01-R04: a browser input diagnostic page, a Rust `uinput` virtual-tablet probe, an application compatibility test procedure, and a WebSocket transport measurement harness.
- Record environment details, commands, methodology, observations, limitations, and per-criterion status (`PASS`, `FAIL`, `BLOCKED`, `NOT RUN`) under `docs/evidence/m00/`.
- Produce an evidence-backed feasibility summary, risk register, and the consequential architecture decisions needed to start M01; record decisions as ADRs only when supported by evidence.
- Keep spikes isolated from production code and avoid claiming any hardware-dependent result before it has been executed.

## Capabilities

### New Capabilities

- `feasibility-research`: observable requirements for M00 diagnostic probes, measurement methodology, evidence classification, and the exit decision.

### Modified Capabilities

None.

## Impact

Adds research-only frontend diagnostics, Rust spike tooling, and evidence documentation. It does not implement the M01-M04 product scope, production pairing, packaging, or any privileged system changes. Findings may revise the planned protocol, virtual-device capabilities, transport encoding, and pressure/navigation UX before implementation commits to them.
