import Foundation
import AVFoundation
import CoreMedia
import CoreVideo
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers
import Photos
import AppKit
import ImageCaptureCore
import VideoToolbox

// MARK: - C ABI Helpers

private func makeCString(_ string: String) -> UnsafeMutablePointer<CChar> {
    return strdup(string)!
}

private struct SuccessEnvelope<P: Encodable>: Encodable {
    let ok: Bool
    let data: P
}

private struct ErrorEnvelope: Encodable {
    let ok: Bool
    let code: String
    let detail: String
}

/// An error the UI translates by `code` (see `problem.*` in ui/i18n/locales).
/// `detail` is for logs, plus the few messages that show the system's own explanation.
struct BridgeFailure: Error {
    let code: String
    let detail: String
}

func jsonSuccess<T: Encodable>(_ payload: T) -> UnsafeMutablePointer<CChar> {
    let encoder = JSONEncoder()
    if let data = try? encoder.encode(SuccessEnvelope(ok: true, data: payload)),
       let str = String(data: data, encoding: .utf8) {
        return makeCString(str)
    }
    return jsonError("internal", "Failed to encode JSON response")
}

func jsonError(_ code: String, _ detail: String) -> UnsafeMutablePointer<CChar> {
    if let data = try? JSONEncoder().encode(ErrorEnvelope(ok: false, code: code, detail: detail)),
       let str = String(data: data, encoding: .utf8) {
        return makeCString(str)
    }
    return makeCString("{\"ok\":false,\"code\":\"internal\",\"detail\":\"Unknown serialization error\"}")
}

func jsonError(_ error: Error, fallback code: String) -> UnsafeMutablePointer<CChar> {
    if let failure = error as? BridgeFailure {
        return jsonError(failure.code, failure.detail)
    }
    return jsonError(code, error.localizedDescription)
}

/// Bridges an async macOS 13+ AVFoundation load call to a synchronous C ABI entry point.
func runBlocking<T>(_ operation: @escaping () async throws -> T) throws -> T {
    let semaphore = DispatchSemaphore(value: 0)
    var outcome: Result<T, Error>!
    Task.detached(priority: .userInitiated) {
        do {
            outcome = .success(try await operation())
        } catch {
            outcome = .failure(error)
        }
        semaphore.signal()
    }
    semaphore.wait()
    return try outcome.get()
}

struct LoadedAssetMetadata {
    let durationSec: Double
    let videoTrack: AVAssetTrack
    let audioTrack: AVAssetTrack?
    let preferredTransform: CGAffineTransform
    let naturalSize: CGSize
    let nominalFrameRate: Float
    let videoFormatDescriptions: [CMFormatDescription]
    let audioFormatDescriptions: [CMFormatDescription]
}

func loadAssetMetadata(_ asset: AVURLAsset) throws -> LoadedAssetMetadata {
    try runBlocking {
        let duration = try await asset.load(.duration)
        let videoTracks = try await asset.loadTracks(withMediaType: .video)
        guard let videoTrack = videoTracks.first else {
            throw BridgeFailure(code: "no_video", detail: "No video track in the file")
        }
        let audioTracks = try await asset.loadTracks(withMediaType: .audio)
        let audioTrack = audioTracks.first

        let (preferredTransform, naturalSize, nominalFrameRate, videoFormatDescs) = try await videoTrack.load(
            .preferredTransform,
            .naturalSize,
            .nominalFrameRate,
            .formatDescriptions
        )
        let audioFormatDescs: [CMFormatDescription]
        if let audioTrack = audioTrack {
            audioFormatDescs = try await audioTrack.load(.formatDescriptions)
        } else {
            audioFormatDescs = []
        }

        return LoadedAssetMetadata(
            durationSec: CMTimeGetSeconds(duration),
            videoTrack: videoTrack,
            audioTrack: audioTrack,
            preferredTransform: preferredTransform,
            naturalSize: naturalSize,
            nominalFrameRate: nominalFrameRate,
            videoFormatDescriptions: videoFormatDescs,
            audioFormatDescriptions: audioFormatDescs
        )
    }
}

@_cdecl("lp_free_string")
public func lp_free_string(_ ptr: UnsafeMutablePointer<CChar>?) {
    if let ptr = ptr {
        free(ptr)
    }
}

// MARK: - Helpers

private func fourCCString(_ code: FourCharCode) -> String {
    let bytes: [UInt8] = [
        UInt8((code >> 24) & 0xFF),
        UInt8((code >> 16) & 0xFF),
        UInt8((code >> 8) & 0xFF),
        UInt8(code & 0xFF),
    ]
    return String(bytes: bytes, encoding: .ascii)?.trimmingCharacters(in: .whitespaces) ?? "unknown"
}

func rotationDegrees(from transform: CGAffineTransform) -> Int32 {
    let angle = atan2(transform.b, transform.a)
    let degrees = Int32(round(angle * 180.0 / .pi))
    let normalized = ((degrees % 360) + 360) % 360
    return normalized
}

// MARK: - 1. Probe Video Metadata

private struct ProbePayload: Encodable {
    let path: String
    let file_name: String
    let file_size_bytes: UInt64
    let duration_sec: Double
    let width: UInt32
    let height: UInt32
    let fps: Double
    let codec: String
    let is_passthrough_compatible: Bool
    let is_hdr: Bool
    let rotation_degrees: Int32
    let has_audio: Bool
}

