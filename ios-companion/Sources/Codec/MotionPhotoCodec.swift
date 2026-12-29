import Foundation

// MARK: - Protocol

/// Contract for encoding and decoding Android Motion Photo containers (`MVIMG_*.jpg`).
protocol MotionPhotoCoding: Sendable {
    func build(jpegData: Data, mp4Data: Data, keyframeOffsetSec: Double) throws -> Data
    func parse(_ data: Data) throws -> ParsedMotionPhoto
    func looksLikeISOVideo(_ data: Data) -> Bool
}

// MARK: - Pure-Swift Implementation

/// Pure-Swift Android Motion Photo builder and parser.
///
/// Supports Google Pixel (XMP v2 `Container:Directory` + XMP v1 `MicroVideo`), Samsung
/// (`MotionPhoto_Data`), Xiaomi, OPPO, and vivo containers, with a fallback scan for JPEG EOI
/// (`FF D9`) followed by an ISO BMFF `ftyp` box.
struct MotionPhotoCodec: MotionPhotoCoding {
    private static let xmpHeader: [UInt8] = Array("http://ns.adobe.com/xap/1.0/".utf8) + [0x00]
    private static let ftypBytes: [UInt8] = [0x66, 0x74, 0x79, 0x70] // "ftyp"
    private static let samsungMarker: [UInt8] = Array("MotionPhoto_Data".utf8)

    // MARK: Protocol Forwarding

    func build(jpegData: Data, mp4Data: Data, keyframeOffsetSec: Double) throws -> Data {
        try Self.build(jpegData: jpegData, mp4Data: mp4Data, keyframeOffsetSec: keyframeOffsetSec)
    }

    func parse(_ data: Data) throws -> ParsedMotionPhoto {
        try Self.parse(data)
    }

    func looksLikeISOVideo(_ data: Data) -> Bool {
        Self.looksLikeISOVideo(data)
    }

    // MARK: Builder (XMP v2 + XMP v1)

    /// Strips any pre-existing XMP APP1 segment while preserving EXIF, injects Google XMP v2 + v1
    /// Motion Photo metadata, and appends Samsung's SEFT trailer (`MotionPhoto_Data` +
    /// `MotionPhoto_Version="mpv3"` + `SEFH`/`SEFT`) for Samsung Gallery (One UI) and Google Photos / Pixel.
    /// `AndroidBrands` adds the marks for Xiaomi, OPPO and vivo.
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

        let motionDataTagID: [UInt8] = [0x00, 0x00, 0x30, 0x0A]
        let motionVerTagID: [UInt8] = [0x00, 0x00, 0x31, 0x0A]
        let motionDataName = Array("MotionPhoto_Data".utf8)
        let motionVerName = Array("MotionPhoto_Version".utf8)
        let motionVerValue = Array("mpv3".utf8)
        let sefhVersion: UInt32 = 107

        let imagePadding = 4 + 4 + motionDataName.count // 24 bytes before mp4Data[0]
        let tag1Len = imagePadding + mp4Data.count
        let tag2Len = 4 + 4 + motionVerName.count + motionVerValue.count // 31 bytes
        let sefhBodyLen = 4 + 4 + 4 + 12 + 12 // 36 bytes
        let sefhTotalLen = sefhBodyLen + 4 + 4 // 44 bytes
        let xmpVideoLen = mp4Data.count + tag2Len + sefhTotalLen // V + 75

        let xmpXML =
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"LivePhoto Studio\">" +
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">" +
            "<rdf:Description rdf:about=\"\" " +
            "xmlns:GCamera=\"http://ns.google.com/photos/1.0/camera/\" " +
            "xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" " +
            "xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" " +
            AndroidBrands.xmp(ptsUs: ptsUs, videoLength: xmpVideoLen) +
            "GCamera:MotionPhoto=\"1\" " +
            "GCamera:MotionPhotoVersion=\"1\" " +
            "GCamera:MotionPhotoPresentationTimestampUs=\"\(ptsUs)\" " +
            "GCamera:MicroVideo=\"1\" " +
            "GCamera:MicroVideoVersion=\"1\" " +
            "GCamera:MicroVideoOffset=\"\(xmpVideoLen)\" " +
            "GCamera:MicroVideoPresentationTimestampUs=\"\(ptsUs)\">" +
            "<Container:Directory>" +
            "<rdf:Seq>" +
            "<rdf:li rdf:parseType=\"Resource\">" +
            "<Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\" Item:Length=\"0\" Item:Padding=\"\(imagePadding)\"/>" +
            "</rdf:li>" +
            "<rdf:li rdf:parseType=\"Resource\">" +
            "<Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"\(xmpVideoLen)\" Item:Padding=\"0\"/>" +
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

