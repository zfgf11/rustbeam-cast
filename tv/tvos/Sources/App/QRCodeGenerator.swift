import CoreImage.CIFilterBuiltins
import UIKit

/// Generates a crisp, non-blurry QR code `UIImage` for pairing payloads (e.g. `vb://pair?...`).
enum QRCodeGenerator {
    private static let context = CIContext()

    static func generate(from payload: String, scale: CGFloat = 10) -> UIImage? {
        let trimmed = payload.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(trimmed.utf8)
        filter.correctionLevel = "M"

        guard let outputImage = filter.outputImage else { return nil }
        let scaled = outputImage.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        guard let cgImage = context.createCGImage(scaled, from: scaled.extent) else { return nil }
        return UIImage(cgImage: cgImage)
    }
}
