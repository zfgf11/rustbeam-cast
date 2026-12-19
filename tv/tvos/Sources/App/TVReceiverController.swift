import AVFoundation
import CoreMedia
import CoreVideo
import Darwin
import Foundation
import SwiftUI
import UIKit
import VideoToolbox

/// Manages the receive-only tvOS session via `vb-ffi` (`vb_receiver_start_encoded`),
/// decodes incoming Annex-B H.264/HEVC frames with `VTDecompressionSession`, renders
/// `CVPixelBuffer`s onto `AVSampleBufferDisplayLayer`, and advertises `_vectorbeam._udp`.
@MainActor
final class TVReceiverController: ObservableObject {
    static let defaultTCPPort: UInt16 = 4242
    static let defaultMediaPort: UInt16 = 4243

    @Published var isListening = false
    @Published var isReceivingVideo = false
    @Published var isShowingPairingOverlay = true
    @Published var pairingURI = ""
    @Published var pin = ""
    @Published var deviceName: String = UIDevice.current.name
    @Published var status = "Starting receiver…"
    @Published var fps: Double = 0
    @Published var mbps: Double = 0
    @Published var securityMode: UInt8 = 0

    let displayLayer = AVSampleBufferDisplayLayer()

    private var receiverHandle: OpaquePointer?
    private nonisolated(unsafe) var decoder: TVHardwareDecoder?

    init() {
        displayLayer.videoGravity = .resizeAspect
        displayLayer.backgroundColor = UIColor.black.cgColor
    }

    var formattedPIN: String {
        let digits = pin.trimmingCharacters(in: .whitespacesAndNewlines)
        guard digits.count == 6 else { return digits.isEmpty ? "------" : digits }
        let mid = digits.index(digits.startIndex, offsetBy: 3)
        return "\(digits[..<mid]) \(digits[mid...])"
    }

    var securityLabel: String {
        switch securityMode {
        case UInt8(VB_SECURITY_QUANTUM_SAFE.rawValue):
            return "Post-Quantum"
        case UInt8(VB_SECURITY_ENCRYPTED.rawValue):
            return "Encrypted"
        default:
            return "Unencrypted"
        }
    }

    func start() {
        guard receiverHandle == nil else { return }

        UIApplication.shared.isIdleTimerDisabled = true
        let host = Self.localIPv4Address() ?? "0.0.0.0"

        decoder = TVHardwareDecoder { [weak self] pixelBuffer in
            guard let sampleBuffer = Self.makeDisplaySampleBuffer(from: pixelBuffer) else { return }
            nonisolated(unsafe) let sendableBuffer = sampleBuffer
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                if self.displayLayer.status == .failed || self.displayLayer.requiresFlushToResumeDecoding {
                    self.displayLayer.flush()
                }
                self.displayLayer.sampleBufferRenderer.enqueue(sendableBuffer)
                if !self.isReceivingVideo {
                    self.isReceivingVideo = true
                    self.isShowingPairingOverlay = false
                    self.status = "Receiving live stream"
                }
            }
        }

        let context = Unmanaged.passUnretained(self).toOpaque()
        let handle = host.withCString {
            vb_receiver_start_encoded(
                $0,
                Self.defaultTCPPort,
                Self.defaultMediaPort,
                tvReceiverEncodedCallback,
                tvReceiverStatsCallback,
                context
            )
        }

        guard let handle else {
            decoder?.invalidate()
            decoder = nil
            UIApplication.shared.isIdleTimerDisabled = false
            status = "Could not start receiver (ports \(Self.defaultTCPPort)/\(Self.defaultMediaPort) in use)"
            return
        }

        receiverHandle = handle
        isListening = true
        isReceivingVideo = false
        isShowingPairingOverlay = true
        status = "Waiting for sender…"

        if let uriPtr = vb_receiver_pairing_uri(handle) {
            pairingURI = String(cString: uriPtr)
            vb_free_string(uriPtr)
        }
        if let pinPtr = vb_receiver_pin(handle) {
            pin = String(cString: pinPtr)
            vb_free_string(pinPtr)
        }

