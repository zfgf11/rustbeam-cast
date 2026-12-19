package com.vectorbeam.receiver

import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.net.Inet4Address
import java.net.NetworkInterface
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Main TV activity showing the Vectorbeam pairing screen (QR code, 6-digit PIN, device name,
 * and connection status) and automatically switching to a full-screen aspect-fit [SurfaceView]
 * when encoded video frames arrive.
 */
class MainActivity : AppCompatActivity(), SurfaceHolder.Callback {

    private lateinit var rootContainer: FrameLayout
    private lateinit var surfaceView: SurfaceView
    private lateinit var pairingOverlay: LinearLayout
    private lateinit var qrImageView: ImageView
    private lateinit var pinTextView: TextView
    private lateinit var deviceNameTextView: TextView
    private lateinit var statusTextView: TextView

    private lateinit var videoDecoder: VideoDecoder
    private lateinit var audioPlayback: AudioPlayback
    private lateinit var discoveryAdvertiser: DiscoveryAdvertiser

    private var receiverHandle: Long = 0L
    private var videoWidth: Int = 1920
    private var videoHeight: Int = 1080
    private var isStreaming: Boolean = false
    private var licensesDialog: AlertDialog? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        enableImmersiveFullscreen()

        buildUi()

        audioPlayback = AudioPlayback()
        discoveryAdvertiser = DiscoveryAdvertiser(this)
        videoDecoder = VideoDecoder { width, height ->
            runOnUiThread {
                videoWidth = width
                videoHeight = height
                updateSurfaceAspectFit()
            }
        }