@_cdecl("lp_probe_video")
public func lp_probe_video(_ pathPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr = pathPtr else {
        return jsonError("internal", "Video path pointer is null")
    }
    let path = String(cString: pathPtr)
    let url = URL(fileURLWithPath: path)
    guard FileManager.default.fileExists(atPath: path) else {
        return jsonError("file_missing", path)
    }

    let asset = AVURLAsset(url: url)
    let loaded: LoadedAssetMetadata
    do {
        loaded = try loadAssetMetadata(asset)
    } catch {
        return jsonError(error, fallback: "read_failed")
    }

    let durationSec = loaded.durationSec
    let transform = loaded.preferredTransform
    let naturalSize = loaded.naturalSize
    let transformedSize = naturalSize.applying(transform)
    let width = UInt32(abs(round(transformedSize.width)))
    let height = UInt32(abs(round(transformedSize.height)))
    let fps = Double(loaded.nominalFrameRate)
    let rot = rotationDegrees(from: transform)
    let hasAudio = loaded.audioTrack != nil

    var codecName = "unknown"
    var passthroughCompatible = false
    var isHdr = false

    if let desc = loaded.videoFormatDescriptions.first {
        let subType = CMFormatDescriptionGetMediaSubType(desc)
        let fourCC = fourCCString(subType).lowercased()
        switch fourCC {
        case "avc1", "avc3":
            codecName = "h264"
            passthroughCompatible = true
        case "hvc1", "hev1":
            codecName = "hevc"
            passthroughCompatible = true
        default:
            codecName = fourCC
            passthroughCompatible = false
        }

        if let extensions = CMFormatDescriptionGetExtensions(desc) as? [String: Any],
           let transfer = extensions[kCVImageBufferTransferFunctionKey as String] as? String {
            if transfer == (kCVImageBufferTransferFunction_ITU_R_2100_HLG as String) ||
               transfer == (kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ as String) {
                isHdr = true
            }
        }
    }

    let attrs = try? FileManager.default.attributesOfItem(atPath: path)
    let fileSize = (attrs?[.size] as? NSNumber)?.uint64Value ?? 0

    let payload = ProbePayload(
        path: path,
        file_name: url.lastPathComponent,
        file_size_bytes: fileSize,
        duration_sec: durationSec.isFinite ? durationSec : 0.0,
        width: width,
        height: height,
        fps: fps > 0 ? fps : 30.0,
        codec: codecName,
        is_passthrough_compatible: passthroughCompatible,
        is_hdr: isHdr,
        rotation_degrees: rot,
        has_audio: hasAudio
    )
    return jsonSuccess(payload)
}

// MARK: - 2. Exact Keyframe Preview (Base64 Data URL)

private struct FramePreviewPayload: Encodable {
    let data_url: String
    let actual_time_sec: Double
}

@_cdecl("lp_extract_frame_data_url")
public func lp_extract_frame_data_url(
    _ pathPtr: UnsafePointer<CChar>?,
    _ timeSec: Double,
    _ maxWidth: UInt32
) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr = pathPtr else {
        return jsonError("internal", "Video path pointer is null")
    }
    let path = String(cString: pathPtr)
    let url = URL(fileURLWithPath: path)
    let asset = AVURLAsset(url: url)

    let generator = AVAssetImageGenerator(asset: asset)
    generator.appliesPreferredTrackTransform = true
    generator.requestedTimeToleranceBefore = .zero
    generator.requestedTimeToleranceAfter = .zero
    if maxWidth > 0 {
        generator.maximumSize = CGSize(width: CGFloat(maxWidth), height: CGFloat(maxWidth))
    }

    let targetTime = CMTime(seconds: max(0.0, timeSec), preferredTimescale: 600)
    var actualTime = CMTime.zero

    do {
        let cgImage = try generator.copyCGImage(at: targetTime, actualTime: &actualTime)
        return jsonSuccess(FramePreviewPayload(
            data_url: try jpegDataURL(cgImage),
            actual_time_sec: CMTimeGetSeconds(actualTime)
        ))
    } catch {
        return jsonError(error, fallback: "frame_failed")
    }
}

private func jpegDataURL(_ image: CGImage) throws -> String {
    let data = NSMutableData()
    guard let dest = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else {
        throw BridgeFailure(code: "frame_failed", detail: "Could not create the preview encoder")
    }
    let opts: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: 0.85]
    CGImageDestinationAddImage(dest, image, opts as CFDictionary)
    guard CGImageDestinationFinalize(dest) else {
        throw BridgeFailure(code: "frame_failed", detail: "Could not encode the preview")
    }
    return "data:image/jpeg;base64,\((data as Data).base64EncodedString())"
}

/// A small JPEG of a finished cover photo, no longer than `maxSize` on its long side.
@_cdecl("lp_image_thumbnail_data_url")
public func lp_image_thumbnail_data_url(
    _ pathPtr: UnsafePointer<CChar>?,
    _ maxSize: UInt32
) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr else { return jsonError("internal", "Image path pointer is null") }
    let path = String(cString: pathPtr)
    guard FileManager.default.fileExists(atPath: path) else { return jsonError("file_missing", path) }
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: Int(maxSize),
    ]
    guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
          let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else {
        return jsonError("frame_failed", "Could not read the cover photo")
    }
    do {
        return jsonSuccess(try jpegDataURL(image))
    } catch {
        return jsonError(error, fallback: "frame_failed")
    }
}

// MARK: - 3. Lossless Video -> Live Photo Conversion (0 Dropped Frames, 100% Quality)

private struct ConversionPayload: Encodable {
    let asset_id: String
    let image_path: String
    let video_path: String
    let pvt_path: String
    let mode: String
    let duration_sec: Double
    let keyframe_offset_sec: Double
    let width: UInt32
    let height: UInt32
    let fps: Double
    let frame_count: UInt32
    let dropped_frames: UInt32
}

/// What every cover photo carries: the ID it shares with its movie, and a date, which Photos sorts by.
/// The date is the one of the video when `info` has it, otherwise now.
func coverProperties(assetIdentifier: String, info: StoredInfo) -> CFDictionary {
    let now = Date()
    let format = DateFormatter()
    format.locale = Locale(identifier: "en_US_POSIX")
    format.dateFormat = "yyyy:MM:dd HH:mm:ss"
    let today = format.string(from: now)
    format.dateFormat = "xxx"
    let date = info.exif_date ?? today
    let offset = info.exif_date == nil ? format.string(from: now) : info.exif_offset ?? "+00:00"
    var tiff: [CFString: Any] = [kCGImagePropertyTIFFDateTime: date]
    tiff[kCGImagePropertyTIFFMake] = info.make
    tiff[kCGImagePropertyTIFFModel] = info.model
    var properties: [CFString: Any] = [
        kCGImageDestinationLossyCompressionQuality: 1.0,
        kCGImagePropertyMakerAppleDictionary: ["17": assetIdentifier],
        kCGImagePropertyTIFFDictionary: tiff,
        kCGImagePropertyExifDictionary: [
            kCGImagePropertyExifDateTimeOriginal: date,
            kCGImagePropertyExifDateTimeDigitized: date,
            kCGImagePropertyExifOffsetTime: offset,
            kCGImagePropertyExifOffsetTimeOriginal: offset,
            kCGImagePropertyExifOffsetTimeDigitized: offset,
        ],
    ]
    properties[kCGImagePropertyGPSDictionary] = info.gps
    return properties as CFDictionary
}

