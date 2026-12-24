import Foundation
import AVFoundation
import CoreMedia
import CoreVideo
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers
import Photos
import AppKit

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
private struct BridgeFailure: Error {
    let code: String
    let detail: String
}

private func jsonSuccess<T: Encodable>(_ payload: T) -> UnsafeMutablePointer<CChar> {
    let encoder = JSONEncoder()
    if let data = try? encoder.encode(SuccessEnvelope(ok: true, data: payload)),
       let str = String(data: data, encoding: .utf8) {
        return makeCString(str)
    }
    return jsonError("internal", "Failed to encode JSON response")
}

private func jsonError(_ code: String, _ detail: String) -> UnsafeMutablePointer<CChar> {
    if let data = try? JSONEncoder().encode(ErrorEnvelope(ok: false, code: code, detail: detail)),
       let str = String(data: data, encoding: .utf8) {
        return makeCString(str)
    }
    return makeCString("{\"ok\":false,\"code\":\"internal\",\"detail\":\"Unknown serialization error\"}")
}

private func jsonError(_ error: Error, fallback code: String) -> UnsafeMutablePointer<CChar> {
    if let failure = error as? BridgeFailure {
        return jsonError(failure.code, failure.detail)
    }
    return jsonError(code, error.localizedDescription)
}

/// Bridges an async macOS 13+ AVFoundation load call to a synchronous C ABI entry point.
private func runBlocking<T>(_ operation: @escaping () async throws -> T) throws -> T {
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

private struct LoadedAssetMetadata {
    let durationSec: Double
    let videoTrack: AVAssetTrack
    let audioTrack: AVAssetTrack?
    let preferredTransform: CGAffineTransform
    let naturalSize: CGSize
    let nominalFrameRate: Float
    let videoFormatDescriptions: [CMFormatDescription]
    let audioFormatDescriptions: [CMFormatDescription]
}

private func loadAssetMetadata(_ asset: AVURLAsset) throws -> LoadedAssetMetadata {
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

private func rotationDegrees(from transform: CGAffineTransform) -> Int32 {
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
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else {
            return jsonError("frame_failed", "Could not create the preview encoder")
        }
        let opts: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: 0.85]
        CGImageDestinationAddImage(dest, cgImage, opts as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            return jsonError("frame_failed", "Could not encode the preview")
        }
        let base64 = (data as Data).base64EncodedString()
        return jsonSuccess(FramePreviewPayload(
            data_url: "data:image/jpeg;base64,\(base64)",
            actual_time_sec: CMTimeGetSeconds(actualTime)
        ))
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

private func writeHeicKeyFrame(
    asset: AVURLAsset,
    keyframeSec: Double,
    assetIdentifier: String,
    outputURL: URL
) throws {
    let generator = AVAssetImageGenerator(asset: asset)
    generator.appliesPreferredTrackTransform = true
    generator.requestedTimeToleranceBefore = .zero
    generator.requestedTimeToleranceAfter = .zero

    let targetTime = CMTime(seconds: max(0.0, keyframeSec), preferredTimescale: 600)
    var actualTime = CMTime.zero
    let cgImage = try generator.copyCGImage(at: targetTime, actualTime: &actualTime)

    let targetType = UTType.heic.identifier as CFString
    guard let dest = CGImageDestinationCreateWithURL(outputURL as CFURL, targetType, 1, nil) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not create the HEIC file")
    }

    let properties: [CFString: Any] = [
        kCGImageDestinationLossyCompressionQuality: 1.0,
        kCGImagePropertyMakerAppleDictionary: [
            "17": assetIdentifier
        ]
    ]

    CGImageDestinationAddImage(dest, cgImage, properties as CFDictionary)
    guard CGImageDestinationFinalize(dest) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not write the HEIC file")
    }
}

private func createStillImageTimeMetadataFormat() -> CMMetadataFormatDescription? {
    let spec: NSDictionary = [
        kCMMetadataFormatDescriptionMetadataSpecificationKey_Identifier as NSString: "mdta/com.apple.quicktime.still-image-time",
        kCMMetadataFormatDescriptionMetadataSpecificationKey_DataType as NSString: kCMMetadataBaseDataType_SInt8 as NSString,
    ]
    var desc: CMMetadataFormatDescription?
    let status = CMMetadataFormatDescriptionCreateWithMetadataSpecifications(
        allocator: kCFAllocatorDefault,
        metadataType: kCMMetadataFormatType_Boxed,
        metadataSpecifications: [spec] as CFArray,
        formatDescriptionOut: &desc
    )
    return status == noErr ? desc : nil
}