        surfaceView.holder.addCallback(this)
        rootContainer.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
            updateSurfaceAspectFit()
        }

        startReceiver()
    }

    override fun onDestroy() {
        super.onDestroy()
        if (::discoveryAdvertiser.isInitialized) {
            discoveryAdvertiser.stop()
        }
        val handle = receiverHandle
        receiverHandle = 0L
        if (handle != 0L && NativeBridge.isLoaded) {
            NativeBridge.nativeReceiverStop(handle)
        }
        if (::videoDecoder.isInitialized) {
            videoDecoder.release()
        }
        if (::audioPlayback.isInitialized) {
            audioPlayback.release()
        }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        videoDecoder.setSurface(holder.surface)
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        videoDecoder.setSurface(holder.surface)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        videoDecoder.setSurface(null)
    }

    private fun startReceiver() {
        val deviceName = resolveDeviceName()
        deviceNameTextView.text = deviceName

        if (!NativeBridge.isLoaded) {
            statusTextView.text = "Native library error: ${NativeBridge.loadError ?: "unknown"}"
            statusTextView.setTextColor(ContextCompat.getColor(this, R.color.vb_status_error))
            return
        }

        val hostIp = resolveLocalIpv4Address()
        if (hostIp == null) {
            statusTextView.text = getString(R.string.status_no_network)
            statusTextView.setTextColor(ContextCompat.getColor(this, R.color.vb_status_error))
            return
        }

        val callback = object : NativeBridge.ReceiverCallback {
            override fun onEncodedFrame(data: ByteArray, timestampUs: Long, keyframe: Boolean) {
                if (!isStreaming) {
                    isStreaming = true
                    runOnUiThread {
                        pairingOverlay.visibility = View.GONE
                    }
                }
                videoDecoder.submitFrame(data, timestampUs, keyframe)
            }

            override fun onAudioFrame(pcmData: ByteArray, timestampUs: Long) {
                audioPlayback.enqueue(pcmData)
            }

            override fun onStats(fps: Double, mbps: Double, securityMode: Int) {
                val modeLabel = when (securityMode) {
                    2 -> "PQ-Encrypted"
                    1 -> "Encrypted"
                    else -> "Unencrypted"
                }
                runOnUiThread {
                    statusTextView.text = String.format(
                        "Streaming · %.1f fps · %.2f Mbps · %s",
                        fps,
                        mbps,
                        modeLabel
                    )
                }
            }
        }

        // Bind TCP on standard discovery port 4242, falling back to ephemeral port 0 if busy.
        var handle = NativeBridge.nativeReceiverStart(
            hostIp,
            DiscoveryAdvertiser.DEFAULT_PORT,
            0,
            callback
        )
        if (handle == 0L) {
            handle = NativeBridge.nativeReceiverStart(hostIp, 0, 0, callback)
        }
        if (handle == 0L) {
            statusTextView.text = "Failed to bind receiver sockets on $hostIp"
            statusTextView.setTextColor(ContextCompat.getColor(this, R.color.vb_status_error))
            return
        }

        receiverHandle = handle
        val pairingUri = NativeBridge.nativeReceiverPairingUri(handle).orEmpty()
        val pin = NativeBridge.nativeReceiverPin(handle).orEmpty()
        val tcpPort = NativeBridge.nativeReceiverTcpPort(handle)

        pinTextView.text = formatPin(pin)
        qrImageView.setImageBitmap(QrCodeGenerator.generate(pairingUri, dpToPx(280)))
        statusTextView.text = "${getString(R.string.status_waiting)} ($hostIp:$tcpPort)"
        statusTextView.setTextColor(ContextCompat.getColor(this, R.color.vb_status_ready))

        discoveryAdvertiser.start(
            serviceName = deviceName,
            host = hostIp,
            port = tcpPort,
            pairingUri = pairingUri
        )
    }

    /**
     * Aspect-fit (letterboxing, no cropping) sizing for the full-screen [SurfaceView].
     */
    private fun updateSurfaceAspectFit() {
        val containerW = rootContainer.width
        val containerH = rootContainer.height
        if (containerW <= 0 || containerH <= 0 || videoWidth <= 0 || videoHeight <= 0) return

        val scale = min(
            containerW.toFloat() / videoWidth.toFloat(),
            containerH.toFloat() / videoHeight.toFloat()
        )
        val fittedW = (videoWidth * scale).roundToInt().coerceAtLeast(1)
        val fittedH = (videoHeight * scale).roundToInt().coerceAtLeast(1)

        val params = surfaceView.layoutParams as FrameLayout.LayoutParams
        if (params.width != fittedW || params.height != fittedH) {
            params.width = fittedW
            params.height = fittedH
            params.gravity = Gravity.CENTER
            surfaceView.layoutParams = params
        }
    }

    private fun buildUi() {
        val bgColor = ContextCompat.getColor(this, R.color.vb_background)
        val accentColor = ContextCompat.getColor(this, R.color.vb_accent)
        val primaryText = ContextCompat.getColor(this, R.color.vb_text_primary)
        val secondaryText = ContextCompat.getColor(this, R.color.vb_text_secondary)

        rootContainer = FrameLayout(this).apply {
            setBackgroundColor(bgColor)
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        }

        surfaceView = SurfaceView(this).apply {
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
                Gravity.CENTER
            )
        }
        rootContainer.addView(surfaceView)

        pairingOverlay = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dpToPx(44), dpToPx(40), dpToPx(44), dpToPx(40))
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.CENTER
            )
        }

        val qrBackground = GradientDrawable().apply {
            setColor(0xFFFFFFFF.toInt())
            cornerRadius = dpToPx(16).toFloat()
        }

        qrImageView = ImageView(this).apply {
            background = qrBackground
            setPadding(dpToPx(12), dpToPx(12), dpToPx(12), dpToPx(12))
            scaleType = ImageView.ScaleType.FIT_CENTER
            layoutParams = LinearLayout.LayoutParams(dpToPx(280), dpToPx(280)).apply {
                marginEnd = dpToPx(44)
            }
        }
        pairingOverlay.addView(qrImageView)

        val infoColumn = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(
                dpToPx(420),
                LinearLayout.LayoutParams.WRAP_CONTENT
            )
        }

        val titleView = TextView(this).apply {
            text = getString(R.string.pairing_title)
            setTextColor(primaryText)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 32f)
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
        }
        infoColumn.addView(titleView)

        val subtitleView = TextView(this).apply {
            text = getString(R.string.pairing_subtitle)
            setTextColor(secondaryText)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dpToPx(10)
            }
        }
        infoColumn.addView(subtitleView)

        val pinLabelView = TextView(this).apply {
            text = getString(R.string.pin_label)
            setTextColor(accentColor)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            letterSpacing = 0.15f
            typeface = Typeface.DEFAULT_BOLD
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dpToPx(24)
            }
        }
        infoColumn.addView(pinLabelView)

        pinTextView = TextView(this).apply {
            text = "------"
            setTextColor(primaryText)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 48f)
            typeface = Typeface.MONOSPACE
            letterSpacing = 0.2f
        }
        infoColumn.addView(pinTextView)

        val deviceLabelView = TextView(this).apply {
            text = getString(R.string.device_label)
            setTextColor(secondaryText)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            letterSpacing = 0.15f
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dpToPx(16)
            }
        }
        infoColumn.addView(deviceLabelView)

        deviceNameTextView = TextView(this).apply {
            text = Build.MODEL
            setTextColor(primaryText)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 20f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }
        infoColumn.addView(deviceNameTextView)

        statusTextView = TextView(this).apply {
            text = getString(R.string.status_initializing)
            setTextColor(secondaryText)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dpToPx(16)
            }
        }
        infoColumn.addView(statusTextView)

        pairingOverlay.addView(infoColumn)
        rootContainer.addView(pairingOverlay)

        setContentView(rootContainer)
    }

    private fun enableImmersiveFullscreen() {
        WindowCompat.setDecorFitsSystemWindows(window, false)
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        controller.hide(WindowInsetsCompat.Type.systemBars())
        controller.systemBarsBehavior =
            WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    }

    private fun resolveDeviceName(): String {
        val globalName = try {
            Settings.Global.getString(contentResolver, "device_name")
        } catch (_: Throwable) {
            null
        }
        return globalName?.takeIf { it.isNotBlank() } ?: Build.MODEL ?: "Vectorbeam TV"
    }

    private fun resolveLocalIpv4Address(): String? {
        return try {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return null
            var fallback: String? = null
            while (interfaces.hasMoreElements()) {
                val iface = interfaces.nextElement()
                if (!iface.isUp || iface.isLoopback) continue
                val addrs = iface.inetAddresses
                while (addrs.hasMoreElements()) {
                    val addr = addrs.nextElement()
                    if (addr is Inet4Address && !addr.isLoopbackAddress) {
                        val ip = addr.hostAddress ?: continue
                        if (addr.isSiteLocalAddress) {
                            return ip
                        }
                        if (fallback == null) {
                            fallback = ip
                        }
                    }
                }
            }
            fallback
        } catch (_: Throwable) {
            null
        }
    }

    private fun formatPin(pin: String): String {
        return if (pin.length == 6) {
            "${pin.substring(0, 3)} ${pin.substring(3, 6)}"
        } else {
            pin
        }
    }

    private fun dpToPx(dp: Int): Int {
        return (dp * resources.displayMetrics.density).roundToInt()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (keyCode == KeyEvent.KEYCODE_MENU ||
            keyCode == KeyEvent.KEYCODE_INFO ||
            keyCode == KeyEvent.KEYCODE_SETTINGS
        ) {
            toggleLicensesDialog()
            return true
        }
        return super.onKeyDown(keyCode, event)
    }

    private fun toggleLicensesDialog() {
        val current = licensesDialog
        if (current != null && current.isShowing) {
            current.dismiss()
            licensesDialog = null
            return
        }
        val text = buildString {
            appendLine("RustBeam Cast TV (MIT)")
            appendLine("https://github.com/zfgf11/rustbeam-cast")
            appendLine()
            appendLine("Powered by RustBeam Protocol (MPL-2.0)")
            appendLine("rustbeam, rustbeam-media, rustbeam-net, rustbeam-ctrl")
            appendLine("https://github.com/zfgf11/rustbeam")
            appendLine()
            appendLine("Third-Party Open Source Crates:")
            appendLine("• tokio (MIT)")
            appendLine("• ed25519-dalek, x25519-dalek, curve25519-dalek (BSD-3-Clause)")
            appendLine("• chacha20poly1305, ml-kem (Apache-2.0 OR MIT)")
            appendLine("• hkdf, hmac, sha2, sha3 (MIT OR Apache-2.0)")
            appendLine("• reed-solomon-erasure (MIT)")
            appendLine("• serde, thiserror, zeroize (MIT OR Apache-2.0)")
            appendLine("• mdns-sd (Apache-2.0 OR MIT)")
        }
        licensesDialog = AlertDialog.Builder(this)
            .setTitle("Open Source Licenses")
            .setMessage(text)
            .setPositiveButton("Close") { dialog, _ -> dialog.dismiss() }
            .setOnDismissListener { licensesDialog = null }
            .show()
    }
}