/// Writes the frame shown at `time`. Pass a moment inside the frame, not its exact start: rounding could
/// otherwise pick the frame before it.
func writeHeicKeyFrame(
    asset: AVURLAsset,
    at time: CMTime,
    assetIdentifier: String,
    info: StoredInfo,
    outputURL: URL
) throws {
    let generator = AVAssetImageGenerator(asset: asset)
    generator.appliesPreferredTrackTransform = true
    generator.requestedTimeToleranceBefore = .zero
    generator.requestedTimeToleranceAfter = .zero
    let cgImage = try generator.copyCGImage(at: time, actualTime: nil)

    guard let dest = CGImageDestinationCreateWithURL(outputURL as CFURL, UTType.heic.identifier as CFString, 1, nil) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not create the HEIC file")
    }
    CGImageDestinationAddImage(dest, cgImage, coverProperties(assetIdentifier: assetIdentifier, info: info))
    guard CGImageDestinationFinalize(dest) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not write the HEIC file")
    }
}

// The Lock Screen only plays a Live Photo whose movie also describes its motion, as the Camera app does.
// Without these two entries iOS says "Motion Not Available", even though Photos plays it normally.
private let livePhotoInfoIdentifier = "mdta/com.apple.quicktime.live-photo-info"
private let livePhotoInfoDataType = "com.apple.quicktime.com.apple.quicktime.live-photo-info"
/// The iOS 17 release of the entry layout written by `livePhotoInfoEntry`.
private let livePhotoInfoFormatVersion = "446.5.3"
private let stillImageTimeIdentifier = "mdta/com.apple.quicktime.still-image-time"
private let stillImageTransformIdentifier = "mdta/com.apple.quicktime.live-photo-still-image-transform"

private func createMetadataFormat(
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
        throw BridgeFailure(code: "write_failed", detail: "Could not create a metadata format (\(status))")
    }
    return desc
}

