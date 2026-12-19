# M00 feasibility summary

## Decision

**Recommendation: adapt / continue only with staged validation. M00 is not
complete.** An iPad Safari export now demonstrates pen-typed events and
varying pressure/tilt fields. Follow-up strokes show pressure increasing with
subjectively increasing force on the owner-confirmed iPad mini 6 + Apple Pencil
2, though the response is not calibrated. A Linux virtual tablet has now been
registered and traced through evdev, libinput, and Hyprland, though udev
classification indicators differ.
Implementation beyond isolated research tooling must not treat physical-device
application pressure or network reliability as confirmed.

## Exit criteria and evidence

| Exit criterion | Status | Evidence |
|---|---|---|
| Browser/Pencil capabilities on target hardware | BLOCKED | [R01](r01-browser-input.md) |
| Linux virtual tablet registration and event path | PASS | [R02](r02-linux-virtual-tablet.md) |
| Linux browser/application pen semantics | PASS (controlled synthetic input) | [R03](r03-application-compatibility.md) |
| JSON WebSocket behavior and latency | BLOCKED | [R04](r04-network-transport.md) |
| Known constraints and risks recorded | PASS (inventory only) | R01–R04 records below |

## Known risks and blockers

- The latest iPad Safari LAN export contains 420 pen events at about 117 Hz,
  varying pressure/tilt, and a complete captured stroke. Coalesced events are
  unavailable; finger concurrency, lifecycle interruption, and PWA installation
  remain untested. Earlier subjective force levels produced
  ordered pressure summaries, not a calibrated curve. Hover is not supported
  on the confirmed target setup.
- The iPad mini 6 + Apple Pencil 2 model is owner-confirmed; the export itself
  identifies only iPad and Safari.
- `/dev/uinput` is accessible through the current-seat ACL. The probe
  registered and delivered tablet events through evdev, libinput, and Hyprland.
  udev also reports `.INPUT_CLASS=mouse` alongside `ID_INPUT_TABLET=1`. SIGTERM
  cleanup emits contact release and removes the device; real write-error
  injection remains untested. No permission or system configuration change was
  made.
- A controlled native-Wayland Chrome run reports pen semantics, and Excalidraw
  showed pressure-dependent stroke width. Browser-DOM tilt readback, Krita, and
  physical iPad-to-Linux input remain untested; see [R03](r03-application-compatibility.md).
- R04 loopback scenarios are implemented and measured; target-iPad Wi-Fi
  validation remains unrun, and the harness is currently loopback-only.
- End-to-end latency cannot be inferred from RTT; clock synchronization is
  unassessed.
- No-hover navigation UX remains unknown.

## Architecture decisions

No evidence-backed ADR is justified yet. JSON remains the simplest initial
transport candidate, not a measured performance decision. Avoid production
security, compatibility, and latency claims until the blockers are cleared.

## Status

**M00 acceptance: NOT MET.** Hardware-dependent and transport criteria remain
open. Do not archive this change or describe the product as feasible until
these mandatory checks have evidence.
