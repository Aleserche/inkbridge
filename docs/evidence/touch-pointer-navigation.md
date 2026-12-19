# Touch Pointer Navigation Validation

## Goal

Verify browser gesture contracts, shared host input validation, and the
production relative-pointer output for buttonless touch movement and Pencil
drag lifecycle. Distinguish host-side testing from physical-device behavior.

## Environment

- Date: 2026-12-19
- Host: Linux x86_64 development workstation
- Rust: `rustc 1.98.1` through mise
- uinput: accessible to the normal user; no permission changes or elevation
- Test server: release binary, bound only to `127.0.0.1:18080`
- Target device: user reports testing with the project iPad mini 6 / Apple Pencil 2 setup
- iPadOS/Safari versions, iPad orientation, and exact host display/compositor settings: not reported

## Automated checks

Commands and results:

```sh
mise x rust@1.98.1 -- cargo fmt --all -- --check       # PASS
mise x rust@1.98.1 -- cargo clippy --all-targets --all-features -- -D warnings # PASS
mise x rust@1.98.1 -- cargo test --all-features        # PASS
mise x rust@1.98.1 -- cargo build --release            # PASS
node web/test-app.mjs                                  # PASS
openspec validate "touch-pointer-navigation" --strict  # PASS
```

The Rust test run passed 39 library tests, 16 M00 uinput-probe tests, and 12
M00 WebSocket harness tests (67 total). The browserless contract test passed
coverage for tap/sub-threshold filtering, the 8 CSS-pixel Euclidean threshold,
threshold-crossing delta behavior, bounded deltas, multi-touch cancellation,
Pencil overlap in both arrival orders, cancellation/reset, reconnect, shared
sequence ordering, and unchanged Pencil messages. These tests do not emulate
Safari or a physical touch surface.

Clippy initially flagged a test mutex guard held lexically across an async
operation; the guard scope was corrected and the required `-D warnings`
rerun passed.

Protocol tests verify that touch movement has no contact field, rejects
out-of-range/unknown fields, shares session and sequence validation with Pencil
samples, and does not mutate Pencil contact. Server tests exercise the
authorized WebSocket touch message, mismatched session rejection, buttonless
idle movement, and suppression during active Pencil contact. Existing shared
tests verify frame-size, rate, and bounded-queue guards.

## Live host uinput/libinput check

**PASS (host-only).** An authorized loopback test sent:

1. Touch movement `(8.5, -5.25)` while idle.
2. Pencil contact.
3. Touch movement `(40, 30)` while Pencil contact was active.
4. Pencil movement `(4, 3)` and contact release.

`evtest /dev/input/event5` observed idle touch output as `REL_X=8`,
`REL_Y=-5`, followed by Pencil `BTN_LEFT` press, `REL_X=4`, `REL_Y=3`, and
`BTN_LEFT` release. It emitted no frame for the overlapping touch sample.
`libinput list-devices` classified the device as a pointer; `libinput
debug-events --device /dev/input/event5` reported relative pointer motion,
button press, the Pencil movement, and release, with no touch-generated button
event. Pointer acceleration changed the displayed motion as expected.

The server was stopped with graceful shutdown. This confirms the production
uinput/libinput host path and protocol arbitration; it does not establish
physical touch detection or iPad event ordering.

## Target-device validation

- **iPad Safari touch and Pencil interaction: PASS (user-confirmed).** The user
  tested the feature on the target setup via the host's Wi-Fi URL, reported
  “Норм” (“Looks good”), and explicitly
  requested this result be recorded as PASS. No detailed test log was
  provided. iPadOS/Safari versions, iPad orientation, host display/compositor
  settings, and individual scenario results were not recorded.
- **Network confidentiality/integrity: NOT TESTED.** The diagnostic
  HTTP/WebSocket transport remains plaintext and is unsuitable for untrusted
  networks.

## Conclusion

Automated checks, the loopback production uinput/libinput path, and the
user-confirmed hands-on target trial are recorded as PASS. The target result is
user-reported rather than independently observed, and detailed scenario
results and device/browser settings were not recorded.
