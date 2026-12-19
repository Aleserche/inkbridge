# R01 — Browser input capability evidence

## Goal

Observe Apple Pencil Pointer Events behavior in Safari on the target iPad mini
6, including meaningful pressure/tilt values, capture, coalesced events,
concurrent touch, page lifecycle, transport origin, and installation behavior.

## Environment and versions

- Evidence date: 2026-12-19
- Target: iPad mini 6 + Apple Pencil 2 (model confirmed by owner); iPadOS 18.7,
  Safari 27.3 (user-agent in diagnostic export)
- Origin: `http://<host-ip>:8765` (not a secure context)
- Diagnostic started: `2026-12-19T02:30:25.699Z`
- Host: Omarchy Linux 4.6.1, kernel `7.3.6-17-omarchy`, x86_64, Wayland
- Python HTTP server: Python 3.14.10
- Chrome on Linux host: `159.0.8154.112` (used separately for R03)

## Commands and method

The diagnostic is `spikes/m00/browser-input/index.html`; instructions are in
its README. The earlier supplied export was inspected as JSON:
`~/Downloads/Telegram Desktop/inkbridge-pointer-2026-12-19T02-32-45.878Z.json`.
The latest iPad-on-LAN export was also inspected as JSON:
`~/Downloads/Telegram Desktop/inkbridge-pointer-2026-12-19T04-19-58.463Z.json`.
Both are external research inputs and are not copied into the repository.
Static serving command:

```sh
python3 -m http.server 8765 --bind 0.0.0.0 --directory spikes/m00/browser-input
```

The page records pointer event fields, whether capture is held at the event,
coalesced event counts, lifecycle transitions, and JSON samples/statistics.
Property values that do not vary are labeled “not demonstrated”; this is a
tool behavior, not an observation about Safari.

## Outcomes

- Diagnostic page authored: **PASS** (source inspection; standalone HTML/JS)
- Synthetic diagnostic export/statistics/lifecycle test: **PASS**
  (`node spikes/m00/browser-input/test-diagnostic.mjs`; generated export parsed
  as JSON, distinct pointer types, coalesced count, capture, event rate, and
  missing-pointerup anomaly verified)
- Static HTTP response: **PASS** (`curl` to `127.0.0.1:8765`, HTTP 200; 9,220
  bytes at the time of check)
- Target iPad Safari diagnostic export: **PASS** (user-supplied JSON parsed;
  5,738 events from 2026-12-19 02:30:27.359Z through 02:32:00.825Z)
- LAN iPad Safari diagnostic export: **PASS** (user-supplied JSON parsed;
  origin `http://<host-ip>:8765`, `secureContext: false`; 420 events over
  a 3.569-second contact, about 117.4 events/s)
- LAN export event/lifecycle result: one `pointerdown`, 418 `pointermove`, one
  `pointerup`; all events were `pointerType: pen`, shared one pointer ID, and
  reported pointer capture. No `pointercancel` or export anomalies.
- LAN export pressure/tilt: contact moves varied in pressure from 0.02709 to
  1.0 (192 distinct values), `tiltX` 29–40 (12 values), and `tiltY` 0–18
  (17 values). Altitude and azimuth also varied. This is one observed stroke,
  not a calibrated force or angle test.
- LAN export coalescing/PWA: `getCoalescedEvents` reported unavailable and
  `coalescedCount` stayed 0; service worker was unavailable and standalone mode
  was false.
- Event types: 12 `pointerdown`, 5,714 `pointermove`, 12 `pointerup`;
  all 5,738 events report `pointerType: pen`. No `pointercancel` observed.
- Initial-export pressure: range 0–0.16117, 1,000 distinct values; that export
  labels physical support unconfirmed and does not document a controlled
  force-at-contact protocol. Owner reports this Apple Pencil 2 setup does not
  support hover, so hover behavior is not an applicable capability for this
  target.
- Tilt/angles: **OBSERVED variation**; `tiltX` 24–53 (30 values),
  `tiltY` -38–47 (54 values), altitude 0.6218–0.8970 (213 values), azimuth
  -1.0437–1.0032 (872 values). Variation does not alone establish calibrated
  physical accuracy.
- Pointer capture: **OBSERVED**; all exported events report `captured: true`.
- Coalesced events: API reported unavailable; all event samples have
  `coalescedCount: 0`.
- Export anomaly list: empty. All events used the same pointer ID and were
  marked primary.
- Follow-up subjective force comparison: **PASS for ordered response, not
  calibrated**. Three subsequent exports were supplied in the requested light,
  medium, firm order (`inkbridge-pointer-2026-12-19T02-53-03.153Z.json`,
  `inkbridge-pointer-2026-12-19T02-53-19.294Z.json`, and
  `inkbridge-pointer-2026-12-19T02-53-29.261Z.json`). Considering only
  `pointermove` samples with
  `pointerType: pen` and `buttons: 1`, pressure summaries were:

  | Subjective force | Samples | Median pressure | P90 pressure | Maximum |
  |---|---:|---:|---:|---:|
  | Light | 263 | 0.01843 | 0.04109 | 0.08000 |
  | Medium | 158 | 0.07551 | 0.18802 | 0.24059 |
  | Firm | 174 | 0.43165 | 0.57918 | 0.66924 |

  These ordered distributions support that Safari's pressure field responds
  to applied force on this setup. Force levels were not instrumented, stroke
  speed/angle were not controlled, and the samples are sequential event
  observations rather than independent calibrated measurements.
- Pencil + finger concurrency and page lifecycle behavior: **NOT RUN**
- PWA installation: **NOT RUN**

## Limitations and conclusion

The exports provide direct evidence that Safari delivered pen-typed Pointer
Events with varying pressure, tilt, and angle fields. In the follow-up,
subjectively increasing force levels produced strictly increasing median and
maximum contact pressure, supporting pressure responsiveness on the confirmed
target. This is not a calibrated force curve or a claim about pressure
linearity/accuracy. Hover is not supported on the confirmed target setup and
is not treated as a pending test. The diagnostic page's API-availability
flags are not evidence of physical capability. Other scenarios remain
untested. Do not expose this unauthenticated plaintext server to an untrusted
network.
