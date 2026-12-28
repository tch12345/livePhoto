import AVFoundation
import Foundation

/// Measures how much every frame of a clip differs from the one before it.
enum MotionMeter {
    struct Reading: Sendable {
        let motion: FrameMotion
        /// When each frame is shown, in seconds from the start of the clip.
        let times: [Double]

        var repeatedTimes: [Double] { motion.repeated.compactMap { times.indices.contains($0) ? times[$0] : nil } }
    }

    /// Runs away from the main thread and stops early when the task is cancelled.
    static func measure(url: URL, startSec: Double, durationSec: Double) async throws -> Reading {
        let asset = AVURLAsset(url: url)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else {
            throw CompanionError.invalidMedia(L10n.tr("error.noVideoTrack"))
        }
        let range = CMTimeRange(
            start: CMTime(seconds: max(0, startSec), preferredTimescale: 600),
            duration: CMTime(seconds: min(max(durationSec, 0.2), 6), preferredTimescale: 600)
        )
        // A detached task does not notice by itself that the caller was cancelled.
        let work = Task.detached(priority: .utility) { [asset] in try read(asset, track, range) }
        return try await withTaskCancellationHandler { try await work.value } onCancel: { work.cancel() }
    }

    private static func read(_ asset: AVURLAsset, _ track: AVAssetTrack, _ range: CMTimeRange) throws -> Reading {
        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = range
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
            kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange),
        ])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { throw CompanionError.exportFailed("Could not read the video track") }
        reader.add(output)
        guard reader.startReading() else { throw reader.error ?? CompanionError.exportFailed("Could not start reading") }
        var previous: [Float]?
        var changes: [FrameChange] = []
        var times: [Double] = []
        while let sample = output.copyNextSampleBuffer() {
            try Task.checkCancellation()
            autoreleasepool {
                guard let buffer = CMSampleBufferGetImageBuffer(sample), let grid = brightnessGrid(buffer) else { return }
                if let previous {
                    var sum: Float = 0, peak: Float = 0
                    for index in grid.indices {
                        let moved = abs(grid[index] - previous[index])
                        sum += moved
                        peak = max(peak, moved)
                    }
                    changes.append(FrameChange(mean: Double(sum) / Double(grid.count), peak: Double(peak)))
                }
                times.append(max(0, CMTimeSubtract(CMSampleBufferGetOutputPresentationTimeStamp(sample), range.start).seconds))
                previous = grid
            }
        }
        guard reader.status == .completed, let first = times.first, let last = times.last else {
            throw reader.error ?? CompanionError.exportFailed("The video could not be read completely")
        }
        let fps = Double(changes.count) / max(0.001, last - first)
        return Reading(motion: FrameMotion(changes: changes, fps: fps), times: times)
    }

    /// The brightness of a frame averaged into 80x45 blocks (0-255), the grid every app compares.
    private static func brightnessGrid(_ buffer: CVPixelBuffer) -> [Float]? {
        CVPixelBufferLockBaseAddress(buffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddressOfPlane(buffer, 0) else { return nil }
        let (width, height) = (CVPixelBufferGetWidthOfPlane(buffer, 0), CVPixelBufferGetHeightOfPlane(buffer, 0))
        let rowBytes = CVPixelBufferGetBytesPerRowOfPlane(buffer, 0)
        let (columns, rows) = (80, 45)
        guard width >= columns, height >= rows else { return nil }
        let pixels = base.assumingMemoryBound(to: UInt8.self)
        // Every pixel counts: with fewer samples, compression noise hides some of the repeated frames.
        var grid = [Float](repeating: 0, count: columns * rows)
        for row in 0..<rows {
            let (top, bottom) = (row * height / rows, (row + 1) * height / rows)
            for column in 0..<columns {
                let (left, right) = (column * width / columns, (column + 1) * width / columns)
                var sum: UInt32 = 0
                for y in top..<bottom {
                    let line = pixels + y * rowBytes
                    for x in left..<right { sum &+= UInt32(line[x]) }
                }
                grid[row * columns + column] = Float(sum) / Float((bottom - top) * (right - left))
            }
        }
        return grid
    }
}