        if !pairingURI.isEmpty {
            let advertisedPort = Int32(vb_receiver_tcp_port(handle))
            LocalDiscoveryAdvertiser.shared.startAdvertising(
                name: deviceName,
                port: advertisedPort > 0 ? advertisedPort : Int32(Self.defaultTCPPort),
                pairingURI: pairingURI
            )
        }
    }

    func stop() {
        LocalDiscoveryAdvertiser.shared.stopAdvertising()
        if let handle = receiverHandle {
            vb_receiver_stop(handle)
            receiverHandle = nil
        }
        decoder?.invalidate()
        decoder = nil
        displayLayer.flushAndRemoveImage()
        UIApplication.shared.isIdleTimerDisabled = false

        isListening = false
        isReceivingVideo = false
        isShowingPairingOverlay = true
        pairingURI = ""
        pin = ""
        fps = 0
        mbps = 0
        securityMode = 0
        status = "Receiver stopped"
    }

    func showPairingOverlay() {
        isShowingPairingOverlay = true
    }

    func resumeVideoIfActive() {
        if isReceivingVideo {
            isShowingPairingOverlay = false
        }
    }

    nonisolated fileprivate func handleEncodedFrame(data: Data, timestampUs: UInt64) {
        decoder?.decode(annexBData: data, timestampUs: timestampUs)
    }

    nonisolated fileprivate func handleStats(fps: Double, mbps: Double, securityMode: UInt8) {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.fps = fps
            self.mbps = mbps
            self.securityMode = securityMode
        }
    }

    private nonisolated static func makeDisplaySampleBuffer(from pixelBuffer: CVPixelBuffer) -> CMSampleBuffer? {
        var formatDesc: CMVideoFormatDescription?
        let fmtStatus = CMVideoFormatDescriptionCreateForImageBuffer(
            allocator: kCFAllocatorDefault,
            imageBuffer: pixelBuffer,
            formatDescriptionOut: &formatDesc
        )
        guard fmtStatus == noErr, let formatDesc else { return nil }

        var timing = CMSampleTimingInfo(
            duration: .invalid,
            presentationTimeStamp: .zero,
            decodeTimeStamp: .invalid
        )
        var sampleBuffer: CMSampleBuffer?
        let sbStatus = CMSampleBufferCreateReadyWithImageBuffer(
            allocator: kCFAllocatorDefault,
            imageBuffer: pixelBuffer,
            formatDescription: formatDesc,
            sampleTiming: &timing,
            sampleBufferOut: &sampleBuffer
        )
        guard sbStatus == noErr, let buffer = sampleBuffer else { return nil }

        if let attachments = CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: true) {
            let dict = unsafeBitCast(CFArrayGetValueAtIndex(attachments, 0), to: CFMutableDictionary.self)
            CFDictionarySetValue(
                dict,
                Unmanaged.passUnretained(kCMSampleAttachmentKey_DisplayImmediately).toOpaque(),
                Unmanaged.passUnretained(kCFBooleanTrue).toOpaque()
            )
            CFDictionarySetValue(
                dict,
                Unmanaged.passUnretained(kCMSampleAttachmentKey_DoNotDisplay).toOpaque(),
                Unmanaged.passUnretained(kCFBooleanFalse).toOpaque()
            )
        }
        return buffer
    }

    private static func localIPv4Address() -> String? {
        var ifaddr: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&ifaddr) == 0, let first = ifaddr else { return nil }
        defer { freeifaddrs(first) }

        var fallback: String?
        var ptr: UnsafeMutablePointer<ifaddrs>? = first
        while let current = ptr {
            let flags = Int32(current.pointee.ifa_flags)
            let addr = current.pointee.ifa_addr
            if (flags & IFF_UP) != 0,
               (flags & IFF_LOOPBACK) == 0,
               let addr,
               addr.pointee.sa_family == UInt8(AF_INET)
            {
                var hostname = [CChar](repeating: 0, count: Int(NI_MAXHOST))
                if getnameinfo(
                    addr,
                    socklen_t(addr.pointee.sa_len),
                    &hostname,
                    socklen_t(hostname.count),
                    nil,
                    0,
                    NI_NUMERICHOST
                ) == 0 {
                    let ip = String(cString: hostname)
                    let name = String(cString: current.pointee.ifa_name)
                    if name == "en0" {
                        return ip
                    }
                    fallback = fallback ?? ip
                }
            }
            ptr = current.pointee.ifa_next
        }
        return fallback
    }
}

