import AVFoundation
import Foundation

// Reads finished or source movies back: when each frame is shown, how much the picture moves, and a plain
// MP4 copy for Android.

private struct FrameTimesPayload: Encodable {
    let times: [Double]
    let packet_count: UInt32
}

/// Every shown frame's time in seconds, and how many frames the file stores. A trimmed copy stores a few
/// hidden ones, because decoding must start at an earlier key frame.
@_cdecl("lp_frame_times")
public func lp_frame_times(_ pathPtr: UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr else { return jsonError("internal", "Null argument") }
    let asset = AVURLAsset(url: URL(fileURLWithPath: String(cString: pathPtr)))
    do {
        let loaded = try loadAssetMetadata(asset)
        let whole = CMTimeRange(start: .zero, duration: CMTime(seconds: loaded.durationSec, preferredTimescale: 90_000))
        let times = try frameTimes(of: loaded.videoTrack, in: asset, timeRange: whole).map { $0.start.seconds }
        guard let cursor = loaded.videoTrack.makeSampleCursorAtFirstSampleInDecodeOrder() else {
            throw BridgeFailure(code: "read_failed", detail: "The video has no frames")
        }
        var stored: UInt32 = 1
        while cursor.stepInDecodeOrder(byCount: 1) == 1 { stored += 1 }
        return jsonSuccess(FrameTimesPayload(times: times, packet_count: stored))
    } catch {
        return jsonError(error, fallback: "read_failed")
    }
}

private struct FrameChange: Encodable {
    let mean: Double
    let peak: Double
}

private struct MotionPayload: Encodable {
    /// When each frame is shown, in seconds from the start of the clip.
    let times: [Double]
    let changes: [FrameChange]
}

/// The brightness of a frame averaged into 80x45 blocks (0-255), the grid the Windows app compares.
private func brightnessGrid(_ buffer: CVPixelBuffer) -> [Float]? {
    CVPixelBufferLockBaseAddress(buffer, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddressOfPlane(buffer, 0) else { return nil }
    let (width, height) = (CVPixelBufferGetWidthOfPlane(buffer, 0), CVPixelBufferGetHeightOfPlane(buffer, 0))
    let rowBytes = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0)
    let (columns, rows) = (80, 45)
    guard width >= columns, height >= rows else { return nil }
    let pixels = base.assumingMemoryBound(to: UInt8.self)
    var grid = [Float](repeating: 0, count: columns * rows)
    for row in 0..<rows {
        let (top, bottom) = (row * height / rows, (row + 1) * height / rows)
        for column in 0..<columns {
            let (left, right) = (column * width / columns, (column + 1) * width / columns)
            var sum = 0
            for y in top..<bottom {
                let line = pixels + y * rowBytes
                for x in left..<right { sum += Int(line[x]) }
            }
            grid[row * columns + column] = Float(sum) / Float((bottom - top) * (right - left))
        }
    }
    return grid
}

/// How much each frame differs from the one before it: the brightness change, 0-255.
/// `livephoto_core::analyze_motion` decides what that means.
@_cdecl("lp_motion_differences")
public func lp_motion_differences(
    _ pathPtr: UnsafePointer<CChar>?,
    _ startSec: Double,
    _ durationSec: Double
) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr else { return jsonError("internal", "Null argument") }
    let asset = AVURLAsset(url: URL(fileURLWithPath: String(cString: pathPtr)))
    do {
        let loaded = try loadAssetMetadata(asset)
        let range = CMTimeRange(
            start: CMTime(seconds: max(0, startSec), preferredTimescale: 600),
            duration: CMTime(seconds: min(max(durationSec, 0.2), 6), preferredTimescale: 600)
        )
        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = range
        let output = AVAssetReaderTrackOutput(track: loaded.videoTrack, outputSettings: [
            kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange),
        ])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else {
            throw BridgeFailure(code: "read_failed", detail: "Could not read the video track")
        }
        reader.add(output)
        guard reader.startReading() else {
            throw reader.error ?? BridgeFailure(code: "read_failed", detail: "Could not start reading the video")
        }
        var previous: [Float]?
        var changes: [FrameChange] = []
        var times: [Double] = []
        while let sample = output.copyNextSampleBuffer() {
            autoreleasepool {
                guard let buffer = CMSampleBufferGetImageBuffer(sample), let grid = brightnessGrid(buffer) else { return }
                if let previous {
                    let moved = zip(previous, grid).map { Double(abs($0 - $1)) }
                    changes.append(FrameChange(mean: moved.reduce(0, +) / Double(moved.count), peak: moved.max() ?? 0))
                }
                times.append(max(0, CMTimeSubtract(CMSampleBufferGetPresentationTimeStamp(sample), range.start).seconds))
                previous = grid
            }
        }
        guard reader.status == .completed else {
            throw BridgeFailure(code: "read_failed", detail: reader.error?.localizedDescription ?? "The video could not be read completely")
        }
        guard previous != nil else {
            throw BridgeFailure(code: "read_failed", detail: "No frame could be measured")
        }
        return jsonSuccess(MotionPayload(times: times, changes: changes))
    } catch {
        return jsonError(error, fallback: "read_failed")
    }
}

