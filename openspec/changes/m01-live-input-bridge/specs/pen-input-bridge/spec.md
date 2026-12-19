# Spec Delta

## Purpose

Carry live Apple Pencil movement from the paired iPad browser to Linux as relative-pointer input. Preserve explicit contact lifecycle and ensure malformed or interrupted input cannot leave a stuck button press.

## ADDED Requirements

### Requirement: Capture and forward relative pen movement
The paired browser client SHALL capture only Pointer Events whose `pointerType` is `pen` and SHALL forward ordered movement deltas and contact state to the authorized server.

#### Scenario: Apple Pencil drag
- **WHEN** the paired page receives pen down, move, and up events
- **THEN** it sends zero movement for the initial contact, bounded relative deltas for movement, and a contact release on lift

#### Scenario: New contact after lift
- **WHEN** the Pencil touches a different location after being lifted
- **THEN** the new contact establishes a fresh movement baseline without sending a location-derived pointer jump

#### Scenario: Non-pen pointer
- **WHEN** the page receives mouse or finger Pointer Events
- **THEN** it does not forward them as pen input

### Requirement: Validate and bound remote input
The server SHALL validate message shape, session identity, sequence, finite relative deltas, message size, and event rate before applying any sample, and SHALL use bounded queues.

#### Scenario: Invalid or excessive input
- **WHEN** an authorized connection sends malformed, stale, out-of-range, oversized, or over-rate input
- **THEN** the input is rejected, resource use remains bounded, and invalid data is not emitted through uinput

### Requirement: Emit relative pointer events
The Linux host SHALL expose validated movement as relative X/Y pointer events and represent Pencil contact with the primary button, without exposing absolute tablet position, pressure, or tilt.

#### Scenario: Valid contact and movement
- **WHEN** the server receives a valid contact followed by a pen movement sample
- **THEN** the relative pointer presses the primary button and emits movement deltas with equal-axis sensitivity

#### Scenario: uinput unavailable
- **WHEN** the process cannot create or write its relative pointer with the current user's permissions
- **THEN** it reports the failure without elevating privileges or changing system configuration, and accepts no control input

### Requirement: Release pointer input on interruption
The server SHALL release an active primary-button press when input ends, the client disconnects, the session expires, a contact becomes stale, or the server shuts down.

#### Scenario: Abrupt client loss during contact
- **WHEN** the transport closes or the active contact times out before a pen-up event
- **THEN** the relative pointer emits primary-button release before the session is cleared

#### Scenario: Server shutdown during contact
- **WHEN** the server receives a graceful shutdown request during an active drag
- **THEN** it releases the primary button and destroys the relative pointer before exiting
