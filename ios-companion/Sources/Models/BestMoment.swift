import Foundation

/// One frame of a scan: how much it differs from the one before it, and how much fine detail it shows.
struct ScannedFrame: Equatable, Sendable {
    let time: Double
    let mean: Double
    let peak: Double
    let sharp: Double
}

/// A good moment in a long video: no hard cut, even and visible but calm movement, a sharp cover. This is our own
/// preference, not an Apple rule. The same as `highlight.rs` of the desktop app, tested with spec/best-moment.json.
struct BestMoment: Equatable, Sendable {
    /// The longest part of a video that is looked at, so that a tap never takes minutes.
    static let scanSeconds = 60.0
    static let scanFPS = 30.0
    /// Every frame is made this small first (gray).
    static let scanWidth = 240, scanHeight = 135
    /// A video hardly longer than the clip leaves nothing to choose.
    static let shortestVideo = 3.5

    let start: Double
    let length: Double
    let cover: Double

    /// nil when the video is too short to choose from.
    static func find(in frames: [ScannedFrame], videoSec: Double) -> BestMoment? {
        let clipLength = 2.5, step = 0.25
        // Where the cover may lie in the clip. iOS plays the frames before it.
        let coverRange = (from: 0.6, to: 0.85)
        // Average change of brightness (0-255) of movement that is easy to see and still calm.
        let lively = 1.5, restless = 6.0

        guard let lastTime = frames.last?.time else { return nil }
        let last = min(videoSec, lastTime) - clipLength
        guard last >= step else { return nil }
        let sharpest = frames.map(\.sharp).reduce(Double.leastNormalMagnitude, max)
        var best: (score: Double, moment: BestMoment)?
        for index in 0...Int(last / step) {
            let start = Double(index) * step
            func within(_ from: Double, _ to: Double) -> ArraySlice<ScannedFrame> {
                let first = frames.partition { $0.time < start + from }
                return frames[first..<max(first, frames.partition { $0.time <= start + to })]
            }
            // The first frame is compared with one outside of the clip, which does not matter here.
            let changes = within(0, clipLength).dropFirst().map { FrameChange(mean: $0.mean, peak: $0.peak) }
            let covers = within(clipLength * coverRange.from, clipLength * coverRange.to)
            guard let firstCover = covers.first, !changes.isEmpty else { continue }
            let cover = covers.reduce(firstCover) { $1.sharp > $0.sharp ? $1 : $0 }
            let motion = FrameMotion(changes: changes, fps: scanFPS)
            let moved = changes.map(\.mean).reduce(0, +) / Double(changes.count)
            let visible = min(moved / lively, 1) - min(max((moved - restless) / restless, 0), 1)
            let faults = Double(FrameMotion.penalty(motion.status)) + (motion.jumps > 0 ? 60 : 0)
            let score = 20 * visible + 15 * cover.sharp / sharpest - faults
            // The earlier moment wins when two are nearly the same.
            if let best, score <= best.score + 0.5 { continue }
            best = (score, BestMoment(start: start, length: clipLength, cover: cover.time))
        }
        return best?.moment
    }
}

private extension [ScannedFrame] {
    /// How many frames at the beginning fulfil the condition. The frames are in order of time.
    func partition(_ isBefore: (ScannedFrame) -> Bool) -> Int {
        var (low, high) = (0, count)
        while low < high {
            let middle = (low + high) / 2
            if isBefore(self[middle]) { low = middle + 1 } else { high = middle }
        }
        return low
    }
}
