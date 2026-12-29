import Foundation

/// How much one frame differs from the one before it, in brightness steps of 0-255.
struct FrameChange: Equatable, Sendable {
    let mean: Double
    let peak: Double
}

/// How evenly a clip moves. The same rules as `analyze_motion` in crates/livephoto-core, tested with spec/clip-repair.json.
struct FrameMotion: Equatable, Sendable {
    struct Smoothed: Equatable, Sendable {
        let status: WallpaperCheckStatus
        let fps: Double
    }

    let status: WallpaperCheckStatus
    let totalFrames: Int
    let frozenFrames: Int
    let jumps: Int
    /// What is left after `repeated` frames are taken out, or nil when nothing can be improved.
    let smoothed: Smoothed?
    /// Numbers of the frames that only repeat the one before.
    let repeated: [Int]

    init(changes: [FrameChange], fps: Double) {
        let asIs = Self.classify(changes)
        let repeated = Self.repeatedFrames(changes)
        self.repeated = repeated
        totalFrames = changes.count + 1
        jumps = asIs.jumps
        guard !repeated.isEmpty else {
            (status, frozenFrames, smoothed) = (asIs.status, asIs.frozen, nil)
            return
        }
        frozenFrames = max(asIs.frozen, repeated.count)
        // A picture held twice this often is visible as a regular stutter.
        let stutters = Double(repeated.count) > Double(changes.count) * 0.05
        status = asIs.status == .pass && stutters ? .warn : asIs.status
        let copies = Set(repeated)
        let real = changes.enumerated().filter { !copies.contains($0.offset + 1) }.map(\.element)
        let rate = fps * Double(real.count + 1) / Double(changes.count + 1)
        smoothed = Smoothed(
            status: Self.classify(real).status,
            fps: rate < WallpaperReadiness.lockScreenMinFPS - 0.5
                ? WallpaperReadiness.lockScreenTargetFPS : min(rate, WallpaperReadiness.lockScreenMaxFPS)
        )
    }

    /// What uneven motion takes off the readiness score, so that a warning never stands beside 100 points.
    static func penalty(_ status: WallpaperCheckStatus) -> Int {
        switch status {
        case .pass: 0
        case .warn: 15
        case .fail: 40
        }
    }

    /// Long freezes and hard cuts are what Lock Screen motion handles badly.
    private static func classify(_ changes: [FrameChange]) -> (status: WallpaperCheckStatus, frozen: Int, jumps: Int) {
        guard !changes.isEmpty else { return (.fail, 0, 0) }
        var frozen = 0, run = 0, longestRun = 0
        for change in changes {
            // Below a peak of 1.5 no part of the picture moved: what is left is compression noise.
            run = change.mean < 0.15 && change.peak < 1.5 ? run + 1 : 0
            if run > 0 { frozen += 1 }
            longestRun = max(longestRun, run)
        }
        let sorted = changes.map(\.mean).sorted()
        let cut = max(sorted[sorted.count / 2] * 4.5, 8)
        let jumps = changes.filter { $0.mean > cut }.count
        let share = Double(frozen) / Double(changes.count)
        if share > 0.35 || jumps >= 2 || longestRun >= 12 { return (.fail, frozen, jumps) }
        if share > 0.12 || jumps >= 1 || longestRun >= 6 { return (.warn, frozen, jumps) }
        return (.pass, frozen, jumps)
    }

    /// Frames that only repeat the one before, as when 24 or 54 pictures a second are stored as 60. Each is far more
    /// alike than its neighbours are. A longer still moment belongs to the video and is kept.
    private static func repeatedFrames(_ changes: [FrameChange]) -> [Int] {
        let neighbours = 8, longestRun = 5, fewest = 3
        func usual(_ values: [Double]) -> Double { values.sorted()[values.count * 85 / 100] }
        let alike = changes.indices.map { index -> Bool in
            // The same number of neighbours at the ends of the clip as in the middle.
            let from = min(max(0, index - neighbours), max(0, changes.count - (2 * neighbours + 1)))
            let near = changes[from..<min(from + 2 * neighbours + 1, changes.count)]
            let change = changes[index]
            return change.peak < 2.5 && change.mean < usual(near.map(\.mean)) * 0.45 && change.peak < usual(near.map(\.peak)) * 0.35
        }
        var found: [Int] = []
        var index = 0
        while index < alike.count {
            let run = alike[index...].prefix { $0 }.count
            // changes[i] compares frame i + 1 with frame i.
            if run <= longestRun { found += Array(index + 1..<index + 1 + run) }
            index += run + 1
        }
        let total = changes.count + 1
        let copies = Set(found)
        let kept = (0..<total).filter { !copies.contains($0) }
        // Even spacing may move a picture by 4% of the clip at most.
        let shift = kept.enumerated()
            .map { abs(Double($0.offset) / Double(kept.count) - Double($0.element) / Double(total)) }.max() ?? 0
        return found.count < fewest || shift > 0.04 ? [] : found
    }
}

/// The frames that are left when repeated ones are taken out, spaced evenly on both sides of the cover.
struct FrameSchedule: Sendable {
    let times: [Double]
    private let original: [Double]

    init(kept: [Double], cover: Double, length: Double) {
        let before = kept.firstIndex(of: cover) ?? 0
        let after = kept.count - before
        let first = kept.first ?? 0
        original = kept
        times = kept.indices.map { index in
            index < before
                ? first + (cover - first) * Double(index) / Double(before)
                : cover + (length - cover) * Double(index - before) / Double(after)
        }
    }

    /// nil for a frame that was left out.
    func newTime(of time: Double) -> Double? {
        original.firstIndex { abs($0 - time) < 0.001 }.map { times[$0] }
    }
}
