# Design

## Context

See proposal.md for motivation and specs/relative-pencil-pointer/spec.md for the behavior contract. The current browser sends normalized absolute surface coordinates; `PenSample` validates them as `0..=1`, and the server emits `ABS_X`/`ABS_Y` tablet axes plus pressure and tilt. The user-reported portrait trial produced visible strokes, while the captured `libinput` trace confirmed tablet events but not cursor accuracy in Excalidraw.

## Goals / Non-Goals

**Goals:**

- Convert Pencil movement into relative Linux pointer motion without deriving motion from absolute contact location.
- Keep contact/button state explicit and ensure interruptions cannot leave a pressed button.
- Preserve existing session authorization, sequencing, input rate, frame-size, queue, and stale-contact protections.
- Keep the browser sample unit independent of screen or input-surface aspect ratio.

**Non-Goals:**

- Preserve pressure or tilt axes in applications; relative pointer semantics intentionally expose a primary-button drag, not a graphics-tablet tool.
- Add a sensitivity UI, per-application mapping, absolute mode toggle, custom acceleration, or calibration workflow.
- Change the HTTP/WS transport or its diagnostic-only security posture.

## Decisions

1. **Use browser client-coordinate deltas in CSS pixels.** On pen down, save `clientX/clientY` as the contact baseline and send a zero-motion contact-start sample. On each captured pen move, calculate the delta from the prior client coordinates and advance the baseline. Do not derive motion from the surface bounds or normalize by width/height. Ignore final coordinates on pointer up/cancel for movement, and release contact. This prevents a jump on initial contact and makes equal CSS-pixel movement independent of portrait/landscape surface proportions.

2. **Use one scalar sensitivity and let the compositor apply pointer acceleration.** Initially map one CSS pixel of accumulated movement to one relative evdev unit on either axis. Do not implement application-side acceleration or per-axis multipliers. Preserve fractional deltas between samples before emitting integer evdev units so small motion is not systematically discarded. OS pointer acceleration means end-to-end cursor distance can vary with host settings; automated assertions target emitted relative units, and hardware trials assess usability rather than claim universal physical scaling.

3. **Replace the virtual absolute tablet with a relative pointer device.** Advertise `REL_X`, `REL_Y`, and `BTN_LEFT`, and emit relative motion plus primary-button transitions. Remove absolute X/Y, pressure, tilt, and pen-tool state from this backend. A relative pointer is chosen over synthesizing a moving absolute tablet because the bridge cannot know the current desktop cursor position; inventing an initial absolute position would teleport the cursor. The trade-off is loss of pressure/tilt support in target applications.

4. **Retain the current remote-input safety envelope.** Validate finite, bounded deltas together with session identity and sequence before output. Keep the existing frame, sample-rate, queue, one-session, and contact-watchdog bounds. A protocol or output failure closes the active session and releases `BTN_LEFT`; disconnect, session expiry, cancellation, and shutdown also release it. Choose explicit per-axis delta bounds that accommodate normal Pointer Events while remaining compatible with existing frame and rate limits, then cover boundary and rejection behavior in tests.

5. **Reconcile the in-progress M01 plan without claiming its hardware gate passed.** M01 currently describes absolute tablet output. During implementation, update its planning text only as needed to state that relative pointer behavior supersedes that output choice, while retaining any unrelated incomplete research and target-validation tasks. Do not mark any hardware-dependent check complete without running it.

## Risks / Trade-offs

- [Applications lose pressure and tilt] → State this prominently in user-facing documentation and verify ordinary drag drawing in the target application.
- [Host pointer acceleration and display settings vary] → Keep both axes on one scalar mapping, document that host acceleration determines final cursor response, and validate with the user's actual compositor/application.
- [Very small deltas can be fractional] → Retain fractional remainder in bounded per-session state and test cumulative output and reset behavior.
- [Large, malformed, or burst deltas can move the pointer unexpectedly] → Reject non-finite/out-of-range samples before emitting events; retain rate, queue, frame-size, sequence, authorization, and session limits.
- [A lost pen-up can leave a drag active] → Reuse timeout/disconnect/shutdown paths and verify that each emits a primary-button release.
- [Existing M01 documentation describes a tablet] → Reconcile the relevant planning contract during implementation without rewriting unrelated unfinished research.

## Migration Plan

No persistent data or server configuration migration is expected. Replace the current input contract and virtual-device behavior together; do not run a mixed browser/server protocol. On rollback, deploy the matching prior client and server build as a pair. Keep the existing pairing and Origin protections unchanged.

## Evidence Plan

- Run the required Rust formatting, clippy, test, and release-build gates plus `node web/test-app.mjs`.
- Add tests for delta conversion and fractional accumulation, equal-axis sensitivity, baseline/no-jump behavior, contact transitions, rejected deltas, and button release on all interruption paths.
- Inspect emitted uinput capabilities and event frames, then verify with `libinput debug-events` that the device is a relative pointer with button state and no absolute tablet axes.
- Repeat a real iPad mini 6 / Apple Pencil 2 Safari trial against a pointer-based drawing application. Record iPadOS/Safari versions, orientation, host compositor/display settings, and whether lift/re-contact preserves the cursor without a jump. Mark this hardware check NOT RUN until performed.
