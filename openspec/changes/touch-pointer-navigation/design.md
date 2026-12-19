# Design

## Context

See proposal.md for motivation and specs/touch-pointer-navigation/spec.md for the behavior contract. The browser currently forwards only Pencil `pen_sample` messages. The server validates a shared session/sequence state and routes samples to a `PointerDriver`; that driver supports relative movement only while `BTN_LEFT` is held. Touch navigation therefore needs a separately identified, buttonless input path without weakening existing authorization, ordering, or resource limits.

## Goals / Non-Goals

**Goals:**

- Arbitrate touch and Pencil Pointer Events in the browser so ambiguous gestures fail closed.
- Preserve one ordered, bounded authorized input stream for Pencil and touch movement.
- Support relative movement while the pointer is idle without changing its primary-button state.
- Prevent touch movement from moving the pointer during an active Pencil drag, including if the browser sends an overlapping sample.

**Non-Goals:**

- Touch tap-to-click, touch drawing, multi-finger gestures, scrolling, or configurable gesture settings.
- Treat client-reported pointer type as a security guarantee; pairing and existing input guards remain the host trust boundary.
- Change the plaintext transport or claim hardware validation before performing the iPad/Safari trial.

## Decisions

- **Use a distinct buttonless movement message.** Add a touch-navigation message carrying the existing session ID, monotonic sequence, and bounded `dx`/`dy`; keep `PenSample` and its contact lifecycle unchanged. Reusing `PenSample` with `hover` would conflate pen proximity with touch and risks changing the button lifecycle. Both message variants share the existing frame-size, sample-rate, queue, session, and sequence protections.
- **Make pointer movement valid while idle.** Extend the host input path so a touch-navigation sample can emit `REL_X`/`REL_Y` when no Pencil contact is active, without issuing `BTN_LEFT`. During active Pencil contact the input worker rejects or ignores touch-navigation motion while preserving the Pencil button state. Pencil samples continue to be the only messages that begin or end the button drag.
- **Use fail-closed browser gesture arbitration.** Track active touch pointer IDs and one Pencil pointer ID on the existing surface. A fresh touch is eligible only when no Pencil contact is active and exactly one touch is down. Track displacement from the touch start using Euclidean CSS-pixel distance; do not forward movement until it reaches 8 CSS px. On the crossing event, send only that event's delta (not the accumulated displacement from the start), then forward subsequent deltas. A second touch or Pencil contact cancels the gesture; keep it suppressed until all touches from that gesture have ended. A touch that starts during Pencil contact is suppressed. Use pointer capture for accepted gesture pointers and handle `pointerup`, `pointercancel`, and connection loss by clearing local gesture state; touch emits no release sample because it never presses a button.
- **Keep Pencil behavior authoritative and unchanged.** Pencil down/move/up retains the existing wire format and button lifecycle. Touch cancellation must not send a pen-up or otherwise release the Pencil button. The host-side active-contact check is a second guard against accidental client overlap.
- **Keep threshold a browser-side intent filter, not a security control.** A paired client can still send an authorized movement message directly. The host validates and bounds it exactly like other input; authorization is the permission boundary, while the threshold and pointer-type filtering reduce accidental input from the supported browser UI.

## Risks / Trade-offs

- [A touch sensor or Safari may report palm contact as a touch Pointer Event] → require a single pointer, threshold movement, and cancel on any second touch or Pencil contact; validate on the target iPad and leave unsupported behavior as NOT RUN until tested.
- [The initial 8 CSS px of deliberate movement is discarded, which can feel like a small dead zone] → keep the selected threshold explicit in user guidance and verify the feel in the target-device trial.
- [A future client could send touch-motion messages during Pencil contact] → the host input worker must suppress that movement without ending or changing the active Pencil contact.
- [Relative response depends on host pointer acceleration] → reuse the existing relative CSS-pixel delta mapping and document that host settings control cursor response.

## Migration Plan

No persisted data or host configuration changes are required. Older browser clients send only `pen_sample` messages and continue to work. Deploy the server and embedded client together; on rollback, restore the prior binary, which will not accept the new message variant. Verify Pencil drawing regressions, browser contract tests, and live uinput behavior before asking the user to repeat the iPad Safari trial.
