# RustBeam Cast for Apple TV (tvOS)

Receive-only tvOS client for RustBeam Cast. Advertises this Apple TV over Bonjour (`_vectorbeam._udp`), displays a pairing QR code (`vb://pair`) and 6-digit PIN on a pure black background, decodes incoming H.264/HEVC streams via VideoToolbox (`VTDecompressionSession`), and renders fullscreen via `AVSampleBufferDisplayLayer`.

## Requirements

- macOS with Xcode 15+ and the tvOS 17.0+ SDK
- [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`)
- Rust toolchain with Apple TV targets installed:

```bash
rustup target add aarch64-apple-tvos aarch64-apple-tvos-sim
```

## 1. Build `vb-ffi`

From the `rustbeam-clients` repository root:

```bash
# Apple TV hardware
cargo build -p vb-ffi --release --target aarch64-apple-tvos

# Apple TV Simulator (Apple Silicon)
cargo build -p vb-ffi --release --target aarch64-apple-tvos-sim
```

The generated Xcode project links `libvb_ffi.a` from:
- `../../target/aarch64-apple-tvos/release` (device)
- `../../target/aarch64-apple-tvos-sim/release` (simulator)

## 2. Generate the Xcode Project

```bash
cd apps/tvos
xcodegen generate
open RustBeamTV.xcodeproj
```

## 3. Run on Apple TV or Simulator

1. Select the `RustBeamTV` scheme.
2. Choose an Apple TV Simulator or paired Apple TV device.
3. For device builds, select your development team under **Signing & Capabilities**.
4. Build and run (`Cmd+R`).

## Controls

- On launch, the receiver starts listening on TCP port `4242` / media port `4243` and advertises `_vectorbeam._udp` (`uri_base` TXT record without `pin`).
- When a sender connects and frames arrive, the app automatically switches to fullscreen video.
- Press **Menu / Back** on the Siri Remote to return to the pairing overlay.
- Press **Play / Pause** while viewing the pairing overlay during an active stream to return to fullscreen video.
