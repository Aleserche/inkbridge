# Spec Delta

## Purpose

Establish an explicitly authorized diagnostic control session between the iPad browser and Linux host. This capability limits browser origins and sessions but does not protect plaintext traffic from network peers.

## ADDED Requirements

### Requirement: Plaintext browser connection
The server SHALL serve the control page and pairing API over HTTP and accept control traffic over WebSocket.

#### Scenario: Diagnostic connection
- **WHEN** the iPad opens the configured HTTP origin
- **THEN** the page and WebSocket connect and identify the session as unencrypted diagnostic use

#### Scenario: Network exposure
- **WHEN** a user opens the diagnostic page
- **THEN** the page warns that network peers can observe or alter the session and advises against shared or untrusted networks

### Requirement: Explicit pairing authorization
The server SHALL require a short-lived, single-use pairing code before issuing a short-lived credential for control input.

#### Scenario: Successful pairing
- **WHEN** a browser from the configured origin submits the current pairing code
- **THEN** the server consumes the code and authorizes that browser's control session

#### Scenario: Invalid, expired, or reused pairing code
- **WHEN** a browser submits a code that is invalid, expired, or already consumed
- **THEN** authorization is denied and no input is accepted

#### Scenario: Pairing guesses are exhausted
- **WHEN** five invalid codes are submitted during one server run
- **THEN** the current pairing code is invalidated and further pairing attempts are denied until restart

### Requirement: Origin and session limits
The server SHALL accept control connections only from the configured browser origin and SHALL permit at most one active control session.

#### Scenario: Untrusted origin or occupied session
- **WHEN** a WebSocket request has an unconfigured Origin or another control session is active
- **THEN** the request is rejected without creating or changing tablet contact state

### Requirement: Credential handling
The client and server SHALL keep pairing credentials out of URLs, persistent browser storage, and logs, and SHALL invalidate authorization when the control session ends or expires.

#### Scenario: Session ends
- **WHEN** the WebSocket closes, authorization expires, or the server shuts down
- **THEN** the credential is invalidated and cannot authorize a later connection