private let tvReceiverEncodedCallback: VbEncodedFrameCallback = { userData, dataPtr, len, timestampUs, _ in
    guard let userData, let dataPtr, len > 0 else { return }
    let controller = Unmanaged<TVReceiverController>.fromOpaque(userData).takeUnretainedValue()
    let data = Data(bytes: dataPtr, count: Int(len))
    controller.handleEncodedFrame(data: data, timestampUs: timestampUs)
}

private let tvReceiverStatsCallback: VbStatsCallback = { userData, fps, mbps, securityMode in
    guard let userData else { return }
    let controller = Unmanaged<TVReceiverController>.fromOpaque(userData).takeUnretainedValue()
    controller.handleStats(fps: fps, mbps: mbps, securityMode: securityMode)
}

/// Hardware H.264 / HEVC VideoToolbox decoder producing `CVPixelBuffer`s for `AVSampleBufferDisplayLayer`.
private final class TVHardwareDecoder: @unchecked Sendable {
    private let onFrame: @Sendable (CVPixelBuffer) -> Void
    private var session: VTDecompressionSession?
    private var formatDescription: CMVideoFormatDescription?
    private var isHEVC = false
    private var currentVPS: Data?
    private var currentSPS: Data?
    private var currentPPS: Data?

    init(onFrame: @escaping @Sendable (CVPixelBuffer) -> Void) {
        self.onFrame = onFrame
    }

