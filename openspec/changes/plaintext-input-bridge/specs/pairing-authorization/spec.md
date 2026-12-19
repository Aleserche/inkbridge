# Spec Delta

## Purpose

Authorize a single browser controller through explicit short-lived pairing while documenting that plaintext transport makes credentials observable to network peers.

## ADDED Requirements

### Requirement: Explicit pairing authorization
The server SHALL require a short-lived, single-use pairing code before issuing a short-lived credential for control input, without representing the exchange as encrypted.

#### Scenario: Successful pairing
- **WHEN** a browser from the configured HTTP origin submits the current pairing code
- **THEN** the server consumes the code and returns a credential while the client is informed that the exchange is unencrypted

#### Scenario: Invalid, expired, or reused pairing code
- **WHEN** a browser submits a code that is invalid, expired, or already consumed
- **THEN** authorization is denied and no input is accepted

#### Scenario: Pairing guesses are exhausted
- **WHEN** five invalid codes are submitted during one server run
- **THEN** the current pairing code is invalidated and further pairing attempts are denied until restart

### Requirement: Origin and session limits
The server SHALL accept pairing and control connections only from the configured exact HTTP origin and SHALL permit at most one active control session.

#### Scenario: Untrusted origin or occupied session
- **WHEN** a pairing or WebSocket request has an unconfigured Origin or another control session is active
- **THEN** the request is rejected without creating or changing tablet contact state

#### Scenario: Origin checks are not treated as transport security
- **WHEN** a network peer can observe or alter plaintext traffic
- **THEN** the system does not claim that Origin validation prevents that peer from observing credentials or modifying traffic

### Requirement: Credential handling
The client and server SHALL keep credentials out of URLs, persistent browser storage, and logs, and SHALL invalidate authorization when the control session ends or expires.

#### Scenario: Session ends
- **WHEN** the WebSocket closes, authorization expires, or the server shuts down
- **THEN** the credential is invalidated and cannot authorize a later connection

#### Scenario: Plaintext credential exposure
- **WHEN** a credential is sent over HTTP or WebSocket
- **THEN** user-facing instructions warn that a network observer may capture it and that in-memory handling does not encrypt the credential
