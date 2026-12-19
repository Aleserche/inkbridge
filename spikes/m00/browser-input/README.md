# R01 browser input diagnostic

This standalone page has no build step and stores input only in the current tab.
It is a research instrument, not the InkBridge product UI.

## Serve on the Linux workstation

From the repository root:

```sh
python3 -m http.server 8765 --bind 0.0.0.0 --directory spikes/m00/browser-input
```

Open `http://<workstation-LAN-address>:8765/` on the test device. Stop the
server with Ctrl-C when finished. This server is unauthenticated plaintext HTTP;
use it only on a controlled research network, do not send production input or
credentials, and do not treat this procedure as a secure pairing mechanism.
Browser-specific API support must be tested on-device. This diagnostic page
does not establish that Pencil input will work in the product browser context.

## Test checklist

1. Record the iPad model, iPadOS and Safari versions, origin/protocol, and date.
2. Draw slowly and quickly with Apple Pencil, including variable force and
   different Pencil angles. Inspect pressure, tilt, altitude, azimuth, event
   rate, and coalesced sample counts. API presence or constant values are not
   evidence of meaningful support.
3. Draw while touching with one or more fingers; verify pointer IDs and types
   remain separate. Leave the dashed area to test pointer capture.
4. During contact, switch apps or lock/return to the page. Record blur,
   visibility, pagehide, pointercancel, and any missing pointerup anomaly.
5. Test Add to Home Screen separately; this page reports API presence and
   standalone display state, not PWA installability as a proven result.
6. Export JSON and review it for accidental sensitive information before
   attaching it to project evidence. The page does not upload the export.

To test locally, open `http://127.0.0.1:8765/` in a desktop browser. Desktop
mouse input only validates basic page operation; it cannot validate Apple
Pencil or Safari behavior.

The browserless synthetic diagnostic test can be run with:

```sh
node spikes/m00/browser-input/test-diagnostic.mjs
```

It checks generated JSON, varying synthetic values, rendered pressure/tilt,
coalesced-event counts, pointer capture, distinct pen/mouse streams and
mouse-only fallback, event-rate calculation, and a missing-`pointerup`
lifecycle anomaly. It does not emulate a browser engine.
