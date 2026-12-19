# InkBridge

Use an iPad, Apple Pencil, and finger as a wireless relative pointer for Linux.
InkBridge is a Rust HTTP/WebSocket diagnostic bridge that emits Linux pointer
events through evdev/uinput.

> [!WARNING]
> **Unencrypted diagnostic transport.** HTTP, WebSocket, pairing codes,
> credentials, and input are sent in plaintext. Network peers may observe or
> alter them; pairing and Origin checks do not provide confidentiality or
> integrity. Use only on an isolated, trusted network. Do not expose the server
> to the internet, shared Wi-Fi, or an untrusted LAN.

## How it works

- **Apple Pencil:** moves the Linux cursor relatively. Each contact starts a
  fresh movement baseline, so lifting and touching elsewhere does not teleport
  the cursor. Keep Pencil down to draw with a primary-button drag.
- **One finger:** moves the cursor without clicking or drawing after an
  8 CSS-pixel movement threshold. Taps and smaller movements are ignored.
- **Accidental contact protection:** a second finger or overlapping Pencil
  contact cancels touch navigation until all fingers lift.
- Applications receive ordinary relative pointer and button events, not
  absolute tablet coordinates. Pencil pressure and tilt are not available;
  host pointer acceleration controls cursor response.

## Status

The implementation and automated checks pass. The owner has also confirmed a
hands-on trial with the target iPad mini 6 / Apple Pencil 2 setup. Detailed
iPadOS/Safari versions and a per-gesture test log were not recorded. See
[`docs/evidence/touch-pointer-navigation.md`](docs/evidence/touch-pointer-navigation.md)
and [`docs/evidence/relative-pencil-pointer.md`](docs/evidence/relative-pencil-pointer.md).

## Run

### Requirements

- Linux with `/dev/uinput` accessible to the current desktop user.
- A host address reachable from the iPad on an isolated diagnostic network.
- Rust and mise to build and run from source.

InkBridge refuses to run as root and never changes device permissions. If the
current user cannot access `/dev/uinput`, arrange least-privilege access with
the system operator; do not make the device world-writable.

Start the server as your normal desktop user. Replace the example bind address
and origin with addresses that resolve/reach this host from the iPad:

```sh
mise x rust@1.98.1 -- cargo run --bin inkbridge -- \
  --bind 192.168.1.20:8080 \
  --origin http://tablet.example.lan:8080
```

The `--origin` value must exactly match the origin opened on the iPad: scheme,
host, and port, with no trailing slash or path. The server supports plaintext
HTTP and WebSocket (`ws://`) only.

1. Open `http://tablet.example.lan:8080/` in iPad Safari.
2. Enter the one-time eight-digit pairing code shown in the server terminal.
   It expires after 120 seconds by default; five incorrect attempts lock
   pairing until the server restarts.
3. Use Apple Pencil to move and draw, or drag one finger to move the pointer.
   Touch taps do not click. Only one controller can be active at a time.

The browser keeps the session credential in memory. If the connection ends,
pair again to reconnect. An interrupted or idle Pencil contact is released
automatically. Stop the server with **Ctrl-C**.

## Development and checks

The browser contract test runs without a browser or iPad:

```sh
node web/test-app.mjs
```

Run the Rust quality gates with the project toolchain:

```sh
mise x rust@1.98.1 -- cargo fmt --all -- --check
mise x rust@1.98.1 -- cargo clippy --all-targets --all-features -- -D warnings
mise x rust@1.98.1 -- cargo test --all-features
mise x rust@1.98.1 -- cargo build --release
```

## License

Apache-2.0. See [`LICENSE`](LICENSE).
