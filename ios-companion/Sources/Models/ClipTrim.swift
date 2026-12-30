import Foundation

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

/// How the trimmer writes a time. Its arithmetic is `trim.rs` in the Rust core.
enum ClipTrim {
    /// "4.20s", or "01:04.20" from one minute on.
    static func shortText(_ seconds: Double) -> String {
        seconds < 59.995 ? String(format: "%.2fs", max(0, seconds)) : timeText(seconds)
    }

    static func timeText(_ seconds: Double) -> String {
        let hundredths = Int((max(0, seconds) * 100).rounded())
        return String(format: "%02d:%02d.%02d", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
    }
}

extension TrimClip {
    var length: Double { end - start }

    func time(of part: TrimPart) -> Double {
        switch part {
        case .start, .window: return start
        case .end: return end
        case .cover: return cover
        }
    }
}
