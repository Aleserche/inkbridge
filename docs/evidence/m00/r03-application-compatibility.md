# R03 — Application compatibility evidence

## Goal

Trace pen semantics from uinput through evdev, libinput, compositor, Linux
browser Pointer Events, and applications; distinguish each layer.

## Environment and versions

- Evidence date: 2026-12-19
- Omarchy Linux 4.6.1; kernel `7.3.6-17-omarchy`
- Hyprland `0.57.2` on native Wayland
- libinput `1.32.0`
- Google Chrome `159.0.8154.112`, native Wayland window (`xwayland: false`)
- `evtest` is installed; Firefox and Krita were not found on PATH
- Excalidraw loaded in a separate temporary Chrome profile; its test drawing
  remained in that temporary profile and was not exported
- `/dev/uinput` is writable through the active-seat ACL as recorded in
  [R02](r02-linux-virtual-tablet.md); no permission changes were made

## Commands and method

The research page was served at `http://127.0.0.1:8765/`. Its pre-existing
server listens on `0.0.0.0:8765`; it is unauthenticated plaintext HTTP and
must remain limited to controlled research use.

The canonical `target/release/m00-uinput-probe` sequence and
`libinput debug-events --udev seat0` confirmed the R02 path. The first browser
observation showed only mouse events, but that run was not a valid pen test:
the probe's fixed initial contact landed in browser chrome/outside the page
canvas. It is not treated as evidence of a Chrome or compositor failure.

For a targeted browser check, launched a separate temporary Chrome app profile
with `WAYLAND_DEBUG=client` and `--ozone-platform=wayland`, then sent a
temporary evdev/uinput device with the same tablet axes to coordinates inside
the diagnostic page. The page displayed both `mouse` and `pen` and
“Pen semantics observed”. Chrome's Wayland log showed
`zwp_tablet_tool_v2` proximity/down/up, pressure (including 7620 and 32444 on
the protocol's 16-bit scale), and tilt (`20,-12`) delivered to the page's
native Wayland surface.

For Excalidraw, used another temporary uinput device with the same axis/button
capabilities and coordinates aimed at its blank canvas. The free-draw tool was
selected. A variable-pressure stroke drew, then two otherwise similar strokes
at pressure 0.125 and 1.0 produced visibly thin and thick lines respectively.
The temporary profile was isolated; no drawing was exported.

## Layer outcomes

The standalone page `spikes/m00/browser-input/index.html` reports pointer type,
pressure, tilt, and explicitly labels a mouse-only stream. Its synthetic Node
test remains **PASS** for page logic only; the following are real-browser
observations from the virtual tablet probe.

| Layer | Status | Observation |
|---|---|---|
| Kernel/uinput registration | PASS | Canonical probe registered a virtual tablet and released it after the deterministic sequence. Targeted temporary devices were also created and removed. |
| evdev | PASS | Temporary device nodes were enumerated and their reports consumed by libinput. |
| libinput | PASS | `libinput debug-events` identified tablet capability (`cap:T`), proximity, tip down/up, changing coordinates, pressure (0.12, 0.50, 1.00, 0.24), and tilt. Device removal was observed. |
| Hyprland/Wayland to Chrome | PASS | Native Wayland trace showed `zwp_tablet_tool_v2` events, including pressure and tilt, delivered to the diagnostic page's surface. |
| Chrome Pointer Events | PASS for pen identity and pressure path; tilt DOM readback not independently captured | The diagnostic page reported `mouse, pen` and “Pen semantics observed”. Wayland protocol pressure/tilt were observed; Excalidraw's response independently demonstrates that pressure reached browser content. |
| Excalidraw | PASS for drawing and pressure response; tilt use NOT RUN | Targeted synthetic pen strokes appeared on the canvas. At input pressure 0.125 versus 1.0, the otherwise similar strokes were visibly thin versus thick. Tilt response was not tested. |
| Krita | NOT RUN | Krita is not installed/on PATH. |

## Limitations and conclusion

This controlled run demonstrates the virtual tablet-to-native-Wayland-Chrome
pen path and pressure-sensitive drawing in Excalidraw. Pressure values were
synthetic test inputs, not a calibrated physical force curve. The initial
mouse-only observation resulted from incorrect test geometry and must not be
used as a product compatibility failure.

Tilt was observed at the Wayland protocol boundary but was not independently
verified in the browser DOM or Excalidraw. Krita was unavailable. Real iPad
Safari-to-Linux delivery, multiple-pointer behavior, and physical-pencil
interaction remain untested.
