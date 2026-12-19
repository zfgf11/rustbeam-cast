package com.vectorbeam.receiver

import android.media.MediaCodec
import android.media.MediaFormat
import android.util.Log
import android.view.Surface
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
    private var currentWidth = DEFAULT_WIDTH
    private var currentHeight = DEFAULT_HEIGHT

    fun setSurface(newSurface: Surface?) {
        synchronized(lock) {
            if (surface === newSurface) return
            releaseCodecLocked()
            surface = newSurface
        }
    }

    fun submitFrame(data: ByteArray, timestampUs: Long, keyframe: Boolean) {
        if (released.get() || data.isEmpty()) return

        synchronized(lock) {
            if (released.get()) return
            val targetSurface = surface ?: return
            if (!targetSurface.isValid) return

            val detectedMime = detectMimeTypeFromAnnexB(data)
            if (codec == null) {
                val mime = detectedMime ?: if (keyframe) MediaFormat.MIMETYPE_VIDEO_AVC else return
                if (!configureCodecLocked(mime, targetSurface)) return
            } else if (detectedMime != null && detectedMime != activeMimeType) {
                Log.i(TAG, "Codec switched from $activeMimeType to $detectedMime; reconfiguring")
                releaseCodecLocked()
                if (!configureCodecLocked(detectedMime, targetSurface)) return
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
                Log.e(TAG, "MediaCodec error (recoverable=${e.isRecoverable}): ${e.diagnosticInfo}", e)
                releaseCodecLocked()
            } catch (t: Throwable) {
                Log.e(TAG, "Unexpected decoder error", t)
                releaseCodecLocked()
            }
        }
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        synchronized(lock) {
            releaseCodecLocked()
            surface = null
        }
    }

    private fun configureCodecLocked(mimeType: String, targetSurface: Surface): Boolean {
        return try {
            val format = MediaFormat.createVideoFormat(mimeType, currentWidth, currentHeight)
            // Hint low-latency decoding on API 30+ devices when supported
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R) {
                format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            }
            val mediaCodec = MediaCodec.createDecoderByType(mimeType)
            mediaCodec.configure(format, targetSurface, null, 0)
            mediaCodec.start()
            codec = mediaCodec
            activeMimeType = mimeType
            Log.i(TAG, "Configured MediaCodec for $mimeType (${currentWidth}x${currentHeight})")
            true
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to configure MediaCodec for $mimeType", t)
            releaseCodecLocked()
            false
        }
    }

    private fun drainOutputLocked(mediaCodec: MediaCodec) {
        val bufferInfo = MediaCodec.BufferInfo()
        while (true) {
            val outIndex = mediaCodec.dequeueOutputBuffer(bufferInfo, 0)
            when {
                outIndex >= 0 -> {
                    val render = bufferInfo.size > 0
                    mediaCodec.releaseOutputBuffer(outIndex, render)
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
        private const val INPUT_TIMEOUT_US = 10_000L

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
