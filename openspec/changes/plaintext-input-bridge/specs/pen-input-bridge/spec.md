# Spec Delta

## Purpose

Carry live Apple Pencil input from a paired iPad browser to Linux as virtual-tablet events, while making the prototype's unencrypted diagnostic-only transport limitations visible to users.

## ADDED Requirements

### Requirement: Serve the bridge over HTTP
The server SHALL serve its page and pairing API over HTTP and accept input only over an ordinary WebSocket connection.

#### Scenario: Plaintext bridge startup
- **WHEN** the operator starts the bridge with a bind address and matching HTTP origin
- **THEN** the page, pairing API, and WebSocket endpoint are available over HTTP/WS

#### Scenario: Other transport schemes are not provided
- **WHEN** a client attempts to use another transport scheme against the diagnostic server
- **THEN** the server does not establish a connection using that scheme

### Requirement: Identify plaintext operation as diagnostic-only
The server and user-facing instructions SHALL clearly state that HTTP/WS traffic, including pairing credentials and input, is unencrypted and is not safe for untrusted or shared networks.

#### Scenario: User opens the page
- **WHEN** a user loads the bridge page
- **THEN** the page identifies the session as unencrypted diagnostic use and warns that network peers may observe or alter traffic

#### Scenario: User follows launch instructions
- **WHEN** an operator reads the launch and safety instructions
- **THEN** they are warned not to expose the service to untrusted networks and are told that pairing and Origin checks do not provide transport confidentiality or integrity

### Requirement: Report browser input limitations
The browser client SHALL not claim that pen capture is available merely because the page loaded over HTTP, and SHALL present an actionable status when the browser does not expose the required input behavior.

#### Scenario: Browser does not provide usable pen events
- **WHEN** the browser does not deliver usable Apple Pencil Pointer Events to the page
- **THEN** the client reports that input is unavailable in the current browser context and sends no tablet samples

#### Scenario: Browser delivers pen events
- **WHEN** the browser delivers pen down, move, and up events to the paired input surface
- **THEN** the client forwards ordered normalized samples over the plaintext WebSocket
