# Spec Delta

## Purpose

Allow deliberate one-finger touch movement to navigate the Linux pointer without clicking or drawing. Filter taps, small accidental movements, multi-touch, and touch gestures that overlap Pencil use.

## ADDED Requirements

### Requirement: Activate touch navigation only after deliberate movement
The paired browser client SHALL ignore touch input until one touch moves at least 8 CSS pixels from its starting point, and SHALL send no button or contact state for touch navigation.

#### Scenario: Tap or small touch movement
- **WHEN** a touch ends or moves less than 8 CSS pixels from its starting point
- **THEN** the client sends no pointer input and the host emits no movement or button event

#### Scenario: Single-finger drag crosses threshold
- **WHEN** exactly one eligible touch moves at least 8 CSS pixels from its starting point
- **THEN** the client sends bounded relative movement without beginning contact or pressing a button

#### Scenario: Continued touch movement
- **WHEN** an activated single-finger gesture moves again
- **THEN** the client forwards bounded relative deltas and the host moves the pointer without a button press

### Requirement: Reject ambiguous touch gestures
The paired browser client SHALL cancel touch navigation when multiple touches overlap or Pencil contact begins, and SHALL keep that touch gesture suppressed until all participating touches end.

#### Scenario: A second touch begins
- **WHEN** another touch becomes active before or after the first touch crosses the threshold
- **THEN** the client cancels touch navigation and sends no further touch movement for that gesture

#### Scenario: Pencil contact overlaps touch
- **WHEN** Pencil contact begins during a touch gesture, or touch begins while Pencil contact is active
- **THEN** the client suppresses touch navigation for the overlapping gesture and preserves Pencil contact behavior

#### Scenario: Suppressed gesture ends
- **WHEN** all touches from a cancelled multi-touch or Pencil-overlapping gesture have ended
- **THEN** a later fresh single-touch gesture may be considered independently

### Requirement: Emit buttonless relative touch movement
The authorized host SHALL apply accepted touch-navigation deltas as relative pointer movement without changing Pencil contact state or emitting button events.

#### Scenario: Authorized touch movement
- **WHEN** the server receives a valid, ordered touch-navigation movement sample
- **THEN** it emits relative X/Y motion while leaving the primary button released

#### Scenario: Invalid or excessive touch movement
- **WHEN** an authorized client sends an invalid, stale, oversized, or over-rate touch-navigation sample
- **THEN** the server rejects the sample without emitting pointer movement and keeps resource use bounded

### Requirement: Preserve authorization and Pencil safety
Touch-navigation movement SHALL use the existing authorized single-session control channel and SHALL NOT weaken the existing bounds, Origin protection, or Pencil interruption behavior.

#### Scenario: Unauthorized touch movement
- **WHEN** a client sends touch-navigation movement before authorization or with a mismatched session or sequence
- **THEN** the server rejects the input without moving the pointer

#### Scenario: Touch cancellation during Pencil drawing
- **WHEN** touch input is suppressed or cancelled while Pencil contact is active
- **THEN** touch handling does not release or otherwise alter the Pencil-held primary button

#### Scenario: Overlapping touch movement reaches the host
- **WHEN** an authorized touch-navigation sample arrives while Pencil contact is active
- **THEN** the host emits no touch movement and leaves the Pencil-held primary button unchanged
