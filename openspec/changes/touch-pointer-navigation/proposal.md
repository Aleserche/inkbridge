# Proposal

## Why

The relative Apple Pencil mode now moves the Linux cursor without tying it to a position on the iPad surface. The user also wants to move the cursor with a finger, but ordinary taps and incidental palm or multi-touch contact must not cause pointer movement or drawing.

## What Changes

- Add one-finger relative cursor navigation on the existing input surface, with no button press, click, or drawing from touch.
- Require at least 8 CSS pixels of displacement from the initial touch point before activating finger navigation; ignore taps and smaller movements.
- Cancel finger navigation if a second touch becomes active or Pencil contact begins, and do not resume that gesture until all of its touches end.
- Continue to forward only Apple Pencil contact as a primary-button drag; preserve existing session authorization, sequencing, rate and message bounds.

Acceptance criteria:

- Touch movement below the 8 CSS-pixel threshold sends no input.
- A deliberate one-finger drag past the threshold moves the Linux cursor relatively without pressing a button.
- A tap, multi-touch gesture, or touch overlapping active Pencil contact does not move or click the pointer.
- Touch navigation does not alter Pencil drawing behavior, and malformed or over-rate input remains rejected.

The threshold is the user's selected default. The pointer-input backend and current browser client are already relative; the new work adds touch gesture arbitration and buttonless motion. Physical iPad Safari behavior remains a validation item, not an assumed result.

## Capabilities

### New Capabilities

- `touch-pointer-navigation`: Allow deliberate single-finger relative pointer movement while filtering taps, multi-touch, and Pencil overlap.

### Modified Capabilities

None. The repository has no main specs under `openspec/specs/`; this behavior is introduced as a new capability alongside the active `relative-pencil-pointer` change.

## Impact

- The browser Pointer Events handler will distinguish pen and touch gestures, track touch count and threshold state, and send buttonless relative movement samples.
- The server/input contract must distinguish movement without contact from a Pencil drag while keeping sequence, authorization, and resource bounds intact.
- Browser contract tests, user instructions, and target-device evidence will be updated. No transport or dependency change is expected.
