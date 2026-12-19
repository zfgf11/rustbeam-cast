import Foundation

/// Advertises this Apple TV receiver on the local network using Bonjour (`_vectorbeam._udp`).
/// The `uri_base` TXT record intentionally omits the `pin` query parameter so senders must
/// still authenticate using the PIN shown on screen or encoded in the QR code.
final class LocalDiscoveryAdvertiser: NSObject, @unchecked Sendable {
    static let shared = LocalDiscoveryAdvertiser()

    static let serviceType = "_vectorbeam._udp."
    static let serviceDomain = "local."

    private var netService: NetService?

    func startAdvertising(name: String, port: Int32, pairingURI: String) {
        stopAdvertising()
        guard let baseURI = Self.stripPin(from: pairingURI), !baseURI.isEmpty else { return }

        let service = NetService(
            domain: Self.serviceDomain,
            type: Self.serviceType,
            name: name,
            port: port
        )
        let txtData = NetService.data(fromTXTRecord: ["uri_base": Data(baseURI.utf8)])
        service.setTXTRecord(txtData)
        service.publish()
        netService = service
    }

    func stopAdvertising() {
        netService?.stop()
        netService = nil
    }

    /// Removes the `pin` query parameter from a `vb://pair` URI before publishing via mDNS.
    static func stripPin(from uri: String) -> String? {
        guard var components = URLComponents(string: uri) else { return nil }
        let filtered = components.queryItems?.filter { $0.name != "pin" }
        components.queryItems = (filtered?.isEmpty == false) ? filtered : nil
        return components.string
    }
}