/// `frameSize` is the size the frame transforms refer to. Without it, or without the version record,
/// iOS ignores every transform and reports the metadata as missing.
private func createLivePhotoInfoFormat(frameSize: CGSize) throws -> CMMetadataFormatDescription {
    if !CMMetadataDataTypeRegistryDataTypeIsRegistered(livePhotoInfoDataType as CFString) {
        let status = CMMetadataDataTypeRegistryRegisterDataType(
            livePhotoInfoDataType as CFString,
            description: "Live Photo frame info" as CFString,
            conformingDataTypes: [kCMMetadataBaseDataType_RawData] as CFArray
        )
        guard status == noErr else {
            throw BridgeFailure(code: "write_failed", detail: "Could not register the live-photo-info type (\(status))")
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

/// One version 3 `live-photo-info` entry: 136 little-endian bytes, all zero except the fields set here.
/// The source is an ordinary video, so the entry only says: this frame, at this time, with no camera
/// correction, blur or zoom to undo. Camera readings we do not have (exposure, focus) stay unset.
private func livePhotoInfoEntry(secondsIntoClip: Double) -> Data {
    var entry = Data(count: 136)
    func put<T>(_ value: T, at offset: Int) {
        withUnsafeBytes(of: value) { entry.replaceSubrange(offset..<offset + $0.count, with: $0) }
    }
    put(UInt32(3).littleEndian, at: 0x00) // layout version
    put(UInt16(0b1_1100).littleEndian, at: 0x2A) // present: centre motion, motion blur (both zero), zoom
    put(Float(1).bitPattern.littleEndian, at: 0x20) // zoom factor
    put(UInt16(0b111).littleEndian, at: 0x40) // the three fields below are present; iOS rejects an entry with no flags
    for diagonal in [0, 4, 8] { // 3x3 frame transform: identity
        put(Float(1).bitPattern.littleEndian, at: 0x44 + diagonal * 4)
    }
    let nanoseconds = UInt64(max(0, secondsIntoClip) * 1_000_000_000).littleEndian
    put(nanoseconds, at: 0x68) // presentation time
    put(nanoseconds, at: 0x70) // original presentation time
    return entry
}

private func metadataItem(_ identifier: String, dataType: String, value: NSCopying & NSObjectProtocol) -> AVMetadataItem {
    let item = AVMutableMetadataItem()
    item.identifier = AVMetadataIdentifier(identifier)
    item.dataType = dataType
    item.value = value
    return item
}

/// AVAssetReader can report `completed` for a cut-off file, mostly when the Mac is busy. So the frames
/// themselves must reach the end of the clip, or the end of the video if that comes first.
func requireFrames(upTo lastEnd: CMTime, of track: AVAssetTrack, in timeRange: CMTimeRange) throws {
    let trackEnd = track.segments.last { !$0.isEmpty }?.timeMapping.target.end ?? track.timeRange.end
    let expected = min(timeRange.end, trackEnd).seconds
    // One frame may lack a duration, and containers round their times.
    let tolerance = 0.1 + 1 / Double(max(1, track.nominalFrameRate))
    guard lastEnd.seconds >= expected - tolerance else {
        throw BridgeFailure(code: "read_failed", detail: "The video stops at \(lastEnd.seconds) s instead of \(expected) s")
    }
}

/// The time range of every frame shown in `timeRange`, in display order.
func frameTimes(of track: AVAssetTrack, in asset: AVAsset, timeRange: CMTimeRange) throws -> [CMTimeRange] {
    let reader = try AVAssetReader(asset: asset)
    reader.timeRange = timeRange
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else {
        throw BridgeFailure(code: "read_failed", detail: "Could not read the video track")
    }
    reader.add(output)
    guard reader.startReading() else {
        throw reader.error ?? BridgeFailure(code: "read_failed", detail: "Could not start reading the source")
    }
    var starts: [CMTime] = []
    var lastEnd = timeRange.start
    while let sample = output.copyNextSampleBuffer() {
        // When the frame is shown. Its stored time can be later, because of an edit list.
        let time = CMSampleBufferGetOutputPresentationTimeStamp(sample)
        if CMSampleBufferGetNumSamples(sample) > 0, time.isNumeric, time < timeRange.end {
            starts.append(time)
            let duration = CMSampleBufferGetOutputDuration(sample)
            lastEnd = max(lastEnd, duration.isNumeric ? CMTimeAdd(time, duration) : time)
        }
    }
    guard reader.status == .completed else {
        throw BridgeFailure(code: "read_failed", detail: reader.error?.localizedDescription ?? "The source could not be read completely")
    }
    try requireFrames(upTo: lastEnd, of: track, in: timeRange)
    starts.sort { $0 < $1 }
    // Decoding may start at an earlier key frame, so skip frames that end before the clip. The frame
    // already on screen when the clip begins counts from the start of the clip.
    return starts.enumerated().compactMap { index, frameStart in
        let start = max(frameStart, timeRange.start)
        let end = index + 1 < starts.count ? starts[index + 1] : timeRange.end
        return end > start ? CMTimeRange(start: start, end: end) : nil
    }
}

/// The part of the video to convert, kept inside the video.
private func clipRange(of loaded: LoadedAssetMetadata, startSec: Double, durationSec: Double) -> CMTimeRange {
    let start = max(0.0, min(startSec, max(0.0, loaded.durationSec - 0.1)))
    let length = max(0.5, min(durationSec, max(0.5, loaded.durationSec - start)))
    return CMTimeRange(
        start: CMTime(seconds: start, preferredTimescale: 600),
        duration: CMTime(seconds: length, preferredTimescale: 600)
    )
}

/// `cover` is one of `frames`, the frames shown in `timeRange`.
private func writePairedMovie(
    asset: AVURLAsset,
    loaded: LoadedAssetMetadata,
    timeRange: CMTimeRange,
    frames: [CMTimeRange],
    cover: CMTimeRange,
    assetIdentifier: String,
    usePassthrough: Bool,
    mute: Bool,
    info: StoredInfo,
    outputURL: URL
) throws -> (mode: String, actualDuration: Double, framesAppended: Int) {
    if FileManager.default.fileExists(atPath: outputURL.path) {
        try FileManager.default.removeItem(at: outputURL)
    }

    let videoTrack = loaded.videoTrack
    let reader = try AVAssetReader(asset: asset)
    reader.timeRange = timeRange

    let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mov)

    // Top-level QuickTime ContentIdentifier
    let idItem = AVMutableMetadataItem()
    idItem.keySpace = .quickTimeMetadata
    idItem.key = "com.apple.quicktime.content.identifier" as NSString
    idItem.value = assetIdentifier as NSString
    idItem.dataType = kCMMetadataBaseDataType_UTF8 as String
    writer.metadata = [idItem] + info.movieItems

    // Determine whether passthrough is valid for this track
    let formatDesc = loaded.videoFormatDescriptions.first
    let subType = formatDesc.map { fourCCString(CMFormatDescriptionGetMediaSubType($0)).lowercased() } ?? ""
    let canPassthrough = usePassthrough && (subType == "avc1" || subType == "avc3" || subType == "hvc1" || subType == "hev1")

    let videoOutputSettings: [String: Any]? = canPassthrough ? nil : [
        kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_32BGRA)
    ]
    let videoReaderOutput = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: videoOutputSettings)
    videoReaderOutput.alwaysCopiesSampleData = false
    guard reader.canAdd(videoReaderOutput) else {
        throw BridgeFailure(code: "read_failed", detail: "Could not read the video track")
    }
    reader.add(videoReaderOutput)

    let videoWriterSettings: [String: Any]?
    if canPassthrough {
        videoWriterSettings = nil
    } else {
        let natural = CGSize(width: abs(loaded.naturalSize.width), height: abs(loaded.naturalSize.height))
        videoWriterSettings = [
            AVVideoCodecKey: AVVideoCodecType.hevc,
            AVVideoWidthKey: Int(natural.width),
            AVVideoHeightKey: Int(natural.height),
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: encodedBitRate,
                kVTCompressionPropertyKey_DataRateLimits as String: encodedRateLimit,
                AVVideoExpectedSourceFrameRateKey: max(24, Int(round(loaded.nominalFrameRate))),
            ]
        ]
    }

    let videoWriterInput = AVAssetWriterInput(
        mediaType: .video,
        outputSettings: videoWriterSettings,
        sourceFormatHint: canPassthrough ? formatDesc : nil
    )
    videoWriterInput.expectsMediaDataInRealTime = false
    videoWriterInput.transform = loaded.preferredTransform
    // The writer counts 600 units a second by default, which cannot hold 29.97 fps exactly: a frame and its
    // live-photo-info entry were then rounded apart. The clock of the source holds every frame exactly.
    let sourceClock = max(600, try runBlocking { try await videoTrack.load(.naturalTimeScale) })
    videoWriterInput.mediaTimeScale = sourceClock
    guard writer.canAdd(videoWriterInput) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not add the video track")
    }
    writer.add(videoWriterInput)

    // Optional Audio Track (Passthrough)
    var audioReaderOutput: AVAssetReaderTrackOutput?
    var audioWriterInput: AVAssetWriterInput?
    if !mute, let audioTrack = loaded.audioTrack {
        let aDesc = loaded.audioFormatDescriptions.first
        let aReaderOut = AVAssetReaderTrackOutput(track: audioTrack, outputSettings: nil)
        aReaderOut.alwaysCopiesSampleData = false
        let aWriterIn = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: aDesc)
        aWriterIn.expectsMediaDataInRealTime = false
        if reader.canAdd(aReaderOut) && writer.canAdd(aWriterIn) {
            reader.add(aReaderOut)
            writer.add(aWriterIn)
            audioReaderOutput = aReaderOut
            audioWriterInput = aWriterIn
        }
    }

    // Per-frame motion description
    let infoWriterInput = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: try createLivePhotoInfoFormat(frameSize: loaded.naturalSize))
    infoWriterInput.expectsMediaDataInRealTime = false
    infoWriterInput.mediaTimeScale = sourceClock
    let infoAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: infoWriterInput)
    guard writer.canAdd(infoWriterInput) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not add the live-photo-info track")
    }
    writer.add(infoWriterInput)

    // Cover frame time, and how the cover lines up with the video (exactly: it is one of its frames)
    let metaFormat = try createMetadataFormat([
        (stillImageTimeIdentifier, kCMMetadataBaseDataType_SInt8 as String),
        (stillImageTransformIdentifier, kCMMetadataBaseDataType_PerspectiveTransformF64 as String),
    ])
    let metaWriterInput = AVAssetWriterInput(mediaType: .metadata, outputSettings: nil, sourceFormatHint: metaFormat)
    metaWriterInput.expectsMediaDataInRealTime = false
    let metaAdaptor = AVAssetWriterInputMetadataAdaptor(assetWriterInput: metaWriterInput)
    guard writer.canAdd(metaWriterInput) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not add the metadata track")
    }
    writer.add(metaWriterInput)

    guard reader.startReading() else {
        throw reader.error ?? BridgeFailure(code: "read_failed", detail: "Could not start reading the source")
    }
    guard writer.startWriting() else {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not start writing the movie")
    }
    writer.startSession(atSourceTime: timeRange.start)

    // The still-image-time entry must cover the exact time of the cover frame. The movie clock has 600 ticks
    // a second, so round down: an entry that starts even a little after the frame does not cover it.
    let stillItems = [
        metadataItem(stillImageTimeIdentifier, dataType: kCMMetadataBaseDataType_SInt8 as String, value: -1 as NSNumber),
        metadataItem(
            stillImageTransformIdentifier,
            dataType: kCMMetadataBaseDataType_PerspectiveTransformF64 as String,
            value: [1, 0, 0, 0, 1, 0, 0, 0, 1] as NSArray
        ),
    ]
    let stillStart = CMTimeConvertScale(cover.start, timescale: 600, method: .roundTowardZero)
    let stillRange = CMTimeRange(
        start: stillStart,
        duration: CMTime(value: 1, timescale: 600)
    )
    guard metaAdaptor.append(AVTimedMetadataGroup(items: stillItems, timeRange: stillRange)) else {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not write the cover frame time")
    }
    metaWriterInput.markAsFinished()

    let incompleteError = BridgeFailure(code: "read_failed", detail: "The source could not be read completely")
    let group = DispatchGroup()
    let queue = DispatchQueue(label: "com.livephotostudio.remux", qos: .userInitiated)
    var lastVideoEnd: CMTime = timeRange.start
    var framesAppended = 0
    var writeError: Error?

    // Pump video samples directly in source timeline (preserves B-frame DTS/PTS order & preroll GOP frames)
    group.enter()
    videoWriterInput.requestMediaDataWhenReady(on: queue) {
        while videoWriterInput.isReadyForMoreMediaData {
            if let sample = videoReaderOutput.copyNextSampleBuffer() {
                let pts = CMSampleBufferGetOutputPresentationTimeStamp(sample)
                let dur = CMSampleBufferGetDuration(sample)
                if pts.isValid && pts.isNumeric {
                    let sampleEnd = (dur.isValid && dur.isNumeric && dur.seconds > 0) ? CMTimeAdd(pts, dur) : pts
                    if CMTimeCompare(sampleEnd, lastVideoEnd) > 0 {
                        lastVideoEnd = sampleEnd
                    }
                }
                if !videoWriterInput.append(sample) {
                    writeError = writer.error ?? incompleteError
                    videoWriterInput.markAsFinished()
                    group.leave()
                    return
                }
                framesAppended += CMSampleBufferGetNumSamples(sample)
            } else {
                videoWriterInput.markAsFinished()
                group.leave()
                return
            }
        }
    }

    var nextFrame = 0
    group.enter()
    infoWriterInput.requestMediaDataWhenReady(on: queue) {
        while infoWriterInput.isReadyForMoreMediaData {
            guard nextFrame < frames.count else {
                infoWriterInput.markAsFinished()
                group.leave()
                return
            }
            let frame = frames[nextFrame]
            nextFrame += 1
            let entry = livePhotoInfoEntry(secondsIntoClip: CMTimeSubtract(frame.start, timeRange.start).seconds)
            let item = metadataItem(livePhotoInfoIdentifier, dataType: livePhotoInfoDataType, value: entry as NSData)
            if !infoAdaptor.append(AVTimedMetadataGroup(items: [item], timeRange: frame)) {
                writeError = writer.error ?? incompleteError
                infoWriterInput.markAsFinished()
                group.leave()
                return
            }
        }
    }

    // Pump audio samples if present (same source timeline as video)
    if let aOut = audioReaderOutput, let aIn = audioWriterInput {
        group.enter()
        aIn.requestMediaDataWhenReady(on: queue) {
            while aIn.isReadyForMoreMediaData {
                if let sample = aOut.copyNextSampleBuffer() {
                    if !aIn.append(sample) {
                        writeError = writer.error ?? incompleteError
                        aIn.markAsFinished()
                        group.leave()
                        return
                    }
                } else {
                    aIn.markAsFinished()
                    group.leave()
                    return
                }
            }
        }
    }

    // A failed writer stops asking for data, so waiting on the group alone could hang forever.
    while group.wait(timeout: .now() + 0.25) == .timedOut {
        if writer.status == .failed { break }
    }

    // copyNextSampleBuffer() returns nil both at the end and on failure; only the status tells them apart.
    if writer.status == .failed || writeError != nil || reader.status != .completed {
        let failure: Error
        if let error = writer.error ?? writeError {
            failure = BridgeFailure(code: "write_failed", detail: error.localizedDescription)
        } else {
            failure = BridgeFailure(code: "read_failed", detail: reader.error?.localizedDescription ?? incompleteError.detail)
        }
        reader.cancelReading()
        writer.cancelWriting()
        throw failure
    }

    do {
        try requireFrames(upTo: lastVideoEnd, of: videoTrack, in: timeRange)
    } catch {
        writer.cancelWriting()
        throw error
    }

    let finishSemaphore = DispatchSemaphore(value: 0)
    writer.finishWriting {
        finishSemaphore.signal()
    }
    finishSemaphore.wait()

    if writer.status != .completed {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not finish the movie")
    }

    // Frames copied only for decoding can lie after the clip; the player never shows them.
    let measuredDur = CMTimeSubtract(min(lastVideoEnd, timeRange.end), timeRange.start).seconds
    let actualDur = (measuredDur.isFinite && measuredDur > 0) ? measuredDur : timeRange.duration.seconds
    return (mode: canPassthrough ? "passthrough" : "hevc", actualDuration: actualDur, framesAppended: framesAppended)
}

