@preconcurrency import AVFoundation
import CoreImage
import CoreImage.CIFilterBuiltins
import CoreMedia
import Darwin
import ImageIO
import Network
import Photos
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Companion iOS/iPadOS 16+ bridge app for LivePhoto Studio.
///
/// Supports 4 transfer modes with zero external dependencies:
/// 1. Direct iPhone Live Photo -> Android Motion Photo (no PC, no Android app)
/// 2. Direct Android Motion Photo -> iPhone Live Photo (no PC, no Android app)
/// 3. PC -> iPhone Live Photo (scan LivePhoto Studio QR or `livephotostudio://` deep link)
/// 4. iPhone -> PC unmodified Live Photo pair (scan PC Upload QR)
@main
struct LivePhotoReceiverApp: App {
    @StateObject private var model = ReceiverModel()

    var body: some Scene {
        WindowGroup {
            ReceiverView(model: model)
                .onOpenURL { url in
                    model.handleIncomingURL(url)
                }
        }
    }
}

// MARK: - Models & Errors

private struct TransferManifest: Decodable {
    let version: Int
    let title: String
    let photo_filename: String
    let video_filename: String
    let photo_url: String
    let video_url: String
}

enum BridgeTab: String, CaseIterable, Identifiable {
    case directAndroid
    case pcBridge

    var id: String { rawValue }
}

enum ScanPurpose {
    case receiveFromPC
    case sendToPC
}

enum PickerPurpose {
    case sendToAndroidDirect
    case sendToPC
}

enum DirectServerKind: Sendable {
    case serveToAndroid
    case receiveFromAndroid
}

struct NetworkEndpointInfo: Equatable {
    let ip: String
    let interfaceName: String
    let isHotspot: Bool

    var label: String {
        if isHotspot {
            return "个人热点 / Hotspot (\(interfaceName))"
        }
        return "Wi-Fi (\(interfaceName))"
    }
}

struct ActiveDirectSession {
    let kind: DirectServerKind
    let port: UInt16
    let token: String
    let endpoints: [NetworkEndpointInfo]
    var selectedEndpointIndex: Int
    let filename: String
    var transferCount: Int
    var lastEventText: String

    var currentEndpoint: NetworkEndpointInfo {
        endpoints[min(selectedEndpointIndex, max(0, endpoints.count - 1))]
    }

    var shareURL: String {
        "http://\(currentEndpoint.ip):\(port)/\(token)/"
    }
}

enum CompanionError: LocalizedError {
    case noLocalNetwork
    case invalidJPEG
    case emptyVideo
    case notMotionPhoto
    case invalidMedia(String)
    case exportFailed(String)
    case writeFailed(String)
    case serverFailed(String)

    var errorDescription: String? {
        switch self {
        case .noLocalNetwork:
            return "未检测到可用局域网地址，请连接 Wi-Fi 或开启 iPhone 个人热点后重试。\nNo Wi-Fi or Personal Hotspot IPv4 address detected."
        case .invalidJPEG:
            return "图片不是有效的 JPEG 文件。\nImage is not a valid JPEG."
        case .emptyVideo:
            return "动态照片中的视频数据为空。\nEmbedded video payload is empty."
        case .notMotionPhoto:
            return "该图片不包含安卓动态照片视频（未找到 Motion Photo / MicroVideo 数据）。\nNo Motion Photo video found in this image."
        case .invalidMedia(let detail):
            return "媒体解析失败：\(detail)\nMedia error: \(detail)"
        case .exportFailed(let detail):
            return "视频封装失败：\(detail)\nVideo export failed: \(detail)"
        case .writeFailed(let detail):
            return "文件写入失败：\(detail)\nWrite failed: \(detail)"
        case .serverFailed(let detail):
            return "本地传输服务启动失败：\(detail)\nLocal HTTP server failed: \(detail)"
        }
    }
}

// MARK: - Local Network IPv4 Discovery (Darwin getifaddrs)

private enum LocalNetworkInfo {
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

        // Prefer Wi-Fi (en0), then Personal Hotspot (bridge100), then other Ethernet/USB interfaces.
        return wifiEndpoints + hotspotEndpoints + otherEndpoints
    }
}

// MARK: - QR Code Generator (CoreImage)

private enum QRCodeGenerator {
    private static let context = CIContext()

    static func makeImage(from text: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        guard let cgImage = context.createCGImage(scaled, from: scaled.extent) else { return nil }
        return UIImage(cgImage: cgImage)
    }
}

// MARK: - Pure Swift Android Motion Photo Assembler & Parser

private struct ParsedMotionPhoto {
    let jpegData: Data
    let mp4Data: Data
    let presentationTimestampUs: Int64
}

private enum MotionPhotoCodec {
    private static let xmpHeader: [UInt8] = Array("http://ns.adobe.com/xap/1.0/".utf8) + [0x00]
    private static let ftypBytes: [UInt8] = [0x66, 0x74, 0x79, 0x70] // "ftyp"

    /// Strips any pre-existing XMP APP1 segment while preserving EXIF, injects Google XMP v2 + v1
    /// Motion Photo metadata, and appends the MP4 payload directly after JPEG EOI (`FF D9`).
    static func build(jpegData: Data, mp4Data: Data, keyframeOffsetSec: Double) throws -> Data {
        let jpeg = [UInt8](jpegData)
        guard jpeg.count >= 4, jpeg[0] == 0xFF, jpeg[1] == 0xD8 else {
            throw CompanionError.invalidJPEG
        }
        guard mp4Data.count >= 8 else {
            throw CompanionError.emptyVideo
        }

        let ptsUs: Int64 = (keyframeOffsetSec.isFinite && keyframeOffsetSec >= 0)
            ? Int64((keyframeOffsetSec * 1_000_000.0).rounded())
            : -1
        let videoLen = mp4Data.count

        let xmpXML =
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"LivePhoto Studio\">" +
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">" +
            "<rdf:Description rdf:about=\"\" " +
            "xmlns:GCamera=\"http://ns.google.com/photos/1.0/camera/\" " +
            "xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" " +
            "xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" " +
            "GCamera:MotionPhoto=\"1\" " +
            "GCamera:MotionPhotoVersion=\"1\" " +
            "GCamera:MotionPhotoPresentationTimestampUs=\"\(ptsUs)\" " +
            "GCamera:MicroVideo=\"1\" " +
            "GCamera:MicroVideoVersion=\"1\" " +
            "GCamera:MicroVideoOffset=\"\(videoLen)\" " +
            "GCamera:MicroVideoPresentationTimestampUs=\"\(ptsUs)\">" +
            "<Container:Directory>" +
            "<rdf:Seq>" +
            "<rdf:li rdf:parseType=\"Resource\">" +
            "<Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\" Item:Length=\"0\" Item:Padding=\"0\"/>" +
            "</rdf:li>" +
            "<rdf:li rdf:parseType=\"Resource\">" +
            "<Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"\(videoLen)\" Item:Padding=\"0\"/>" +
            "</rdf:li>" +
            "</rdf:Seq>" +
            "</Container:Directory>" +
            "</rdf:Description>" +
            "</rdf:RDF>" +
            "</x:xmpmeta>"

        let xmpXMLBytes = Array(xmpXML.utf8)
        let payloadLen = xmpHeader.count + xmpXMLBytes.count
        guard payloadLen + 2 <= Int(UInt16.max) else {
            throw CompanionError.writeFailed("XMP metadata segment exceeds JPEG APP1 limit")
        }
        let segmentLen = UInt16(payloadLen + 2)

        let (cleanedJPEG, insertPos) = stripExistingXMPAndFindInsert(jpeg)

        var out = Data()
        out.reserveCapacity(cleanedJPEG.count + 4 + payloadLen + mp4Data.count)
        out.append(contentsOf: cleanedJPEG[0..<insertPos])
        out.append(0xFF)
        out.append(0xE1)
        out.append(UInt8((segmentLen >> 8) & 0xFF))
        out.append(UInt8(segmentLen & 0xFF))
        out.append(contentsOf: xmpHeader)
        out.append(contentsOf: xmpXMLBytes)
        out.append(contentsOf: cleanedJPEG[insertPos..<cleanedJPEG.count])
        out.append(mp4Data)
        return out
    }

    private static func stripExistingXMPAndFindInsert(_ jpeg: [UInt8]) -> ([UInt8], Int) {
        var out: [UInt8] = []
        out.reserveCapacity(jpeg.count)
        out.append(jpeg[0])
        out.append(jpeg[1])

        var pos = 2
        var insertPos: Int?

        while pos + 4 <= jpeg.count && jpeg[pos] == 0xFF {
            let marker = jpeg[pos + 1]
            if marker == 0xDA || marker == 0xD9 {
                break
            }
            let segLen = (Int(jpeg[pos + 2]) << 8) | Int(jpeg[pos + 3])
            let segEnd = pos + 2 + segLen
            if segLen < 2 || segEnd > jpeg.count {
                break
            }

            let bodyStart = pos + 4
            let bodyCount = segEnd - bodyStart
            if marker == 0xE1 && bodyCount >= xmpHeader.count && matchesPrefix(jpeg, at: bodyStart, pattern: xmpHeader) {
                if insertPos == nil {
                    insertPos = out.count
                }
                pos = segEnd
                continue
            }

            if marker != 0xE0 && marker != 0xE1 && insertPos == nil {
                insertPos = out.count
            }
            out.append(contentsOf: jpeg[pos..<segEnd])
            pos = segEnd
        }

        let finalInsert = insertPos ?? out.count
        out.append(contentsOf: jpeg[pos..<jpeg.count])
        return (out, finalInsert)
    }

    /// Splits an Android Motion Photo `.jpg` into its still JPEG and embedded MP4 video.
    /// Supports Google Pixel (XMP v1 MicroVideo + XMP v2 Container:Directory), Samsung, Xiaomi,
    /// OPPO, vivo, and falls back to scanning for JPEG EOI (`FF D9`) followed by an ISO `ftyp` box.
    static func parse(_ data: Data) throws -> ParsedMotionPhoto {
        let bytes = [UInt8](data)
        guard bytes.count >= 16, bytes[0] == 0xFF, bytes[1] == 0xD8 else {
            throw CompanionError.invalidJPEG
        }

        let xmp = extractXMPString(from: bytes)
        let ptsUs = xmp.flatMap { extractPresentationTimestampUs(from: $0) } ?? -1

        // 1. Try XMP declared video lengths first (MicroVideoOffset and Container Item:Length).
        if let xmp {
            var candidateLengths: [Int] = []
            if let mvOffset = extractXMLValue(xmp, key: "GCamera:MicroVideoOffset").flatMap(Int.init), mvOffset > 0 {
                candidateLengths.append(mvOffset)
            }
            if let itemLength = extractMotionPhotoItemLength(from: xmp), itemLength > 0 {
                candidateLengths.append(itemLength)
            }

            for length in candidateLengths {
                guard length >= 16, length < bytes.count else { continue }
                let split = bytes.count - length
                if isValidFtypBox(in: bytes, at: split) {
                    let jpegEnd = trimTrailingBytesToEOI(in: bytes, upperBound: split)
                    return ParsedMotionPhoto(
                        jpegData: Data(bytes[0..<jpegEnd]),
                        mp4Data: Data(bytes[split..<bytes.count]),
                        presentationTimestampUs: ptsUs
                    )
                }
                // Some vendors add a tiny padding gap between EOI and ftyp; scan a narrow window.
                let scanLow = max(4, split - 64)
                let scanHigh = min(bytes.count - 12, split + 64)
                if scanLow <= scanHigh {
                    for offset in scanLow...scanHigh where isValidFtypBox(in: bytes, at: offset) {
                        let jpegEnd = trimTrailingBytesToEOI(in: bytes, upperBound: offset)
                        return ParsedMotionPhoto(
                            jpegData: Data(bytes[0..<jpegEnd]),
                            mp4Data: Data(bytes[offset..<bytes.count]),
                            presentationTimestampUs: ptsUs
                        )
                    }
                }
            }
        }

        // 2. Fallback: scan for an ISO BMFF `ftyp` box located after a JPEG EOI (`FF D9`).
        if let fallbackSplit = findEmbeddedMP4Start(in: bytes) {
            let jpegEnd = trimTrailingBytesToEOI(in: bytes, upperBound: fallbackSplit)
            guard jpegEnd >= 4 else {
                throw CompanionError.notMotionPhoto
            }
            return ParsedMotionPhoto(
                jpegData: Data(bytes[0..<jpegEnd]),
                mp4Data: Data(bytes[fallbackSplit..<bytes.count]),
                presentationTimestampUs: ptsUs
            )
        }

        throw CompanionError.notMotionPhoto
    }

    static func looksLikeISOVideo(_ data: Data) -> Bool {
        guard data.count >= 16 else { return false }
        let header = [UInt8](data.prefix(16))
        return isValidFtypBox(in: header, at: 0, totalLength: data.count)
    }

    private static func extractXMPString(from bytes: [UInt8]) -> String? {
        var pos = 2
        while pos + 4 <= bytes.count && bytes[pos] == 0xFF {
            let marker = bytes[pos + 1]
            if marker == 0xDA || marker == 0xD9 {
                break
            }
            let segLen = (Int(bytes[pos + 2]) << 8) | Int(bytes[pos + 3])
            let segEnd = pos + 2 + segLen
            if segLen < 2 || segEnd > bytes.count {
                break
            }
            let bodyStart = pos + 4
            let bodyCount = segEnd - bodyStart
            if marker == 0xE1 && bodyCount >= xmpHeader.count && matchesPrefix(bytes, at: bodyStart, pattern: xmpHeader) {
                let xmlSlice = bytes[(bodyStart + xmpHeader.count)..<segEnd]
                return String(decoding: xmlSlice, as: UTF8.self)
            }
            pos = segEnd
        }
        return nil
    }

