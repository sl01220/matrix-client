# Matrix Client

Encrypted [Matrix](https://matrix.org) chat for the M5Stack CardputerZero, on its own 320x170
screen and keyboard. Green phosphor, chipped corners, and it stays out of the way of the battery.

![Rooms](store/screenshots/1-rooms.png) ![Chat](store/screenshots/2-chat.png)
![Connecting](store/screenshots/3-connect.png) ![Checking a device](store/screenshots/4-check.png)

- **End-to-end encryption**, by the official [matrix-rust-sdk](https://github.com/matrix-org/matrix-rust-sdk).
- **Check devices** by comparing seven emoji, or type your recovery key. Old messages open
  too, if your account has a key backup.
- Chats, rooms and invites; search; write to `@name:server.org`, join `#room:server.org`.
- Once, on a device that is set up, it asks if you want to join
  [#cardputerzero:matrix.org](https://matrix.to/#/#cardputerzero:matrix.org), the public space for
  people with a CardputerZero. *No* is chosen first, and it never asks again.
- A short ring and a pop-down for new messages. Rooms you muted elsewhere stay quiet here.
- Your chats open at once, also without a network. What couldn't be sent waits for another try.
- Chinese, Japanese, Korean, Greek and Cyrillic text. Emoji are shown as words, like `:thumbs up:`.
- One program without root or a background service: it runs only while it is open.

## Install

Copy `matrix-client_<version>_arm64.deb` from the
[releases](https://github.com/sl01220/matrix-client/releases) to the device, then:

    sudo apt install ./matrix-client_<version>_arm64.deb

You need a Matrix account that has a password. If you signed up with Google, Apple or GitHub, set
a password in your account settings first.

## Keys

| Key | What it does |
|---|---|
| Arrows, or F X Z C in lists | Move; in a chat, Fn + up reads back |
| Enter / Esc | Open or send / go back, and quit from the list |
| 4, 5, 8 | Search, new chat, menu: they sit under their labels |
| Tab | Open the chat of the message that just dropped down |
| Left, Right | Choose between *no* and *yes*; the solid one is chosen |

## Security

The cryptography is all matrix-rust-sdk's; this app only sets it to its strict mode and shows the
result. It follows the [Matrix specification](https://spec.matrix.org/latest/client-server-api/) and
[MSC4153](https://github.com/matrix-org/matrix-spec-proposals/pull/4153):

- **Check first.** An unchecked device can't send encrypted messages. Compare seven emoji with a
  device you already use, or type your recovery key. *No* is chosen until you move to *yes*.
- **Only confirmed devices.** Keys go only to devices their owner has confirmed. A message from any
  other device is hidden and says why. People whose app never set up cross-signing can't read you.
- **New keys stop the chat.** If someone's identity changes, nothing more is sent to that chat until
  you say you trust it.
- **https only.** A password is never sent to a server without it.
- **No disguises.** Only the writer can edit a message, an unencrypted message in an encrypted chat
  says so, two people with one name show their full addresses, and invisible direction marks are removed.

It has not been audited by anyone. Report a hole privately with GitHub's *Report a vulnerability*.

## What it keeps on the device

In `~/.local/share/matrix-client`, readable only by you: the session, and the message store,
encrypted. The key to that store lies beside it, so whoever can log in to the device as you can
read your chats. Your password is not kept. *Sign out* in the menu removes all of it.

## Not there yet

Sending or showing pictures, voice and calls; reactions; threads; signing in through a browser.

## Build

On an x86-64 Linux PC, with Rust and [zig](https://ziglang.org) 0.13 (it compiles the C parts):

    rustup target add aarch64-unknown-linux-musl
    ZIG=/path/to/zig ./cross.sh && ./build-deb.sh     # out/matrix-client_<version>_arm64.deb

Without a device:

    cargo test
    mkdir shots; echo "wait:4000 shot:rooms" | cargo run --release -- --sim shots
    rustup target add wasm32-unknown-unknown
    cargo build --release --lib --target wasm32-unknown-unknown --target-dir target/w
    python3 web/make.py                               # web/index.html: the same UI in a browser

`examples/` has two test clients for a local server: one with a key backup, one that behaves like an
attacker. `src/gfx.rs` draws, `src/ui.rs` has the screens, `src/net.rs` talks Matrix, `src/main.rs` is the
device: framebuffer, keys, sound. `src/demo.rs` has the made-up people in the pictures above.

**The line rule.** Every stroke has one weight and one brightness: 2 px when straight, 3 px per
row at 45 degrees (2.1 px across), never anti-aliased. A test checks it for all four corners.

## Licence

[MIT](LICENSE). Fonts under the SIL Open Font License: Terminus, Fusion Pixel for Chinese,
Japanese and Korean, and Noto Color Emoji for the device check (texts in [LICENSES](LICENSES)). Interface sounds by
[Kenney](https://kenney.nl), CC0. The rings are made for this app.

This is an independent project, not connected to The Matrix.org Foundation or M5Stack.
