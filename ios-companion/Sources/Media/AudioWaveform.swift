@preconcurrency import AVFoundation
import Foundation

/// Lightweight mono peak amplitude envelope across a video's duration, normalized to 0...1.
enum AudioWaveform {
    static let buckets = 96

    /// Reads normalized audio peaks on a background thread. Returns empty when the video has no sound.
    static func read(_ url: URL, durationSec: Double, buckets: Int = Self.buckets) async -> [Float] {
        guard durationSec > 0 else { return [] }
        let asset = AVURLAsset(url: url)
        guard let track = try? await asset.loadTracks(withMediaType: .audio).first else { return [] }
        return await Task.detached(priority: .utility) {
            samplePeaks(asset: asset, track: track, durationSec: durationSec, buckets: max(16, min(buckets, 240)))
        }.value
    }

    private static func samplePeaks(asset: AVURLAsset, track: AVAssetTrack, durationSec: Double, buckets: Int) -> [Float] {
        guard let reader = try? AVAssetReader(asset: asset) else { return [] }
        let sampleRate = 8_000.0
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
            AVLinearPCMIsNonInterleaved: false,
            AVSampleRateKey: sampleRate,
            AVNumberOfChannelsKey: 1,
        ])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { return [] }
        reader.add(output)
        guard reader.startReading() else { return [] }

        var peaks = [Float](repeating: 0, count: buckets)
        var fallbackSampleIndex: Int64 = 0
        while let sample = output.copyNextSampleBuffer() {
            if Task.isCancelled {
                reader.cancelReading()
                return []
            }
            autoreleasepool {
                guard let block = CMSampleBufferGetDataBuffer(sample) else { return }
                let sampleCount = CMBlockBufferGetDataLength(block) / MemoryLayout<Int16>.size
                guard sampleCount > 0 else { return }
                let pts = CMSampleBufferGetPresentationTimeStamp(sample)
                let baseSec = pts.isNumeric ? max(0, pts.seconds) : Double(fallbackSampleIndex) / sampleRate
                fallbackSampleIndex += Int64(sampleCount)
                var pcm = [Int16](repeating: 0, count: sampleCount)
                let status = pcm.withUnsafeMutableBytes { buf in
                    CMBlockBufferCopyDataBytes(
                        block,
                        atOffset: 0,
                        dataLength: sampleCount * MemoryLayout<Int16>.size,
                        destination: buf.baseAddress!
                    )
                }
                guard status == kCMBlockBufferNoErr else { return }
                for (i, value) in pcm.enumerated() {
                    let t = baseSec + Double(i) / sampleRate
                    let idx = min(buckets - 1, max(0, Int((t / durationSec) * Double(buckets))))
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
        return peaks
    }
}
