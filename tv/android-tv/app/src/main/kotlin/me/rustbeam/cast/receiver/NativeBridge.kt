package me.rustbeam.cast.receiver

/**
 * JNI bridge to the Rust `vb-ffi` receiver library (`libvb_ffi.so`).
 */
object NativeBridge {

    interface ReceiverCallback {
        fun onEncodedFrame(data: ByteArray, timestampUs: Long, keyframe: Boolean)
        fun onAudioFrame(pcmData: ByteArray, timestampUs: Long)
        fun onStats(fps: Double, mbps: Double, securityMode: Int)
    }

    interface SlotCallback {
        fun onSlotFrame(slot: Int, data: ByteArray, timestampUs: Long, keyframe: Boolean)
        fun onSlotEvent(slot: Int, connected: Boolean, deviceName: String)
    }

    val isLoaded: Boolean
    val loadError: String?

    init {
        var loaded = false
        var error: String? = null
        try {
            System.loadLibrary("vb_ffi")
            loaded = true
        } catch (t: Throwable) {
            error = t.message ?: t::class.java.simpleName
        }
        isLoaded = loaded
        loadError = error
    }

    external fun nativeProtocolVersion(): Int

    external fun nativeReceiverStart(
        host: String,
        tcpPort: Int,
        mediaPort: Int,
        callback: ReceiverCallback
    ): Long

    external fun nativeReceiverPairingUri(handle: Long): String?

    external fun nativeReceiverPin(handle: Long): String?

    external fun nativeReceiverTcpPort(handle: Long): Int

    external fun nativeReceiverMediaPort(handle: Long): Int

    external fun nativeReceiverHasActiveClient(handle: Long): Boolean

    external fun nativeReceiverSetSlotCallbacks(handle: Long, callback: SlotCallback?)

    external fun nativeReceiverStop(handle: Long)
}