/// Reopens the finished movie, checks its Live Photo metadata and returns how many video frames it holds.
private func verifyPairedMovie(at url: URL, assetIdentifier: String) throws -> Int {
    try runBlocking {
        func invalid(_ reason: String) -> BridgeFailure {
            BridgeFailure(code: "write_failed", detail: reason)
        }
        let movie = AVURLAsset(url: url)
        let identifiers = AVMetadataItem.metadataItems(
            from: try await movie.load(.metadata),
            filteredByIdentifier: .quickTimeMetadataContentIdentifier
        )
        guard try await identifiers.first?.load(.stringValue) == assetIdentifier else {
            throw invalid("The output has no Live Photo identifier")
        }
        var described: Set<String> = []
        for track in try await movie.loadTracks(withMediaType: .metadata) {
            for format in try await track.load(.formatDescriptions) {
                described.formUnion(CMMetadataFormatDescriptionGetIdentifiers(format) as? [String] ?? [])
            }
        }
        for required in [stillImageTimeIdentifier, stillImageTransformIdentifier, livePhotoInfoIdentifier]
        where !described.contains(required) {
            throw invalid("The output has no \(required)")
        }
        guard let track = try await movie.loadTracks(withMediaType: .video).first,
              let cursor = track.makeSampleCursorAtFirstSampleInDecodeOrder() else {
            throw invalid("The output has no video frames")
        }
        var frames = 1
        while cursor.stepInDecodeOrder(byCount: 1) == 1 { frames += 1 }
        return frames
    }
}

