// Checks the iPhone app's Lock Screen rules against spec/wallpaper-rules.json. Runs on a Mac:
//   bash ios-companion/Tests/run.sh
import Foundation

private struct Spec: Decodable {
    struct Limits: Decodable {
        let ideal_min_sec, ideal_max_sec, usable_min_sec, usable_max_sec: Double
        let min_fps, max_fps, low_fps_becomes: Double
        let tall_max_side, other_max_side: Int
    }
    struct Case: Decodable {
        let name: String
        let width, height: Int
        let fps, duration_sec, keyframe_sec: Double
        let not_passed: [String: String]
        let score: Int
        let ready: Bool
        let resized: [Int]?
        let adjusted_fps: Double?
    }
    let limits: Limits
    let cases: [Case]
}

private struct Adjustments: Decodable {
    struct Curve: Decodable { let curve: String; let strength, duration, cover: Double; let samples: [[Double]] }
    struct Collage: Decodable { let layout: String; let count: Int; let panels: [[CGFloat]] }
    struct Placed: Decodable {
        let source, panel, drawn: [CGFloat]
        let zoom: Double
        let offset: [Double]
        let stays_inside: Bool
    }
    let canvas: [CGFloat]
    let curves: [Curve]
    let collage: [Collage]
    let framing: [Placed]
}

private struct Repairs: Decodable {
    struct Change: Decodable { let mean, peak: Double }
    struct Smoothed: Decodable { let status: String; let fps: Double }
    struct Motion: Decodable { let name: String; let fps: Double; let changes: String; let repeated: [Int]; let status: String; let smoothed: Smoothed? }
    struct Received: Decodable { let total, cover, fps, start, length, used_cover: Double }
    struct Small: Decodable { let width, height: Int; let enlarged: [Int]? }
    let moved, copied: Change
    let score_penalty: [String: Int]
    let motion: [Motion]
    let received: [Received]
    let small: [Small]
    let small_strength: Double
}

