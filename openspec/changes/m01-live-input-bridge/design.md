# Design

## Context

The crate contains a research-only uinput probe, a loopback-only WebSocket measurement harness, and a standalone browser diagnostic. M00 observed about 117 pen events/s from Safari, verified virtual-tablet pressure through libinput and Chrome, and confirmed current-seat ACL access to `/dev/uinput`. The current HTTP diagnostic path still needs target-device validation.

## Goals / Non-Goals

**Goals:**
- Join the existing browser, transport, and relative-pointer paths in one runnable Rust executable.
- Keep the security boundary ahead of all input handling and make disconnect/reset behavior explicit.
- Provide a reproducible local deployment and a real iPad-to-Linux validation path.

**Non-Goals:**
- Claim production readiness, pressure-sensitive tablet behavior, calibrated pointer response, latency, or application compatibility.
- Add finger/mouse navigation, concurrent clients, coordinate calibration UI, or packaging.
- Modify host permissions or install system-wide network trust settings.

## Decisions

- **Use HTTP/WS for isolated diagnostics.** Bind to the configured address and use an exact HTTP origin. The transport is plaintext; warn users that credentials and input are observable and do not describe this mode as suitable for untrusted networks.
- **Pair out of band with a short-lived code.** On startup, the server prints one randomly generated eight-digit code to its local terminal. The code expires after the configured 15–600 seconds (default 120) and five invalid attempts lock pairing until restart. The browser submits it over the configured HTTP origin; the server consumes it and returns a random 256-bit credential, valid for at most 30 minutes, in the response body. The browser keeps that credential in memory and sends it in the first WebSocket message, never in a URL or persistent storage. A disconnect invalidates the credential and requires pairing again.
- **Enforce one origin and one controller.** Configure the expected HTTP origin explicitly; validate it for the page, pairing request, and WebSocket upgrade. A single authorized session owns the input state. Rejected origins, invalid credentials, or a second controller cannot affect the device.
- **Use relative pointer events, not absolute tablet coordinates.** The current browser sends bounded CSS-pixel deltas without normalizing against the input surface. A contact presses `BTN_LEFT`; movement emits `REL_X`/`REL_Y`; lift releases the button. Do not expose pressure or tilt as tablet axes. The absolute virtual-tablet shape was an earlier implementation and is superseded by the `relative-pencil-pointer` change. Keep M00 research binaries isolated.
- **Bound network work.** Use JSON initially, cap a frame at 4 KiB, accept at most 240 input samples/s with a burst of 32, and use a queue of at most 64 samples. Do not log per-event content or credentials. Invalid sequence, values, rate, or queue state are rejected without unbounded allocation.
- **Fail closed and release the pointer button.** Create and validate uinput resources before serving. Track contact independently of pressure. A disconnect or shutdown releases `BTN_LEFT` immediately; an active contact with no fresh sample for one second is also released. A uinput write failure disables the session and reports an error rather than continuing with partial state.
- **Serve a minimal embedded browser client.** Keep the product client separate from the M00 diagnostic page; serve it from the same configured HTTP origin as the pairing and WebSocket endpoints. Start with a simple full-page pen surface and status/readout, avoiding a frontend framework or build pipeline.

## Risks / Trade-offs

- [Safari does not deliver usable pen events on the diagnostic page] → verify on the target iPad and record the limitation without claiming support.
- [LAN rates or scheduling exceed the fixed first-pass limit] → measure the actual iPad path; adjust limits only with evidence and tests.
- [Relative pointer response varies with host acceleration and display settings] → use the same scalar delta mapping on both axes and validate against the user's actual compositor/application; custom acceleration and calibration UX are out of scope.
- [A reset or write failure is missed] → unit-test state transitions and faults, then verify disconnect/shutdown release with evdev/libinput during live validation.
- [Wi-Fi or target application behavior differs from M00] → report end-to-end status separately and leave unexecuted hardware checks `NOT RUN` or `BLOCKED`.

## Migration Plan

1. Implement and test protocol/session state and safe relative-pointer uinput lifecycle without exposing a network listener.
2. Add HTTP/WebSocket serving, pairing, and the embedded pen client; validate malformed input and denial paths.
3. Run local automated gates, then a real iPad-to-Linux drag on the configured HTTP origin and inspect relative evdev/libinput/application output.
4. Rollback by stopping the process and removing the temporary uinput device; no system permissions or persistent trust settings are changed by InkBridge.