private func writePvtBundle(imageURL: URL, videoURL: URL, pvtURL: URL) throws {
    let fm = FileManager.default
    if fm.fileExists(atPath: pvtURL.path) {
        try fm.removeItem(at: pvtURL)
    }
    try fm.createDirectory(at: pvtURL, withIntermediateDirectories: true)
    try fm.copyItem(at: imageURL, to: pvtURL.appendingPathComponent(imageURL.lastPathComponent))
    try fm.copyItem(at: videoURL, to: pvtURL.appendingPathComponent(videoURL.lastPathComponent))

    let plist: [String: Any] = [
        "PFVideoComplementMetadataVersionKey": "1"
    ]
    let plistData = try PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0)
    try plistData.write(to: pvtURL.appendingPathComponent("metadata.plist"))
}

@_cdecl("lp_convert_video_to_live_photo")
public func lp_convert_video_to_live_photo(
    _ videoPathPtr: UnsafePointer<CChar>?,
    _ outputDirPtr: UnsafePointer<CChar>?,
    _ startSec: Double,
    _ durationSec: Double,
    _ keyframeSec: Double,
    _ losslessPassthrough: Bool,
    _ mute: Bool,
    _ infoPtr: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let videoPathPtr = videoPathPtr, let outputDirPtr = outputDirPtr else {
        return jsonError("internal", "Null argument")
    }

    let videoPath = String(cString: videoPathPtr)
    let outputDir = String(cString: outputDirPtr)
    let videoURL = URL(fileURLWithPath: videoPath)
    let outDirURL = URL(fileURLWithPath: outputDir, isDirectory: true)

    let asset = AVURLAsset(url: videoURL)
    let loaded: LoadedAssetMetadata
    do {
        loaded = try loadAssetMetadata(asset)
    } catch {
        return jsonError(error, fallback: "read_failed")
    }

    let info = StoredInfo.decode(infoPtr)
    let assetId = UUID().uuidString
    let stem = videoURL.deletingPathExtension().lastPathComponent
    let imageURL = outDirURL.appendingPathComponent("\(stem).heic")
    let movieURL = outDirURL.appendingPathComponent("\(stem).mov")
    let pvtURL = outDirURL.appendingPathComponent("\(stem).pvt")

    do {
        try FileManager.default.createDirectory(at: outDirURL, withIntermediateDirectories: true)

        // 1. Write exact keyframe HEIC with Apple MakerNote key "17"
        // The cover is a real frame of the clip: the one on screen at the chosen moment.
        let timeRange = clipRange(of: loaded, startSec: startSec, durationSec: durationSec)
        let frames = try frameTimes(of: loaded.videoTrack, in: asset, timeRange: timeRange)
        guard let cover = frames.last(where: { $0.start.seconds <= keyframeSec + 0.001 }) ?? frames.first else {
            throw BridgeFailure(code: "read_failed", detail: "The clip has no frames")
        }
        try writeHeicKeyFrame(
            asset: asset,
            at: CMTimeAdd(cover.start, CMTimeMultiplyByRatio(cover.duration, multiplier: 1, divisor: 2)),
            assetIdentifier: assetId,
            info: info,
            outputURL: imageURL
        )

        // 2. Write lossless passthrough MOV with ContentIdentifier + still-image-time
        let keyframeOffset = CMTimeSubtract(cover.start, timeRange.start).seconds
        let (mode, actualDur, framesAppended) = try writePairedMovie(
            asset: asset,
            loaded: loaded,
            timeRange: timeRange,
            frames: frames,
            cover: cover,
            assetIdentifier: assetId,
            usePassthrough: losslessPassthrough,
            mute: mute,
            info: info,
            outputURL: movieURL
        )

        let frameCount = try verifyPairedMovie(at: movieURL, assetIdentifier: assetId)

        // 3. Create .pvt Live Photo bundle for Finder / AirDrop convenience
        try writePvtBundle(imageURL: imageURL, videoURL: movieURL, pvtURL: pvtURL)

        let transformed = loaded.naturalSize.applying(loaded.preferredTransform)
        let width = UInt32(abs(round(transformed.width)))
        let height = UInt32(abs(round(transformed.height)))
        let fps = Double(loaded.nominalFrameRate)

        return jsonSuccess(ConversionPayload(
            asset_id: assetId,
            image_path: imageURL.path,
            video_path: movieURL.path,
            pvt_path: pvtURL.path,
            mode: mode,
            duration_sec: actualDur,
            keyframe_offset_sec: keyframeOffset,
            width: width,
            height: height,
            fps: fps > 0 ? fps : 30.0,
            frame_count: UInt32(frameCount),
            dropped_frames: UInt32(max(0, framesAppended - frameCount))
        ))
    } catch {
        return jsonError(error, fallback: "write_failed")
    }
}

// MARK: - 4. Import to macOS Photos (PhotoKit -> iCloud Photos Sync to iPhone)

private struct ActionPayload: Encodable {
    let success: Bool
    let channel: String
}

