# R04 — WebSocket transport evidence

## Goal

Measure JSON WebSocket event rate, server processing latency/jitter, RTT,
backpressure, slow consumers, disconnection during contact, reconnection, and
stale-event isolation.

## Environment and versions

- Evidence date: 2026-12-19
- Host: Omarchy Linux 4.6.1, kernel `7.3.6-17-omarchy`, x86_64
- Rust: 1.98.1 installed via mise
- Harness: `src/bin/m00-ws-harness.rs`, research-only plaintext loopback;
  binds to `127.0.0.1` on an ephemeral port.

## Method and outcomes

- Harness implementation and scripted loopback scenarios: **PASS**
  (`mise x rust@1.98.1 -- cargo run --release --bin m00-ws-harness -- --json`)
- Baseline, 300 sequential loopback events: **PASS**; 300 accepted, 0 rejected;
  server-ingress rate 37,984 events/s over 7.872 ms. Server processing:
  median 0.055 us, p95 0.095 us, p99 0.266 us, max 2.385 us. Client-measured
  loopback RTT: median 24.865 us, p95 33.613 us, p99 61.260 us, max
  101.228 us. No queue backpressure or move-ack drops in this run.
- Slow-consumer scripted fault: **PASS**; with outbound capacity 16 and writer
  paused, 64 move acknowledgements attempted, 16 queued and 48 dropped;
  contact-down and contact-up acknowledgements were preserved. Inbound queue
  reached capacity 32 and applied backpressure. RTT was not measured in this
  scenario.
- Disconnect/reconnect scripted fault: **PASS**; server observed and reset
  active contact on disconnect; reconnect was accepted with sequence 0.
- Stale-session scripted fault: **PASS**; three stale-session events and one
  duplicate sequence were rejected; stale Hello was rejected and the active
  session's contact state remained intact.
- Rust quality gates: **PASS** (`cargo fmt --all -- --check`,
  `cargo clippy --all-targets --all-features -- -D warnings`,
  `cargo test --all-features`, and `cargo build --release`).
- Wi-Fi measurements from target iPad: **NOT RUN**; requires a real Wi-Fi
  client/server run and is not represented by loopback measurements.
- One-way and end-to-end latency: **NOT MEASURED**; no synchronized clocks or
  browser/uinput/compositor/application path was exercised. RTT is client-
  measured request/response round-trip time on one host, not one-way or
  end-to-end latency.
- Binary encoding decision: **NOT JUSTIFIED**; the loopback baseline does not
  establish a JSON bottleneck or represent Wi-Fi performance.

## Limitations and conclusion

These scripted results verify harness behavior and provide a local loopback
baseline only. The deterministic slow-consumer control pauses the harness's
outbound writer; it does not emulate TCP buffers or a constrained Wi-Fi link.
Do not infer production throughput, wireless latency, or acceptable user
experience from these figures. Wi-Fi validation and the M00 exit review remain
open.
