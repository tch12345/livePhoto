package com.livephotostudio.bridge.network

import com.livephotostudio.bridge.domain.LanEndpoint
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.Collections
import java.util.Locale

/**
 * Discovers local Wi-Fi and Hotspot IPv4 endpoints suitable for LAN QR transfers.
 */
object NetworkUtils {

    fun discoverLanEndpoints(): List<LanEndpoint> {
        val interfaces = try {
            Collections.list(NetworkInterface.getNetworkInterfaces())
        } catch (_: Exception) {
            return emptyList()
        }

        val wifi = mutableListOf<LanEndpoint>()
        val hotspot = mutableListOf<LanEndpoint>()
        val other = mutableListOf<LanEndpoint>()
        val seenIps = HashSet<String>()

        for (iface in interfaces) {
            val active = try {
                iface.isUp && !iface.isLoopback && !iface.isVirtual
            } catch (_: Exception) {
                false
            }
            if (!active) continue

            val name = iface.name?.lowercase(Locale.US) ?: continue
            // Skip cellular & VPN tunnel interfaces.
            if (name.startsWith("rmnet") || name.startsWith("ccmni") ||
                name.startsWith("tun") || name.startsWith("ppp") || name.startsWith("dummy")
            ) {
                continue
            }

            val addresses = Collections.list(iface.inetAddresses)
            for (addr in addresses) {
                if (addr !is Inet4Address) continue
                if (addr.isLoopbackAddress || addr.isLinkLocalAddress) continue
                val ip = addr.hostAddress ?: continue
                if (ip.startsWith("127.") || ip.startsWith("169.254.")) continue
                if (!seenIps.add(ip)) continue

                val isHotspotIface = name.startsWith("ap") ||
                    name.startsWith("swlan") ||
                    name.startsWith("softap") ||
                    name.startsWith("rndis") ||
                    name.startsWith("bridge")

                when {
                    name == "wlan0" || (name.startsWith("wlan") && !isHotspotIface) ->
                        wifi.add(LanEndpoint(ip = ip, interfaceName = iface.name, isHotspot = false))

                    isHotspotIface ->
                        hotspot.add(LanEndpoint(ip = ip, interfaceName = iface.name, isHotspot = true))

                    isPrivateIpv4(ip) ->
                        other.add(LanEndpoint(ip = ip, interfaceName = iface.name, isHotspot = false))
                }
            }
        }

        return wifi + hotspot + other
    }

    private fun isPrivateIpv4(ip: String): Boolean {
        if (ip.startsWith("192.168.") || ip.startsWith("10.")) return true
        if (ip.startsWith("172.")) {
            val second = ip.split('.').getOrNull(1)?.toIntOrNull() ?: return false
            return second in 16..31
        }
        return false
    }
}
