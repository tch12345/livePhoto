import AVFoundation
import Foundation

/// Looks at the first minute of a video in small gray pictures. The same measure as `lp_scan_frames` on the Mac.
enum MomentScanner {
    /// The longest part of a video that is looked at, so that a tap never takes minutes.
    private static let longestScan = 60.0
    private static let fps = 30.0
    /// A video hardly longer than the clip leaves nothing to choose.
    static let shortestVideo = 3.5

    static func find(in meta: StudioVideoMetadata) async throws -> BestMoment? {
        bestMoment(frames: try await scan(meta.url), videoSec: meta.durationSec)
    }

    /// Runs away from the main thread and stops early when the task is cancelled.
    static func scan(_ url: URL) async throws -> [ScannedFrame] {
        let asset = AVURLAsset(url: url)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else {
            throw CompanionError.invalidMedia(L10n.tr("error.noVideoTrack"))
        }
        let work = Task.detached(priority: .utility) { [asset] in try read(asset, track) }
        return try await withTaskCancellationHandler { try await work.value } onCancel: { work.cancel() }
    }

    private static func read(_ asset: AVURLAsset, _ track: AVAssetTrack) throws -> [ScannedFrame] {
        let (width, height) = (240, 135)
        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = CMTimeRange(start: .zero, duration: CMTime(seconds: longestScan, preferredTimescale: 600))
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
            kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange),
            kCVPixelBufferWidthKey as String: width,
            kCVPixelBufferHeightKey as String: height + height % 2,
        ])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { throw CompanionError.exportFailed("Could not read the video track") }
        reader.add(output)
        guard reader.startReading() else { throw reader.error ?? CompanionError.exportFailed("Could not start reading") }
        defer { reader.cancelReading() }

        var previous: [Float]?
        var frames: [ScannedFrame] = []
        while let sample = output.copyNextSampleBuffer() {
            try Task.checkCancellation()
            autoreleasepool {
                let time = CMSampleBufferGetOutputPresentationTimeStamp(sample).seconds
                if let last = frames.last, time - last.time < 0.9 / fps { return }
                guard let buffer = CMSampleBufferGetImageBuffer(sample),
                      let (blocks, sharp) = look(at: buffer, width, height) else { return }
                var sum = 0.0, peak = 0.0
                if let previous {
                    for index in blocks.indices {
                        let moved = Double(abs(blocks[index] - previous[index]))
                        sum += moved
                        peak = max(peak, moved)
                    }
                }
                frames.append(ScannedFrame(time: max(0, time), mean: sum / Double(blocks.count), peak: peak, sharp: sharp))
                previous = blocks
            }
        }
        guard reader.status == .completed, !frames.isEmpty else {
            throw reader.error ?? CompanionError.exportFailed("The video could not be read completely")
        }
        return frames
    }

    /// The brightness in blocks of 3 by 3 pixels, and how much a pixel differs from its neighbours on average.
    private static func look(at buffer: CVPixelBuffer, _ width: Int, _ height: Int) -> (blocks: [Float], sharp: Double)? {
        CVPixelBufferLockBaseAddress(buffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddressOfPlane(buffer, 0),
              CVPixelBufferGetWidthOfPlane(buffer, 0) >= width, CVPixelBufferGetHeightOfPlane(buffer, 0) >= height else { return nil }
        let row = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0)
        let pixels = base.assumingMemoryBound(to: UInt8.self)
        var detail = 0
        for y in 1..<height - 1 {
            for x in 1..<width - 1 {
                let at = pixels + y * row + x
                detail += abs(4 * Int(at[0]) - Int(at[-1]) - Int(at[1]) - Int(at[-row]) - Int(at[row]))
            }
        }
        let columns = width / 3, rows = height / 3
        var blocks = [Float](repeating: 0, count: columns * rows)
        for y in 0..<rows * 3 {
            for x in 0..<columns * 3 { blocks[y / 3 * columns + x / 3] += Float(pixels[y * row + x]) / 9 }
        }
        return (blocks, Double(detail) / Double((width - 2) * (height - 2)))
    }
}