    private static func extractPresentationTimestampUs(from xml: String) -> Int64? {
        for key in [
            "GCamera:MotionPhotoPresentationTimestampUs",
            "Camera:MotionPhotoPresentationTimestampUs",
            "GCamera:MicroVideoPresentationTimestampUs",
        ] {
            if let str = extractXMLValue(xml, key: key), let val = Int64(str) {
                return val
            }
        }
        return nil
    }

    private static func extractMotionPhotoItemLength(from xml: String) -> Int? {
        let markers = [
            "Item:Semantic=\"MotionPhoto\"",
            "Item:Semantic='MotionPhoto'",
            "Item:Mime=\"video/mp4\"",
            "Item:Mime='video/mp4'",
            "Item:Mime=\"video/quicktime\"",
            "<Item:Semantic>MotionPhoto</Item:Semantic>",
            "<Item:Mime>video/mp4</Item:Mime>",
        ]
        for marker in markers {
            guard let markerRange = xml.range(of: marker) else { continue }
            let searchStart = xml.index(markerRange.lowerBound, offsetBy: -220, limitedBy: xml.startIndex) ?? xml.startIndex
            let searchEnd = xml.index(markerRange.upperBound, offsetBy: 260, limitedBy: xml.endIndex) ?? xml.endIndex
            let window = String(xml[searchStart..<searchEnd])
            if let lenStr = extractXMLValue(window, key: "Item:Length"), let len = Int(lenStr), len > 0 {
                return len
            }
        }
        return nil
    }

    private static func extractXMLValue(_ xml: String, key: String) -> String? {
        for quote in ["\"", "'"] {
            let needle = "\(key)=\(quote)"
            if let startRange = xml.range(of: needle) {
                let rest = xml[startRange.upperBound...]
                if let endIdx = rest.firstIndex(of: Character(quote)) {
                    return String(rest[..<endIdx]).trimmingCharacters(in: .whitespacesAndNewlines)
                }
            }
        }
        let openTag = "<\(key)>"
        let closeTag = "</\(key)>"
        if let openRange = xml.range(of: openTag),
           let closeRange = xml.range(of: closeTag, range: openRange.upperBound..<xml.endIndex) {
            return String(xml[openRange.upperBound..<closeRange.lowerBound])
                .trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return nil
    }

    private static func findEmbeddedMP4Start(in bytes: [UInt8]) -> Int? {
        var firstEOI: Int?
        var i = 2
        while i + 1 < bytes.count {
            if bytes[i] == 0xFF && bytes[i + 1] == 0xD9 {
                firstEOI = i + 2
                let windowEnd = min(bytes.count - 12, i + 2 + 128)
                if i + 2 <= windowEnd {
                    for candidate in (i + 2)...windowEnd where isValidFtypBox(in: bytes, at: candidate) {
                        return candidate
                    }
                }
            }
            i += 1
        }
        let startScan = firstEOI ?? 16
        var pos = max(4, startScan)
        while pos + 12 <= bytes.count {
            if bytes[pos + 4] == ftypBytes[0] &&
               bytes[pos + 5] == ftypBytes[1] &&
               bytes[pos + 6] == ftypBytes[2] &&
               bytes[pos + 7] == ftypBytes[3] &&
               isValidFtypBox(in: bytes, at: pos) {
                return pos
            }
            pos += 1
        }
        return nil
    }

    private static func trimTrailingBytesToEOI(in bytes: [UInt8], upperBound: Int) -> Int {
        if upperBound >= 2 && bytes[upperBound - 2] == 0xFF && bytes[upperBound - 1] == 0xD9 {
            return upperBound
        }
        let low = max(2, upperBound - 128)
        var idx = upperBound - 2
        while idx >= low {
            if bytes[idx] == 0xFF && bytes[idx + 1] == 0xD9 {
                return idx + 2
            }
            idx -= 1
        }
        return upperBound
    }

    private static func isValidFtypBox(in bytes: [UInt8], at offset: Int, totalLength: Int? = nil) -> Bool {
        let limit = totalLength ?? bytes.count
        guard offset >= 0, offset + 12 <= bytes.count else { return false }
        guard bytes[offset + 4] == ftypBytes[0],
              bytes[offset + 5] == ftypBytes[1],
              bytes[offset + 6] == ftypBytes[2],
              bytes[offset + 7] == ftypBytes[3] else {
            return false
        }
        let boxSize = (Int(bytes[offset]) << 24)
            | (Int(bytes[offset + 1]) << 16)
            | (Int(bytes[offset + 2]) << 8)
            | Int(bytes[offset + 3])
        return boxSize >= 16 && boxSize <= 512 && offset + boxSize <= limit
    }

    private static func matchesPrefix(_ bytes: [UInt8], at offset: Int, pattern: [UInt8]) -> Bool {
        guard offset + pattern.count <= bytes.count else { return false }
        for idx in 0..<pattern.count where bytes[offset + idx] != pattern[idx] {
            return false
        }
        return true
    }
}

// MARK: - On-Device Media Conversion (iPhone <-> Android)

private struct AndroidMotionBuildResult {
    let outputURL: URL
    let previewImage: UIImage?
    let previewJPEGData: Data
    let filename: String
    let fileSizeBytes: Int
}

private struct ImportedLivePhotoResult {
    let previewImage: UIImage?
    let title: String
    let durationSec: Double
}

private enum OnDeviceConverter {
    private static let livePhotoInfoIdentifier = "mdta/com.apple.quicktime.live-photo-info"
    private static let livePhotoInfoDataType = "com.apple.quicktime.com.apple.quicktime.live-photo-info"
    private static let livePhotoInfoFormatVersion = "446.5.3"
    private static let stillImageTimeIdentifier = "mdta/com.apple.quicktime.still-image-time"
    private static let stillImageTransformIdentifier = "mdta/com.apple.quicktime.live-photo-still-image-transform"

    // MARK: Mode 1: iPhone Live Photo (.HEIC/.JPG + .MOV) -> Android Motion Photo (MVIMG_*.jpg)

    static func convertLivePhotoToAndroidMotionPhoto(
        photoURL: URL,
        movURL: URL,
        outputDir: URL
    ) async throws -> AndroidMotionBuildResult {
        // 1. Convert full-resolution cover image to quality 0.95 JPEG while preserving resolution & EXIF orientation.
        let coverJPEGData = try encodeFullResJPEG(from: photoURL, quality: 0.95)
        let previewJPEGData = makePreviewJPEG(from: photoURL, maxPixelSize: 1200) ?? coverJPEGData
        let previewImage = UIImage(data: previewJPEGData)

        // 2. Determine still-image-time from the paired .MOV (or fall back to midpoint).
        let movAsset = AVURLAsset(url: movURL)
        let duration = (try? await movAsset.load(.duration)) ?? .zero
        let durationSec = CMTimeGetSeconds(duration)
        let safeDuration = durationSec.isFinite && durationSec > 0 ? durationSec : 0
        let stillTimeSec = await extractStillImageTimeSec(from: movAsset) ?? (safeDuration > 0 ? safeDuration * 0.5 : -1)

        // 3. Remux .MOV -> clean ISO .MP4 (stripping Apple-only mdta tracks via AVMutableComposition + Passthrough).
        let mp4URL = outputDir.appendingPathComponent("paired-\(UUID().uuidString).mp4")
        let videoData: Data
        if let remuxed = try? await remuxMovToCleanMP4(movAsset: movAsset, outputURL: mp4URL), remuxed.count >= 16 {
            videoData = remuxed
            try? FileManager.default.removeItem(at: mp4URL)
        } else {
            // Fallback to raw .mov bytes if passthrough MP4 export fails.
            videoData = try Data(contentsOf: movURL)
        }

        // 4. Assemble standard Android Motion Photo (`MVIMG_*.jpg`).
        let motionPhotoData = try MotionPhotoCodec.build(
            jpegData: coverJPEGData,
            mp4Data: videoData,
            keyframeOffsetSec: stillTimeSec
        )

        let timestamp = Int(Date().timeIntervalSince1970)
        let filename = "MVIMG_\(timestamp).jpg"
        let outURL = outputDir.appendingPathComponent(filename)
        try motionPhotoData.write(to: outURL, options: .atomic)

        return AndroidMotionBuildResult(
            outputURL: outURL,
            previewImage: previewImage,
            previewJPEGData: previewJPEGData,
            filename: filename,
            fileSizeBytes: motionPhotoData.count
        )
    }

    private static func encodeFullResJPEG(from sourceURL: URL, quality: CGFloat) throws -> Data {
        guard let source = CGImageSourceCreateWithURL(sourceURL as CFURL, nil) else {
            throw CompanionError.invalidMedia("Could not open cover photo")
        }
        let mutableData = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            mutableData as CFMutableData,
            UTType.jpeg.identifier as CFString,
            1,
            nil
        ) else {
            throw CompanionError.writeFailed("Could not create JPEG encoder")
        }
        let options: [CFString: Any] = [
            kCGImageDestinationLossyCompressionQuality: quality,
        ]
        CGImageDestinationAddImageFromSource(dest, source, 0, options as CFDictionary)
        if CGImageDestinationFinalize(dest), mutableData.length >= 4 {
            return mutableData as Data
        }

