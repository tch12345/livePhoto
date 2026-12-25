import Darwin
import Foundation

// MARK: - Protocol

/// Contract for discovering active local IPv4 addresses on Wi-Fi or Personal Hotspot interfaces.
protocol NetworkEndpointDiscovering: Sendable {
    func availableIPv4Endpoints() -> [NetworkEndpointInfo]
}

// MARK: - Darwin `getifaddrs` Implementation

/// Enumerates active IPv4 local network interfaces via POSIX `getifaddrs`.
///
/// Orders results by reliability for direct device transfers:
/// 1. Wi-Fi (`en0`)
/// 2. iPhone Personal Hotspot (`bridge100` / `bridge*`)
/// 3. Other Ethernet / USB interfaces (`en*`)
struct NetworkInterfaces: NetworkEndpointDiscovering {
    func availableIPv4Endpoints() -> [NetworkEndpointInfo] {
        Self.availableIPv4Endpoints()
    }

    static func availableIPv4Endpoints() -> [NetworkEndpointInfo] {
        var ifaddr: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&ifaddr) == 0, let firstAddr = ifaddr else {
            return []
        }
        defer { freeifaddrs(firstAddr) }

        var wifiEndpoints: [NetworkEndpointInfo] = []
        var hotspotEndpoints: [NetworkEndpointInfo] = []
        var otherEndpoints: [NetworkEndpointInfo] = []

        var cursor: UnsafeMutablePointer<ifaddrs>? = firstAddr
        while let current = cursor {
            defer { cursor = current.pointee.ifa_next }

            let flags = Int32(current.pointee.ifa_flags)
            guard (flags & IFF_UP) != 0,
                  (flags & IFF_LOOPBACK) == 0,
                  let addr = current.pointee.ifa_addr,
                  addr.pointee.sa_family == UInt8(AF_INET) else {
                continue
            }

            let name = String(cString: current.pointee.ifa_name)
            var hostname = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            let result = getnameinfo(
                addr,
                socklen_t(addr.pointee.sa_len),
                &hostname,
                socklen_t(hostname.count),
                nil,
                0,
                NI_NUMERICHOST
            )
            guard result == 0 else { continue }
            let ip = String(cString: hostname)
            guard !ip.isEmpty, !ip.hasPrefix("127."), !ip.hasPrefix("169.254.") else {
                continue
            }

            if name == "en0" {
                wifiEndpoints.append(NetworkEndpointInfo(ip: ip, interfaceName: name, isHotspot: false))
            } else if name == "bridge100" || name.hasPrefix("bridge") {
                hotspotEndpoints.append(NetworkEndpointInfo(ip: ip, interfaceName: name, isHotspot: true))
            } else if name.hasPrefix("en") {
                otherEndpoints.append(NetworkEndpointInfo(ip: ip, interfaceName: name, isHotspot: false))
            }
        }

        return wifiEndpoints + hotspotEndpoints + otherEndpoints
    }
}