private func writePairedMovie(
    asset: AVURLAsset,
    loaded: LoadedAssetMetadata,
    startSec: Double,
    durationSec: Double,
    keyframeOffsetSec: Double,
    assetIdentifier: String,
    usePassthrough: Bool,
    outputURL: URL
) throws -> (mode: String, actualDuration: Double, framesAppended: Int) {
    if FileManager.default.fileExists(atPath: outputURL.path) {
        try FileManager.default.removeItem(at: outputURL)
    }

    let videoTrack = loaded.videoTrack
    let assetDuration = loaded.durationSec
    let clampedStart = max(0.0, min(startSec, max(0.0, assetDuration - 0.1)))
    let clampedDur = max(0.5, min(durationSec, max(0.5, assetDuration - clampedStart)))
    let timeRange = CMTimeRange(
        start: CMTime(seconds: clampedStart, preferredTimescale: 600),
        duration: CMTime(seconds: clampedDur, preferredTimescale: 600)
    )

    let reader = try AVAssetReader(asset: asset)
    reader.timeRange = timeRange

    let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mov)

    // Top-level QuickTime ContentIdentifier
    let idItem = AVMutableMetadataItem()
    idItem.keySpace = .quickTimeMetadata
    idItem.key = "com.apple.quicktime.content.identifier" as NSString
    idItem.value = assetIdentifier as NSString
    idItem.dataType = kCMMetadataBaseDataType_UTF8 as String
    writer.metadata = [idItem]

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
        let natural = loaded.naturalSize
        videoWriterSettings = [
            AVVideoCodecKey: AVVideoCodecType.hevc,
            AVVideoWidthKey: Int(abs(natural.width)),
            AVVideoHeightKey: Int(abs(natural.height)),
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: 18_000_000,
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
    guard writer.canAdd(videoWriterInput) else {
        throw BridgeFailure(code: "write_failed", detail: "Could not add the video track")
    }
    writer.add(videoWriterInput)

    // Optional Audio Track (Passthrough)
    var audioReaderOutput: AVAssetReaderTrackOutput?
    var audioWriterInput: AVAssetWriterInput?
    if let audioTrack = loaded.audioTrack {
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

    // Still-Image-Time Timed Metadata Track
    guard let metaFormat = createStillImageTimeMetadataFormat() else {
        throw BridgeFailure(code: "write_failed", detail: "Could not create the still-image-time format")
    }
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

    // Write still-image-time timed metadata group at exact keyframe time in source timeline.
    // Because the writer session starts at `timeRange.start`, AVAssetWriter maps this to `clampedOffset`
    // in the output movie timeline and creates a proper edit list for preroll GOP frames.
    let clampedOffset = max(0.0, min(keyframeOffsetSec, clampedDur))
    let stillItem = AVMutableMetadataItem()
    stillItem.key = "com.apple.quicktime.still-image-time" as NSString
    stillItem.keySpace = .quickTimeMetadata
    stillItem.value = 0 as NSNumber
    stillItem.dataType = kCMMetadataBaseDataType_SInt8 as String
    let stillStart = CMTimeAdd(timeRange.start, CMTime(seconds: clampedOffset, preferredTimescale: 600))
    let stillRange = CMTimeRange(
        start: stillStart,
        duration: CMTime(value: 1, timescale: 600)
    )
    metaAdaptor.append(AVTimedMetadataGroup(items: [stillItem], timeRange: stillRange))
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
                let pts = CMSampleBufferGetPresentationTimeStamp(sample)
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

    let finishSemaphore = DispatchSemaphore(value: 0)
    writer.finishWriting {
        finishSemaphore.signal()
    }
    finishSemaphore.wait()

    if writer.status != .completed {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not finish the movie")
    }

    let measuredDur = CMTimeSubtract(lastVideoEnd, timeRange.start).seconds
    let actualDur = (measuredDur.isFinite && measuredDur > 0) ? measuredDur : clampedDur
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
        guard try await !movie.loadTracks(withMediaType: .metadata).isEmpty else {
            throw invalid("The output has no cover frame time")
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
    _ losslessPassthrough: Bool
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

    let assetId = UUID().uuidString
    let stem = videoURL.deletingPathExtension().lastPathComponent
    let imageURL = outDirURL.appendingPathComponent("\(stem).heic")
    let movieURL = outDirURL.appendingPathComponent("\(stem).mov")
    let pvtURL = outDirURL.appendingPathComponent("\(stem).pvt")

    do {
        try FileManager.default.createDirectory(at: outDirURL, withIntermediateDirectories: true)

        // 1. Write exact keyframe HEIC with Apple MakerNote key "17"
        try writeHeicKeyFrame(
            asset: asset,
            keyframeSec: keyframeSec,
            assetIdentifier: assetId,
            outputURL: imageURL
        )

        // 2. Write lossless passthrough MOV with ContentIdentifier + still-image-time
        let keyframeOffset = max(0.0, keyframeSec - startSec)
        let (mode, actualDur, framesAppended) = try writePairedMovie(
            asset: asset,
            loaded: loaded,
            startSec: startSec,
            durationSec: durationSec,
            keyframeOffsetSec: keyframeOffset,
            assetIdentifier: assetId,
            usePassthrough: losslessPassthrough,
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
