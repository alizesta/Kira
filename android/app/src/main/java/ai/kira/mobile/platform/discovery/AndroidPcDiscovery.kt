package ai.kira.mobile.platform.discovery

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import java.net.InetAddress
import java.util.concurrent.atomic.AtomicBoolean

/** A local-network discovery result is untrusted metadata, never an authenticated PC session. */
data class DiscoveredKiraPc(
    val serviceName: String,
    val hostAddress: String,
    val port: Int,
    val protocolVersion: String,
    val tlsSha256Fingerprint: String,
    val pairingRequired: Boolean
)

class AndroidPcDiscovery(context: Context) {
    private val manager = context.applicationContext.getSystemService(NsdManager::class.java)
    private val active = AtomicBoolean(false)
    private val mainHandler = Handler(Looper.getMainLooper())
    private var listener: NsdManager.DiscoveryListener? = null
    private val resolving = HashSet<String>()

    @Synchronized
    fun start(
        onFound: (DiscoveredKiraPc) -> Unit,
        onStatus: (String) -> Unit,
        onLost: (String) -> Unit = {}
    ) {
        if (!active.compareAndSet(false, true)) return
        val nsdManager = manager
        if (nsdManager == null) {
            active.set(false)
            onStatus("سرویس کشف شبکه در این دستگاه موجود نیست.")
            return
        }
        val discovery = object : NsdManager.DiscoveryListener {
            override fun onStartDiscoveryFailed(serviceType: String?, errorCode: Int) {
                stop()
                mainHandler.post { onStatus("شروع کشف رایانه ناموفق بود (کد $errorCode).") }
            }

            override fun onStopDiscoveryFailed(serviceType: String?, errorCode: Int) {
                stop()
                mainHandler.post { onStatus("توقف کشف رایانه ناموفق بود (کد $errorCode).") }
            }

            override fun onDiscoveryStarted(serviceType: String?) {
                mainHandler.post { if (active.get()) onStatus("در حال جست‌وجوی سرویس Kira روی شبکهٔ محلی…") }
            }

            override fun onDiscoveryStopped(serviceType: String?) {
                active.set(false)
                mainHandler.post { onStatus("کشف شبکه متوقف شد.") }
            }

            override fun onServiceFound(serviceInfo: NsdServiceInfo?) {
                if (!active.get()) return
                val candidate = serviceInfo ?: return
                if (candidate.serviceType != SERVICE_TYPE) return
                val key = sanitizeServiceName(candidate.serviceName)
                if (key.isBlank()) return
                synchronized(resolving) {
                    if (resolving.size >= MAX_CONCURRENT_RESOLVES || !resolving.add(key)) return
                }
                nsdManager.resolveService(candidate, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(serviceInfo: NsdServiceInfo?, errorCode: Int) {
                        synchronized(resolving) { resolving.remove(key) }
                    }

                    override fun onServiceResolved(resolved: NsdServiceInfo?) {
                        synchronized(resolving) { resolving.remove(key) }
                        if (!active.get()) return
                        val service = resolved ?: return
                        val host = service.host ?: return
                        val address = host.hostAddress?.takeIf { it.isNotBlank() } ?: return
                        if (!PcDiscoveryAddressPolicy.isAllowed(host)) return
                        if (service.port !in 1..MAX_PORT) return
                        val attributes = service.attributes
                        if (attributes.size > MAX_SERVICE_ATTRIBUTES || attributes.values.any { it.size > MAX_ATTRIBUTE_VALUE_BYTES }) return
                        val protocol = attributes["protocol"]?.toString(Charsets.UTF_8).orEmpty()
                        val pairing = attributes["pairing_required"]?.toString(Charsets.UTF_8)
                            ?.equals("true", ignoreCase = true) == true
                        val fingerprint = attributes["tls_sha256"]?.toString(Charsets.UTF_8).orEmpty()
                        if (protocol != SUPPORTED_PROTOCOL || !pairing ||
                            !PcDiscoveryAddressPolicy.isValidFingerprint(fingerprint)
                        ) return
                        val result = DiscoveredKiraPc(
                            serviceName = sanitizeServiceName(service.serviceName),
                            hostAddress = address,
                            port = service.port,
                            protocolVersion = protocol,
                            tlsSha256Fingerprint = fingerprint.lowercase(),
                            pairingRequired = pairing
                        )
                        if (result.serviceName.isBlank()) return
                        mainHandler.post { if (active.get()) onFound(result) }
                    }
                })
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo?) {
                val name = serviceInfo?.serviceName?.let(::sanitizeServiceName) ?: return
                mainHandler.post { onLost(name) }
            }
        }
        listener = discovery
        try {
            manager.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, discovery)
        } catch (error: RuntimeException) {
            active.set(false)
            listener = null
            mainHandler.post { onStatus(error.message?.filterNot(Char::isISOControl)?.take(120) ?: "کشف شبکه در این دستگاه در دسترس نیست.") }
        }
    }

    @Synchronized
    fun stop() {
        val current = listener ?: return
        listener = null
        active.set(false)
        try {
            manager.stopServiceDiscovery(current)
        } catch (_: IllegalArgumentException) {
            // The platform may already have stopped this listener.
        }
        synchronized(resolving) { resolving.clear() }
    }

    private companion object {
        const val SERVICE_TYPE = "_kira-pc._tcp."
        const val SUPPORTED_PROTOCOL = "1"
        const val MAX_SERVICE_NAME_CHARS = 80
        const val MAX_CONCURRENT_RESOLVES = 16
        const val MAX_SERVICE_ATTRIBUTES = 8
        const val MAX_ATTRIBUTE_VALUE_BYTES = 128
        const val MAX_PORT = 65_535
    }

    private fun sanitizeServiceName(value: String): String =
        value.filter { it.isLetterOrDigit() || it in " ._-" }
            .trim()
            .take(MAX_SERVICE_NAME_CHARS)
}

internal object PcDiscoveryAddressPolicy {
    fun isValidFingerprint(value: String): Boolean = value.matches(Regex("[0-9a-fA-F]{64}"))

    fun isAllowed(address: InetAddress): Boolean =
        !address.isAnyLocalAddress &&
            !address.isLoopbackAddress &&
            !address.isMulticastAddress &&
            (address.isSiteLocalAddress || address.isLinkLocalAddress)
}
