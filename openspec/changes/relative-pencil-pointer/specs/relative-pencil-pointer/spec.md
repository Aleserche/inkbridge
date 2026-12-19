# Spec Delta

## Purpose

Let a paired Apple Pencil move the Linux pointer by relative motion rather than by mapping its location on the iPad surface to the desktop. Pencil contact acts as a button drag so pointer-based drawing applications can receive strokes without surface-to-screen positioning.

## ADDED Requirements

### Requirement: Move the pointer from relative pen motion
The paired client SHALL forward bounded movement deltas in a consistent coordinate unit, and the host SHALL emit relative pointer motion with equal horizontal and vertical sensitivity independent of the input surface dimensions.

#### Scenario: Equal movement on either axis
- **WHEN** the Pencil moves by the same delta along either input axis
- **THEN** the host emits equal-magnitude relative movement on the corresponding pointer axis without aspect-ratio scaling

#### Scenario: Initial contact establishes a baseline
- **WHEN** a new Pencil contact begins at any location on the input surface
- **THEN** the host begins contact without deriving pointer movement from that absolute location

#### Scenario: Invalid or excessive delta
- **WHEN** an authorized client sends a non-finite, out-of-range, stale, oversized, or over-rate movement sample
- **THEN** the server rejects it and emits no pointer movement for that sample while preserving bounded resource use

### Requirement: Draw through pointer contact
The host SHALL represent Pencil contact as a primary-button press and release it when contact ends, while movement during contact remains relative pointer motion.

#### Scenario: Pencil drag draws
- **WHEN** the Pencil moves while in contact
- **THEN** the host emits relative pointer movement while the primary button remains pressed

#### Scenario: Lift and re-contact
- **WHEN** the Pencil lifts and later touches a different location on the iPad surface
- **THEN** the host releases the button on lift, establishes a new movement baseline on re-contact, and does not teleport the pointer

### Requirement: Release pointer state on interruption
The host SHALL release any active primary-button press when the client disconnects, the session or contact expires, pointer input is cancelled, or the server shuts down.

#### Scenario: Interrupted drag
- **WHEN** an active contact is interrupted by disconnect, expiry, cancellation, or shutdown
- **THEN** the host emits a button release before clearing the active input state or removing the virtual device

### Requirement: Expose relative pointer semantics
The Linux input device SHALL present relative pointer movement and primary-button state to applications; it SHALL NOT present absolute tablet position, pressure, or tilt in this mode.

#### Scenario: Pointer-based drawing application
- **WHEN** a drawing application receives a Pencil contact and movement
- **THEN** it observes a primary-button drag with relative pointer motion and no pressure or tilt axis