    func decode(annexBData: Data, timestampUs: UInt64) {
        let nalus = splitAnnexB(annexBData)
        guard !nalus.isEmpty else { return }

        let hasHEVCParams = nalus.contains { (($0.first ?? 0) >> 1) & 0x3F == 32 }
        let hasH264Params = nalus.contains { ($0.first ?? 0) & 0x1F == 7 }
        if hasHEVCParams {
            isHEVC = true
        } else if hasH264Params {
            isHEVC = false
        }

        var vclNalus: [Data] = []
        var paramsChanged = false

        for nalu in nalus where !nalu.isEmpty {
            if isHEVC {
                let nalType = (nalu[0] >> 1) & 0x3F
                switch nalType {
                case 32:
                    if currentVPS != nalu { currentVPS = nalu; paramsChanged = true }
                case 33:
                    if currentSPS != nalu { currentSPS = nalu; paramsChanged = true }
                case 34:
                    if currentPPS != nalu { currentPPS = nalu; paramsChanged = true }
                default:
                    vclNalus.append(nalu)
                }
            } else {
                let nalType = nalu[0] & 0x1F
                switch nalType {
                case 7:
                    if currentSPS != nalu { currentSPS = nalu; paramsChanged = true }
                case 8:
                    if currentPPS != nalu { currentPPS = nalu; paramsChanged = true }
                default:
                    vclNalus.append(nalu)
                }
            }
        }

        if paramsChanged || session == nil {
            if isHEVC, let vps = currentVPS, let sps = currentSPS, let pps = currentPPS {
                rebuildSession(format: makeHEVCFormatDescription(vps: vps, sps: sps, pps: pps))
            } else if !isHEVC, let sps = currentSPS, let pps = currentPPS {
                rebuildSession(format: makeH264FormatDescription(sps: sps, pps: pps))
            }
        }

        guard let session, let formatDescription, !vclNalus.isEmpty else { return }

        var avcc = Data()
        for nalu in vclNalus {
            var bigLen = UInt32(nalu.count).bigEndian
            withUnsafeBytes(of: &bigLen) { avcc.append(contentsOf: $0) }
            avcc.append(nalu)
        }

        var blockBuffer: CMBlockBuffer?
        let bStatus = CMBlockBufferCreateWithMemoryBlock(
            allocator: kCFAllocatorDefault,
            memoryBlock: nil,
            blockLength: avcc.count,
            blockAllocator: kCFAllocatorDefault,
            customBlockSource: nil,
            offsetToData: 0,
            dataLength: avcc.count,
            flags: kCMBlockBufferAssureMemoryNowFlag,
            blockBufferOut: &blockBuffer
        )
        guard bStatus == noErr, let block = blockBuffer else { return }

        let copyStatus = avcc.withUnsafeBytes { raw in
            CMBlockBufferReplaceDataBytes(
                with: raw.baseAddress!,
                blockBuffer: block,
                offsetIntoDestination: 0,
                dataLength: avcc.count
            )
        }
        guard copyStatus == noErr else { return }

        var timing = CMSampleTimingInfo(
            duration: .invalid,
            presentationTimeStamp: CMTime(value: Int64(timestampUs), timescale: 1_000_000),
            decodeTimeStamp: .invalid
        )
        var sampleSize = avcc.count
        var sampleBuffer: CMSampleBuffer?
        let sStatus = CMSampleBufferCreateReady(
            allocator: kCFAllocatorDefault,
            dataBuffer: block,
            formatDescription: formatDescription,
            sampleCount: 1,
            sampleTimingEntryCount: 1,
            sampleTimingArray: &timing,
            sampleSizeEntryCount: 1,
            sampleSizeArray: &sampleSize,
            sampleBufferOut: &sampleBuffer
        )
        guard sStatus == noErr, let sampleBuffer else { return }

        let flags: VTDecodeFrameFlags = [._1xRealTimePlayback]
        var outFlags: VTDecodeInfoFlags = []
        VTDecompressionSessionDecodeFrame(
            session,
            sampleBuffer: sampleBuffer,
            flags: flags,
            frameRefcon: nil,
            infoFlagsOut: &outFlags
        )
    }

    func invalidate() {
        if let old = session {
            VTDecompressionSessionInvalidate(old)
            session = nil
        }
        formatDescription = nil
        currentVPS = nil
        currentSPS = nil
        currentPPS = nil
    }

    private func rebuildSession(format: CMVideoFormatDescription?) {
        guard let format else { return }
        if let old = session {
            VTDecompressionSessionInvalidate(old)
            session = nil
        }
        formatDescription = format

        let attrs: [String: Any] = [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
        ]
        var callback = VTDecompressionOutputCallbackRecord(
            decompressionOutputCallback: tvDecompressionCallback,
            decompressionOutputRefCon: Unmanaged.passUnretained(self).toOpaque()
        )
        var created: VTDecompressionSession?
        let status = VTDecompressionSessionCreate(
            allocator: kCFAllocatorDefault,
            formatDescription: format,
            decoderSpecification: nil,
            imageBufferAttributes: attrs as CFDictionary,
            outputCallback: &callback,
            decompressionSessionOut: &created
        )
        if status == noErr, let created {
            VTSessionSetProperty(created, key: kVTDecompressionPropertyKey_RealTime, value: kCFBooleanTrue)
            session = created
        }
    }

    fileprivate func emit(pixelBuffer: CVPixelBuffer) {
        onFrame(pixelBuffer)
    }