        let (cleanedJPEG, insertPos) = stripExistingXMPAndFindInsert(AndroidBrands.addExif(to: jpeg))

        var out = Data()
        out.reserveCapacity(cleanedJPEG.count + 4 + payloadLen + tag1Len + tag2Len + sefhTotalLen)
        out.append(contentsOf: cleanedJPEG[0..<insertPos])
        out.append(0xFF)
        out.append(0xE1)
        out.append(UInt8((segmentLen >> 8) & 0xFF))
        out.append(UInt8(segmentLen & 0xFF))
        out.append(contentsOf: xmpHeader)
        out.append(contentsOf: xmpXMLBytes)
        out.append(contentsOf: cleanedJPEG[insertPos..<cleanedJPEG.count])

        // Tag 1: MotionPhoto_Data
        out.append(contentsOf: motionDataTagID)
        appendLE32(&out, UInt32(motionDataName.count))
        out.append(contentsOf: motionDataName)
        out.append(mp4Data)

        // Tag 2: MotionPhoto_Version = "mpv3"
        out.append(contentsOf: motionVerTagID)
        appendLE32(&out, UInt32(motionVerName.count))
        out.append(contentsOf: motionVerName)
        out.append(contentsOf: motionVerValue)

        // SEFH directory + SEFT footer
        out.append(contentsOf: "SEFH".utf8)
        appendLE32(&out, sefhVersion)
        appendLE32(&out, 2)
        // Entry 1: MotionPhoto_Data
        out.append(contentsOf: motionDataTagID)
        appendLE32(&out, UInt32(tag1Len + tag2Len))
        appendLE32(&out, UInt32(tag1Len))
        // Entry 2: MotionPhoto_Version
        out.append(contentsOf: motionVerTagID)
        appendLE32(&out, UInt32(tag2Len))
        appendLE32(&out, UInt32(tag2Len))
        // SEFH body length + SEFT magic
        appendLE32(&out, UInt32(sefhBodyLen))
        out.append(contentsOf: "SEFT".utf8)