@_cdecl("lp_import_to_macos_photos")
public func lp_import_to_macos_photos(
    _ imagePathPtr: UnsafePointer<CChar>?,
    _ videoPathPtr: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let imagePathPtr = imagePathPtr, let videoPathPtr = videoPathPtr else {
        return jsonError("internal", "Null file path")
    }
    let imageURL = URL(fileURLWithPath: String(cString: imagePathPtr))
    let videoURL = URL(fileURLWithPath: String(cString: videoPathPtr))

    let authSem = DispatchSemaphore(value: 0)
    var authStatus: PHAuthorizationStatus = .notDetermined
    PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
        authStatus = status
        authSem.signal()
    }
    authSem.wait()

    guard authStatus == .authorized || authStatus == .limited else {
        return jsonError("photos_denied", "Photos access not granted")
    }

    let importSem = DispatchSemaphore(value: 0)
    var importError: Error?

    PHPhotoLibrary.shared().performChanges({
        let request = PHAssetCreationRequest.forAsset()
        let photoOpts = PHAssetResourceCreationOptions()
        photoOpts.shouldMoveFile = false
        let videoOpts = PHAssetResourceCreationOptions()
        videoOpts.shouldMoveFile = false
        request.addResource(with: .photo, fileURL: imageURL, options: photoOpts)
        request.addResource(with: .pairedVideo, fileURL: videoURL, options: videoOpts)
    }) { success, error in
        if !success {
            importError = error
        }
        importSem.signal()
    }
    importSem.wait()

    if let err = importError {
        return jsonError("photos_failed", err.localizedDescription)
    }

    return jsonSuccess(ActionPayload(
        success: true,
        channel: "photos_icloud"
    ))
}

// MARK: - 5. AirDrop Directly to iPhone

@_cdecl("lp_airdrop_live_photo")
public func lp_airdrop_live_photo(
    _ imagePathPtr: UnsafePointer<CChar>?,
    _ videoPathPtr: UnsafePointer<CChar>?,
    _ pvtPathPtr: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let imagePathPtr = imagePathPtr, let videoPathPtr = videoPathPtr else {
        return jsonError("internal", "Null file path")
    }
    let imageURL = URL(fileURLWithPath: String(cString: imagePathPtr))
    let videoURL = URL(fileURLWithPath: String(cString: videoPathPtr))
    let pvtURL = pvtPathPtr.map { URL(fileURLWithPath: String(cString: $0)) }

    var launched = false
    let sem = DispatchSemaphore(value: 0)

    DispatchQueue.main.async {
        if let service = NSSharingService(named: .sendViaAirDrop) {
            let items: [Any]
            if let pvt = pvtURL, FileManager.default.fileExists(atPath: pvt.path) {
                items = [pvt]
            } else {
                items = [imageURL, videoURL]
            }
            if service.canPerform(withItems: items) {
                service.perform(withItems: items)
                launched = true
            }
        }
        sem.signal()
    }
    sem.wait()

    if !launched {
        return jsonError("airdrop_unavailable", "AirDrop could not be opened")
    }

    return jsonSuccess(ActionPayload(
        success: true,
        channel: "airdrop"
    ))
}

// MARK: - 6. Reveal in Finder

@_cdecl("lp_reveal_in_finder")
public func lp_reveal_in_finder(_ pathPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr = pathPtr else {
        return jsonError("internal", "Null path")
    }
    let url = URL(fileURLWithPath: String(cString: pathPtr))
    DispatchQueue.main.async {
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }
    return jsonSuccess(ActionPayload(
        success: true,
        channel: "finder"
    ))
}

// MARK: - 7. Connected iPhone Video Browser & Import (ImageCaptureCore)

private struct DeviceVideoPayload: Encodable {
    let id: String
    let name: String
    let size_bytes: UInt64
    let duration_sec: Double
    let created_at: String
    let device_name: String
}

private struct PulledVideoPayload: Encodable {
    let local_path: String
}

private final class IPhoneCameraCoordinator: NSObject, ICDeviceBrowserDelegate, ICCameraDeviceDelegate {
    private let browser = ICDeviceBrowser()
    private var camera: ICCameraDevice?
    private let readySem = DispatchSemaphore(value: 0)
    private var signaledReady = false
    private var catalogReady = false
    private var sessionError: Error?

    override init() {
        super.init()
        browser.delegate = self
        let mask: UInt = ICDeviceTypeMask.camera.rawValue | ICDeviceLocationTypeMask.local.rawValue
        browser.browsedDeviceTypeMask = ICDeviceTypeMask(rawValue: mask) ?? .camera
    }

    private func signalReadyOnce() {
        if !signaledReady {
            signaledReady = true
            readySem.signal()
        }
    }

    func openFirstCamera(timeoutSec: Double = 5.0) throws -> ICCameraDevice {
        DispatchQueue.main.async {
            self.browser.start()
        }
        let waitResult = readySem.wait(timeout: .now() + timeoutSec)
        if let err = sessionError {
            cleanup()
            throw BridgeFailure(code: "device_locked", detail: err.localizedDescription)
        }
        guard let cam = camera else {
            cleanup()
            throw BridgeFailure(code: "device_not_found", detail: "No connected iPhone camera found")
        }
        if waitResult == .timedOut && !catalogReady {
            let hasFiles = !(cam.mediaFiles ?? []).isEmpty
            if !hasFiles {
                cleanup()
                throw BridgeFailure(code: "device_locked", detail: "Unlock iPhone and tap Trust This Computer")
            }
        }
        return cam
    }

    func cleanup() {
        let cam = self.camera
        DispatchQueue.main.async {
            cam?.requestCloseSession()
            self.browser.stop()
        }
    }

    // MARK: ICDeviceBrowserDelegate

    func deviceBrowser(_ browser: ICDeviceBrowser, didAdd device: ICDevice, moreComing: Bool) {
        guard self.camera == nil, let cam = device as? ICCameraDevice else { return }
        self.camera = cam
        cam.delegate = self
        cam.requestOpenSession()
    }

    func deviceBrowser(_ browser: ICDeviceBrowser, didRemove device: ICDevice, moreGoing: Bool) {
        if device === self.camera {
            self.camera = nil
            signalReadyOnce()
        }
    }

    // MARK: ICCameraDeviceDelegate

    func device(_ device: ICDevice, didOpenSessionWithError error: Error?) {
        if let error = error {
            self.sessionError = error
            signalReadyOnce()
        }
    }

    func device(_ device: ICDevice, didCloseSessionWithError error: Error?) {}

    func didRemove(_ device: ICDevice) {
        if device === self.camera {
            self.camera = nil
            signalReadyOnce()
        }
    }

    func deviceDidBecomeReady(withCompleteContentCatalog device: ICCameraDevice) {
        self.catalogReady = true
        signalReadyOnce()
    }

