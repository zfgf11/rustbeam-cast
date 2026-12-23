package me.rustbeam.cast.receiver

import android.media.MediaCodec
import android.media.MediaCodecList
import android.media.MediaFormat
import android.util.Log
import android.view.Surface
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Hardware-accelerated zero-copy Annex-B video decoder rendering directly to a [Surface].
 *
 * Automatically detects H.265/HEVC (`video/hevc`) vs H.264/AVC (`video/avc`) from
 * incoming Annex-B NAL unit headers.
 */
class VideoDecoder(
    private val onVideoSizeChanged: (width: Int, height: Int) -> Unit
) {
    private val lock = Any()
    private val released = AtomicBoolean(false)

    private var surface: Surface? = null
    private var codec: MediaCodec? = null
    private var activeMimeType: String? = null
    private var activeCodecName: String? = null
    private var lastCsd: ByteArray? = null
    private var lastCsdMimeType: String? = null
    private var pendingKeyframeData: ByteArray? = null
    private var pendingKeyframeTimestampUs: Long = 0L
    private var fallbackToSoftware = false
    private val failedCodecNames = mutableSetOf<String>()
    private var currentWidth = DEFAULT_WIDTH
    private var currentHeight = DEFAULT_HEIGHT

    fun setSurface(newSurface: Surface?) {
        synchronized(lock) {
            if (surface === newSurface) return
            releaseCodecLocked()
            failedCodecNames.clear()
            fallbackToSoftware = false
            surface = newSurface
            val pending = pendingKeyframeData
            if (newSurface != null && newSurface.isValid && pending != null) {
                pendingKeyframeData = null
                submitFrameLocked(pending, pendingKeyframeTimestampUs, true, newSurface)
            }
        }
    }

    fun submitFrame(data: ByteArray, timestampUs: Long, keyframe: Boolean) {
        if (released.get() || data.isEmpty()) return

        synchronized(lock) {
            if (released.get()) return

            val detectedMime = detectMimeTypeFromAnnexB(data)
            if (codec != null && detectedMime != null && detectedMime != activeMimeType) {
                Log.i(TAG, "Codec switched from $activeMimeType to $detectedMime; reconfiguring")
                releaseCodecLocked()
                failedCodecNames.clear()
                fallbackToSoftware = false
                lastCsd = null
                lastCsdMimeType = null
            }

            val currentMime = detectedMime ?: activeMimeType ?: lastCsdMimeType
            var extractedCsd = ByteArray(0)
            if (currentMime != null) {
                extractedCsd = extractCodecConfig(data, currentMime)
                if (extractedCsd.isNotEmpty()) {
                    lastCsd = extractedCsd
                    lastCsdMimeType = currentMime
                }
            }

            val targetSurface = surface
            if (targetSurface == null || !targetSurface.isValid) {
                if (keyframe || extractedCsd.isNotEmpty()) {
                    pendingKeyframeData = data.copyOf()
                    pendingKeyframeTimestampUs = timestampUs
                }
                return
            }

            submitFrameLocked(data, timestampUs, keyframe, targetSurface, detectedMime)
        }
    }

    private fun submitFrameLocked(
        data: ByteArray,
        timestampUs: Long,
        keyframe: Boolean,
        targetSurface: Surface,
        detectedMime: String? = detectMimeTypeFromAnnexB(data)
    ) {
        if (codec == null) {
            val mime = detectedMime ?: lastCsdMimeType ?: return
            val csdBytes = if (lastCsdMimeType == mime) lastCsd else null
            if (csdBytes == null || csdBytes.isEmpty()) {
                return
            }
            if (!configureCodecLocked(mime, targetSurface, csdBytes)) return
        }

        val mediaCodec = codec ?: return
        try {
            val inputIndex = mediaCodec.dequeueInputBuffer(INPUT_TIMEOUT_US)
            if (inputIndex >= 0) {
                val inputBuffer = mediaCodec.getInputBuffer(inputIndex)
                if (inputBuffer != null) {
                    inputBuffer.clear()
                    if (data.size <= inputBuffer.capacity()) {
                        inputBuffer.put(data)
                        val flags = if (keyframe) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                        mediaCodec.queueInputBuffer(inputIndex, 0, data.size, timestampUs, flags)
                    } else {
                        Log.w(TAG, "Frame size ${data.size} exceeds MediaCodec input capacity ${inputBuffer.capacity()}")
                        mediaCodec.queueInputBuffer(inputIndex, 0, 0, timestampUs, 0)
                    }
                }
            }
            drainOutputLocked(mediaCodec)
        } catch (e: MediaCodec.CodecException) {
            Log.e(TAG, "MediaCodec error on $activeCodecName (recoverable=${e.isRecoverable}): ${e.diagnosticInfo}", e)
            activeCodecName?.let { failedCodecNames.add(it) }
            fallbackToSoftware = true
            releaseCodecLocked()
        } catch (e: IllegalStateException) {
            Log.e(TAG, "MediaCodec illegal state on $activeCodecName", e)
            activeCodecName?.let { failedCodecNames.add(it) }
            fallbackToSoftware = true
            releaseCodecLocked()
        } catch (t: Throwable) {
            Log.e(TAG, "Unexpected decoder error on $activeCodecName", t)
            activeCodecName?.let { failedCodecNames.add(it) }
            releaseCodecLocked()
        }
    }

    fun reset() {
        synchronized(lock) {
            releaseCodecLocked()
            lastCsd = null
            lastCsdMimeType = null
            pendingKeyframeData = null
            pendingKeyframeTimestampUs = 0L
            failedCodecNames.clear()
            fallbackToSoftware = false
        }
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        synchronized(lock) {
            releaseCodecLocked()
            lastCsd = null
            lastCsdMimeType = null
            pendingKeyframeData = null
            pendingKeyframeTimestampUs = 0L
            failedCodecNames.clear()
            fallbackToSoftware = false
            surface = null
        }
    }

    private fun configureCodecLocked(mimeType: String, targetSurface: Surface, csdBytes: ByteArray): Boolean {
        var mediaCodec: MediaCodec? = null
        var codecName: String? = null
        return try {
            val format = MediaFormat.createVideoFormat(mimeType, currentWidth, currentHeight)
            if (csdBytes.isNotEmpty()) {
                format.setByteBuffer("csd-0", ByteBuffer.wrap(csdBytes))
            }
            format.setInteger(MediaFormat.KEY_MAX_WIDTH, MAX_VIDEO_WIDTH)
            format.setInteger(MediaFormat.KEY_MAX_HEIGHT, MAX_VIDEO_HEIGHT)
            // Hint low-latency decoding on API 30+ devices when supported
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R) {
                format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            }

            if (!fallbackToSoftware) {
                val primary = MediaCodec.createDecoderByType(mimeType)
                if (primary.name in failedCodecNames) {
                    try {
                        primary.release()
                    } catch (_: Throwable) {
                    }
                    fallbackToSoftware = true
                } else {
                    mediaCodec = primary
                    codecName = primary.name
                }
            }

            if (mediaCodec == null) {
                val fallbackName = findFallbackDecoderName(mimeType)
                if (fallbackName == null) {
                    Log.w(TAG, "No remaining fallback decoder for $mimeType (failed=$failedCodecNames)")
                    return false
                }
                val fallback = MediaCodec.createByCodecName(fallbackName)
                mediaCodec = fallback
                codecName = fallback.name
            }

            if (!fallbackToSoftware && android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.M) {
                format.setInteger(MediaFormat.KEY_PRIORITY, 0)
                format.setInteger(MediaFormat.KEY_OPERATING_RATE, 120)
            }
            Log.i(TAG, "Using decoder $codecName for $mimeType (fallback=$fallbackToSoftware, csd=${csdBytes.size}B)")
            mediaCodec.configure(format, targetSurface, null, 0)
            mediaCodec.start()
            codec = mediaCodec
            activeMimeType = mimeType
            activeCodecName = codecName
            Log.i(TAG, "Configured MediaCodec $codecName for $mimeType (${currentWidth}x${currentHeight})")
            true
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to configure MediaCodec $codecName for $mimeType", t)
            codecName?.let { failedCodecNames.add(it) }
            fallbackToSoftware = true
            try {
                mediaCodec?.stop()
            } catch (_: Throwable) {
            }
            try {
                mediaCodec?.release()
            } catch (_: Throwable) {
            }
            releaseCodecLocked()
            false
        }
    }

    private fun findFallbackDecoderName(mimeType: String): String? {
        val codecInfos = try {
            MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to enumerate MediaCodecList", t)
            return null
        }

        var firstAlternate: String? = null
        for (info in codecInfos) {
            if (info.isEncoder) continue
            if (info.name in failedCodecNames) continue
            val supportsMime = info.supportedTypes.any { it.equals(mimeType, ignoreCase = true) }
            if (!supportsMime) continue

            if (info.name.startsWith("c2.android.") || info.name.startsWith("OMX.google.")) {
                return info.name
            }
            if (firstAlternate == null) {
                firstAlternate = info.name
            }
        }
        return firstAlternate
    }

    private fun drainOutputLocked(mediaCodec: MediaCodec) {
        val bufferInfo = MediaCodec.BufferInfo()
        var latestOutIndex = -1
        while (true) {
            val outIndex = mediaCodec.dequeueOutputBuffer(bufferInfo, 0)
            when {
                outIndex >= 0 -> {
                    if (bufferInfo.size > 0) {
                        if (latestOutIndex >= 0) {
                            mediaCodec.releaseOutputBuffer(latestOutIndex, false)
                        }
                        latestOutIndex = outIndex
                    } else {
                        mediaCodec.releaseOutputBuffer(outIndex, false)
                    }
                }
                outIndex == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                    val format = mediaCodec.outputFormat
                    val width = extractDisplayWidth(format)
                    val height = extractDisplayHeight(format)
                    if (width > 0 && height > 0 && (width != currentWidth || height != currentHeight)) {
                        currentWidth = width
                        currentHeight = height
                        Log.i(TAG, "Output video size changed: ${width}x${height}")
                        onVideoSizeChanged(width, height)
                    }
                }
                outIndex == MediaCodec.INFO_TRY_AGAIN_LATER -> break
                else -> break
            }
        }
        if (latestOutIndex >= 0) {
            mediaCodec.releaseOutputBuffer(latestOutIndex, true)
        }
    }

    private fun extractDisplayWidth(format: MediaFormat): Int {
        if (format.containsKey("crop-right") && format.containsKey("crop-left")) {
            return format.getInteger("crop-right") - format.getInteger("crop-left") + 1
        }
        return if (format.containsKey(MediaFormat.KEY_WIDTH)) {
            format.getInteger(MediaFormat.KEY_WIDTH)
        } else {
            0
        }
    }

    private fun extractDisplayHeight(format: MediaFormat): Int {
        if (format.containsKey("crop-bottom") && format.containsKey("crop-top")) {
            return format.getInteger("crop-bottom") - format.getInteger("crop-top") + 1
        }
        return if (format.containsKey(MediaFormat.KEY_HEIGHT)) {
            format.getInteger(MediaFormat.KEY_HEIGHT)
        } else {
            0
        }
    }

    private fun releaseCodecLocked() {
        val mediaCodec = codec ?: return
        codec = null
        activeMimeType = null
        activeCodecName = null
        try {
            mediaCodec.stop()
        } catch (_: Throwable) {
        }
        try {
            mediaCodec.release()
        } catch (_: Throwable) {
        }
    }

    companion object {
        private const val TAG = "VideoDecoder"
        private const val DEFAULT_WIDTH = 1920
        private const val DEFAULT_HEIGHT = 1080
        private const val MAX_VIDEO_WIDTH = 3840
        private const val MAX_VIDEO_HEIGHT = 2160
        private const val INPUT_TIMEOUT_US = 10_000L

        /**
         * Extracts Annex-B codec configuration NAL units (including their start codes)
         * suitable for populating `MediaFormat`'s `csd-0` buffer.
         */
        fun extractCodecConfig(data: ByteArray, mimeType: String): ByteArray {
            val isHevc = mimeType == MediaFormat.MIMETYPE_VIDEO_HEVC
            val isAvc = mimeType == MediaFormat.MIMETYPE_VIDEO_AVC
            if (!isHevc && !isAvc) return ByteArray(0)

            val out = ByteArrayOutputStream()
            val nals = mutableListOf<Triple<Int, Int, Int>>() // (startCodeOffset, startCodeLen, nalOffset)

            var i = 0
            while (i + 2 < data.size) {
                val startCodeLen = when {
                    i + 3 < data.size &&
                        data[i] == 0.toByte() &&
                        data[i + 1] == 0.toByte() &&
                        data[i + 2] == 0.toByte() &&
                        data[i + 3] == 1.toByte() -> 4
                    data[i] == 0.toByte() &&
                        data[i + 1] == 0.toByte() &&
                        data[i + 2] == 1.toByte() -> 3
                    else -> {
                        i++
                        continue
                    }
                }
                val nalOffset = i + startCodeLen
                if (nalOffset < data.size) {
                    nals.add(Triple(i, startCodeLen, nalOffset))
                }
                i = nalOffset
            }

            for (idx in nals.indices) {
                val (startOffset, _, nalOffset) = nals[idx]
                val endOffset = if (idx + 1 < nals.size) nals[idx + 1].first else data.size
                if (nalOffset >= endOffset) continue

                val nalHeader = data[nalOffset].toInt() and 0xFF
                val forbiddenZero = (nalHeader ushr 7) and 0x01
                if (forbiddenZero != 0) continue

                val keep = if (isHevc) {
                    val hevcNalType = (nalHeader ushr 1) and 0x3F
                    if (hevcNalType in 32..34 && (nalHeader and 0x01) == 0 && nalOffset + 1 < endOffset) {
                        val byte1 = data[nalOffset + 1].toInt() and 0xFF
                        (byte1 and 0xF8) == 0 && (byte1 and 0x07) >= 1
                    } else {
                        false
                    }
                } else {
                    val avcNalType = nalHeader and 0x1F
                    avcNalType == 7 || avcNalType == 8
                }

                if (keep) {
                    out.write(data, startOffset, endOffset - startOffset)
                }
            }
            return out.toByteArray()
        }

        /**
         * Inspects Annex-B start-code-delimited NAL units to distinguish HEVC from AVC.
         * Returns `null` if no unambiguous parameter set or slice NAL header is found.
         */
        fun detectMimeTypeFromAnnexB(data: ByteArray): String? {
            var i = 0
            val limit = data.size - 4
            while (i <= limit) {
                val startCodeLen = when {
                    data[i] == 0.toByte() && data[i + 1] == 0.toByte() && data[i + 2] == 1.toByte() -> 3
                    i + 4 < data.size &&
                        data[i] == 0.toByte() &&
                        data[i + 1] == 0.toByte() &&
                        data[i + 2] == 0.toByte() &&
                        data[i + 3] == 1.toByte() -> 4
                    else -> {
                        i++
                        continue
                    }
                }

                val nalOffset = i + startCodeLen
                if (nalOffset >= data.size) break
                val nalHeader = data[nalOffset].toInt() and 0xFF
                val forbiddenZero = (nalHeader ushr 7) and 0x01
                if (forbiddenZero == 0) {
                    val hevcNalType = (nalHeader ushr 1) and 0x3F
                    val avcNalType = nalHeader and 0x1F

                    // AVC: SPS=7, PPS=8
                    if (avcNalType == 7 || avcNalType == 8) {
                        return MediaFormat.MIMETYPE_VIDEO_AVC
                    }
                    // HEVC: VPS=32, SPS=33, PPS=34 (verify base-layer 2-byte header)
                    if (hevcNalType in 32..34 && (nalHeader and 0x01) == 0 && nalOffset + 1 < data.size) {
                        val byte1 = data[nalOffset + 1].toInt() and 0xFF
                        if ((byte1 and 0xF8) == 0 && (byte1 and 0x07) >= 1) {
                            return MediaFormat.MIMETYPE_VIDEO_HEVC
                        }
                    }
                }
                i = nalOffset + 1
            }
            return null
        }
    }
}