@main
private enum WallpaperRulesCheck {
    static func main() throws {
        let spec = try JSONDecoder().decode(Spec.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1])))
        var failures = 0
        func expect<T: Equatable>(_ found: T, _ wanted: T, _ what: String) {
            guard found != wanted else { return }
            failures += 1
            print("FAIL \(what): found \(found), wanted \(wanted)")
        }
        typealias Rules = WallpaperReadiness
        let limits = spec.limits
        expect([Rules.idealMinDuration, Rules.idealMaxDuration, Rules.warnMinDuration, Rules.warnMaxDuration],
               [limits.ideal_min_sec, limits.ideal_max_sec, limits.usable_min_sec, limits.usable_max_sec], "lengths")
        expect([Rules.lockScreenMinFPS, Rules.lockScreenMaxFPS, Rules.lockScreenTargetFPS],
               [limits.min_fps, limits.max_fps, limits.low_fps_becomes], "frame rates")
        expect([Rules.lockScreenMaxSide(width: 1080, height: 1920), Rules.lockScreenMaxSide(width: 1920, height: 1080)],
               [limits.tall_max_side, limits.other_max_side], "sizes")

        for item in spec.cases {
            let meta = StudioVideoMetadata(
                url: URL(fileURLWithPath: "/clip.mov"), fileName: "clip.mov", fileSizeBytes: 0, durationSec: 10,
                width: item.width, height: item.height, fps: item.fps, codec: "hevc",
                isPassthroughCompatible: true, isHDR: false, rotationDegrees: 0, hasAudio: true
            )
            let report = Rules.evaluate(meta: meta, startSec: 0, durationSec: item.duration_sec, keyframeSec: item.keyframe_sec)
            let notPassed = report.checks.filter { $0.status != .pass && $0.id != .aspect }
                .map { ($0.id.rawValue, $0.status.rawValue) }
            expect(Dictionary(uniqueKeysWithValues: notPassed), item.not_passed, item.name)
            expect(report.score, item.score, "\(item.name), score")
            expect(report.ready, item.ready, "\(item.name), ready")
            if item.score == 100 { expect(report.verdict, .pass, "\(item.name), verdict") }
            expect(Rules.lockScreenSize(width: item.width, height: item.height).map { [$0.width, $0.height] }, item.resized, "\(item.name), size")
            expect(Rules.lockScreenFPS(item.fps), item.adjusted_fps, "\(item.name), fps")
        }
        // Smooth motion: the cover and the length stay in place, the picture slows down before the cover.
        let curve = SettleCurve(duration: 2, cover: 1.5, strength: SmoothMotion.strength)
        expect([0, 1.5, 2].map { (curve.sourceTime($0) * 1000).rounded() }, [0, 1500, 2000], "smooth motion, fixed points")
        expect(curve.sourceTime(1.5) - curve.sourceTime(1.4) < 0.07, true, "smooth motion, slow before the cover")
        let times = (0...120).map { curve.sourceTime(Double($0) / 60) }
        expect(zip(times, times.dropFirst()).allSatisfy { $0 < $1 }, true, "smooth motion, never backwards")
        expect(SmoothMotion.enlargedSize(width: 360, height: 480), PixelSize(width: 720, height: 960), "small video, enlarged")
        expect(SmoothMotion.enlargedSize(width: 1080, height: 1920), nil, "large video, not enlarged")

        // Framing, collage and motion: the same results as the other apps
        let shared = try JSONDecoder().decode(Adjustments.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2])))
        func sides(_ rect: CGRect) -> [CGFloat] { [rect.minX, rect.minY, rect.width, rect.height] }
        expect([ClipEdit.canvas.width, ClipEdit.canvas.height], shared.canvas, "canvas")
        for item in shared.curves {
            let curve = SettleCurve(duration: item.duration, cover: item.cover, strength: item.strength, curve: MotionCurve(rawValue: item.curve)!)
            for sample in item.samples {
                expect(abs(curve.sourceTime(sample[0]) - sample[1]) < 1e-5, true, "\(item.curve) \(item.strength) at \(sample[0])")
                expect(abs(curve.outputTime(of: sample[1]) - sample[0]) < 1e-3, true, "\(item.curve) \(item.strength), back from \(sample[1])")
            }
        }
        for item in shared.collage {
            expect(ClipEdit.panelRects(count: item.count, columns: item.layout == "columns").map(sides), item.panels, "\(item.layout) \(item.count)")
        }
        for item in shared.framing {
            let framing = Framing(zoom: item.zoom, offsetX: item.offset[0], offsetY: item.offset[1])
            let drawn = framing.drawnRect(
                source: CGSize(width: item.source[0], height: item.source[1]),
                panel: CGSize(width: item.panel[0], height: item.panel[1]), staysInside: item.stays_inside
            )
            expect(zip(sides(drawn), item.drawn).allSatisfy { abs($0 - $1) < 0.01 }, true, "framing \(item.source) zoom \(item.zoom): \(drawn)")
        }
        let wide = CGSize(width: 1920, height: 1080)
        expect(Framing(zoom: 9, offsetX: 9, offsetY: 9).limited(source: wide, panel: ClipEdit.canvas, inCollage: false).zoom, 3, "largest zoom")
        expect(Framing(zoom: 0.4).limited(source: wide, panel: ClipEdit.canvas, inCollage: true).zoom, 1, "a collage panel stays full")

        // Uneven frames, received and small videos: the same repairs as the other apps
        let repairs = try JSONDecoder().decode(Repairs.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[3])))
        for item in repairs.motion {
            let changes = item.changes.map { $0 == "1" ? repairs.moved : repairs.copied }.map { FrameChange(mean: $0.mean, peak: $0.peak) }
            let motion = FrameMotion(changes: changes, fps: item.fps)
            expect(motion.repeated, item.repeated, "motion, \(item.name)")
            expect(motion.status.rawValue, item.status, "motion status, \(item.name)")
            expect(FrameMotion.penalty(motion.status), repairs.score_penalty[item.status]!, "motion score, \(item.name)")
            expect(motion.smoothed?.status.rawValue, item.smoothed?.status, "smoothed status, \(item.name)")
            expect(abs((motion.smoothed?.fps ?? 0) - (item.smoothed?.fps ?? 0)) < 0.05, true, "smoothed fps, \(item.name)")
        }
        for item in repairs.received {
            let clip = LockScreenClip(total: item.total, cover: item.cover, fps: item.fps)
            expect([clip.start, clip.length, clip.cover].map { ($0 * 1e6).rounded() }, [item.start, item.length, item.used_cover].map { ($0 * 1e6).rounded() }, "received \(item.total) s")
        }
        for item in repairs.small {
            expect(SmoothMotion.enlargedSize(width: item.width, height: item.height).map { [$0.width, $0.height] }, item.enlarged, "small \(item.width)")
        }
        expect(SmoothMotion.strength, repairs.small_strength, "strength for small videos")
        let schedule = FrameSchedule(kept: [0, 0.1, 0.3, 0.4], cover: 0.3, length: 0.5)
        expect(schedule.times.map { ($0 * 1000).rounded() }, [0, 150, 300, 400], "frames are spaced evenly around the cover")
        expect(schedule.newTime(of: 0.2), nil, "a repeated frame is left out")

        // A finished Live Photo, judged from its files
        func finished(_ place: Rules.StillPlace = .onFrame, fps: Double = 30, still: Double? = 1.9, data: Bool = true, sameID: Bool = true) -> [String: String] {
            let meta = StudioVideoMetadata(
                url: URL(fileURLWithPath: "/clip.mov"), fileName: "clip.mov", fileSizeBytes: 0, durationSec: 2.5,
                width: 1080, height: 1920, fps: fps, codec: "hevc",
                isPassthroughCompatible: true, isHDR: false, rotationDegrees: 0, hasAudio: true
            )
            let report = Rules.evaluateFinished(meta: meta, stillSec: still, place: place, hasLockScreenData: data, hasSameID: sameID)
            expect(report.ready, !report.checks.contains { $0.status == .fail }, "finished, ready")
            return Dictionary(uniqueKeysWithValues: report.checks.filter { $0.status != .pass }.map { ($0.id.rawValue, $0.status.rawValue) })
        }
        expect(finished(), [:], "finished, complete")
        expect(finished(.late), ["keyframe": "fail"], "finished, cover late")
        expect(finished(.betweenFrames, fps: 22.6), ["keyframe": "warn", "fps": "warn"], "finished, taken with an iPhone")
        expect(finished(fps: 120), ["fps": "fail"], "finished, 120 fps")
        expect(finished(.missing, still: nil, data: false), ["keyframe": "fail", "metadata": "fail"], "finished, no Lock Screen data")
        expect(finished(sameID: false), ["metadata": "fail"], "finished, other photo")

        // Received from Android: what the Lock Screen can play
        for (total, cover, fps) in [(2.37, 1.6, 30.0), (10, 9.9, 30), (6, 0, 30), (4, 2, 60), (1.6, 0.2, 24)] {
            let clip = LockScreenClip(total: total, cover: cover, fps: fps)
            let meta = StudioVideoMetadata(
                url: URL(fileURLWithPath: "/clip.mov"), fileName: "clip.mov", fileSizeBytes: 0, durationSec: total,
                width: 1080, height: 1920, fps: fps, codec: "hevc",
                isPassthroughCompatible: true, isHDR: false, rotationDegrees: 0, hasAudio: true
            )
            let report = Rules.evaluate(meta: meta, startSec: clip.start, durationSec: clip.length, keyframeSec: clip.cover)
            expect(report.ready, true, "received \(total) s, cover \(cover): \(clip)")
            expect(clip.start >= 0 && clip.start + clip.length <= total + 1e-9, true, "received \(total) s, inside the video")
        }
        expect(LockScreenClip(total: 2.37, cover: 1.6, fps: 30).cover, 1.6, "received, the chosen cover stays")

        // Trimmer
        let trim = ClipTrim(total: 60, minLength: 0.5, maxLength: 6, fps: 30)
        let clip = ClipTrim.Span(start: 10, end: 12.5)
        for width in [CGFloat(230), 280, 600] { // the strip on a small iPhone, a large one and an iPad
            let view = trim.closeUp(of: clip)
            let startX = width * CGFloat((clip.start - view.start) / view.length), endX = width * CGFloat((clip.end - view.start) / view.length)
            let touched = stride(from: CGFloat(-22), through: width + 22, by: 1).map { ClipTrim.part(at: $0, startX: startX, endX: endX) }
            for part in [ClipTrim.Part.start, .end, .window] {
                expect(touched.filter { $0 == part }.count >= 44, true, "trimmer, \(part) is 44 points wide at \(width)")
            }
        }
        expect(trim.hasOverview, true, "trimmer, a long video has the whole-video bar")
        expect(ClipTrim(total: 1, minLength: 0.5, maxLength: 1, fps: 30).hasOverview, false, "trimmer, a tiny video needs none")
        expect(trim.moved(clip, .window, by: 3), ClipTrim.Span(start: 13, end: 15.5), "trimmer, whole clip moves")
        expect(trim.moved(clip, .window, by: 999).end, 60, "trimmer, stops at the end")
        expect(trim.moved(clip, .window, by: -999).start, 0, "trimmer, stops at the start")
        expect(trim.moved(clip, .start, by: 9), ClipTrim.Span(start: 12, end: 12.5), "trimmer, shortest clip")
        expect(trim.moved(clip, .end, by: 9), ClipTrim.Span(start: 10, end: 16), "trimmer, longest clip")
        expect(trim.moved(clip, .start, by: 0.04).start, 301.0 / 30, "trimmer, lands on a frame")
        expect(trim.closeUp(of: ClipTrim.Span(start: 0, end: 2.5)).start, 0, "trimmer, close-up at the start")
        expect(ClipTrim.timeText(59.999), "01:00.00", "trimmer, time")
        expect([4.2, 64.2].map(ClipTrim.shortText), ["4.20s", "01:04.20"], "trimmer, short time")

        print("\(spec.cases.count) clips checked, \(failures) differences")
        exit(failures == 0 ? 0 : 1)
    }
}
