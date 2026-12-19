<p align="center">
  <img src="assets/logo.png" alt="RustBeam Cast Logo" width="128" />
</p>

# RustBeam Cast (Open Source · MIT)

An open-source, Wayland-first desktop and TV receiver suite for the [RustBeam](https://github.com/zfgf11/rustbeam) network display protocol.

## Features

- **Share & Receive modes** in a single, simplistic native Rust UI (`eframe`/`egui`).
- **QR Code & 6-digit PIN pairing** + **mDNS LAN discovery** (`_vectorbeam._udp.local.`).
- **3-way Security Mode toggle:** Unencrypted, Encrypted (`X25519` + `ChaCha20-Poly1305`), and Quantum-Safe (`X25519 + ML-KEM-768`).
- **Customizable theme:** Live dark/light and accent switcher persisted to `~/.config/vectorbeam/theme.toml`.

## Run

```sh
cargo run --release
```

## Raspberry Pi & ChromeOS (Crostini)

Prebuilt Linux releases target both **x86_64** and **arm64 (`aarch64-unknown-linux-gnu`)** (Raspberry Pi 4/5 and ARM64 Chromebooks).

### Packaging options

- **Tarball:** `rustbeam-cast-linux-x86_64.tar.gz` or `rustbeam-cast-linux-arm64.tar.gz` containing the `vectorbeam-client` binary.
- **Debian/Ubuntu (`.deb`):** Install with `sudo apt install ./vectorbeam-client_*.deb` on Raspberry Pi OS, Debian, Ubuntu, or ChromeOS Crostini.
- **Flatpak:** Install the `.flatpak` bundle (`flatpak install --user ./rustbeam-cast-linux-x86_64.flatpak`) where Flathub runtimes are available.

### Quick setup script

On Debian, Ubuntu, Raspberry Pi OS, or ChromeOS Crostini, run the helper script to install runtime libraries and verify your display/audio environment:

```sh
./packaging/linux/install-rpi-chromeos.sh
```

### Raspberry Pi (4/5) notes

- Use a **64-bit** Raspberry Pi OS (Bookworm or newer) for `aarch64-unknown-linux-gnu` builds.
- **Display:** Wayland (`labwc` / `wayfire`) is supported by default, with X11 fallback.
- **Screen capture:** Install `pipewire` and `xdg-desktop-portal` (plus `xdg-desktop-portal-wlr` or `xdg-desktop-portal-gtk` for your compositor) for Wayland sharing.
- **Audio & GPU:** Ensure `libasound2` (or `libasound2t64` on newer releases) / PipeWire and Mesa DRI drivers (`libgl1-mesa-dri`) are installed for hardware-accelerated rendering.

### ChromeOS (Crostini Linux) notes

- Enable the **Linux development environment** in ChromeOS Settings (works on both x86_64 and ARM64 Chromebooks).
- **Display:** Crostini exposes Wayland and X11 via Sommelier (`WAYLAND_DISPLAY` / `DISPLAY` are configured automatically).
- **Screen capture:** Because Crostini runs inside an isolated container, receiving and LAN discovery work inside Linux, while capturing the full ChromeOS host desktop may be restricted by XDG portal availability.
- **Audio & GPU:** Audio routes through the Crostini PipeWire/PulseAudio bridge; enable GPU acceleration in ChromeOS settings/flags if rendering falls back to software GL.

## TV Receiver Apps (Open Source · MIT)

- **[`tv/android-tv`](tv/android-tv)** — Native Android TV / Fire TV receiver (pure `#000000` pairing screen with QR code, 6-digit PIN, mDNS discovery, hardware `MediaCodec` decode, and audio playback).
- **[`tv/tvos`](tv/tvos)** — Native Apple TV (`tvOS 17+`) receiver (`RustBeamTV.xcodeproj`, `VideoToolbox` decode, Bonjour `_vectorbeam._udp`, and Siri Remote controls). Includes `Sources/App/vb_ffi.h`.
- **[`tv/smart-tv`](tv/smart-tv)** — LG **webOS** and Samsung **Tizen TV** web receiver packages connecting to the Browser Link WebSocket endpoint (`ws://<host>:<port>/ws?pin=...`).