private struct ScannedFrame: Encodable {
    let time: Double
    let mean: Double
    let peak: Double
    let sharp: Double
}

/// Looks at the video in small gray pictures of `width` by `height`, at most `fps` a second. Movement is compared
/// in blocks of 3 by 3 pixels; `sharp` is how much a pixel differs from its neighbours on average.
@_cdecl("lp_scan_frames")
public func lp_scan_frames(
    _ pathPtr: UnsafePointer<CChar>?,
    _ seconds: Double,
    _ fps: Double,
    _ width: Int,
    _ height: Int
) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr else { return jsonError("internal", "Null argument") }
    let asset = AVURLAsset(url: URL(fileURLWithPath: String(cString: pathPtr)))
    do {
        let loaded = try loadAssetMetadata(asset)
        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = CMTimeRange(start: .zero, duration: CMTime(seconds: seconds, preferredTimescale: 600))
        let output = AVAssetReaderTrackOutput(track: loaded.videoTrack, outputSettings: [
            kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange),
            kCVPixelBufferWidthKey as String: width,
            kCVPixelBufferHeightKey as String: height + height % 2,
        ])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else {
            throw BridgeFailure(code: "read_failed", detail: "Could not read the video track")
        }
        reader.add(output)
        guard reader.startReading() else {
            throw reader.error ?? BridgeFailure(code: "read_failed", detail: "Could not start reading the video")
        }
        var previous: [Float]?
        var frames: [ScannedFrame] = []
        while let sample = output.copyNextSampleBuffer() {
            autoreleasepool {
                let time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
                if let last = frames.last, time - last.time < 0.9 / fps { return }
                guard let buffer = CMSampleBufferGetImageBuffer(sample) else { return }
                CVPixelBufferLockBaseAddress(buffer, .readOnly)
                defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
                guard let base = CVPixelBufferGetBaseAddressOfPlane(buffer, 0) else { return }
                let row = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0)
                let pixels = base.assumingMemoryBound(to: UInt8.self)
                var detail = 0
                for y in 1..<height - 1 {
                    for x in 1..<width - 1 {
                        let at = pixels + y * row + x
                        detail += abs(4 * Int(at[0]) - Int(at[-1]) - Int(at[1]) - Int(at[-row]) - Int(at[row]))
                    }
                }
                var blocks = [Float](repeating: 0, count: (width / 3) * (height / 3))
                for y in 0..<(height / 3) * 3 {
                    for x in 0..<(width / 3) * 3 { blocks[y / 3 * (width / 3) + x / 3] += Float(pixels[y * row + x]) / 9 }
                }
                let moved = previous.map { zip($0, blocks).map { Double(abs($0 - $1)) } } ?? [0]
                frames.append(ScannedFrame(
                    time: max(0, time),
                    mean: moved.reduce(0, +) / Double(moved.count),
                    peak: moved.max() ?? 0,
                    sharp: Double(detail) / Double((width - 2) * (height - 2))
                ))
                previous = blocks
            }
        }
        guard reader.status == .completed, !frames.isEmpty else {
            throw BridgeFailure(code: "read_failed", detail: reader.error?.localizedDescription ?? "The video could not be read")
        }
        return jsonSuccess(frames)
    } catch {
        return jsonError(error, fallback: "read_failed")
    }
}

