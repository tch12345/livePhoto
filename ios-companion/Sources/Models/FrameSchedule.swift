import Foundation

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
