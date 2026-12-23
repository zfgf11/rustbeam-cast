package me.rustbeam.cast.receiver

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.util.Log
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.ArrayDeque
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.max

/**
 * Jitter-buffered stereo 48 kHz float PCM playback backed by Android [AudioTrack].
 */
class AudioPlayback {

    private val lock = Object()
    private val released = AtomicBoolean(false)
    private val queue = ArrayDeque<FloatArray>()
    private var queuedSamples = 0
    private var audioTrack: AudioTrack? = null
    private var writerThread: Thread? = null

    fun start() {
        synchronized(lock) {
            if (released.get() || writerThread != null) return

            val minBufBytes = AudioTrack.getMinBufferSize(
                SAMPLE_RATE_HZ,
                CHANNEL_MASK,
                ENCODING
            )
            val targetBufBytes = max(minBufBytes * 4, TARGET_BUFFER_BYTES)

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
                .build()

            if (track.state != AudioTrack.STATE_INITIALIZED) {
                Log.e(TAG, "AudioTrack failed to initialize (state=${track.state})")
                track.release()
                return
            }

            audioTrack = track
            val thread = Thread(::drainLoop, "vb-audio-playback").apply {
                priority = Thread.MAX_PRIORITY
                isDaemon = true
                start()
            }
            writerThread = thread
            Log.i(TAG, "AudioTrack started: ${SAMPLE_RATE_HZ}Hz stereo float, buf=${targetBufBytes}B")
        }
    }

    /**
     * Enqueues interleaved little-endian 32-bit float stereo PCM samples.
     */
    fun enqueue(pcmBytes: ByteArray) {
        if (released.get() || pcmBytes.size < 4) return
        val sampleCount = pcmBytes.size / 4
        val floats = FloatArray(sampleCount)
        ByteBuffer.wrap(pcmBytes, 0, sampleCount * 4)
            .order(ByteOrder.LITTLE_ENDIAN)
            .asFloatBuffer()
            .get(floats, 0, sampleCount)

        synchronized(lock) {
            if (released.get()) return
            if (writerThread == null) {
                start()
                if (writerThread == null) return
            }
            while (queuedSamples + sampleCount > MAX_QUEUED_SAMPLES && queue.isNotEmpty()) {
                val dropped = queue.removeFirst()
                queuedSamples -= dropped.size
            }
            queue.addLast(floats)
            queuedSamples += sampleCount
            lock.notifyAll()
        }
    }

    private fun drainLoop() {
        var startedPlayback = false
        while (!released.get()) {
            var nextChunk: FloatArray? = null
            var nextTrack: AudioTrack? = null
            synchronized(lock) {
                while (!released.get() && queue.isEmpty()) {
                    try {
                        lock.wait(500L)
                    } catch (_: InterruptedException) {
                        if (released.get()) return
                    }
                }
                if (released.get()) return
                if (!startedPlayback && queuedSamples < PREBUFFER_SAMPLES) {
                    try {
                        lock.wait(40L)
                    } catch (_: InterruptedException) {
                        if (released.get()) return
                    }
                }
                if (!released.get() && queue.isNotEmpty()) {
                    nextTrack = audioTrack
                    nextChunk = queue.removeFirst()
                    queuedSamples -= nextChunk!!.size
                }
            }
            val chunk = nextChunk ?: continue
            val track = nextTrack ?: return

            try {
                if (!startedPlayback || track.playState != AudioTrack.PLAYSTATE_PLAYING) {
                    track.play()
                    startedPlayback = true
                }
                var offset = 0
                while (offset < chunk.size && !released.get()) {
                    val written = track.write(
                        chunk,
                        offset,
                        chunk.size - offset,
                        AudioTrack.WRITE_BLOCKING
                    )
                    if (written < 0) {
                        Log.w(TAG, "AudioTrack.write returned error=$written")
                        break
                    }
                    offset += written
                }
            } catch (t: Throwable) {
                if (!released.get()) {
                    Log.w(TAG, "AudioTrack playback error: ${t.message}")
                }
                return
            }
        }
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        val threadToJoin: Thread?
        synchronized(lock) {
            queue.clear()
            queuedSamples = 0
            threadToJoin = writerThread
            writerThread = null
            audioTrack?.let { track ->
                try {
                    track.pause()
                    track.flush()
                } catch (_: Throwable) {
                }
            }
            lock.notifyAll()
        }
        try {
            threadToJoin?.join(250L)
        } catch (_: InterruptedException) {
        }
        synchronized(lock) {
            audioTrack?.let { track ->
                try {
                    track.release()
                } catch (_: Throwable) {
                }
            }
            audioTrack = null
        }
    }

    companion object {
        private const val TAG = "AudioPlayback"
        const val SAMPLE_RATE_HZ = 48_000
        const val CHANNEL_MASK = AudioFormat.CHANNEL_OUT_STEREO
        const val ENCODING = AudioFormat.ENCODING_PCM_FLOAT
        private const val CHANNELS = 2
        private const val TARGET_BUFFER_BYTES = (SAMPLE_RATE_HZ / 5) * CHANNELS * 4
        private const val PREBUFFER_SAMPLES = (SAMPLE_RATE_HZ * 80 / 1000) * CHANNELS
        private const val MAX_QUEUED_SAMPLES = (SAMPLE_RATE_HZ * 320 / 1000) * CHANNELS
    }
}