    private func splitAnnexB(_ data: Data) -> [Data] {
        var starts: [(Int, Int)] = []
        let count = data.count
        var i = 0
        while i + 3 <= count {
            if i + 4 <= count && data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 0 && data[i + 3] == 1 {
                starts.append((i, 4))
                i += 4
            } else if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
                starts.append((i, 3))
                i += 3
            } else {
                i += 1
            }
        }
        var result: [Data] = []
        for idx in 0..<starts.count {
            let start = starts[idx].0 + starts[idx].1
            let end = idx + 1 < starts.count ? starts[idx + 1].0 : count
            if start < end {
                result.append(data.subdata(in: start..<end))
            }
        }
        return result
    }

    private func makeH264FormatDescription(sps: Data, pps: Data) -> CMVideoFormatDescription? {
        var desc: CMVideoFormatDescription?
        let status: OSStatus = sps.withUnsafeBytes { spsBuf in
            pps.withUnsafeBytes { ppsBuf in
                guard let spsPtr = spsBuf.baseAddress?.assumingMemoryBound(to: UInt8.self),
                      let ppsPtr = ppsBuf.baseAddress?.assumingMemoryBound(to: UInt8.self)
                else { return kCMFormatDescriptionError_InvalidParameter }
                let ptrs = [spsPtr, ppsPtr]
                let sizes = [sps.count, pps.count]
                return CMVideoFormatDescriptionCreateFromH264ParameterSets(
                    allocator: kCFAllocatorDefault,
                    parameterSetCount: 2,
                    parameterSetPointers: ptrs,
                    parameterSetSizes: sizes,
                    nalUnitHeaderLength: 4,
                    formatDescriptionOut: &desc
                )
            }
        }
        return status == noErr ? desc : nil
    }

    private func makeHEVCFormatDescription(vps: Data, sps: Data, pps: Data) -> CMVideoFormatDescription? {
        var desc: CMVideoFormatDescription?
        let status: OSStatus = vps.withUnsafeBytes { vpsBuf in
            sps.withUnsafeBytes { spsBuf in
                pps.withUnsafeBytes { ppsBuf in
                    guard let vpsPtr = vpsBuf.baseAddress?.assumingMemoryBound(to: UInt8.self),
                          let spsPtr = spsBuf.baseAddress?.assumingMemoryBound(to: UInt8.self),
                          let ppsPtr = ppsBuf.baseAddress?.assumingMemoryBound(to: UInt8.self)
                    else { return kCMFormatDescriptionError_InvalidParameter }
                    let ptrs = [vpsPtr, spsPtr, ppsPtr]
                    let sizes = [vps.count, sps.count, pps.count]
                    return CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                        allocator: kCFAllocatorDefault,
                        parameterSetCount: 3,
                        parameterSetPointers: ptrs,
                        parameterSetSizes: sizes,
                        nalUnitHeaderLength: 4,
                        extensions: nil,
                        formatDescriptionOut: &desc
                    )
                }
            }
        }
        return status == noErr ? desc : nil
    }
}

private func tvDecompressionCallback(
    decompressionOutputRefCon: UnsafeMutableRawPointer?,
    sourceFrameRefCon: UnsafeMutableRawPointer?,
    status: OSStatus,
    infoFlags: VTDecodeInfoFlags,
    imageBuffer: CVImageBuffer?,
    presentationTimeStamp: CMTime,
    presentationDuration: CMTime
) {
    guard status == noErr,
          let refCon = decompressionOutputRefCon,
          let imageBuffer
    else { return }
    let decoder = Unmanaged<TVHardwareDecoder>.fromOpaque(refCon).takeUnretainedValue()
    decoder.emit(pixelBuffer: imageBuffer)
}

/// Hosts `AVSampleBufferDisplayLayer` inside SwiftUI on tvOS.
struct TVVideoDisplayView: UIViewRepresentable {
    let displayLayer: AVSampleBufferDisplayLayer

    func makeUIView(context: Context) -> TVVideoContainerUIView {
        TVVideoContainerUIView(displayLayer: displayLayer)
    }

    func updateUIView(_ uiView: TVVideoContainerUIView, context: Context) {}
}

final class TVVideoContainerUIView: UIView {
    private let displayLayer: AVSampleBufferDisplayLayer

    init(displayLayer: AVSampleBufferDisplayLayer) {
        self.displayLayer = displayLayer
        super.init(frame: .zero)
        backgroundColor = .black
        layer.addSublayer(displayLayer)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        displayLayer.frame = bounds
    }
}
