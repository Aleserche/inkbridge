# Proposal

## Why

The current bridge maps the Pencil's position on the iPad input surface to absolute tablet coordinates on Linux. In a user-reported portrait-orientation trial, strokes reached Excalidraw but cursor positioning felt awkward, with scale/proportion mismatch and a consistent offset. The user wants trackpad-like relative movement instead of mapping cursor position to a location on the iPad surface.

## What Changes

- Replace absolute surface-to-tablet positioning with relative pointer movement derived from Pencil movement deltas.
- Treat Pencil contact as a primary-button drag: contact begins a press, movement while in contact moves and draws, and lift ends the press.
- Make the first sample of each contact establish a delta baseline only; lifting and touching elsewhere MUST NOT teleport the Linux pointer.
- Use equal horizontal and vertical sensitivity independent of the iPad surface aspect ratio. The operating system remains responsible for pointer acceleration.
- **BREAKING:** Applications receive ordinary relative pointer/button input rather than an absolute tablet tool. Pressure and tilt are not exposed to applications in this mode.
- Preserve existing pairing, Origin validation, input bounds/rate limits, one-session policy, and guaranteed button release on disconnect, timeout, cancellation, and shutdown.

Acceptance criteria:

- Moving the Pencil by the same CSS-pixel delta along either axis produces equal-axis relative movement, independent of the input surface's aspect ratio.
- A contact's initial position and every subsequent lift/re-contact cause no pointer jump; only movement deltas move the pointer.
- Contact draws as a primary-button drag and every normal or interrupted end releases the button.
- Invalid, stale, oversized, or over-rate input never emits pointer events; automated tests and the available real-device path are reported separately.

Observed evidence is limited to the user's report of visible Excalidraw strokes and the captured libinput log showing virtual-tablet events. The exact iPadOS/Safari versions and a reproducible cursor-position comparison were not recorded. The relative behavior and loss of pressure/tilt are design assumptions inferred from the requested trackpad-like interaction.

## Capabilities

### New Capabilities

- `relative-pencil-pointer`: Move the Linux pointer from Pencil movement deltas and use Pencil contact as a button drag.

### Modified Capabilities

None. The repository currently has no main specs under `openspec/specs/`; this change defines the relative-pointer behavior as a new capability. The in-progress M01 change contains an absolute-tablet design delta and must be reconciled when that change is next maintained.

## Impact

- Browser input handling and the WebSocket sample contract will change from normalized surface coordinates to bounded relative deltas.
- Rust protocol validation, input state processing, and the uinput backend will change to emit relative pointer motion and button transitions.
- The user-visible input device behavior changes from a virtual absolute tablet with pressure/tilt to a relative pointer; target applications must be checked for drag/draw behavior.
- No new dependency or transport change is expected. Existing pairing and remote-input security controls remain in force.
