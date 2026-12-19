import SwiftUI

@main
struct RustBeamTVApp: App {
    var body: some Scene {
        WindowGroup {
            ContentView()
        }
    }
}

private enum TVDisplayMode: String, CaseIterable, Identifiable {
    case single = "Single Device"
    case split2Up = "2-Up Split"
    case grid2x2 = "2×2 Grid"

    var id: String { rawValue }
}

struct ContentView: View {
    @StateObject private var receiver = TVReceiverController()
    @State private var displayMode: TVDisplayMode = .single
    @State private var showMenu = false
    @State private var showLicenses = false

    var body: some View {
        ZStack {
            Color.black
                .ignoresSafeArea()

            if displayMode == .single {
                if receiver.isReceivingVideo {
                    TVVideoDisplayView(displayLayer: receiver.displayLayer)
                        .ignoresSafeArea()
                }

                if receiver.isShowingPairingOverlay || !receiver.isReceivingVideo {
                    PairingOverlayView(receiver: receiver)
                        .transition(.opacity)
                }
            } else {
                MultiDeviceGridView(receiver: receiver, displayMode: displayMode)
                    .transition(.opacity)
            }

            if showMenu {
                TVMenuOverlay(
                    displayMode: $displayMode,
                    onSelectMode: { mode in
                        withAnimation(.easeInOut(duration: 0.2)) {
                            displayMode = mode
                            showMenu = false
                        }
                    },
                    onOpenLicenses: {
                        withAnimation(.easeInOut(duration: 0.2)) {
                            showMenu = false
                            showLicenses = true
                        }
                    }
                )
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
            } else if showMenu {
                withAnimation(.easeInOut(duration: 0.2)) {
                    showMenu = false
                }
            } else if displayMode == .single && receiver.isReceivingVideo && !receiver.isShowingPairingOverlay {
                withAnimation(.easeInOut(duration: 0.2)) {
                    receiver.showPairingOverlay()
                }
            } else {
                withAnimation(.easeInOut(duration: 0.2)) {
                    showMenu.toggle()
                }
            }
        }
        .onPlayPauseCommand {
            if displayMode == .single && receiver.isReceivingVideo && receiver.isShowingPairingOverlay {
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

private struct MultiDeviceGridView: View {
    @ObservedObject var receiver: TVReceiverController
    let displayMode: TVDisplayMode

    var body: some View {
        let isGrid = displayMode == .grid2x2
        let qrSize: CGFloat = isGrid ? 160 : 220
        let pinFontSize: CGFloat = isGrid ? 36 : 48
        let labelFontSize: CGFloat = isGrid ? 20 : 24

        ZStack {
            Color.black
                .ignoresSafeArea()

            if isGrid {
                VStack(spacing: 16) {
                    HStack(spacing: 16) {
                        slotView(slotIndex: 0, qrSize: qrSize, pinFontSize: pinFontSize, labelFontSize: labelFontSize)
                        slotView(slotIndex: 1, qrSize: qrSize, pinFontSize: pinFontSize, labelFontSize: labelFontSize)
                    }
                    HStack(spacing: 16) {
                        slotView(slotIndex: 2, qrSize: qrSize, pinFontSize: pinFontSize, labelFontSize: labelFontSize)
                        slotView(slotIndex: 3, qrSize: qrSize, pinFontSize: pinFontSize, labelFontSize: labelFontSize)
                    }
                }
                .padding(24)
            } else {
                HStack(spacing: 16) {
                    slotView(slotIndex: 0, qrSize: qrSize, pinFontSize: pinFontSize, labelFontSize: labelFontSize)
                    slotView(slotIndex: 1, qrSize: qrSize, pinFontSize: pinFontSize, labelFontSize: labelFontSize)
                }
                .padding(24)
            }
        }
    }

    @ViewBuilder
    private func slotView(slotIndex: Int, qrSize: CGFloat, pinFontSize: CGFloat, labelFontSize: CGFloat) -> some View {
        ZStack {
            RoundedRectangle(cornerRadius: 16)
                .fill(Color.black)
                .overlay(
                    RoundedRectangle(cornerRadius: 16)
                        .stroke(Color.white.opacity(0.14), lineWidth: 1.5)
                )

            if slotIndex == 0 && receiver.isReceivingVideo {
                TVVideoDisplayView(displayLayer: receiver.displayLayer)
                    .clipShape(RoundedRectangle(cornerRadius: 16))
            } else {
                VStack(spacing: 18) {
                    if let qrImage = QRCodeGenerator.generate(from: receiver.pairingURI) {
                        Image(uiImage: qrImage)
                            .interpolation(.none)
                            .resizable()
                            .scaledToFit()
                            .frame(width: qrSize, height: qrSize)
                            .padding(12)
                            .background(Color.white)
                            .cornerRadius(12)
                    } else {
                        ProgressView()
                            .tint(.white)
                            .frame(width: qrSize + 24, height: qrSize + 24)
                    }

                    Text(receiver.formattedPIN)
                        .font(.system(size: pinFontSize, weight: .bold, design: .monospaced))
                        .foregroundColor(.white)
                        .tracking(4)

                    Text("Slot \(slotIndex + 1) · Waiting for sender…")
                        .font(.system(size: labelFontSize, weight: .regular))
                        .foregroundColor(.white.opacity(0.65))
                }
                .padding(20)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct TVMenuOverlay: View {
    @Binding var displayMode: TVDisplayMode
    let onSelectMode: (TVDisplayMode) -> Void
    let onOpenLicenses: () -> Void

    var body: some View {
        ZStack {
            Color.black.opacity(0.92)
                .ignoresSafeArea()

            VStack(alignment: .leading, spacing: 28) {
                Text("Display Mode")
                    .font(.system(size: 46, weight: .semibold))
                    .foregroundColor(.white)

                VStack(alignment: .leading, spacing: 16) {
                    ForEach(TVDisplayMode.allCases) { mode in
                        Button {
                            onSelectMode(mode)
                        } label: {
                            HStack(spacing: 20) {
                                Image(systemName: displayMode == mode ? "checkmark.circle.fill" : "circle")
                                    .font(.system(size: 30))
                                    .foregroundColor(displayMode == mode ? .white : .white.opacity(0.45))

                                Text(mode.rawValue)
                                    .font(.system(size: 32, weight: displayMode == mode ? .semibold : .regular))
                                    .foregroundColor(.white)

                                Spacer()
                            }
                            .padding(.horizontal, 28)
                            .padding(.vertical, 18)
                            .frame(maxWidth: 680)
                        }
                        .buttonStyle(.card)
                    }
                }

                Divider()
                    .background(Color.white.opacity(0.2))
                    .padding(.vertical, 8)
                    .frame(maxWidth: 680)

                Button {
                    onOpenLicenses()
                } label: {
                    HStack(spacing: 20) {
                        Image(systemName: "doc.text")
                            .font(.system(size: 28))
                            .foregroundColor(.white.opacity(0.8))

                        Text("Open Source Licenses")
                            .font(.system(size: 30, weight: .regular))
                            .foregroundColor(.white)

                        Spacer()
                    }
                    .padding(.horizontal, 28)
                    .padding(.vertical, 16)
                    .frame(maxWidth: 680)
                }
                .buttonStyle(.card)

                Text("Press Menu to close")
                    .font(.system(size: 22))
                    .foregroundColor(.white.opacity(0.45))
                    .padding(.top, 8)
            }
            .padding(96)
        }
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