        // Fallback: decode CGImage and re-encode while copying EXIF properties.
        guard let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            throw CompanionError.invalidMedia("Could not decode cover image")
        }
        let fallbackData = NSMutableData()
        guard let fallbackDest = CGImageDestinationCreateWithData(
            fallbackData as CFMutableData,
            UTType.jpeg.identifier as CFString,
            1,
            nil
        ) else {
            throw CompanionError.writeFailed("Could not create fallback JPEG encoder")
        }
        var props = (CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [String: Any]) ?? [:]
        props[kCGImageDestinationLossyCompressionQuality as String] = quality
        CGImageDestinationAddImage(fallbackDest, cgImage, props as CFDictionary)
        guard CGImageDestinationFinalize(fallbackDest), fallbackData.length >= 4 else {
            throw CompanionError.writeFailed("Could not finalize JPEG cover photo")
        }
        return fallbackData as Data
    }

    static func makePreviewJPEG(from sourceURL: URL, maxPixelSize: Int) -> Data? {
        guard let source = CGImageSourceCreateWithURL(sourceURL as CFURL, nil) else { return nil }
        return makePreviewJPEG(from: source, maxPixelSize: maxPixelSize)
    }

    static func makePreviewJPEG(from data: Data, maxPixelSize: Int) -> Data? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        return makePreviewJPEG(from: source, maxPixelSize: maxPixelSize)
    }

    private static func makePreviewJPEG(from source: CGImageSource, maxPixelSize: Int) -> Data? {
        let thumbOpts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
        ]
        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOpts as CFDictionary) else {
            return nil
        }
        let mutableData = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            mutableData as CFMutableData,
            UTType.jpeg.identifier as CFString,
            1,
            nil
        ) else {
            return nil
        }
        let opts: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: 0.85]
        CGImageDestinationAddImage(dest, cgImage, opts as CFDictionary)
        guard CGImageDestinationFinalize(dest) else { return nil }
        return mutableData as Data
    }

    private static func extractStillImageTimeSec(from asset: AVURLAsset) async -> Double? {
        guard let metaTracks = try? await asset.loadTracks(withMediaType: .metadata) else {
            return nil
        }
        for track in metaTracks {
            guard let reader = try? AVAssetReader(asset: asset) else { continue }
            let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
            let adaptor = AVAssetReaderOutputMetadataAdaptor(assetReaderTrackOutput: output)
            guard reader.canAdd(output) else { continue }
            reader.add(output)
            guard reader.startReading() else { continue }
            while let group = adaptor.nextTimedMetadataGroup() {
                for item in group.items {
                    let id = item.identifier?.rawValue ?? ""
                    let keyStr = (item.key as? String) ?? ""
                    if id == stillImageTimeIdentifier || keyStr == "com.apple.quicktime.still-image-time" {
                        let sec = CMTimeGetSeconds(group.timeRange.start)
                        if sec.isFinite && sec >= 0 {
                            reader.cancelReading()
                            return sec
                        }
                    }
                }
            }
        }
        return nil
    }

    private static func remuxMovToCleanMP4(movAsset: AVURLAsset, outputURL: URL) async throws -> Data {
        if FileManager.default.fileExists(atPath: outputURL.path) {
            try FileManager.default.removeItem(at: outputURL)
        }

        // Compose ONLY video + audio tracks so Apple-only `mdta` metadata tracks do not block `.mp4` passthrough.
        let composition = AVMutableComposition()
        let assetDuration = try await movAsset.load(.duration)
        guard CMTimeGetSeconds(assetDuration).isFinite, CMTimeGetSeconds(assetDuration) > 0.05 else {
            throw CompanionError.invalidMedia("Live Photo video duration is invalid")
        }
        let fullRange = CMTimeRange(start: .zero, duration: assetDuration)

        let videoTracks = try await movAsset.loadTracks(withMediaType: .video)
        guard let srcVideo = videoTracks.first else {
            throw CompanionError.invalidMedia("No video track in Live Photo")
        }
        let videoTransform = try await srcVideo.load(.preferredTransform)

        guard let compVideo = composition.addMutableTrack(
            withMediaType: .video,
            preferredTrackID: kCMPersistentTrackID_Invalid
        ) else {
            throw CompanionError.exportFailed("Could not create video composition track")
        }
        try compVideo.insertTimeRange(fullRange, of: srcVideo, at: .zero)
        compVideo.preferredTransform = videoTransform

        if let audioTracks = try? await movAsset.loadTracks(withMediaType: .audio),
           let srcAudio = audioTracks.first,
           let compAudio = composition.addMutableTrack(
               withMediaType: .audio,
               preferredTrackID: kCMPersistentTrackID_Invalid
           ) {
            try? compAudio.insertTimeRange(fullRange, of: srcAudio, at: .zero)
        }

        guard let exporter = AVAssetExportSession(asset: composition, presetName: AVAssetExportPresetPassthrough) else {
            throw CompanionError.exportFailed("Passthrough export session unavailable")
        }
        exporter.outputURL = outputURL
        exporter.outputFileType = .mp4
        exporter.shouldOptimizeForNetworkUse = true

        await exporter.export()
        guard exporter.status == .completed else {
            throw CompanionError.exportFailed(exporter.error?.localizedDescription ?? "MP4 export failed")
        }
        let mp4Data = try Data(contentsOf: outputURL)
        guard MotionPhotoCodec.looksLikeISOVideo(mp4Data) else {
            throw CompanionError.exportFailed("Exported MP4 header invalid")
        }
        return mp4Data
    }

    // MARK: Mode 2: Android Motion Photo (.jpg or video) -> Native iPhone Live Photo in Photos

    static func importAndroidUploadAsLivePhoto(
        uploadedFileURL: URL,
        originalFilename: String
    ) async throws -> ImportedLivePhotoResult {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-android-in-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let uploadedData = try Data(contentsOf: uploadedFileURL)
        let assetId = UUID().uuidString.uppercased()

        let inputVideoURL = tempDir.appendingPathComponent("source.mp4")
        let coverOutputURL: URL
        let previewImage: UIImage?
        let presentationTimestampUs: Int64

        if MotionPhotoCodec.looksLikeISOVideo(uploadedData) {
            // Also support direct video uploads from Android Chrome (`video/*`).
            try uploadedData.write(to: inputVideoURL, options: .atomic)
            let asset = AVURLAsset(url: inputVideoURL)
            let duration = try await asset.load(.duration)
            let durationSec = max(0.0, CMTimeGetSeconds(duration))
            let midSec = durationSec.isFinite ? durationSec * 0.5 : 0.0
            presentationTimestampUs = Int64((midSec * 1_000_000.0).rounded())
            let cover = try await writeVideoFrameStillWithAssetId(
                asset: asset,
                timeSec: midSec,
                assetId: assetId,
                outputDir: tempDir
            )
            coverOutputURL = cover
            let thumbData = makePreviewJPEG(from: cover, maxPixelSize: 1200)
            previewImage = thumbData.flatMap(UIImage.init(data:))
        } else {
            // Standard Android Motion Photo `.jpg` (Pixel / Xiaomi / Samsung / OPPO / vivo).
            let parsed = try MotionPhotoCodec.parse(uploadedData)
            presentationTimestampUs = parsed.presentationTimestampUs
            try parsed.mp4Data.write(to: inputVideoURL, options: .atomic)
            coverOutputURL = try writeStillWithAssetId(
                jpegData: parsed.jpegData,
                assetId: assetId,
                outputDir: tempDir
            )
            let thumbData = makePreviewJPEG(from: parsed.jpegData, maxPixelSize: 1200)
            previewImage = thumbData.flatMap(UIImage.init(data:))
        }

        let movOutputURL = tempDir.appendingPathComponent("paired.mov")
        let actualDuration = try await remuxToPairedLivePhotoMov(
            inputVideoURL: inputVideoURL,
            outputMovURL: movOutputURL,
            assetId: assetId,
            presentationTimestampUs: presentationTimestampUs
        )

        let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard auth == .authorized || auth == .limited else {
            throw CompanionError.writeFailed("没有相册写入权限，请在系统设置中允许添加照片 / Photos add permission denied.")
        }

        try await PHPhotoLibrary.shared().performChanges {
            let request = PHAssetCreationRequest.forAsset()
            request.addResource(with: .photo, fileURL: coverOutputURL, options: nil)
            request.addResource(with: .pairedVideo, fileURL: movOutputURL, options: nil)
        }

        let cleanTitle = (originalFilename as NSString).deletingPathExtension
        return ImportedLivePhotoResult(
            previewImage: previewImage,
            title: cleanTitle.isEmpty ? "Android Motion Photo" : cleanTitle,
            durationSec: actualDuration
        )
    }

    private static func writeStillWithAssetId(
        jpegData: Data,
        assetId: String,
        outputDir: URL
    ) throws -> URL {
        guard let source = CGImageSourceCreateWithData(jpegData as CFData, nil) else {
            throw CompanionError.invalidJPEG
        }
        let existingProps = (CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [String: Any]) ?? [:]
        var makerApple = (existingProps[kCGImagePropertyMakerAppleDictionary as String] as? [String: Any]) ?? [:]
        makerApple["17"] = assetId

        let overrideProps: [String: Any] = [
            kCGImagePropertyMakerAppleDictionary as String: makerApple,
            kCGImageDestinationLossyCompressionQuality as String: 0.96,
        ]

        let heicURL = outputDir.appendingPathComponent("cover.heic")
        if let dest = CGImageDestinationCreateWithURL(heicURL as CFURL, UTType.heic.identifier as CFString, 1, nil) {
            CGImageDestinationAddImageFromSource(dest, source, 0, overrideProps as CFDictionary)
            if CGImageDestinationFinalize(dest) {
                return heicURL
            }
        }

        // Fallback to JPEG with Apple MakerNote asset ID.
        let jpgURL = outputDir.appendingPathComponent("cover.jpg")
        guard let dest = CGImageDestinationCreateWithURL(jpgURL as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw CompanionError.writeFailed("Could not create still image destination")
        }
        CGImageDestinationAddImageFromSource(dest, source, 0, overrideProps as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            throw CompanionError.writeFailed("Could not finalize still image")
        }
        return jpgURL
    }

    private static func writeVideoFrameStillWithAssetId(
        asset: AVURLAsset,
        timeSec: Double,
        assetId: String,
        outputDir: URL
    ) async throws -> URL {
        let generator = AVAssetImageGenerator(asset: asset)
        generator.appliesPreferredTrackTransform = true
        generator.requestedTimeToleranceBefore = .zero
        generator.requestedTimeToleranceAfter = .zero
        let targetTime = CMTime(seconds: max(0.0, timeSec), preferredTimescale: 600)
        let cgImage = try await generator.image(at: targetTime).image

        let heicURL = outputDir.appendingPathComponent("cover.heic")
        let props: [CFString: Any] = [
            kCGImageDestinationLossyCompressionQuality: 0.96,
            kCGImagePropertyMakerAppleDictionary: ["17": assetId],
        ]
        if let dest = CGImageDestinationCreateWithURL(heicURL as CFURL, UTType.heic.identifier as CFString, 1, nil) {
            CGImageDestinationAddImage(dest, cgImage, props as CFDictionary)
            if CGImageDestinationFinalize(dest) {
                return heicURL
            }
        }
        let jpgURL = outputDir.appendingPathComponent("cover.jpg")
        guard let dest = CGImageDestinationCreateWithURL(jpgURL as CFURL, UTType.jpeg.identifier as CFString, 1, nil) else {
            throw CompanionError.writeFailed("Could not create cover still")
        }
        CGImageDestinationAddImage(dest, cgImage, props as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            throw CompanionError.writeFailed("Could not finalize cover still")
        }
        return jpgURL
    }

    /// Losslessly remuxes an Android Motion Photo `.mp4` into an Apple QuickTime `.mov` with:
    /// 1. Top-level `com.apple.quicktime.content.identifier` = `assetId`
    /// 2. `mdta/com.apple.quicktime.still-image-time` + `live-photo-still-image-transform`
    /// 3. Per-frame `mdta/com.apple.quicktime.live-photo-info` (Lock Screen wallpaper compatible)
    private static func remuxToPairedLivePhotoMov(
        inputVideoURL: URL,
        outputMovURL: URL,
        assetId: String,
        presentationTimestampUs: Int64
    ) async throws -> Double {
        let asset = AVURLAsset(url: inputVideoURL)
        let duration = try await asset.load(.duration)
        let durationSec = CMTimeGetSeconds(duration)
        guard durationSec.isFinite && durationSec > 0.05 else {
            throw CompanionError.invalidMedia("Embedded video duration is too short")
        }

        let videoTracks = try await asset.loadTracks(withMediaType: .video)
        guard let videoTrack = videoTracks.first else {
            throw CompanionError.invalidMedia("No video track found in Motion Photo")
        }
        let audioTracks = (try? await asset.loadTracks(withMediaType: .audio)) ?? []
        let audioTrack = audioTracks.first

        let (preferredTransform, naturalSize, nominalFrameRate, videoFormatDescs) = try await videoTrack.load(
            .preferredTransform,
            .naturalSize,
            .nominalFrameRate,
            .formatDescriptions
        )
        let audioFormatDescs: [CMFormatDescription]
        if let audioTrack {
            audioFormatDescs = (try? await audioTrack.load(.formatDescriptions)) ?? []
        } else {
            audioFormatDescs = []
        }

        let timeRange = CMTimeRange(start: .zero, duration: duration)

        let stillSec: Double
        if presentationTimestampUs >= 0 {
            let requested = Double(presentationTimestampUs) / 1_000_000.0
            stillSec = max(0.0, min(requested, max(0.0, durationSec - 0.05)))
        } else {
            stillSec = durationSec * 0.5
        }

        return try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let frames = (try? collectFrameTimes(of: videoTrack, in: asset, timeRange: timeRange)) ?? []
                    let dur = try performRemuxBlocking(
                        asset: asset,
                        videoTrack: videoTrack,
                        audioTrack: audioTrack,
                        preferredTransform: preferredTransform,
                        naturalSize: naturalSize,
                        nominalFrameRate: nominalFrameRate,
                        videoFormatDesc: videoFormatDescs.first,
                        audioFormatDesc: audioFormatDescs.first,
                        timeRange: timeRange,
                        durationSec: durationSec,
                        stillSec: stillSec,
                        frames: frames,
                        assetId: assetId,
                        outputMovURL: outputMovURL
                    )
                    continuation.resume(returning: dur)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private final class RemuxProgressBox: @unchecked Sendable {
        var framesAppended = 0
        var writeError: Error?
        var videoDone = false
        var audioDone = false
        var infoDone = false
        var nextFrameIdx = 0
    }

    private static func performRemuxBlocking(
        asset: AVURLAsset,
        videoTrack: AVAssetTrack,
        audioTrack: AVAssetTrack?,
        preferredTransform: CGAffineTransform,
        naturalSize: CGSize,
        nominalFrameRate: Float,
        videoFormatDesc: CMFormatDescription?,
        audioFormatDesc: CMFormatDescription?,
        timeRange: CMTimeRange,
        durationSec: Double,
        stillSec: Double,
        frames: [CMTimeRange],
        assetId: String,
        outputMovURL: URL
    ) throws -> Double {
        if FileManager.default.fileExists(atPath: outputMovURL.path) {
            try FileManager.default.removeItem(at: outputMovURL)
        }

        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = timeRange

        let writer = try AVAssetWriter(outputURL: outputMovURL, fileType: .mov)

        // 1. Top-level QuickTime ContentIdentifier
        let idItem = AVMutableMetadataItem()
        idItem.keySpace = .quickTimeMetadata
        idItem.key = "com.apple.quicktime.content.identifier" as NSString
        idItem.value = assetId as NSString
        idItem.dataType = kCMMetadataBaseDataType_UTF8 as String
        writer.metadata = [idItem]

        // 2. Video track (lossless passthrough for H.264/HEVC, HEVC fallback otherwise)
        let subType = videoFormatDesc.map { fourCCString(CMFormatDescriptionGetMediaSubType($0)).lowercased() } ?? ""
        let canPassthrough = (subType == "avc1" || subType == "avc3" || subType == "hvc1" || subType == "hev1")

        let videoReaderSettings: [String: Any]? = canPassthrough ? nil : [
            kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_32BGRA),
        ]
        let videoReaderOutput = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: videoReaderSettings)
        videoReaderOutput.alwaysCopiesSampleData = false
        guard reader.canAdd(videoReaderOutput) else {
            throw CompanionError.exportFailed("Could not read video track")
        }
        reader.add(videoReaderOutput)

        let videoWriterSettings: [String: Any]?
        if canPassthrough {
            videoWriterSettings = nil
        } else {
            let width = max(2, Int(abs(naturalSize.width)))
            let height = max(2, Int(abs(naturalSize.height)))
            let fps = max(24, Int(round(nominalFrameRate > 0 ? nominalFrameRate : 30)))
            videoWriterSettings = [
                AVVideoCodecKey: AVVideoCodecType.hevc,
                AVVideoWidthKey: width,
                AVVideoHeightKey: height,
                AVVideoCompressionPropertiesKey: [
                    AVVideoAverageBitRateKey: max(6_000_000, width * height * 6),
                    AVVideoExpectedSourceFrameRateKey: fps,
                ],
            ]
        }

        let videoWriterInput = AVAssetWriterInput(
            mediaType: .video,
            outputSettings: videoWriterSettings,
            sourceFormatHint: canPassthrough ? videoFormatDesc : nil
        )
        videoWriterInput.expectsMediaDataInRealTime = false
        videoWriterInput.transform = preferredTransform
        guard writer.canAdd(videoWriterInput) else {
            throw CompanionError.exportFailed("Could not add video writer input")
        }
        writer.add(videoWriterInput)

        // 3. Optional Audio track (lossless passthrough)
        var audioReaderOutput: AVAssetReaderTrackOutput?
        var audioWriterInput: AVAssetWriterInput?
        if let audioTrack {
            let aOut = AVAssetReaderTrackOutput(track: audioTrack, outputSettings: nil)
            aOut.alwaysCopiesSampleData = false
            let aIn = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: audioFormatDesc)
            aIn.expectsMediaDataInRealTime = false
            if reader.canAdd(aOut) && writer.canAdd(aIn) {
                reader.add(aOut)
                writer.add(aIn)
                audioReaderOutput = aOut
                audioWriterInput = aIn
            }
        }

        // 4. Per-frame `live-photo-info` metadata track (for iOS Lock Screen wallpaper compatibility)
        var infoWriterInput: AVAssetWriterInput?
        var infoAdaptor: AVAssetWriterInputMetadataAdaptor?
        if !frames.isEmpty && abs(naturalSize.width) > 0 && abs(naturalSize.height) > 0 {
            if let infoFormat = try? createLivePhotoInfoFormat(frameSize: naturalSize) {
                let infoIn = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: infoFormat)
                infoIn.expectsMediaDataInRealTime = false
                if writer.canAdd(infoIn) {
                    writer.add(infoIn)
                    infoWriterInput = infoIn
                    infoAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: infoIn)
                }
            }
        }

        // 5. `still-image-time` + `live-photo-still-image-transform` timed metadata track
        let metaFormat = try createMetadataFormat([
            (stillImageTimeIdentifier, kCMMetadataBaseDataType_SInt8 as String),
            (stillImageTransformIdentifier, kCMMetadataBaseDataType_PerspectiveTransformF64 as String),
        ])
        let metaWriterInput = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: metaFormat)
        metaWriterInput.expectsMediaDataInRealTime = false
        let metaAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: metaWriterInput)
        guard writer.canAdd(metaWriterInput) else {
            throw CompanionError.exportFailed("Could not add still-image-time metadata track")
        }
        writer.add(metaWriterInput)

        guard reader.startReading() else {
            throw reader.error ?? CompanionError.exportFailed("Could not start reading MP4")
        }
        guard writer.startWriting() else {
            throw writer.error ?? CompanionError.exportFailed("Could not start writing MOV")
        }
        writer.startSession(atSourceTime: timeRange.start)

        // Append still-image-time group
        let stillItems = [
            makeMetadataItem(stillImageTimeIdentifier, dataType: kCMMetadataBaseDataType_SInt8 as String, value: -1 as NSNumber),
            makeMetadataItem(
                stillImageTransformIdentifier,
                dataType: kCMMetadataBaseDataType_PerspectiveTransformF64 as String,
                value: [1, 0, 0, 0, 1, 0, 0, 0, 1] as NSArray
            ),
        ]
        let stillStart = CMTimeAdd(timeRange.start, CMTime(seconds: stillSec, preferredTimescale: 600))
        let stillRange = CMTimeRange(start: stillStart, duration: CMTime(value: 1, timescale: 600))
        guard metaAdaptor.append(AVTimedMetadataGroup(items: stillItems, timeRange: stillRange)) else {
            throw writer.error ?? CompanionError.exportFailed("Could not write still-image-time metadata")
        }
        metaWriterInput.markAsFinished()

        let state = RemuxProgressBox()
        let group = DispatchGroup()
        let queue = DispatchQueue(label: "com.livephotostudio.ios.remux", qos: .userInitiated)
        let incompleteError = CompanionError.exportFailed("Video stream ended unexpectedly")

        group.enter()
        videoWriterInput.requestMediaDataWhenReady(on: queue) {
            while videoWriterInput.isReadyForMoreMediaData {
                if state.videoDone { return }
                if let sample = videoReaderOutput.copyNextSampleBuffer() {
                    if !videoWriterInput.append(sample) {
                        state.writeError = writer.error ?? incompleteError
                        state.videoDone = true
                        videoWriterInput.markAsFinished()
                        group.leave()
                        return
                    }
                    state.framesAppended += CMSampleBufferGetNumSamples(sample)
                } else {
                    state.videoDone = true
                    videoWriterInput.markAsFinished()
                    group.leave()
                    return
                }
            }
        }

        if let infoIn = infoWriterInput, let adaptor = infoAdaptor {
            group.enter()
            infoIn.requestMediaDataWhenReady(on: queue) {
                while infoIn.isReadyForMoreMediaData {
                    if state.infoDone { return }
                    guard state.nextFrameIdx < frames.count else {
                        state.infoDone = true
                        infoIn.markAsFinished()
                        group.leave()
                        return
                    }
                    let frame = frames[state.nextFrameIdx]
                    state.nextFrameIdx += 1
                    let sec = CMTimeSubtract(frame.start, timeRange.start).seconds
                    let entry = livePhotoInfoEntry(secondsIntoClip: sec)
                    let item = makeMetadataItem(livePhotoInfoIdentifier, dataType: livePhotoInfoDataType, value: entry as NSData)
                    if !adaptor.append(AVTimedMetadataGroup(items: [item], timeRange: frame)) {
                        state.writeError = writer.error ?? incompleteError
                        state.infoDone = true
                        infoIn.markAsFinished()
                        group.leave()
                        return
                    }
                }
            }
        }

        if let aOut = audioReaderOutput, let aIn = audioWriterInput {
            group.enter()
            aIn.requestMediaDataWhenReady(on: queue) {
                while aIn.isReadyForMoreMediaData {
                    if state.audioDone { return }
                    if let sample = aOut.copyNextSampleBuffer() {
                        if !aIn.append(sample) {
                            state.writeError = writer.error ?? incompleteError
                            state.audioDone = true
                            aIn.markAsFinished()
                            group.leave()
                            return
                        }
                    } else {
                        state.audioDone = true
                        aIn.markAsFinished()
                        group.leave()
                        return
                    }
                }
            }
        }

        while group.wait(timeout: .now() + 0.25) == .timedOut {
            if writer.status == .failed || reader.status == .failed {
                break
            }
        }

        if let err = state.writeError {
            writer.cancelWriting()
            reader.cancelReading()
            throw err
        }
        guard reader.status == .completed else {
            writer.cancelWriting()
            throw reader.error ?? CompanionError.exportFailed("Reader did not complete")
        }
        guard state.framesAppended > 0 else {
            writer.cancelWriting()
            throw CompanionError.exportFailed("No video frames written")
        }

        let finishSem = DispatchSemaphore(value: 0)
        writer.finishWriting {
            finishSem.signal()
        }
        finishSem.wait()

        guard writer.status == .completed else {
            throw writer.error ?? CompanionError.exportFailed("Writer failed to finalize MOV")
        }
        return durationSec
    }

    private static func collectFrameTimes(
        of track: AVAssetTrack,
        in asset: AVURLAsset,
        timeRange: CMTimeRange
    ) throws -> [CMTimeRange] {
        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = timeRange
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { return [] }
        reader.add(output)
        guard reader.startReading() else { return [] }

        var starts: [CMTime] = []
        while let sample = output.copyNextSampleBuffer() {
            let pts = CMSampleBufferGetOutputPresentationTimeStamp(sample)
            if CMSampleBufferGetNumSamples(sample) > 0, pts.isNumeric, pts < timeRange.end {
                starts.append(pts)
            }
        }
        guard reader.status == .completed else { return [] }
        starts.sort { $0 < $1 }
        return starts.enumerated().compactMap { index, frameStart in
            let start = max(frameStart, timeRange.start)
            let end = index + 1 < starts.count ? starts[index + 1] : timeRange.end
            return end > start ? CMTimeRange(start: start, end: end) : nil
        }
    }

    private static func createMetadataFormat(
        _ entries: [(identifier: String, dataType: String)],
        setupData: Data? = nil
    ) throws -> CMMetadataFormatDescription {
        let specs = entries.map { entry -> NSDictionary in
            let spec: NSMutableDictionary = [
                kCMMetadataFormatDescriptionMetadataSpecificationKey_Identifier as NSString: entry.identifier,
                kCMMetadataFormatDescriptionMetadataSpecificationKey_DataType as NSString: entry.dataType,
            ]
            if let setupData {
                spec[kCMMetadataFormatDescriptionMetadataSpecificationKey_SetupData as NSString] = setupData
            }
            return spec
        }
        var desc: CMMetadataFormatDescription?
        let status = CMMetadataFormatDescriptionCreateWithMetadataSpecifications(
            allocator: kCFAllocatorDefault,
            metadataType: kCMMetadataFormatType_Boxed,
            metadataSpecifications: specs as CFArray,
            formatDescriptionOut: &desc
        )
        guard status == noErr, let desc else {
            throw CompanionError.exportFailed("Metadata format creation failed (\(status))")
        }
        return desc
    }

    private static func createLivePhotoInfoFormat(frameSize: CGSize) throws -> CMMetadataFormatDescription {
        if !CMMetadataDataTypeRegistryDataTypeIsRegistered(livePhotoInfoDataType as CFString) {
            let status = CMMetadataDataTypeRegistryRegisterDataType(
                livePhotoInfoDataType as CFString,
                description: "Live Photo frame info" as CFString,
                conformingDataTypes: [kCMMetadataBaseDataType_RawData] as CFArray
            )
            guard status == noErr else {
                throw CompanionError.exportFailed("Could not register live-photo-info data type (\(status))")
            }
        }
        func bigEndian(_ value: Int) -> Data {
            withUnsafeBytes(of: UInt32(value).bigEndian) { Data($0) }
        }
        func atom(_ type: String, _ payload: Data) -> Data {
            bigEndian(payload.count + 8) + Data(type.utf8) + payload
        }
        let versions: [String: Any] = [
            "LivePhotoMetadataSetupDataVersion": 1,
            "FrameworkVersions": ["CMCaptureCore": livePhotoInfoFormatVersion],
        ]
        let versionRecord = try PropertyListSerialization.data(fromPropertyList: versions, format: .binary, options: 0)
        let dimensions = bigEndian(Int(abs(frameSize.width))) + bigEndian(Int(abs(frameSize.height)))
        return try createMetadataFormat(
            [(livePhotoInfoIdentifier, livePhotoInfoDataType)],
            setupData: atom("cfgv", versionRecord) + atom("dims", dimensions)
        )
    }

    private static func livePhotoInfoEntry(secondsIntoClip: Double) -> Data {
        var entry = Data(count: 136)
        func put<T>(_ value: T, at offset: Int) {
            withUnsafeBytes(of: value) { entry.replaceSubrange(offset..<(offset + $0.count), with: $0) }
        }
        put(UInt32(3).littleEndian, at: 0x00)
        put(UInt16(0b1_1100).littleEndian, at: 0x2A)
        put(Float(1).bitPattern.littleEndian, at: 0x20)
        put(UInt16(0b111).littleEndian, at: 0x40)
        for diagonal in [0, 4, 8] {
            put(Float(1).bitPattern.littleEndian, at: 0x44 + diagonal * 4)
        }
        let nanoseconds = UInt64(max(0, secondsIntoClip) * 1_000_000_000).littleEndian
        put(nanoseconds, at: 0x68)
        put(nanoseconds, at: 0x70)
        return entry
    }

    private static func makeMetadataItem(
        _ identifier: String,
        dataType: String,
        value: NSCopying & NSObjectProtocol
    ) -> AVMetadataItem {
        let item = AVMutableMetadataItem()
        item.identifier = AVMetadataIdentifier(rawValue: identifier)
        item.dataType = dataType
        item.value = value
        return item
    }

    private static func fourCCString(_ code: FourCharCode) -> String {
        let bytes: [UInt8] = [
            UInt8((code >> 24) & 0xFF),
            UInt8((code >> 16) & 0xFF),
            UInt8((code >> 8) & 0xFF),
            UInt8(code & 0xFF),
        ]
        return String(bytes: bytes, encoding: .ascii)?.trimmingCharacters(in: .whitespaces) ?? ""
    }
}

