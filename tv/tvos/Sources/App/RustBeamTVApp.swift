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
        }
        .background(Color.black)
        .onAppear {
            receiver.start()
        }
        .onDisappear {
            receiver.stop()
        }
        .onExitCommand {
            if receiver.isReceivingVideo && !receiver.isShowingPairingOverlay {
                withAnimation(.easeInOut(duration: 0.2)) {
                    receiver.showPairingOverlay()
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
