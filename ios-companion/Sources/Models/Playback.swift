import Foundation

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
        let plan = playbackPlan(playback: playback, times: times, length: length).filter { $0.time < length - 0.001 }
            .map { (source: kept[Int($0.index)], shown: $0.time) }
        guard let main = plan.last(where: { $0.shown <= wantedCover + 0.001 }) ?? plan.first else { return nil }
        (shown, self.cover, sourceCover, self.plan) = (plan.map(\.shown), main.shown, main.source, plan)
    }
}