// MARK: - On-Device Local HTTP Server (Network.framework NWListener)

private struct LocalServerConfig: Sendable {
    let mode: DirectServerKind
    let token: String
    let androidFileURL: URL?
    let androidFilename: String
    let previewJPEGData: Data?
    let onAndroidDownload: @Sendable () -> Void
    let onAndroidUpload: @Sendable (URL, String) async -> (Bool, String)
}

private final class PortContinuationBox: @unchecked Sendable {
    private var continuation: CheckedContinuation<UInt16, Error>?

    init(_ continuation: CheckedContinuation<UInt16, Error>) {
        self.continuation = continuation
    }

    func resume(_ result: Result<UInt16, Error>) {
        guard let cont = continuation else { return }
        continuation = nil
        cont.resume(with: result)
    }
}

private final class LocalHTTPServer: @unchecked Sendable {
    private let queue = DispatchQueue(label: "com.livephotostudio.ios.httpserver", qos: .userInitiated)
    private let config: LocalServerConfig
    private var listener: NWListener?
    private var connections: [ObjectIdentifier: HTTPConnectionHandler] = [:]

    init(config: LocalServerConfig) {
        self.config = config
    }

    func start() async throws -> UInt16 {
        let params = NWParameters.tcp
        params.allowLocalEndpointReuse = true
        let newListener = try NWListener(using: params)
        self.listener = newListener

        return try await withCheckedThrowingContinuation { continuation in
            let box = PortContinuationBox(continuation)

            newListener.stateUpdateHandler = { [weak newListener] state in
                switch state {
                case .ready:
                    if let port = newListener?.port?.rawValue, port > 0 {
                        box.resume(.success(port))
                    } else {
                        box.resume(.failure(CompanionError.serverFailed("Could not bind ephemeral port")))
                    }
                case .failed(let err):
                    box.resume(.failure(CompanionError.serverFailed(err.localizedDescription)))
                case .cancelled:
                    box.resume(.failure(CompanionError.serverFailed("Server cancelled")))
                default:
                    break
                }
            }

            newListener.newConnectionHandler = { [weak self] connection in
                guard let self else {
                    connection.cancel()
                    return
                }
                let handler = HTTPConnectionHandler(
                    connection: connection,
                    queue: self.queue,
                    config: self.config
                ) { [weak self] closedHandler in
                    self?.connections.removeValue(forKey: ObjectIdentifier(closedHandler))
                }
                self.connections[ObjectIdentifier(handler)] = handler
                handler.start()
            }

            newListener.start(queue: self.queue)
        }
    }

