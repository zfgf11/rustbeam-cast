# VectorBeam Client (Open Source · MIT)

An open-source, Wayland-first desktop client for the [VectorBeam](https://github.com/zfgf11/vectorbeam) wireless display protocol.

## Features

- **Share & Receive modes** in a single, simplistic native Rust UI (`eframe`/`egui`).
- **QR Code & 6-digit PIN pairing** + **mDNS LAN discovery** (`_vectorbeam._udp.local.`).
- **3-way Security Mode toggle:** Unencrypted, Encrypted (`X25519` + `ChaCha20-Poly1305`), and Quantum-Safe (`X25519 + ML-KEM-768`).
- **Customizable theme:** Live dark/light and accent switcher persisted to `~/.config/vectorbeam/theme.toml`.

## Run

```sh
cargo run --release
```