/// Copies picture and sound into a plain MP4 without encoding the picture again. Android galleries show a
/// Motion Photo as a still when its video is a QuickTime file, so there is no fallback to the .mov.
@_cdecl("lp_write_mp4")
public func lp_write_mp4(
    _ inputPtr: UnsafePointer<CChar>?,
    _ outputPtr: UnsafePointer<CChar>?
) -> UnsafeMutablePointer<CChar> {
    guard let inputPtr, let outputPtr else { return jsonError("internal", "Null argument") }
    let asset = AVURLAsset(url: URL(fileURLWithPath: String(cString: inputPtr)))
    do {
        try writeMP4(asset, to: URL(fileURLWithPath: String(cString: outputPtr)))
        return jsonSuccess(["ok": true])
    } catch {
        return jsonError(error, fallback: "write_failed")
    }
}

private func writeMP4(_ asset: AVURLAsset, to outputURL: URL) throws {
    let loaded = try loadAssetMetadata(asset)
    let range = CMTimeRange(start: .zero, duration: CMTime(seconds: loaded.durationSec, preferredTimescale: 90_000))
    let reader = try AVAssetReader(asset: asset)
    reader.timeRange = range
    let writer = try AVAssetWriter(outputURL: outputURL, fileType: .mp4)
    writer.shouldOptimizeForNetworkUse = true

    let videoOutput = AVAssetReaderTrackOutput(track: loaded.videoTrack, outputSettings: nil)
    let videoInput = AVAssetWriterInput(
        mediaType: .video,
        outputSettings: nil,
        sourceFormatHint: loaded.videoFormatDescriptions.first
    )
    videoInput.transform = loaded.preferredTransform
    guard reader.canAdd(videoOutput), writer.canAdd(videoInput) else {
        throw BridgeFailure(code: "write_failed", detail: "This video format cannot be stored in an MP4")
    }
    reader.add(videoOutput)
    writer.add(videoInput)
    var pairs: [(output: AVAssetReaderTrackOutput, input: AVAssetWriterInput)] = [(videoOutput, videoInput)]

    if let track = loaded.audioTrack, let format = loaded.audioFormatDescriptions.first {
        // MP4 holds AAC as it is. Other sound, such as the PCM of a camera file, becomes AAC.
        let isAAC = CMFormatDescriptionGetMediaSubType(format) == kAudioFormatMPEG4AAC
        let basic = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: isAAC ? nil : [AVFormatIDKey: kAudioFormatLinearPCM])
        let input = AVAssetWriterInput(mediaType: .audio, outputSettings: isAAC ? nil : [
            AVFormatIDKey: kAudioFormatMPEG4AAC,
            AVSampleRateKey: min(48_000, basic?.mSampleRate ?? 44_100),
            AVNumberOfChannelsKey: min(2, Int(basic?.mChannelsPerFrame ?? 2)),
        ], sourceFormatHint: isAAC ? format : nil)
        guard reader.canAdd(output), writer.canAdd(input) else {
            throw BridgeFailure(code: "write_failed", detail: "The sound cannot be stored in an MP4")
        }
        reader.add(output)
        writer.add(input)
        pairs.append((output, input))
    }
    for pair in pairs {
        pair.output.alwaysCopiesSampleData = false
        pair.input.expectsMediaDataInRealTime = false
    }

    guard reader.startReading() else {
        throw reader.error ?? BridgeFailure(code: "read_failed", detail: "Could not start reading the movie")
    }
    guard writer.startWriting() else {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not start writing the MP4")
    }
    writer.startSession(atSourceTime: .zero)

    var lastEnd = CMTime.zero
    do {
        while !pairs.isEmpty {
            var progressed = false
            for (index, pair) in pairs.enumerated().reversed() where pair.input.isReadyForMoreMediaData {
                progressed = true
                guard let sample = pair.output.copyNextSampleBuffer() else {
                    pair.input.markAsFinished()
                    pairs.remove(at: index)
                    continue
                }
                if pair.output === videoOutput {
                    let time = CMSampleBufferGetOutputPresentationTimeStamp(sample)
                    let length = CMSampleBufferGetOutputDuration(sample)
                    if time.isNumeric { lastEnd = max(lastEnd, length.isNumeric ? CMTimeAdd(time, length) : time) }
                }
                guard pair.input.append(sample) else {
                    throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not write the MP4")
                }
            }
            if writer.status == .failed {
                throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not write the MP4")
            }
            if !progressed { usleep(1000) }
        }
        guard reader.status == .completed else {
            throw BridgeFailure(code: "read_failed", detail: reader.error?.localizedDescription ?? "The movie could not be read completely")
        }
        try requireFrames(upTo: lastEnd, of: loaded.videoTrack, in: range)
    } catch {
        reader.cancelReading()
        writer.cancelWriting()
        throw error
    }

    let finished = DispatchSemaphore(value: 0)
    writer.finishWriting { finished.signal() }
    finished.wait()
    guard writer.status == .completed else {
        throw writer.error ?? BridgeFailure(code: "write_failed", detail: "Could not finish the MP4")
    }
}