    func stop() {
        queue.async { [weak self] in
            guard let self else { return }
            self.listener?.cancel()
            self.listener = nil
            let active = Array(self.connections.values)
            self.connections.removeAll()
            for handler in active {
                handler.forceClose()
            }
        }
    }
}

private final class HTTPConnectionHandler: @unchecked Sendable {
    private let connection: NWConnection
    private let queue: DispatchQueue
    private let config: LocalServerConfig
    private let onClosed: (HTTPConnectionHandler) -> Void

    private var headerBuffer = Data()
    private var headersParsed = false
    private var method = ""
    private var rawPath = ""
    private var headers: [String: String] = [:]
    private var contentLength = 0
    private var bodyReceived = 0
    private var uploadTempURL: URL?
    private var uploadFileHandle: FileHandle?
    private var finished = false
    private var didNotifyClosed = false

    private static let maxHeaderBytes = 32 * 1024
    private static let maxUploadBytes = 500 * 1024 * 1024 // 500 MB
    private static let crlf2 = Data([0x0D, 0x0A, 0x0D, 0x0A])

    init(
        connection: NWConnection,
        queue: DispatchQueue,
        config: LocalServerConfig,
        onClosed: @escaping (HTTPConnectionHandler) -> Void
    ) {
        self.connection = connection
        self.queue = queue
        self.config = config
        self.onClosed = onClosed
    }

    func start() {
        connection.stateUpdateHandler = { [weak self] state in
            if case .failed = state {
                self?.closeAndRelease()
            } else if case .cancelled = state {
                self?.closeAndRelease()
            }
        }
        connection.start(queue: queue)
        receiveNextChunk()
    }

    func forceClose() {
        finished = true
        closeAndRelease()
    }

    private func closeAndRelease() {
        cleanupUploadFile()
        if !didNotifyClosed {
            didNotifyClosed = true
            connection.cancel()
            onClosed(self)
        }
    }

