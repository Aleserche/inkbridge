# Agent guide

## Project

InkBridge turns an iPad mini 6 with Apple Pencil 2 into a wireless graphics tablet for Linux: Safari Pointer Events -> WebSocket -> single Rust binary -> evdev/uinput -> libinput/compositor. See `README.md` for the product summary and `openspec/` for planned behavior. Research is not implementation approval.

## OpenSpec workflow

- Use OpenSpec (`openspec new change <name>`, `openspec instructions`, `openspec validate <name>`) for meaningful behavior changes and research spikes; routine fixes do not need a change package.
- Keep proposals, specs, designs, and tasks short and consistent with each other. Write documentation in English. Archive only after acceptance criteria are verified; never check off unexecuted work.
- Do not invent experiment outcomes or mark hardware-dependent checks `PASS` without executing them. Use `PASS`, `FAIL`, `BLOCKED`, or `NOT RUN` with reasons.

## Safety and security

- Treat remote input as untrusted. Require authorization before input events, Origin protection, bounded message sizes/rates/queues, one active session in the MVP, and no secrets in logs.
- Never run the server as root, use `chmod 666 /dev/uinput`, or change privileged system configuration/permissions without explicit owner approval.
- Plaintext HTTP/WebSocket is allowed only for clearly labeled, isolated diagnostics, never as production-safe transport. Do not assume the local network is trusted.
- Keep research isolated from production paths. Sanitize evidence; never commit secrets, credentials, or temporary raw captures.

## Engineering and verification

- Use current Rust stable via mise (initialized with `mise x rust@1.98.1 -- cargo ...`). Prefer one crate, safe idiomatic Rust, explicit domain types, bounded channels, graceful shutdown, and no per-event logging by default. Add dependencies only for a concrete need.
- Required quality gates before completion:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo build --release
```

- Verify real behavior, including negative and fault scenarios; distinguish automated checks from hardware-dependent validation. Record substantive research under `docs/evidence/` with goal, environment/versions, commands, method, observed results, limitations, conclusion, and status.
- Keep diffs focused. Do not commit, push, publish, or release without owner authorization.
