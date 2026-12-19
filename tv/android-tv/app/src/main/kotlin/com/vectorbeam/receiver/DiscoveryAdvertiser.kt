package com.vectorbeam.receiver

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.util.Log
import java.net.URLDecoder
import java.nio.charset.StandardCharsets

/**
 * Advertises this receiver on the local network via Android NsdManager (`_vectorbeam._udp.`).
 *
 * Security invariant: the pairing PIN is NEVER included in mDNS TXT records.
 */
class DiscoveryAdvertiser(context: Context) {

    private val nsdManager = context.getSystemService(Context.NSD_SERVICE) as NsdManager
    private var registrationListener: NsdManager.RegistrationListener? = null

    fun start(
        serviceName: String,
        host: String,
        port: Int,
        pairingUri: String
    ) {
        stop()

        val uriBase = stripPinFromUri(pairingUri)
        val publicKey = extractQueryParam(pairingUri, "pk").orEmpty()

        val serviceInfo = NsdServiceInfo().apply {
            this.serviceName = serviceName
            this.serviceType = SERVICE_TYPE
            this.port = port
            setAttribute("uri_base", uriBase)
            if (publicKey.isNotEmpty()) {
                setAttribute("pk", publicKey)
            }
            setAttribute("host", host)
            setAttribute("port", port.toString())
        }

        val listener = object : NsdManager.RegistrationListener {
            override fun onServiceRegistered(info: NsdServiceInfo) {
                Log.i(TAG, "Registered mDNS service: ${info.serviceName} on port $port")
            }

            override fun onRegistrationFailed(info: NsdServiceInfo, errorCode: Int) {
                Log.e(TAG, "mDNS registration failed: errorCode=$errorCode")
            }

            override fun onServiceUnregistered(info: NsdServiceInfo) {
                Log.i(TAG, "Unregistered mDNS service: ${info.serviceName}")
            }

            override fun onUnregistrationFailed(info: NsdServiceInfo, errorCode: Int) {
                Log.w(TAG, "mDNS unregistration failed: errorCode=$errorCode")
            }
        }

        registrationListener = listener
        try {
            nsdManager.registerService(serviceInfo, NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to register NSD service", t)
            registrationListener = null
        }
    }

    fun stop() {
        val listener = registrationListener ?: return
        registrationListener = null
        try {
            nsdManager.unregisterService(listener)
        } catch (t: Throwable) {
            Log.w(TAG, "Ignoring NSD unregister error: ${t.message}")
        }
    }

    companion object {
        private const val TAG = "DiscoveryAdvertiser"
        const val SERVICE_TYPE = "_vectorbeam._udp."
        const val DEFAULT_PORT = 4242
        const val DEFAULT_MEDIA_PORT = 4243

        /**
         * Strips the `pin` query parameter from a `vb://pair?...` URI so it is never
         * broadcast over unauthenticated mDNS TXT records.
         */
        fun stripPinFromUri(uri: String): String {
            val queryIdx = uri.indexOf('?')
            if (queryIdx < 0) return uri
            val prefix = uri.substring(0, queryIdx + 1)
            val query = uri.substring(queryIdx + 1)
            val filtered = query
                .split('&')
                .filter { entry ->
                    val key = entry.substringBefore('=')
                    key.isNotEmpty() && key != "pin"
                }
            return prefix + filtered.joinToString("&")
        }

        fun extractQueryParam(uri: String, paramName: String): String? {
            val queryIdx = uri.indexOf('?')
            if (queryIdx < 0) return null
            val query = uri.substring(queryIdx + 1)
            for (entry in query.split('&')) {
                val eqIdx = entry.indexOf('=')
                if (eqIdx <= 0) continue
                val key = entry.substring(0, eqIdx)
                if (key == paramName) {
                    val rawValue = entry.substring(eqIdx + 1)
                    return URLDecoder.decode(rawValue, StandardCharsets.UTF_8.name())
                }
            }
            return null
        }
    }
}
