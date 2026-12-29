@preconcurrency import AVFoundation
import CoreGraphics
import CoreMedia
import Foundation

/// QuickTime metadata format & payload builders required for iOS 17+ Lock Screen Live Wallpapers.
///
/// Paired Live Photo `.mov` files require all three metadata entries:
/// 1. Top-level `com.apple.quicktime.content.identifier` matching the cover still's `MakerApple["17"]`
/// 2. Timed `still-image-time` + `live-photo-still-image-transform`
/// 3. Per-frame `live-photo-info` (136-byte v3 records with `cfgv` + `dims` setup atoms)
enum LockScreenMetadata {
    // MARK: - Identifiers

    static let livePhotoInfoIdentifier = "mdta/com.apple.quicktime.live-photo-info"
    static let livePhotoInfoDataType = "com.apple.quicktime.com.apple.quicktime.live-photo-info"
    static let livePhotoInfoFormatVersion = "446.5.3"
    static let stillImageTimeIdentifier = "mdta/com.apple.quicktime.still-image-time"
    static let stillImageTransformIdentifier = "mdta/com.apple.quicktime.live-photo-still-image-transform"

    // MARK: - Frame Timing Discovery

    /// Collects display-ordered presentation time ranges for every video frame using output PTS.
    static func collectFrameTimes(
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

    // MARK: - Format Descriptions

    /// Creates a boxed QuickTime metadata format description from identifier/data-type pairs.
    static func createMetadataFormat(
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

    /// Registers the custom `live-photo-info` data type and constructs its `cfgv` + `dims` format description.
    static func createLivePhotoInfoFormat(frameSize: CGSize) throws -> CMMetadataFormatDescription {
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

    // MARK: - Metadata Items & Payloads

    /// Builds a 136-byte little-endian version-3 `live-photo-info` payload with identity transform.
    static func livePhotoInfoEntry(secondsIntoClip: Double) -> Data {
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

    /// Creates a top-level QuickTime `content.identifier` metadata item.
    static func makeContentIdentifierItem(assetId: String) -> AVMetadataItem {
        makeMovieItem("com.apple.quicktime.content.identifier", assetId)
    }

    /// Creates a top-level QuickTime text item.
    static func makeMovieItem(_ key: String, _ value: String) -> AVMetadataItem {
        let item = AVMutableMetadataItem()
        item.keySpace = .quickTimeMetadata
        item.key = key as NSString
        item.value = value as NSString
        item.dataType = kCMMetadataBaseDataType_UTF8 as String
        return item
    }

    /// Creates a typed timed metadata item for `AVAssetWriterInputMetadataAdaptor`.
    static func makeMetadataItem(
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

    /// Converts a CoreMedia `FourCharCode` to its trimmed 4-character ASCII string.
    static func fourCCString(_ code: FourCharCode) -> String {
        let bytes: [UInt8] = [
            UInt8((code >> 24) & 0xFF),
            UInt8((code >> 16) & 0xFF),
            UInt8((code >> 8) & 0xFF),
            UInt8(code & 0xFF),
        ]
        return String(bytes: bytes, encoding: .ascii)?.trimmingCharacters(in: .whitespaces) ?? ""
    }
}
