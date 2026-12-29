import Foundation

/// In which direction the clip plays. It keeps its length and the time of its main frame, without its sound.
/// The same as `Playback` in crates/livephoto-core, tested with spec/adjustments.json.
enum Playback: String, CaseIterable, Sendable {
    case forward, reverse
    /// Forward through the first half of the clip, then the same way back.
    case boomerang

    /// Which frame of `times` is shown when. `times` are the moments of the frames of a clip of `length` seconds.
    func plan(_ times: [Double], length: Double) -> [(index: Int, time: Double)] {
        switch self {
        case .forward:
            return times.enumerated().map { ($0.offset, $0.element) }
        case .reverse:
            // A frame starts, counted from the end, when it used to make way for the next one.
            return times.indices.reversed().map { index in
                (index, max(0, length - (index + 1 < times.count ? times[index + 1] : length)))
            }
        case .boomerang:
            // Turns on a real frame, which is shown only once, so the turn does not stutter.
            guard let turn = times.lastIndex(where: { $0 <= length / 2 + 0.001 }) else { return [] }
            return (0...turn).map { ($0, times[$0]) } + (0..<turn).reversed().map { ($0, 2 * times[turn] - times[$0]) }
        }
    }
}

/// Which frames of a clip are used and when they are shown: first without the repeated ones, then in the chosen
/// direction. The export and the preview of the main frame both use it.
struct FrameOrder {
    /// When each used frame is shown, in seconds from the start of the clip.
    let shown: [Double]
    /// The moment at which the main frame is shown, and the moment of the video it comes from.
    let cover: Double
    let sourceCover: Double
    /// Set when repeated frames are left out.
    let schedule: FrameSchedule?
    /// Set when the clip does not play forward.
    let plan: [(source: Double, shown: Double)]?
    let frameCount: Int

    /// nil without any frame.
    init?(frames: [Double], repeated: [Double], length: Double, wantedCover: Double, playback: Playback) {
        let kept = frames.filter { frame in !repeated.contains { abs($0 - frame) < 0.001 } }
        guard let first = kept.first else { return nil }
        let cover = kept.last { $0 <= wantedCover + 0.001 } ?? first
        let schedule = kept.count < frames.count ? FrameSchedule(kept: kept, cover: cover, length: length) : nil
        let times = schedule?.times ?? kept
        self.schedule = schedule
        frameCount = kept.count
        guard playback != .forward else {
            (shown, self.cover, sourceCover, plan) = (times, cover, cover, nil)
            return
        }
        let plan = playback.plan(times, length: length).filter { $0.time < length - 0.001 }.map { (source: kept[$0.index], shown: $0.time) }
        guard let main = plan.last(where: { $0.shown <= wantedCover + 0.001 }) ?? plan.first else { return nil }
        (shown, self.cover, sourceCover, self.plan) = (plan.map(\.shown), main.shown, main.source, plan)
    }
}
