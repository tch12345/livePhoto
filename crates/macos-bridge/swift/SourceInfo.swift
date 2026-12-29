import AVFoundation
import CryptoKit
import Foundation
import ImageIO

// What a video says about itself, and whether its picture was copied unchanged.

private struct SourceInfoPayload: Encodable {
    var created: String?
    var location: String?
    var make: String?
    var model: String?
}

/// The facts to write, already in the form each file stores. See `StoredInfo` in Rust.
struct StoredInfo: Decodable {
    var exif_date: String?
    var exif_offset: String?
    var movie_date: String?
    var location: String?
    var latitude: Double?
    var longitude: Double?
    var altitude: Double?
    var make: String?
    var model: String?

    static func decode(_ json: UnsafePointer<CChar>?) -> StoredInfo {
        guard let json else { return StoredInfo() }
        return (try? JSONDecoder().decode(StoredInfo.self, from: Data(String(cString: json).utf8))) ?? StoredInfo()
    }

    var gps: [CFString: Any]? {
        guard let latitude, let longitude else { return nil }
        var gps: [CFString: Any] = [
            kCGImagePropertyGPSLatitude: abs(latitude),
            kCGImagePropertyGPSLatitudeRef: latitude < 0 ? "S" : "N",
            kCGImagePropertyGPSLongitude: abs(longitude),
            kCGImagePropertyGPSLongitudeRef: longitude < 0 ? "W" : "E",
        ]
        if let altitude {
            gps[kCGImagePropertyGPSAltitude] = abs(altitude)
            gps[kCGImagePropertyGPSAltitudeRef] = altitude < 0 ? 1 : 0
        }
        return gps
    }

    var movieItems: [AVMetadataItem] {
        [
            ("com.apple.quicktime.creationdate", movie_date),
            ("com.apple.quicktime.location.ISO6709", location),
            ("com.apple.quicktime.make", make),
            ("com.apple.quicktime.model", model),
        ].compactMap { key, value in
            guard let value else { return nil }
            let item = AVMutableMetadataItem()
            item.keySpace = .quickTimeMetadata
            item.key = key as NSString
            item.value = value as NSString
            item.dataType = kCMMetadataBaseDataType_UTF8 as String
            return item
        }
    }
}

@_cdecl("lp_source_info")
public func lp_source_info(_ pathPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr else { return jsonError("internal", "Null file path") }
    let asset = AVURLAsset(url: URL(fileURLWithPath: String(cString: pathPtr)))
    do {
        return jsonSuccess(try runBlocking {
            let common = try await asset.load(.commonMetadata)
            let all = try await asset.load(.metadata)
            func text(_ identifier: AVMetadataIdentifier, android: String? = nil) async throws -> String? {
                if let item = AVMetadataItem.metadataItems(from: common, filteredByIdentifier: identifier).first {
                    return try await item.load(.stringValue)
                }
                guard let android else { return nil }
                return try await all.first { $0.identifier?.rawValue == "mdta/\(android)" }?.load(.stringValue)
            }
            var info = SourceInfoPayload(
                created: try await text(.commonIdentifierCreationDate),
                location: try await text(.commonIdentifierLocation),
                make: try await text(.commonIdentifierMake, android: "com.android.manufacturer"),
                model: try await text(.commonIdentifierModel, android: "com.android.model")
            )
            // Android phones only set the clock of the movie itself.
            if info.created == nil, let date = try await asset.load(.creationDate)?.load(.dateValue) {
                let format = ISO8601DateFormatter()
                format.timeZone = .current
                info.created = format.string(from: date)
            }
            return info
        })
    } catch {
        return jsonError(error, fallback: "read_failed")
    }
}

/// A fingerprint of every stored picture, in the order of the file.
private func pictureHashes(_ asset: AVURLAsset, in range: CMTimeRange?) throws -> [SHA256.Digest] {
    guard let track = try runBlocking({ try await asset.loadTracks(withMediaType: .video).first }) else {
        throw BridgeFailure(code: "no_video", detail: "No video track in the file")
    }
    let reader = try AVAssetReader(asset: asset)
    if let range { reader.timeRange = range }
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
    guard reader.canAdd(output) else { throw BridgeFailure(code: "read_failed", detail: "Could not read the video track") }
    reader.add(output)
    guard reader.startReading() else {
        throw reader.error ?? BridgeFailure(code: "read_failed", detail: "Could not start reading")
    }
    var hashes: [SHA256.Digest] = []
    while let sample = output.copyNextSampleBuffer() {
        guard let block = CMSampleBufferGetDataBuffer(sample) else { continue }
        hashes.append(SHA256.hash(data: try block.dataBytes()))
    }
    guard reader.status == .completed else {
        throw reader.error ?? BridgeFailure(code: "read_failed", detail: "The video ended early")
    }
    return hashes
}

private struct CopyCheck: Encodable {
    let identical: Bool
}

/// Whether the stored pictures of `output` are, byte for byte, a run of those in `source`.
@_cdecl("lp_copied_exactly")
public func lp_copied_exactly(
    _ sourcePtr: UnsafePointer<CChar>?,
    _ outputPtr: UnsafePointer<CChar>?,
    _ startSec: Double,
    _ durationSec: Double
) -> UnsafeMutablePointer<CChar> {
    guard let sourcePtr, let outputPtr else { return jsonError("internal", "Null file path") }
    do {
        let range = CMTimeRange(
            start: CMTime(seconds: max(0, startSec), preferredTimescale: 600),
            duration: CMTime(seconds: durationSec + 1, preferredTimescale: 600)
        )
        let source = try pictureHashes(AVURLAsset(url: URL(fileURLWithPath: String(cString: sourcePtr))), in: range)
        let output = try pictureHashes(AVURLAsset(url: URL(fileURLWithPath: String(cString: outputPtr))), in: nil)
        let starts = source.indices.filter { source[$0] == output.first && $0 + output.count <= source.count }
        let identical = !output.isEmpty && starts.contains { source[$0..<$0 + output.count].elementsEqual(output) }
        return jsonSuccess(CopyCheck(identical: identical))
    } catch {
        return jsonError(error, fallback: "read_failed")
    }
}
