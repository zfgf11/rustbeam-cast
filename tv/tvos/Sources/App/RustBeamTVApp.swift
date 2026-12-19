import SwiftUI

@main
struct RustBeamTVApp: App {
    var body: some Scene {
        WindowGroup {
            ContentView()
        }
    }
}

struct ContentView: View {
    @StateObject private var receiver = TVReceiverController()
    @State private var showLicenses = false

    var body: some View {
        ZStack {
            Color.black
                .ignoresSafeArea()

            if receiver.isReceivingVideo {
                TVVideoDisplayView(displayLayer: receiver.displayLayer)
                    .ignoresSafeArea()
            }

            if receiver.isShowingPairingOverlay || !receiver.isReceivingVideo {
                PairingOverlayView(receiver: receiver)
                    .transition(.opacity)
            }

            if showLicenses {
                TVLicensesOverlay()
                    .transition(.opacity)
            }
        }
        .background(Color.black)
        .onAppear {
            receiver.start()
        }
        .onDisappear {
            receiver.stop()
        }
        .onExitCommand {
            if showLicenses {
                withAnimation(.easeInOut(duration: 0.2)) {
                    showLicenses = false
                }
            } else if receiver.isReceivingVideo && !receiver.isShowingPairingOverlay {
                withAnimation(.easeInOut(duration: 0.2)) {
                    receiver.showPairingOverlay()
                }
            } else {
                withAnimation(.easeInOut(duration: 0.2)) {
                    showLicenses = true
                }
            }
        }
        .onPlayPauseCommand {
            if receiver.isReceivingVideo && receiver.isShowingPairingOverlay {
                withAnimation(.easeInOut(duration: 0.2)) {
                    receiver.resumeVideoIfActive()
                }
            }
        }
    }
}

private struct PairingOverlayView: View {
    @ObservedObject var receiver: TVReceiverController

    var body: some View {
        ZStack {
            Color.black
                .ignoresSafeArea()

            HStack(alignment: .center, spacing: 84) {
                if let qrImage = QRCodeGenerator.generate(from: receiver.pairingURI) {
                    Image(uiImage: qrImage)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 340, height: 340)
                        .padding(20)
                        .background(Color.white)
                } else {
                    ProgressView()
                        .tint(.white)
                        .scaleEffect(1.6)
                        .frame(width: 380, height: 380)
                }

                VStack(alignment: .leading, spacing: 26) {
                    Text(receiver.deviceName)
                        .font(.system(size: 56, weight: .semibold))
                        .foregroundColor(.white)
                        .lineLimit(2)

                    Text(receiver.formattedPIN)
                        .font(.system(size: 76, weight: .bold, design: .monospaced))
                        .foregroundColor(.white)
                        .tracking(6)

                    Text(statusLine)
                        .font(.system(size: 28, weight: .regular))
                        .foregroundColor(.white.opacity(0.68))

                    if receiver.isReceivingVideo {
                        Text("Press Play/Pause to return to live stream")
                            .font(.system(size: 24, weight: .regular))
                            .foregroundColor(.white.opacity(0.45))
                    }
                }
            }
            .padding(80)
        }
    }

    private var statusLine: String {
        if receiver.isReceivingVideo && receiver.fps > 0 {
            return "\(receiver.status) · \(Int(receiver.fps.rounded())) fps · \(String(format: "%.1f", receiver.mbps)) Mbps · \(receiver.securityLabel)"
        }
        return receiver.status
    }
}

private struct TVLicensesOverlay: View {
    private let entries: [(String, String)] = [
        ("RustBeam Cast TV", "MIT"),
        ("rustbeam / rustbeam-media / rustbeam-net / rustbeam-ctrl", "MPL-2.0"),
        ("tokio", "MIT"),
        ("ed25519-dalek / x25519-dalek / curve25519-dalek", "BSD-3-Clause"),
        ("chacha20poly1305 / ml-kem", "Apache-2.0 OR MIT"),
        ("hkdf / hmac / sha2 / sha3", "MIT OR Apache-2.0"),
        ("reed-solomon-erasure", "MIT"),
        ("serde / thiserror / zeroize", "MIT OR Apache-2.0"),
        ("mdns-sd", "Apache-2.0 OR MIT"),
    ]

    var body: some View {
        ZStack {
            Color.black.opacity(0.95).ignoresSafeArea()
            VStack(alignment: .leading, spacing: 24) {
                Text("Open Source Licenses")
                    .font(.system(size: 46, weight: .semibold))
                    .foregroundColor(.white)
                Text("Source: https://github.com/zfgf11/rustbeam  ·  https://github.com/zfgf11/rustbeam-cast")
                    .font(.system(size: 24))
                    .foregroundColor(.white.opacity(0.65))
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(entries, id: \.0) { name, license in
                        HStack {
                            Text(name)
                                .font(.system(size: 24, design: .monospaced))
                                .foregroundColor(.white)
                            Spacer()
                            Text(license)
                                .font(.system(size: 22))
                                .foregroundColor(.white.opacity(0.65))
                        }
                    }
                }
                Text("Press Menu to close")
                    .font(.system(size: 22))
                    .foregroundColor(.white.opacity(0.45))
                    .padding(.top, 12)
            }
            .padding(96)
            .frame(maxWidth: 1400, alignment: .leading)
        }
    }
}