/// Mono peak amplitude envelope across the full video duration, normalized to 0..1.
/// Returns an empty list when the source has no audio track.
@_cdecl("lp_audio_waveform")
public func lp_audio_waveform(_ pathPtr: UnsafePointer<CChar>?, _ buckets: Int32) -> UnsafeMutablePointer<CChar> {
    guard let pathPtr else { return jsonError("internal", "Null argument") }
    let bucketCount = max(16, min(Int(buckets), 360))
    let asset = AVURLAsset(url: URL(fileURLWithPath: String(cString: pathPtr)))
    do {
        let loaded = try loadAssetMetadata(asset)
        guard let audioTrack = loaded.audioTrack, loaded.durationSec > 0 else {
            return jsonSuccess([Float]())
        }
        let sampleRate = 8_000.0
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(track: audioTrack, outputSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
            AVLinearPCMIsNonInterleaved: false,
            AVSampleRateKey: sampleRate,
            AVNumberOfChannelsKey: 1,
        ])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { return jsonSuccess([Float]()) }
        reader.add(output)
        guard reader.startReading() else { return jsonSuccess([Float]()) }
        var peaks = [Float](repeating: 0, count: bucketCount)
        let duration = max(loaded.durationSec, 0.001)
        var fallbackSampleIndex: Int64 = 0
        while let sample = output.copyNextSampleBuffer() {
            autoreleasepool {
                guard let block = CMSampleBufferGetDataBuffer(sample) else { return }
                let byteLen = CMBlockBufferGetDataLength(block)
                let sampleCount = byteLen / MemoryLayout<Int16>.size
                guard sampleCount > 0 else { return }
                let pts = CMSampleBufferGetPresentationTimeStamp(sample)
                let baseSec = pts.isNumeric ? max(0, pts.seconds) : Double(fallbackSampleIndex) / sampleRate
                fallbackSampleIndex += Int64(sampleCount)
                var pcm = [Int16](repeating: 0, count: sampleCount)
                let status = pcm.withUnsafeMutableBytes { buf in
                    CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: sampleCount * MemoryLayout<Int16>.size, destination: buf.baseAddress!)
                }
                guard status == kCMBlockBufferNoErr else { return }
                for (i, value) in pcm.enumerated() {
                    let t = baseSec + Double(i) / sampleRate
                    let idx = min(bucketCount - 1, max(0, Int((t / duration) * Double(bucketCount))))
                    let mag = Float(abs(Int32(value))) / 32768.0
                    if mag > peaks[idx] { peaks[idx] = mag }
                }
            }
        }
        let maxPeak = peaks.max() ?? 0
        if maxPeak > 0.001 {
            let scale = max(maxPeak, 0.05)
            for i in peaks.indices { peaks[i] = min(1.0, peaks[i] / scale) }
        }
        return jsonSuccess(peaks)
    } catch {
        return jsonError(error, fallback: "read_failed")
    }
}