    func cameraDevice(_ camera: ICCameraDevice, didAdd items: [ICCameraItem]) {}
    func cameraDevice(_ camera: ICCameraDevice, didRemove items: [ICCameraItem]) {}
    func cameraDevice(_ camera: ICCameraDevice, didRenameItems items: [ICCameraItem]) {}
    func cameraDevice(_ camera: ICCameraDevice, didReceiveThumbnail thumbnail: CGImage?, for item: ICCameraItem, error: Error?) {}
    func cameraDevice(_ camera: ICCameraDevice, didReceiveMetadata metadata: [AnyHashable : Any]?, for item: ICCameraItem, error: Error?) {}
    func cameraDeviceDidChangeCapability(_ camera: ICCameraDevice) {}
    func cameraDevice(_ camera: ICCameraDevice, didReceivePTPEvent eventData: Data) {}
    func cameraDeviceDidRemoveAccessRestriction(_ device: ICDevice) {}
    func cameraDeviceDidEnableAccessRestriction(_ device: ICDevice) {}
}

private func isVideoCameraFile(_ file: ICCameraFile) -> Bool {
    if let uti = file.uti, let type = UTType(uti), type.conforms(to: .movie) {
        return true
    }
    let ext = (file.name ?? "").lowercased()
    return ext.hasSuffix(".mov") || ext.hasSuffix(".mp4") || ext.hasSuffix(".m4v")
}

@_cdecl("lp_list_iphone_videos")
public func lp_list_iphone_videos() -> UnsafeMutablePointer<CChar> {
    let coordinator = IPhoneCameraCoordinator()
    do {
        let cam = try coordinator.openFirstCamera(timeoutSec: 5.0)
        defer { coordinator.cleanup() }

        let deviceName = cam.name ?? "iPhone"
        let formatter = ISO8601DateFormatter()
        let allFiles = (cam.mediaFiles ?? []).compactMap { $0 as? ICCameraFile }
        let videos = allFiles
            .filter { isVideoCameraFile($0) }
            .sorted { ($0.creationDate ?? .distantPast) > ($1.creationDate ?? .distantPast) }
            .prefix(60)

        let payload: [DeviceVideoPayload] = videos.compactMap { file in
            guard let name = file.name else { return nil }
            let created = file.creationDate.map { formatter.string(from: $0) } ?? ""
            return DeviceVideoPayload(
                id: name,
                name: name,
                size_bytes: UInt64(max(0, file.fileSize)),
                duration_sec: max(0.0, file.duration),
                created_at: created,
                device_name: deviceName
            )
        }
        return jsonSuccess(payload)
    } catch {
        return jsonError(error, fallback: "device_not_found")
    }
}

@_cdecl("lp_pull_iphone_video")
public func lp_pull_iphone_video(
    _ itemNamePtr: UnsafePointer<CChar>?,
    _ destDirPtr: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let itemNamePtr = itemNamePtr, let destDirPtr = destDirPtr else {
        return jsonError("internal", "Null argument")
    }
    let targetName = String(cString: itemNamePtr)
    let destDir = String(cString: destDirPtr)
    let destURL = URL(fileURLWithPath: destDir, isDirectory: true)

    let coordinator = IPhoneCameraCoordinator()
    do {
        try FileManager.default.createDirectory(at: destURL, withIntermediateDirectories: true)
        let cam = try coordinator.openFirstCamera(timeoutSec: 5.0)
        defer { coordinator.cleanup() }

        let allFiles = (cam.mediaFiles ?? []).compactMap { $0 as? ICCameraFile }
        guard let targetFile = allFiles.first(where: { $0.name == targetName }) else {
            return jsonError("file_missing", "Video not found on iPhone: \(targetName)")
        }

        let dlSem = DispatchSemaphore(value: 0)
        var savedName: String?
        var dlError: Error?

        let opts: [ICDownloadOption: Any] = [
            .downloadsDirectoryURL: destURL,
            .overwrite: true,
            .deleteAfterSuccessfulDownload: false,
        ]

        DispatchQueue.main.async {
            targetFile.requestDownload(options: opts) { filename, error in
                savedName = filename
                dlError = error
                dlSem.signal()
            }
        }
        let waitRes = dlSem.wait(timeout: .now() + 120.0)
        if waitRes == .timedOut {
            return jsonError("device_download_failed", "Timed out downloading video from iPhone")
        }
        if let err = dlError {
            return jsonError("device_download_failed", err.localizedDescription)
        }
        let finalFile = destURL.appendingPathComponent(savedName ?? targetName)
        guard FileManager.default.fileExists(atPath: finalFile.path) else {
            return jsonError("device_download_failed", "Downloaded file missing at destination")
        }
        return jsonSuccess(PulledVideoPayload(local_path: finalFile.path))
    } catch {
        return jsonError(error, fallback: "device_download_failed")
    }
}

// MARK: - 8. macOS Photos Permission Check, Request & System Settings Deep-Link

private struct PermissionStatusPayload: Encodable {
    let photos: String
    let photos_ready: Bool
    let requires_gate: Bool
}

private func mapPhotosAuthStatus(_ status: PHAuthorizationStatus) -> PermissionStatusPayload {
    switch status {
    case .authorized:
        return PermissionStatusPayload(photos: "authorized", photos_ready: true, requires_gate: false)
    case .limited:
        return PermissionStatusPayload(photos: "limited", photos_ready: true, requires_gate: false)
    case .notDetermined:
        return PermissionStatusPayload(photos: "not_determined", photos_ready: false, requires_gate: true)
    case .denied:
        return PermissionStatusPayload(photos: "denied", photos_ready: false, requires_gate: true)
    case .restricted:
        return PermissionStatusPayload(photos: "restricted", photos_ready: false, requires_gate: true)
    @unknown default:
        return PermissionStatusPayload(photos: "denied", photos_ready: false, requires_gate: true)
    }
}

@_cdecl("lp_check_permissions")
public func lp_check_permissions() -> UnsafeMutablePointer<CChar> {
    let status = PHPhotoLibrary.authorizationStatus(for: .addOnly)
    return jsonSuccess(mapPhotosAuthStatus(status))
}

@_cdecl("lp_request_photos_permission")
public func lp_request_photos_permission() -> UnsafeMutablePointer<CChar> {
    let sem = DispatchSemaphore(value: 0)
    var resultStatus: PHAuthorizationStatus = PHPhotoLibrary.authorizationStatus(for: .addOnly)
    PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
        resultStatus = status
        sem.signal()
    }
    sem.wait()
    return jsonSuccess(mapPhotosAuthStatus(resultStatus))
}

@_cdecl("lp_open_privacy_settings")
public func lp_open_privacy_settings() -> UnsafeMutablePointer<CChar> {
    let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Photos")!
    DispatchQueue.main.async {
        NSWorkspace.shared.open(url)
    }
    return jsonSuccess(ActionPayload(
        success: true,
        channel: "settings"
    ))
}
