package com.vectorbeam.receiver

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.util.Log
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.max

/**
 * Low-latency stereo 48 kHz float PCM playback backed by Android [AudioTrack].
 */
class AudioPlayback {

    private val lock = Any()
    private val released = AtomicBoolean(false)
    private var audioTrack: AudioTrack? = null

    fun start() {
        synchronized(lock) {
            if (released.get() || audioTrack != null) return

            val minBufBytes = AudioTrack.getMinBufferSize(
                SAMPLE_RATE_HZ,
                CHANNEL_MASK,
                ENCODING
            )
            val targetBufBytes = max(minBufBytes * 2, MIN_BUFFER_BYTES)

            val attributes = AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
                .build()

            val format = AudioFormat.Builder()
                .setSampleRate(SAMPLE_RATE_HZ)
                .setChannelMask(CHANNEL_MASK)
                .setEncoding(ENCODING)
                .build()

            val track = AudioTrack.Builder()
                .setAudioAttributes(attributes)
                .setAudioFormat(format)
                .setBufferSizeInBytes(targetBufBytes)
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .build()

            if (track.state != AudioTrack.STATE_INITIALIZED) {
                Log.e(TAG, "AudioTrack failed to initialize (state=${track.state})")
                track.release()
                return
            }

            track.play()
            audioTrack = track
            Log.i(TAG, "AudioTrack started: ${SAMPLE_RATE_HZ}Hz stereo float, buf=${targetBufBytes}B")
        }
    }

    /**
     * Enqueues interleaved little-endian 32-bit float stereo PCM samples.
     */
    fun enqueue(pcmBytes: ByteArray) {
        if (released.get() || pcmBytes.isEmpty()) return
        val track = synchronized(lock) {
            if (released.get()) return
            if (audioTrack == null) {
                start()
            }
            audioTrack
        } ?: return

        val written = track.write(pcmBytes, 0, pcmBytes.size, AudioTrack.WRITE_NON_BLOCKING)
        if (written < 0) {
            Log.w(TAG, "AudioTrack.write returned error=$written")
        }
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        synchronized(lock) {
            audioTrack?.let { track ->
                try {
                    track.pause()
                    track.flush()
                } catch (_: Throwable) {
                }
                track.release()
            }
            audioTrack = null
        }
    }

    companion object {
        private const val TAG = "AudioPlayback"
        const val SAMPLE_RATE_HZ = 48_000
        const val CHANNEL_MASK = AudioFormat.CHANNEL_OUT_STEREO
        const val ENCODING = AudioFormat.ENCODING_PCM_FLOAT
        // ~40ms of 48kHz * 2ch * 4 bytes/sample
        private const val MIN_BUFFER_BYTES = (SAMPLE_RATE_HZ / 25) * 2 * 4
    }
}