        return out
    }

    // MARK: Parser (XMP v2/v1 + Samsung MotionPhoto_Data + EOI Fallback)

    /// Splits an Android Motion Photo `.jpg` into its still JPEG and embedded MP4 video.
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
                    let mp4End = trimSamsungSEFTail(in: bytes, videoStart: split)
                    return ParsedMotionPhoto(
                        jpegData: Data(bytes[0..<jpegEnd]),
                        mp4Data: Data(bytes[split..<mp4End]),
                        presentationTimestampUs: ptsUs
                    )
                }
                // Some vendors add a tiny padding gap between EOI and ftyp; scan a narrow window.
                let scanLow = max(4, split - 64)
                let scanHigh = min(bytes.count - 12, split + 64)
                if scanLow <= scanHigh {
                    for offset in scanLow...scanHigh where isValidFtypBox(in: bytes, at: offset) {
                        let jpegEnd = trimTrailingBytesToEOI(in: bytes, upperBound: offset)
                        let mp4End = trimSamsungSEFTail(in: bytes, videoStart: offset)
                        return ParsedMotionPhoto(
                            jpegData: Data(bytes[0..<jpegEnd]),
                            mp4Data: Data(bytes[offset..<mp4End]),
                            presentationTimestampUs: ptsUs
                        )
                    }
                }
            }
        }

        // 2. Check for Samsung `MotionPhoto_Data` trailer marker preceding the embedded MP4.
        if let samsungMatch = findSamsungMotionPhotoSplit(in: bytes) {
            let jpegEnd = trimTrailingBytesToEOI(in: bytes, upperBound: samsungMatch.markerOffset)
            let mp4End = trimSamsungSEFTail(in: bytes, videoStart: samsungMatch.mp4Offset)
            if jpegEnd >= 4 {
                return ParsedMotionPhoto(
                    jpegData: Data(bytes[0..<jpegEnd]),
                    mp4Data: Data(bytes[samsungMatch.mp4Offset..<mp4End]),
                    presentationTimestampUs: ptsUs
                )
            }
        }

        // 3. Fallback: scan for an ISO BMFF `ftyp` box located after a JPEG EOI (`FF D9`).
        if let fallbackSplit = findEmbeddedMP4Start(in: bytes) {
            let jpegEnd = trimTrailingBytesToEOI(in: bytes, upperBound: fallbackSplit)
            let mp4End = trimSamsungSEFTail(in: bytes, videoStart: fallbackSplit)
            guard jpegEnd >= 4 else {
                throw CompanionError.notMotionPhoto
            }
            return ParsedMotionPhoto(
                jpegData: Data(bytes[0..<jpegEnd]),
                mp4Data: Data(bytes[fallbackSplit..<mp4End]),
                presentationTimestampUs: ptsUs
            )
        }

        throw CompanionError.notMotionPhoto
    }

    /// Returns `true` when `data` starts with a plausible ISO BMFF `ftyp` box (MP4/MOV).
    static func looksLikeISOVideo(_ data: Data) -> Bool {
        guard data.count >= 16 else { return false }
        let header = [UInt8](data.prefix(16))
        return isValidFtypBox(in: header, at: 0, totalLength: data.count)
    }

    // MARK: Private JPEG & XMP Helpers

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

    private static func findSamsungMotionPhotoSplit(in bytes: [UInt8]) -> (markerOffset: Int, mp4Offset: Int)? {
        let markerLen = samsungMarker.count
        guard bytes.count >= markerLen + 16 else { return nil }
        let limit = bytes.count - markerLen - 12
        var pos = 4
        while pos <= limit {
            if bytes[pos] == samsungMarker[0] && matchesPrefix(bytes, at: pos, pattern: samsungMarker) {
                let afterMarker = pos + markerLen
                let windowEnd = min(bytes.count - 12, afterMarker + 32)
                if afterMarker <= windowEnd {
                    for candidate in afterMarker...windowEnd where isValidFtypBox(in: bytes, at: candidate) {
                        return (pos, candidate)
                    }
                }
            }
            pos += 1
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

    private static func appendLE32(_ out: inout Data, _ value: UInt32) {
        out.append(UInt8(value & 0xFF))
        out.append(UInt8((value >> 8) & 0xFF))
        out.append(UInt8((value >> 16) & 0xFF))
        out.append(UInt8((value >> 24) & 0xFF))
    }

    private static func readLE32(_ bytes: [UInt8], at offset: Int) -> Int {
        Int(bytes[offset])
            | (Int(bytes[offset + 1]) << 8)
            | (Int(bytes[offset + 2]) << 16)
            | (Int(bytes[offset + 3]) << 24)
    }

    private static func trimSamsungSEFTail(in bytes: [UInt8], videoStart: Int) -> Int {
        let count = bytes.count
        guard count >= 16,
              bytes[count - 4] == 0x53, // 'S'
              bytes[count - 3] == 0x45, // 'E'
              bytes[count - 2] == 0x46, // 'F'
              bytes[count - 1] == 0x54  // 'T'
        else {
            return count
        }
        let sefhLen = readLE32(bytes, at: count - 8)
        let sefhStart = count - 8 - sefhLen
        guard sefhLen >= 12,
              sefhStart >= 0,
              sefhStart + 12 <= count - 8,
              bytes[sefhStart] == 0x53,     // 'S'
              bytes[sefhStart + 1] == 0x45, // 'E'
              bytes[sefhStart + 2] == 0x46, // 'F'
              bytes[sefhStart + 3] == 0x48  // 'H'
        else {
            return count
        }
        let entryCount = readLE32(bytes, at: sefhStart + 8)
        for i in 0..<entryCount {
            let entry = sefhStart + 12 + i * 12
            guard entry + 12 <= count - 8 else { break }
            if bytes[entry] == 0x00 && bytes[entry + 1] == 0x00 && bytes[entry + 2] == 0x30 && bytes[entry + 3] == 0x0A {
                let backOffset = readLE32(bytes, at: entry + 4)
                let tagLen = readLE32(bytes, at: entry + 8)
                let tagStart = sefhStart - backOffset
                let tagEnd = tagStart + tagLen
                if tagStart >= 0 && videoStart >= tagStart && tagEnd > videoStart && tagEnd <= sefhStart {
                    return tagEnd
                }
            }
        }
        return count
    }
}