    private func receiveNextChunk() {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, isComplete, error in
            guard let self, !self.finished else { return }

            if let data, !data.isEmpty {
                self.processIncomingBytes(data)
            }
            if self.finished { return }

            if let error {
                _ = error
                self.closeAndRelease()
                return
            }

            if isComplete {
                if self.headersParsed && self.method == "POST" && self.bodyReceived >= self.contentLength {
                    self.finishUploadRequest()
                } else {
                    self.closeAndRelease()
                }
                return
            }

            self.receiveNextChunk()
        }
    }

    private func processIncomingBytes(_ chunk: Data) {
        if !headersParsed {
            headerBuffer.append(chunk)
            if let range = headerBuffer.range(of: Self.crlf2) {
                let headData = headerBuffer.subdata(in: headerBuffer.startIndex..<range.lowerBound)
                let leftover = headerBuffer.subdata(in: range.upperBound..<headerBuffer.endIndex)
                headerBuffer.removeAll(keepingCapacity: false)
                guard parseHead(headData) else {
                    sendSimpleResponse(status: "400 Bad Request", contentType: "text/plain; charset=utf-8", body: Data("Bad Request".utf8))
                    return
                }
                headersParsed = true

                if method == "POST" {
                    guard prepareUploadReceive() else { return }
                    if let expect = headers["expect"], expect.lowercased().contains("100-continue") {
                        connection.send(content: Data("HTTP/1.1 100 Continue\r\n\r\n".utf8), completion: .idempotent)
                    }
                    if !leftover.isEmpty {
                        appendBodyChunk(leftover)
                    }
                    if bodyReceived >= contentLength {
                        finishUploadRequest()
                    }
                } else {
                    handleNonPostRequest()
                }
            } else if headerBuffer.count > Self.maxHeaderBytes {
                sendSimpleResponse(status: "431 Request Header Fields Too Large", contentType: "text/plain; charset=utf-8", body: Data("Headers too large".utf8))
            }
        } else if method == "POST" {
            appendBodyChunk(chunk)
            if bodyReceived >= contentLength {
                finishUploadRequest()
            }
        }
    }

    private func parseHead(_ headData: Data) -> Bool {
        let headText = String(decoding: headData, as: UTF8.self)
        let lines = headText.components(separatedBy: "\r\n")
        guard let requestLine = lines.first else { return false }
        let parts = requestLine.split(separator: " ", omittingEmptySubsequences: true)
        guard parts.count >= 2 else { return false }
        method = String(parts[0]).uppercased()
        let fullTarget = String(parts[1])
        if let qIdx = fullTarget.firstIndex(of: "?") {
            rawPath = String(fullTarget[..<qIdx])
        } else {
            rawPath = fullTarget
        }

        for line in lines.dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            let key = line[..<colon].trimmingCharacters(in: .whitespaces).lowercased()
            let value = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            headers[key] = value
        }
        return true
    }

    private func handleNonPostRequest() {
        finished = true
        guard method == "GET" || method == "HEAD" else {
            sendSimpleResponse(status: "405 Method Not Allowed", contentType: "text/plain; charset=utf-8", body: Data("Method Not Allowed".utf8))
            return
        }

        let tokenPrefix = "/\(config.token)"
        if rawPath == tokenPrefix {
            let redirect = "HTTP/1.1 302 Found\r\nLocation: \(tokenPrefix)/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            sendAndClose(Data(redirect.utf8))
            return
        }

        switch config.mode {
        case .serveToAndroid:
            if rawPath == "\(tokenPrefix)/" {
                let html = Self.androidDownloadPageHTML(filename: config.androidFilename)
                sendSimpleResponse(status: "200 OK", contentType: "text/html; charset=utf-8", body: Data(html.utf8), headOnly: method == "HEAD")
            } else if rawPath == "\(tokenPrefix)/photo" {
                if let preview = config.previewJPEGData {
                    sendSimpleResponse(status: "200 OK", contentType: "image/jpeg", body: preview, headOnly: method == "HEAD")
                } else {
                    sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("No preview".utf8))
                }
            } else if rawPath == "\(tokenPrefix)/android.jpg" {
                guard let fileURL = config.androidFileURL,
                      let attrs = try? FileManager.default.attributesOfItem(atPath: fileURL.path),
                      let fileSize = (attrs[.size] as? NSNumber)?.intValue,
                      fileSize > 0 else {
                    sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("File unavailable".utf8))
                    return
                }
                let safeFilename = Self.sanitizeFilename(config.androidFilename, fallback: "MVIMG_LivePhoto.jpg")
                let headerStr =
                    "HTTP/1.1 200 OK\r\n" +
                    "Content-Type: image/jpeg\r\n" +
                    "Content-Length: \(fileSize)\r\n" +
                    "Content-Disposition: attachment; filename=\"\(safeFilename)\"\r\n" +
                    "Cache-Control: no-store\r\n" +
                    "Connection: close\r\n\r\n"
                if method == "HEAD" {
                    sendAndClose(Data(headerStr.utf8))
                } else {
                    config.onAndroidDownload()
                    sendFileResponse(headers: Data(headerStr.utf8), fileURL: fileURL)
                }
            } else {
                sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("Not Found".utf8))
            }

        case .receiveFromAndroid:
            if rawPath == "\(tokenPrefix)/" {
                let html = Self.androidUploadPageHTML()
                sendSimpleResponse(status: "200 OK", contentType: "text/html; charset=utf-8", body: Data(html.utf8), headOnly: method == "HEAD")
            } else {
                sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("Not Found".utf8))
            }
        }
    }

    private func prepareUploadReceive() -> Bool {
        let expectedPath = "/\(config.token)/upload"
        guard config.mode == .receiveFromAndroid, rawPath == expectedPath else {
            finished = true
            sendSimpleResponse(status: "404 Not Found", contentType: "text/plain; charset=utf-8", body: Data("Not Found".utf8))
            return false
        }
        guard let lenStr = headers["content-length"], let len = Int(lenStr), len > 0 else {
            finished = true
            sendSimpleResponse(status: "411 Length Required", contentType: "application/json; charset=utf-8", body: Data("{\"ok\":false,\"error\":\"Missing Content-Length\"}".utf8))
            return false
        }
        guard len <= Self.maxUploadBytes else {
            finished = true
            sendSimpleResponse(status: "413 Payload Too Large", contentType: "application/json; charset=utf-8", body: Data("{\"ok\":false,\"error\":\"File too large (max 500 MB)\"}".utf8))
            return false
        }
        contentLength = len
        let tempURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("lp-rx-\(UUID().uuidString).bin")
        FileManager.default.createFile(atPath: tempURL.path, contents: nil)
        guard let handle = try? FileHandle(forWritingTo: tempURL) else {
            finished = true
            sendSimpleResponse(status: "500 Internal Server Error", contentType: "application/json; charset=utf-8", body: Data("{\"ok\":false,\"error\":\"Storage error\"}".utf8))
            return false
        }
        uploadTempURL = tempURL
        uploadFileHandle = handle
        return true
    }

    private func appendBodyChunk(_ chunk: Data) {
        let remaining = contentLength - bodyReceived
        guard remaining > 0 else { return }
        let slice = chunk.count > remaining ? chunk.prefix(remaining) : chunk
        do {
            try uploadFileHandle?.write(contentsOf: slice)
            bodyReceived += slice.count
        } catch {
            finished = true
            cleanupUploadFile()
            sendSimpleResponse(status: "500 Internal Server Error", contentType: "application/json; charset=utf-8", body: Data("{\"ok\":false,\"error\":\"Disk write failed\"}".utf8))
        }
    }

    private func finishUploadRequest() {
        finished = true
        try? uploadFileHandle?.close()
        uploadFileHandle = nil

        guard let tempURL = uploadTempURL else {
            sendSimpleResponse(status: "500 Internal Server Error", contentType: "application/json; charset=utf-8", body: Data("{\"ok\":false,\"error\":\"Missing upload file\"}".utf8))
            return
        }
        uploadTempURL = nil

        let rawHeaderName = headers["x-filename"]?.removingPercentEncoding ?? "MVIMG_Upload.jpg"
        let cleanName = Self.sanitizeFilename(rawHeaderName, fallback: "MVIMG_Upload.jpg")
        let callback = config.onAndroidUpload

        Task.detached(priority: .userInitiated) { [weak self] in
            defer { try? FileManager.default.removeItem(at: tempURL) }
            let (ok, message) = await callback(tempURL, cleanName)
            guard let self else { return }
            let jsonBody = Self.makeJSONResult(ok: ok, message: message)
            let status = ok ? "200 OK" : "422 Unprocessable Entity"
            self.queue.async {
                self.sendSimpleResponse(status: status, contentType: "application/json; charset=utf-8", body: jsonBody)
            }
        }
    }

    private func cleanupUploadFile() {
        try? uploadFileHandle?.close()
        uploadFileHandle = nil
        if let url = uploadTempURL {
            try? FileManager.default.removeItem(at: url)
            uploadTempURL = nil
        }
    }

    private func sendSimpleResponse(status: String, contentType: String, body: Data, headOnly: Bool = false) {
        let headerStr =
            "HTTP/1.1 \(status)\r\n" +
            "Content-Type: \(contentType)\r\n" +
            "Content-Length: \(body.count)\r\n" +
            "Cache-Control: no-store\r\n" +
            "Connection: close\r\n\r\n"
        var payload = Data(headerStr.utf8)
        if !headOnly {
            payload.append(body)
        }
        sendAndClose(payload)
    }

    private func sendAndClose(_ data: Data) {
        connection.send(content: data, completion: .contentProcessed { [weak self] _ in
            self?.closeAndRelease()
        })
    }

    private func sendFileResponse(headers: Data, fileURL: URL) {
        guard let handle = try? FileHandle(forReadingFrom: fileURL) else {
            sendSimpleResponse(status: "500 Internal Server Error", contentType: "text/plain; charset=utf-8", body: Data("Could not read file".utf8))
            return
        }
        connection.send(content: headers, completion: .contentProcessed { [weak self] error in
            guard let self else {
                try? handle.close()
                return
            }
            if error != nil {
                try? handle.close()
                self.closeAndRelease()
                return
            }
            self.streamNextFileChunk(handle: handle)
        })
    }

    private func streamNextFileChunk(handle: FileHandle) {
        let chunkSize = 256 * 1024
        let chunk: Data?
        do {
            chunk = try handle.read(upToCount: chunkSize)
        } catch {
            try? handle.close()
            closeAndRelease()
            return
        }
        guard let data = chunk, !data.isEmpty else {
            try? handle.close()
            closeAndRelease()
            return
        }
        connection.send(content: data, completion: .contentProcessed { [weak self] error in
            guard let self else {
                try? handle.close()
                return
            }
            if error != nil {
                try? handle.close()
                self.closeAndRelease()
                return
            }
            self.streamNextFileChunk(handle: handle)
        })
    }

    private static func sanitizeFilename(_ raw: String, fallback: String) -> String {
        let base = (raw as NSString).lastPathComponent
        let filtered = base.filter { ch in
            ch.isASCII && ch != "\"" && ch != "\\" && ch != "/" && ch != "\r" && ch != "\n"
        }
        return filtered.isEmpty ? fallback : filtered
    }

    private static func makeJSONResult(ok: Bool, message: String) -> Data {
        let obj: [String: Any] = ["ok": ok, "message": message]
        if let data = try? JSONSerialization.data(withJSONObject: obj, options: []) {
            return data
        }
        return Data((ok ? "{\"ok\":true,\"message\":\"OK\"}" : "{\"ok\":false,\"message\":\"Error\"}").utf8)
    }

    private static func androidDownloadPageHTML(filename: String) -> String {
        let safeName = sanitizeFilename(filename, fallback: "MVIMG_LivePhoto.jpg")
        return #"""
        <!doctype html>
        <html lang="zh-CN">
        <head>
          <meta charset="utf-8" />
          <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover" />
          <title>保存安卓动态照片 · Save Motion Photo</title>
          <style>
            :root { color-scheme: light dark; }
            body {
              margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
              background: #0f1115; color: #f5f7fa;
              display: flex; min-height: 100vh; align-items: center; justify-content: center; padding: 20px; box-sizing: border-box;
            }
            .card {
              width: 100%; max-width: 420px; background: #1a1f29; border-radius: 22px;
              padding: 22px; box-shadow: 0 18px 48px rgba(0,0,0,0.45); text-align: center;
            }
            .badge {
              display: inline-block; padding: 4px 12px; border-radius: 999px; font-size: 12px; font-weight: 600;
              background: rgba(52,199,89,0.18); color: #5ce27f; margin-bottom: 12px;
            }
            h1 { margin: 0 0 6px; font-size: 20px; }
            p { margin: 0 0 16px; color: #9aa4b5; font-size: 13px; line-height: 1.5; }
            .preview {
              width: 100%; max-height: 320px; object-fit: contain; border-radius: 14px;
              background: #0d1016; margin-bottom: 18px;
            }
            .btn {
              display: block; width: 100%; padding: 15px 18px; border-radius: 14px; border: 0;
              background: #28c76f; color: #06210f; font-size: 16px; font-weight: 700;
              text-decoration: none; box-sizing: border-box;
            }
            .btn:active { opacity: 0.85; transform: scale(0.99); }
            .tip { margin-top: 14px; font-size: 12px; color: #7e889b; }
          </style>
        </head>
        <body>
          <div class="card">
            <div class="badge">iPhone → Android 直传 · No App Needed</div>
            <h1>安卓动态照片已就绪</h1>
            <p>Android Motion Photo Ready (MVIMG)<br/>下载后在相册 / Google 相册中可直接动态播放。</p>
            <img class="preview" src="photo" alt="Preview" />
            <a class="btn" href="android.jpg" download="\#(safeName)">一键保存安卓动态照片 (.jpg)<br/><span style="font-size:12px;font-weight:600;">Save Android Motion Photo</span></a>
            <div class="tip">文件：\#(safeName) · 原画无损直出</div>
          </div>
        </body>
        </html>
        """#
    }

    private static func androidUploadPageHTML() -> String {
        return #"""
        <!doctype html>
        <html lang="zh-CN">
        <head>
          <meta charset="utf-8" />
          <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover" />
          <title>发送动态照片到 iPhone · Send to iPhone</title>
          <style>
            :root { color-scheme: light dark; }
            body {
              margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
              background: #0f1115; color: #f5f7fa;
              display: flex; min-height: 100vh; align-items: center; justify-content: center; padding: 20px; box-sizing: border-box;
            }
            .card {
              width: 100%; max-width: 420px; background: #1a1f29; border-radius: 22px;
              padding: 24px 22px; box-shadow: 0 18px 48px rgba(0,0,0,0.45); text-align: center;
            }
            .badge {
              display: inline-block; padding: 4px 12px; border-radius: 999px; font-size: 12px; font-weight: 600;
              background: rgba(56,139,253,0.2); color: #6cb4ff; margin-bottom: 12px;
            }
            h1 { margin: 0 0 8px; font-size: 20px; }
            p { margin: 0 0 18px; color: #9aa4b5; font-size: 13px; line-height: 1.5; }
            .pick-label {
              display: block; width: 100%; padding: 16px 18px; border-radius: 14px;
              background: #2f81f7; color: #fff; font-size: 16px; font-weight: 700;
              cursor: pointer; box-sizing: border-box;
            }
            .pick-label.disabled { opacity: 0.55; pointer-events: none; }
            input[type="file"] { display: none; }
            .bar-wrap {
              margin-top: 16px; height: 8px; border-radius: 999px; background: #2a3140; overflow: hidden; display: none;
            }
            .bar { height: 100%; width: 0%; background: #28c76f; transition: width 0.15s ease; }
            .status {
              margin-top: 14px; font-size: 14px; line-height: 1.5; min-height: 24px; color: #c7d1e0;
            }
            .status.ok { color: #5ce27f; font-weight: 600; }
            .status.err { color: #ff7b72; font-weight: 600; }
            .tip { margin-top: 14px; font-size: 12px; color: #7e889b; }
          </style>
        </head>
        <body>
          <div class="card">
            <div class="badge">Android → iPhone 直传 · No App Needed</div>
            <h1>发送安卓动态照片到 iPhone</h1>
            <p>选择安卓相册中的动态照片（MVIMG / Live Photo .jpg）或短视频，iPhone 将自动转成原生实况照片存入相册。</p>
            <label id="pickBtn" class="pick-label" for="fileInput">
              选择动态照片并发送<br/>
              <span style="font-size:12px;font-weight:500;">Pick Android Motion Photo (.jpg)</span>
            </label>
            <input id="fileInput" type="file" accept="image/jpeg,.jpg,video/*" />
            <div id="barWrap" class="bar-wrap"><div id="bar" class="bar"></div></div>
            <div id="status" class="status"></div>
            <div class="tip">提示：请在文件选择器中选原图（不要选压缩图）。<br/>Tip: Choose the original MVIMG .jpg file.</div>
          </div>
          <script>
            const input = document.getElementById('fileInput');
            const btn = document.getElementById('pickBtn');
            const statusEl = document.getElementById('status');
            const barWrap = document.getElementById('barWrap');
            const bar = document.getElementById('bar');

            input.addEventListener('change', () => {
              const file = input.files && input.files[0];
              if (!file) return;
              btn.classList.add('disabled');
              statusEl.className = 'status';
              statusEl.textContent = '正在发送原图到 iPhone… / Uploading...';
              barWrap.style.display = 'block';
              bar.style.width = '5%';

              const xhr = new XMLHttpRequest();
              xhr.open('POST', 'upload', true);
              xhr.setRequestHeader('X-Filename', encodeURIComponent(file.name || 'MVIMG_Upload.jpg'));
              xhr.setRequestHeader('Content-Type', 'application/octet-stream');

              xhr.upload.onprogress = (ev) => {
                if (ev.lengthComputable) {
                  const pct = Math.min(95, Math.round((ev.loaded / ev.total) * 95));
                  bar.style.width = pct + '%';
                  statusEl.textContent = '正在发送 (' + pct + '%)… / Uploading (' + pct + '%)...';
                }
              };

              xhr.upload.onload = () => {
                bar.style.width = '98%';
                statusEl.textContent = 'iPhone 正在封装为原生实况照片… / Converting on iPhone...';
              };

              xhr.onload = () => {
                btn.classList.remove('disabled');
                input.value = '';
                let msg = '';
                let ok = xhr.status >= 200 && xhr.status < 300;
                try {
                  const json = JSON.parse(xhr.responseText || '{}');
                  ok = Boolean(json.ok);
                  msg = json.message || '';
                } catch (_) {
                  msg = xhr.responseText || ('HTTP ' + xhr.status);
                }
                if (ok) {
                  bar.style.width = '100%';
                  statusEl.className = 'status ok';
                  statusEl.textContent = '✓ ' + (msg || '已存入 iPhone 相册实况照片！/ Saved as iPhone Live Photo!');
                } else {
                  bar.style.width = '0%';
                  statusEl.className = 'status err';
                  statusEl.textContent = '✗ ' + (msg || '转换失败 / Conversion failed');
                }
              };

              xhr.onerror = () => {
                btn.classList.remove('disabled');
                input.value = '';
                bar.style.width = '0%';
                statusEl.className = 'status err';
                statusEl.textContent = '✗ 网络连接中断，请确认仍在同一 Wi-Fi 或热点下。/ Network error.';
              };

              xhr.send(file);
            });
          </script>
        </body>
        </html>
        """#
    }
}

// MARK: - ViewModel

@MainActor
final class ReceiverModel: ObservableObject {
    @Published var activeTab: BridgeTab = .directAndroid
    @Published var status: String = "免电脑直连安卓互传实况照片，或与电脑端 LivePhoto Studio 双向互传。\nDirect iPhone ↔ Android Live Photo bridge (no PC) or PC two-way sync."
    @Published var isBusy = false
    @Published var isSuccess = false
    @Published var isError = false
    @Published var isScanning = false
    @Published var isPickingPhoto = false
    @Published var scanPurpose: ScanPurpose = .receiveFromPC
    @Published var pickerPurpose: PickerPurpose = .sendToAndroidDirect
    @Published var manualURL = ""
    @Published var uploadTargetBaseURL = ""
    @Published var previewImage: UIImage?
    @Published var activeSession: ActiveDirectSession?
    @Published var copiedLinkToast = false

    private var httpServer: LocalHTTPServer?
    private var sessionTempDir: URL?

    // MARK: - Direct Mode 1: iPhone Live Photo -> Android Motion Photo

    func startSendToAndroidFlow() async {
        stopDirectServer()
        let auth = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        guard auth == .authorized || auth == .limited else {
            setError("需要相册读取权限才能导出实况原画（.HEIC + .MOV），请在系统设置中允许访问照片。\nPhotos read permission required.")
            return
        }
        pickerPurpose = .sendToAndroidDirect
        isPickingPhoto = true
    }

    private func buildAndServeAndroidMotionPhoto(localIdentifier: String) async {
        guard !isBusy else { return }
        stopDirectServer()

        let endpoints = LocalNetworkInfo.availableIPv4Endpoints()
        guard !endpoints.isEmpty else {
            setError(CompanionError.noLocalNetwork.localizedDescription)
            return
        }

        isBusy = true
        isSuccess = false
        isError = false
        status = "正在本机提取实况照片原件并封装安卓动态照片…\nExtracting Live Photo & building Android Motion Photo on-device..."
        defer { isBusy = false }

        do {
            guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [localIdentifier], options: nil).firstObject else {
                setError("无法读取所选照片，请确认已授权相册访问权限。\nCould not access selected asset.")
                return
            }

            let resources = PHAssetResource.assetResources(for: asset)
            let photoRes = resources.first(where: { $0.type == .fullSizePhoto })
                ?? resources.first(where: { $0.type == .photo })
            let videoRes = resources.first(where: { $0.type == .fullSizePairedVideo })
                ?? resources.first(where: { $0.type == .pairedVideo })

            guard let photoRes, let videoRes else {
                setError("所选照片不是实况照片（缺少配对视频）。请选择带有 LIVE 标记的照片。\nSelected item is not a Live Photo.")
                return
            }

            let workDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-android-out-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: workDir, withIntermediateDirectories: true)

            let opts = PHAssetResourceRequestOptions()
            opts.isNetworkAccessAllowed = true

            let photoExt = (photoRes.originalFilename as NSString).pathExtension
            let photoFile = workDir.appendingPathComponent("source.\(photoExt.isEmpty ? "HEIC" : photoExt)")
            let movExt = (videoRes.originalFilename as NSString).pathExtension
            let movFile = workDir.appendingPathComponent("source.\(movExt.isEmpty ? "MOV" : movExt)")

            status = "正在导出实况原图与视频（iCloud 照片会自动下载）…\nExporting unmodified photo & video..."
            try await writeAssetResource(photoRes, to: photoFile, options: opts)
            try await writeAssetResource(videoRes, to: movFile, options: opts)

            status = "正在封装安卓通用动态照片（MVIMG_.jpg）…\nRemuxing MP4 & injecting Motion Photo XMP..."
            let built = try await OnDeviceConverter.convertLivePhotoToAndroidMotionPhoto(
                photoURL: photoFile,
                movURL: movFile,
                outputDir: workDir
            )
            try? FileManager.default.removeItem(at: photoFile)
            try? FileManager.default.removeItem(at: movFile)

            let token = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
            let config = LocalServerConfig(
                mode: .serveToAndroid,
                token: token,
                androidFileURL: built.outputURL,
                androidFilename: built.filename,
                previewJPEGData: built.previewJPEGData,
                onAndroidDownload: { [weak self] in
                    Task { @MainActor [weak self] in
                        guard let self, var session = self.activeSession, session.kind == .serveToAndroid else { return }
                        session.transferCount += 1
                        session.lastEventText = "安卓已开始下载动态照片（第 \(session.transferCount) 次）！\nAndroid download started (#\(session.transferCount))."
                        self.activeSession = session
                        self.isSuccess = true
                        self.isError = false
                        self.status = session.lastEventText
                    }
                },
                onAndroidUpload: { _, _ in (false, "Unsupported") }
            )

            let server = LocalHTTPServer(config: config)
            let port = try await server.start()

            self.httpServer = server
            self.sessionTempDir = workDir
            self.previewImage = built.previewImage
            UIApplication.shared.isIdleTimerDisabled = true

            let sizeMB = String(format: "%.1f MB", Double(built.fileSizeBytes) / (1024.0 * 1024.0))
            let readyMsg = "安卓动态照片已就绪（\(sizeMB)）！请用安卓扫码或浏览器打开下方链接，一键保存。\nMotion Photo ready (\(sizeMB)). Scan QR with Android to save."
            self.activeSession = ActiveDirectSession(
                kind: .serveToAndroid,
                port: port,
                token: token,
                endpoints: endpoints,
                selectedEndpointIndex: 0,
                filename: built.filename,
                transferCount: 0,
                lastEventText: "等待安卓扫码下载… / Waiting for Android download..."
            )
            self.isSuccess = true
            self.isError = false
            self.status = readyMsg
        } catch {
            setError(error.localizedDescription)
        }
    }

    // MARK: - Direct Mode 2: Android Motion Photo -> iPhone Live Photo

    func startReceiveFromAndroidServer() async {
        guard !isBusy else { return }
        stopDirectServer()

        let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard auth == .authorized || auth == .limited else {
            setError("没有相册写入权限，请在「设置 > 隐私 > 照片」中允许添加照片。\nPhotos add permission required.")
            return
        }

        let endpoints = LocalNetworkInfo.availableIPv4Endpoints()
        guard !endpoints.isEmpty else {
            setError(CompanionError.noLocalNetwork.localizedDescription)
            return
        }

        isBusy = true
        isSuccess = false
        isError = false
        status = "正在启动本机接收服务…\nStarting on-device HTTP receive server..."
        defer { isBusy = false }

        do {
            let token = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
            let config = LocalServerConfig(
                mode: .receiveFromAndroid,
                token: token,
                androidFileURL: nil,
                androidFilename: "",
                previewJPEGData: nil,
                onAndroidDownload: {},
                onAndroidUpload: { [weak self] fileURL, filename in
                    await MainActor.run { [weak self] in
                        self?.isError = false
                        self?.isSuccess = false
                        self?.status = "已收到「\(filename)」，正在转为原生 iPhone 实况照片…\nReceived \(filename), converting to native iPhone Live Photo..."
                        if var session = self?.activeSession {
                            session.lastEventText = "正在转换「\(filename)」… / Converting..."
                            self?.activeSession = session
                        }
                    }

                    do {
                        let imported = try await OnDeviceConverter.importAndroidUploadAsLivePhoto(
                            uploadedFileURL: fileURL,
                            originalFilename: filename
                        )
                        await MainActor.run { [weak self] in
                            guard let self else { return }
                            self.previewImage = imported.previewImage
                            self.isSuccess = true
                            self.isError = false
                            let durStr = String(format: "%.1fs", imported.durationSec)
                            let msg = "已保存为原生 iPhone 实况照片（「\(imported.title)」，\(durStr)）！\nSaved as real iPhone Live Photo in Photos!"
                            self.status = msg
                            if var session = self.activeSession, session.kind == .receiveFromAndroid {
                                session.transferCount += 1
                                session.lastEventText = "已成功保存第 \(session.transferCount) 张实况照片！/ Saved #\(session.transferCount) Live Photo!"
                                self.activeSession = session
                            }
                        }
                        return (true, "已保存为原生 iPhone 实况照片！/ Saved as real iPhone Live Photo!")
                    } catch {
                        let errText = error.localizedDescription
                        await MainActor.run { [weak self] in
                            self?.setError(errText)
                            if var session = self?.activeSession {
                                session.lastEventText = "接收失败，请确认上传的是原图动态照片。/ Conversion failed."
                                self?.activeSession = session
                            }
                        }
                        return (false, errText)
                    }
                }
            )

            let server = LocalHTTPServer(config: config)
            let port = try await server.start()

            self.httpServer = server
            UIApplication.shared.isIdleTimerDisabled = true
            self.activeSession = ActiveDirectSession(
                kind: .receiveFromAndroid,
                port: port,
                token: token,
                endpoints: endpoints,
                selectedEndpointIndex: 0,
                filename: "",
                transferCount: 0,
                lastEventText: "等待安卓扫码上传动态照片… / Waiting for Android upload..."
            )
            self.isSuccess = false
            self.isError = false
            self.status = "接收服务已开启！请用安卓浏览器扫描二维码并选择动态照片原图（同一 Wi-Fi 或连本机热点均可）。\nUpload server running! Scan QR on Android browser to send a Motion Photo."
        } catch {
            setError(error.localizedDescription)
        }
    }

    func selectEndpoint(index: Int) {
        guard var session = activeSession, session.endpoints.indices.contains(index) else { return }
        session.selectedEndpointIndex = index
        activeSession = session
    }

    func copySessionURL() {
        guard let url = activeSession?.shareURL else { return }
        UIPasteboard.general.string = url
        copiedLinkToast = true
        Task {
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            copiedLinkToast = false
        }
    }

    func stopDirectServer() {
        httpServer?.stop()
        httpServer = nil
        activeSession = nil
        UIApplication.shared.isIdleTimerDisabled = false
        if let dir = sessionTempDir {
            try? FileManager.default.removeItem(at: dir)
            sessionTempDir = nil
        }
    }

    // MARK: - Mode 3 & Mode 4: PC <-> iPhone Two-Way Bridge

    func handleIncomingURL(_ url: URL) {
        activeTab = .pcBridge
        if url.scheme == "livephotostudio",
           let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
           let manifest = components.queryItems?.first(where: { $0.name == "manifest" })?.value {
            Task { await importFromManifestURL(manifest) }
            return
        }
        Task { await importFromScannedString(url.absoluteString) }
    }

    func startScan(for purpose: ScanPurpose) {
        stopDirectServer()
        scanPurpose = purpose
        isScanning = true
    }

    func handleScannedCode(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        switch scanPurpose {
        case .receiveFromPC:
            Task { await importFromScannedString(trimmed) }
        case .sendToPC:
            uploadTargetBaseURL = trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            Task { await prepareAndOpenPCLivePhotoPicker() }
        }
    }

    func handlePickedAsset(_ assetId: String?) {
        guard let assetId else { return }
        switch pickerPurpose {
        case .sendToAndroidDirect:
            Task { await buildAndServeAndroidMotionPhoto(localIdentifier: assetId) }
        case .sendToPC:
            Task { await sendPickedAssetToPC(localIdentifier: assetId) }
        }
    }

    private func prepareAndOpenPCLivePhotoPicker() async {
        let auth = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        guard auth == .authorized || auth == .limited else {
            setError("需要相册读取权限才能导出实况原画（.HEIC + .MOV），请在系统设置中允许访问照片。\nPhotos read permission required to export unmodified Live Photos.")
            return
        }
        pickerPurpose = .sendToPC
        isPickingPhoto = true
    }

    func sendPickedAssetToPC(localIdentifier: String) async {
        guard !isBusy else { return }
        let base = uploadTargetBaseURL.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard let uploadURL = URL(string: "\(base)/upload"),
              let doneURL = URL(string: "\(base)/done") else {
            setError("电脑上传地址无效，请重新扫描电脑上的「扫码上传」二维码。\nInvalid PC upload URL.")
            return
        }

        isBusy = true
        isSuccess = false
        isError = false
        status = "正在从相册导出实况照片原件（.HEIC + .MOV）…\nExporting unmodified Live Photo pair..."
        defer { isBusy = false }

        do {
            guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [localIdentifier], options: nil).firstObject else {
                setError("无法读取所选照片，请确认已授权完整相册访问权限。\nCould not access the selected asset.")
                return
            }
            let resources = PHAssetResource.assetResources(for: asset)
            let photoRes = resources.first(where: { $0.type == .fullSizePhoto })
                ?? resources.first(where: { $0.type == .photo })
            let videoRes = resources.first(where: { $0.type == .fullSizePairedVideo })
                ?? resources.first(where: { $0.type == .pairedVideo })
                ?? resources.first(where: { $0.type == .fullSizeVideo })
                ?? resources.first(where: { $0.type == .video })

            var toSend: [(resource: PHAssetResource, filename: String)] = []
            let baseStem = "LIVE_\(Int(Date().timeIntervalSince1970))"
            if let photo = photoRes {
                let ext = (photo.originalFilename as NSString).pathExtension
                let safeExt = ext.isEmpty ? "HEIC" : ext
                toSend.append((photo, "\(baseStem).\(safeExt)"))
            }
            if let video = videoRes {
                let ext = (video.originalFilename as NSString).pathExtension
                let safeExt = ext.isEmpty ? "MOV" : ext
                toSend.append((video, "\(baseStem).\(safeExt)"))
            }

            guard !toSend.isEmpty else {
                setError("所选项目不包含图片或视频资源。\nSelected item has no exportable media.")
                return
            }

            let tempDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-send-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: tempDir) }

            let opts = PHAssetResourceRequestOptions()
            opts.isNetworkAccessAllowed = true

            for (idx, item) in toSend.enumerated() {
                status = "正在发送第 \(idx + 1)/\(toSend.count) 个文件（\(item.filename)）…\nUploading \(item.filename)..."
                let localFile = tempDir.appendingPathComponent(item.filename)
                try await writeAssetResource(item.resource, to: localFile, options: opts)
                if idx == 0, let thumb = OnDeviceConverter.makePreviewJPEG(from: localFile, maxPixelSize: 1200) {
                    previewImage = UIImage(data: thumb)
                }

                var req = URLRequest(url: uploadURL)
                req.httpMethod = "POST"
                let encodedName = item.filename.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? item.filename
                req.setValue(encodedName, forHTTPHeaderField: "X-Filename")
                let (_, resp) = try await URLSession.shared.upload(for: req, fromFile: localFile)
                if let http = resp as? HTTPURLResponse, http.statusCode != 200 {
                    setError("上传失败（HTTP \(http.statusCode)），请确认电脑扫码上传窗口未关闭。\nUpload failed (HTTP \(http.statusCode)).")
                    return
                }
            }

            var doneReq = URLRequest(url: doneURL)
            doneReq.httpMethod = "POST"
            _ = try? await URLSession.shared.data(for: doneReq)

            isSuccess = true
            isError = false
            let sentPair = photoRes != nil && videoRes != nil
            status = sentPair
                ? "已无线发送完整 iPhone 实况原件（\(toSend.count) 个文件）！\n电脑端将自动转成安卓动态照片并弹出扫码二维码。"
                : "已发送原画视频到电脑工作台！\nSent original video to LivePhoto Studio."
        } catch {
            setError("发送失败：\(error.localizedDescription)\n请确认手机与电脑在同一 Wi-Fi。")
        }
    }

    func importFromScannedString(_ raw: String) async {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if let url = URL(string: trimmed), url.scheme == "livephotostudio" {
            handleIncomingURL(url)
            return
        }
        let manifestURL = trimmed.hasSuffix("/manifest.json")
            ? trimmed
            : trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "/")) + "/manifest.json"
        await importFromManifestURL(manifestURL)
    }

    func importFromManifestURL(_ urlString: String) async {
        guard !isBusy, let url = URL(string: urlString) else {
            setError("传输链接无效 / Invalid transfer URL.")
            return
        }
        stopDirectServer()
        isBusy = true
        isSuccess = false
        isError = false
        status = "正在从电脑下载 4K 封面与实况视频…\nDownloading Live Photo from computer..."
        defer { isBusy = false }

        do {
            let (data, response) = try await URLSession.shared.data(from: url)
            if let http = response as? HTTPURLResponse, http.statusCode != 200 {
                setError("连接失败（HTTP \(http.statusCode)），请确认电脑端传输弹窗未关闭。\nConnection failed (HTTP \(http.statusCode)).")
                return
            }
            let manifest = try JSONDecoder().decode(TransferManifest.self, from: data)
            guard let photoRemote = URL(string: manifest.photo_url),
                  let videoRemote = URL(string: manifest.video_url) else {
                setError("传输清单中的文件地址无效 / Invalid media URLs in manifest.")
                return
            }

            let tempDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("lp-import-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: tempDir) }

            let (photoTmp, _) = try await URLSession.shared.download(from: photoRemote)
            let photoLocal = tempDir.appendingPathComponent(manifest.photo_filename)
            try FileManager.default.moveItem(at: photoTmp, to: photoLocal)
            if let thumb = OnDeviceConverter.makePreviewJPEG(from: photoLocal, maxPixelSize: 1200) {
                previewImage = UIImage(data: thumb)
            }

            let (videoTmp, _) = try await URLSession.shared.download(from: videoRemote)
            let videoLocal = tempDir.appendingPathComponent(manifest.video_filename)
            try FileManager.default.moveItem(at: videoTmp, to: videoLocal)

            let auth = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
            guard auth == .authorized || auth == .limited else {
                setError("没有相册写入权限，请在「设置 > 隐私 > 照片」中允许添加照片。\nPhotos permission denied.")
                return
            }

            status = "正在写入 iPhone 系统相册（原生实况照片）…\nSaving native Live Photo to Photos..."
            try await PHPhotoLibrary.shared().performChanges {
                let request = PHAssetCreationRequest.forAsset()
                request.addResource(with: .photo, fileURL: photoLocal, options: nil)
                request.addResource(with: .pairedVideo, fileURL: videoLocal, options: nil)
            }
            isSuccess = true
            isError = false
            status = "已成功存入相册：「\(manifest.title)」\n现在可以直接在相册或锁屏设为动态壁纸！\nSaved as a real Live Photo in Photos."
        } catch {
            setError("导入失败：\(error.localizedDescription)\n请确认手机与电脑在同一 Wi-Fi，且电脑防火墙已允许专用网络。")
        }
    }

    func openPhotosApp() {
        if let url = URL(string: "photos-redirect://") {
            UIApplication.shared.open(url)
        }
    }

    private func setError(_ message: String) {
        isSuccess = false
        isError = true
        status = message
    }

    private func writeAssetResource(
        _ resource: PHAssetResource,
        to url: URL,
        options: PHAssetResourceRequestOptions
    ) async throws {
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            PHAssetResourceManager.default().writeData(for: resource, toFile: url, options: options) { error in
                if let error {
                    continuation.resume(throwing: error)
                } else {
                    continuation.resume(returning: ())
                }
            }
        }
    }
}

// MARK: - SwiftUI Interface

struct ReceiverView: View {
    @ObservedObject var model: ReceiverModel

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    headerSection

                    Picker("Mode", selection: $model.activeTab) {
                        Text("直连安卓 / Android").tag(BridgeTab.directAndroid)
                        Text("电脑互传 / PC").tag(BridgeTab.pcBridge)
                    }
                    .pickerStyle(.segmented)

                    if let session = model.activeSession {
                        activeSessionCard(session)
                    } else if model.isBusy {
                        busyCard
                    } else {
                        statusBanner
                        switch model.activeTab {
                        case .directAndroid:
                            directAndroidCards
                        case .pcBridge:
                            pcBridgeCards
                        }
                    }

                    if model.isSuccess {
                        Button {
                            model.openPhotosApp()
                        } label: {
                            Label("打开系统相册 / Open Photos", systemImage: "photo.on.rectangle.angled")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.large)
                    }
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 14)
            }
            .background(Color(uiColor: .systemGroupedBackground))
            .navigationBarTitleDisplayMode(.inline)
            .sheet(isPresented: $model.isScanning) {
                QRScannerView { scanned in
                    model.isScanning = false
                    model.handleScannedCode(scanned)
                }
            }
            .sheet(isPresented: $model.isPickingPhoto) {
                LivePhotoPickerView(allowVideos: model.pickerPurpose == .sendToPC) { assetId in
                    model.isPickingPhoto = false
                    model.handlePickedAsset(assetId)
                }
            }
        }
    }

    private var headerSection: some View {
        HStack(spacing: 12) {
            ZStack {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(
                        LinearGradient(
                            colors: [Color.blue, Color.indigo],
                            startPoint: .topLeading,
                            endPoint: .bottomTrailing
                        )
                    )
                    .frame(width: 48, height: 48)
                Image(systemName: "livephoto")
                    .font(.system(size: 24, weight: .semibold))
                    .foregroundStyle(.white)
            }

            VStack(alignment: .leading, spacing: 2) {
                Text("LivePhoto Bridge")
                    .font(.title3.bold())
                Text("iPhone ↔ 安卓免电脑直传 · PC 双向桥接")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
        }
    }

    private var statusBanner: some View {
        VStack(spacing: 12) {
            if let preview = model.previewImage {
                Image(uiImage: preview)
                    .resizable()
                    .scaledToFit()
                    .frame(maxHeight: 200)
                    .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            }

            HStack(alignment: .top, spacing: 10) {
                Image(systemName: model.isSuccess ? "checkmark.circle.fill" : (model.isError ? "exclamationmark.triangle.fill" : "info.circle.fill"))
                    .foregroundStyle(model.isSuccess ? .green : (model.isError ? .red : .blue))
                    .font(.title3)
                Text(model.status)
                    .font(.footnote)
                    .foregroundStyle(model.isSuccess ? Color.primary : (model.isError ? Color.red : Color.secondary))
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(14)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
    }

    private var busyCard: some View {
        VStack(spacing: 14) {
            ProgressView()
                .controlSize(.large)
            Text(model.status)
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(24)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }

    private var directAndroidCards: some View {
        VStack(spacing: 14) {
            ActionCard(
                icon: "arrow.up.circle.fill",
                tint: .blue,
                badge: "免电脑 · 免安卓 App",
                title: "发实况照片给安卓",
                subtitle: "iPhone Live Photo → Android Motion Photo",
                detail: "本机无损封装 MVIMG 动态照片并生成二维码，安卓微信/浏览器扫码一键保存。"
            ) {
                Task { await model.startSendToAndroidFlow() }
            }

            ActionCard(
                icon: "arrow.down.circle.fill",
                tint: .green,
                badge: "免电脑 · 免安卓 App",
                title: "接收安卓动态照片",
                subtitle: "Android Motion Photo → iPhone Live Photo",
                detail: "开启本机二维码接收页，安卓选原图上传后自动封装为原生 iPhone 实况存入相册。"
            ) {
                Task { await model.startReceiveFromAndroidServer() }
            }

            HStack(alignment: .top, spacing: 8) {
                Image(systemName: "wifi")
                    .foregroundStyle(.secondary)
                    .font(.caption)
                Text("同一 Wi-Fi 或直接打开 iPhone「个人热点」让安卓连接均可高速直传，全程离线不经云端。\nWorks on the same Wi-Fi or iPhone Personal Hotspot — 100% offline.")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 4)
        }
    }

    private var pcBridgeCards: some View {
        VStack(spacing: 14) {
            ActionCard(
                icon: "qrcode.viewfinder",
                tint: .blue,
                badge: "PC → iPhone",
                title: "扫码接收电脑实况",
                subtitle: "Receive Lock Screen Live Photo from PC",
                detail: "扫描电脑端 LivePhoto Studio 的发送二维码，原画写入系统相册（支持锁屏动态壁纸）。"
            ) {
                model.startScan(for: .receiveFromPC)
            }

            ActionCard(
                icon: "square.and.arrow.up.fill",
                tint: .orange,
                badge: "iPhone → PC",
                title: "发实况原画到电脑",
                subtitle: "Send Unmodified .HEIC + .MOV to PC",
                detail: "扫描电脑端「扫码上传」二维码，无线发送完整实况原件到电脑工作台。"
            ) {
                model.startScan(for: .sendToPC)
            }

            VStack(alignment: .leading, spacing: 8) {
                Text("或粘贴电脑端传输链接 / Or paste PC link")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                HStack {
                    TextField("http://192.168.x.x:port/...", text: $model.manualURL)
                        .textFieldStyle(.roundedBorder)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    Button("接收") {
                        Task { await model.importFromScannedString(model.manualURL) }
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .padding(14)
            .background(Color(uiColor: .secondarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
    }

    @ViewBuilder
    private func activeSessionCard(_ session: ActiveDirectSession) -> some View {
        VStack(spacing: 14) {
            HStack {
                Label(
                    session.kind == .serveToAndroid
                        ? "iPhone → 安卓直传中"
                        : "等待安卓上传动态照片",
                    systemImage: session.kind == .serveToAndroid ? "antenna.radiowaves.left.and.right" : "tray.and.arrow.down.fill"
                )
                .font(.headline)
                .foregroundStyle(session.kind == .serveToAndroid ? .blue : .green)
                Spacer()
                Text(session.currentEndpoint.label)
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(Color.accentColor.opacity(0.14))
                    .clipShape(Capsule())
            }

            if session.endpoints.count > 1 {
                Picker("Network", selection: Binding(
                    get: { session.selectedEndpointIndex },
                    set: { model.selectEndpoint(index: $0) }
                )) {
                    ForEach(Array(session.endpoints.enumerated()), id: \.offset) { idx, ep in
                        Text("\(ep.label) \(ep.ip)").tag(idx)
                    }
                }
                .pickerStyle(.segmented)
            }

            if let qrImage = QRCodeGenerator.makeImage(from: session.shareURL) {
                Image(uiImage: qrImage)
                    .interpolation(.none)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 220, height: 220)
                    .padding(12)
                    .background(Color.white)
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                    .shadow(color: .black.opacity(0.08), radius: 6, y: 2)
            }

            if let preview = model.previewImage {
                HStack(spacing: 12) {
                    Image(uiImage: preview)
                        .resizable()
                        .scaledToFill()
                        .frame(width: 60, height: 60)
                        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(session.kind == .serveToAndroid ? session.filename : "最新已保存实况 / Latest Saved")
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                        Text(session.lastEventText)
                            .font(.caption)
                            .foregroundStyle(model.isSuccess ? .green : .secondary)
                    }
                    Spacer()
                }
                .padding(10)
                .background(Color(uiColor: .tertiarySystemGroupedBackground))
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            } else {
                Text(session.lastEventText)
                    .font(.subheadline)
                    .foregroundStyle(model.isSuccess ? .green : .secondary)
                    .multilineTextAlignment(.center)
            }

            Text(model.status)
                .font(.caption)
                .foregroundStyle(model.isError ? .red : (model.isSuccess ? .green : .secondary))
                .multilineTextAlignment(.center)

            HStack(spacing: 8) {
                Text(session.shareURL)
                    .font(.system(.caption2, design: .monospaced))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer()
                Button(model.copiedLinkToast ? "已复制" : "复制链接") {
                    model.copySessionURL()
                }
                .font(.caption.weight(.semibold))
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(Color(uiColor: .tertiarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))

            Button(role: .destructive) {
                model.stopDirectServer()
                model.status = "已停止局域网传输服务。\nLocal transfer server stopped."
                model.isError = false
            } label: {
                Label("停止分享 / Stop Server", systemImage: "stop.circle.fill")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(.red)
            .controlSize(.large)
        }
        .padding(16)
        .background(Color(uiColor: .secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}

private struct ActionCard: View {
    let icon: String
    let tint: Color
    let badge: String
    let title: String
    let subtitle: String
    let detail: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Image(systemName: icon)
                        .font(.title2.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(width: 42, height: 42)
                        .background(tint)
                        .clipShape(RoundedRectangle(cornerRadius: 11, style: .continuous))

                    VStack(alignment: .leading, spacing: 2) {
                        Text(badge)
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(tint)
                        Text(title)
                            .font(.headline)
                            .foregroundStyle(.primary)
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Image(systemName: "chevron.right")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }

                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.leading)
            }
            .padding(15)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(uiColor: .secondarySystemGroupedBackground))
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
        .buttonStyle(.plain)
    }
}

// MARK: - PHPicker & QR Scanner Bridges

struct LivePhotoPickerView: UIViewControllerRepresentable {
    let allowVideos: Bool
    let onPicked: (String?) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(onPicked: onPicked)
    }

    func makeUIViewController(context: Context) -> PHPickerViewController {
        var config = PHPickerConfiguration(photoLibrary: .shared())
        config.selectionLimit = 1
        config.filter = allowVideos ? .any(of: [.livePhotos, .videos]) : .livePhotos
        config.preferredAssetRepresentationMode = .current
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ uiViewController: PHPickerViewController, context: Context) {}

    final class Coordinator: NSObject, PHPickerViewControllerDelegate {
        let onPicked: (String?) -> Void
        init(onPicked: @escaping (String?) -> Void) { self.onPicked = onPicked }

        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            onPicked(results.first?.assetIdentifier)
        }
    }
}

struct QRScannerView: UIViewControllerRepresentable {
    let onScanned: (String) -> Void

    func makeUIViewController(context: Context) -> ScannerController {
        let controller = ScannerController()
        controller.onScanned = onScanned
        return controller
    }

    func updateUIViewController(_ uiViewController: ScannerController, context: Context) {}
}

final class ScannerController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onScanned: ((String) -> Void)?
    private let session = AVCaptureSession()
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var didFinish = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input) else { return }
        session.addInput(input)

        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else { return }
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        output.metadataObjectTypes = [.qr]

        let preview = AVCaptureVideoPreviewLayer(session: session)
        preview.frame = view.bounds
        preview.videoGravity = .resizeAspectFill
        view.layer.addSublayer(preview)
        previewLayer = preview

        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            self?.session.startRunning()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        if session.isRunning { session.stopRunning() }
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard !didFinish,
              let obj = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              let value = obj.stringValue else { return }
        didFinish = true
        session.stopRunning()
        onScanned?(value)
    }
}
