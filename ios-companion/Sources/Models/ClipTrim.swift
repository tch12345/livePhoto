import CoreGraphics
import Foundation

/// The part of a received video that the Lock Screen can play. The cover stays where the sender chose it when enough
/// frames lie before it.
struct LockScreenClip: Equatable {
    let start: Double
    let length: Double
    let cover: Double

    init(total: Double, cover: Double, fps: Double) {
        let length = min(total, WallpaperReadiness.idealMaxDuration)
        // Most of the clip plays before the cover, as in the Studio.
        let start = min(max(0, cover - length * 0.75), total - length)
        let leadIn = 15 / max(1, min(fps, WallpaperReadiness.lockScreenMaxFPS))
        self.start = start
        self.length = length
        self.cover = cover - start >= leadIn ? cover : start + length * 0.75
    }
}

/// The clip a newly opened video starts with.
struct StartingClip: Equatable {
    let start = 0.0
    let length: Double
    let cover: Double

    init(total: Double) {
        length = min(2.5, total)
        cover = length * 0.75
    }
}

/// The arithmetic of the trimmer, kept apart from the view so `ios-companion/Tests` can check it.
struct ClipTrim {
    enum Part: Equatable { case start, end, window }

    struct Span: Equatable {
        var start: Double
        var end: Double
        var length: Double { end - start }
    }

    let total: Double
    let minLength: Double
    let maxLength: Double
    let fps: Double

    /// A handle can be touched this far to each side, so its target is always 44 points wide.
    static let reach: CGFloat = 22
    static let nudgeStep = 0.1

    /// What a touch at `x` takes hold of. A handle wins over the bar between the handles.
    static func part(at x: CGFloat, startX: CGFloat, endX: CGFloat) -> Part? {
        let inside = min(reach, (endX - startX) / 2)
        let toStart = abs(x - startX), toEnd = abs(x - endX)
        if x < startX + inside, toStart <= reach { return .start }
        if x > endX - inside, toEnd <= reach { return .end }
        return x >= startX && x <= endX ? .window : nil
    }

    func snapped(_ time: Double) -> Double {
        guard fps.isFinite, fps > 0 else { return time }
        return (time * fps).rounded() / fps
    }

    /// `span` after moving one part by `delta` seconds. Lands on a frame and never leaves the video or the allowed lengths.
    func moved(_ span: Span, _ part: Part, by delta: Double) -> Span {
        var next = span
        switch part {
        case .start:
            next.start = min(max(snapped(span.start + delta), max(0, span.end - maxLength)), max(0, span.end - minLength))
        case .end:
            next.end = max(min(snapped(span.end + delta), min(total, span.start + maxLength)), min(total, span.start + minLength))
        case .window:
            next.start = min(max(snapped(span.start + delta), 0), max(0, total - span.length))
            next.end = next.start + span.length
        }
        return next
    }

    /// The part of the video the trimmer shows: the clip fills a little under half of it, so both handles and
    /// the bar between them stay easy to grab in a video of any length. `zoom` narrows the window up to 4×.
    func closeUp(of span: Span, zoom: Double = 1.0) -> Span {
        let scale = max(1.0, min(zoom, 4.0))
        let baseWidth = min(total, span.length * 2.2)
        let width = max(span.length * 1.15, baseWidth / scale)
        let clamped = min(total, width)
        let start = min(max((span.start + span.end - clamped) / 2, 0), total - clamped)
        return Span(start: start, end: start + clamped)
    }

    /// Whether the bar with the whole video is shown. It depends on the video only: a bar that comes and goes with the
    /// length moves the page under the finger.
    var hasOverview: Bool { closeUp(of: Span(start: 0, end: minLength)).length < total - 0.05 }

    /// `view` moved just far enough to keep the clip visible, or widened when the clip no longer fits.
    static func following(_ span: Span, in view: Span) -> Span {
        if span.length >= view.length { return span }
        if span.start < view.start { return Span(start: span.start, end: span.start + view.length) }
        if span.end > view.end { return Span(start: span.end - view.length, end: span.end) }
        return view
    }

    /// "4.20s", or "01:04.20" from one minute on.
    static func shortText(_ seconds: Double) -> String {
        seconds < 59.995 ? String(format: "%.2fs", max(0, seconds)) : timeText(seconds)
    }

    static func timeText(_ seconds: Double) -> String {
        let hundredths = Int((max(0, seconds) * 100).rounded())
        return String(format: "%02d:%02d.%02d", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
    }
}
