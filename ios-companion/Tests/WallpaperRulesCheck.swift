// Checks the iPhone app against the examples in spec/. The rules come from the Rust core; this shows that the app asks it
// correctly and words every answer. Runs on a Mac:
//   bash ios-companion/Tests/run.sh
import Foundation

private struct Spec: Decodable {
    struct Limits: Decodable {
        let ideal_min_sec, ideal_max_sec, usable_min_sec, usable_max_sec: Double
        let min_fps, max_fps, low_fps_becomes: Double
        let max_mbps, encoded_mbps: Double
        let tall_max_side, other_max_side: Int
    }
    struct Case: Decodable {
        let name: String
        let width, height: Int
        let fps, duration_sec, keyframe_sec: Double
        let mbps: Double?
        let not_passed: [String: String]
        let score: Int
        let ready: Bool
        let resized: [Int]?
        let adjusted_fps: Double?
    }
    let limits: Limits
    let cases: [Case]
}

private extension CheckStatus {
    /// As written in the files in spec/.
    var name: String {
        switch self {
        case .pass: "pass"
        case .warn: "warn"
        case .fail: "fail"
        }
    }
}

private extension Playback {
    init(name: String) { self = ["reverse": .reverse, "boomerang": .boomerang][name] ?? .forward }
}

private extension MotionCurve {
    init(name: String) { self = ["ease_in": .easeIn, "ease_in_out": .easeInOut][name] ?? .easeOut }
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
    struct Direction: Decodable { let playback: String; let length: Double; let times: [Double]; let plan: [[Double]] }
    struct FitWake: Decodable { let source_duration, source_cover, output_duration, time_scale, output_cover: Double }
    let canvas: [CGFloat]
    let playback: [Direction]
    let fit_wake: [FitWake]
    struct Turn: Decodable { let quarter_turns: Int; let mirrored: Bool; let size: [Int]; let top_left: [Double]; let top_right: [Double] }
    let turn: [Turn]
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

private struct Moments: Decodable {
    struct Part: Decodable { let seconds, mean, peak, sharp: Double; let cut: Double? }
    struct Case: Decodable { let name: String; let parts: [Part]; let crisp, start, keyframe: Double? }
    let fps: Double
    let cases: [Case]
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
        expect([Rules.limits.idealMinSec, Rules.limits.idealMaxSec, Rules.limits.maxFps], [limits.ideal_min_sec, limits.ideal_max_sec, limits.max_fps], "lengths and frame rate")
        expect([Rules.limits.maxBitRate, Rules.limits.encodedBitRate], [limits.max_mbps * 1e6, limits.encoded_mbps * 1e6], "data rates")

        func video(_ width: Int = 1080, _ height: Int = 1920, fps: Double = 30, mbps: Double = 0, total: Double = 10) -> StudioVideoMetadata {
            StudioVideoMetadata(
                url: URL(fileURLWithPath: "/clip.mov"), fileName: "clip.mov", fileSizeBytes: Int64(mbps * 1e6 / 8 * total), durationSec: total,
                width: width, height: height, fps: fps, codec: "hevc",
                isPassthroughCompatible: true, isHDR: false, rotationDegrees: 0, hasAudio: true
            )
        }
        func notPassed(_ report: WallpaperReadinessReport) -> [String: String] {
            Dictionary(uniqueKeysWithValues: report.checks.filter { $0.status != .pass }.map { ($0.id.rawValue, $0.status.name) })
        }
        for item in spec.cases {
            let meta = video(item.width, item.height, fps: item.fps, mbps: item.mbps ?? 0)
            func judged(_ keepsOriginal: Bool) -> WallpaperReadinessReport {
                Rules.evaluate(
                    meta: meta, startSec: 0, durationSec: item.duration_sec, keyframeSec: item.keyframe_sec,
                    edit: ClipEdit(), keepOriginal: keepsOriginal
                )
            }
            let report = judged(true)
            expect(notPassed(report), item.not_passed, item.name)
            expect(report.score, item.score, "\(item.name), score")
            expect(report.ready, item.ready, "\(item.name), ready")
            if item.score == 100 { expect(report.verdict, .pass, "\(item.name), verdict") }
            let needed = neededAdaptation(video: meta.facts())
            expect(needed.size.map { [Int($0.width), Int($0.height)] }, item.resized, "\(item.name), size")
            expect(needed.fps, item.adjusted_fps, "\(item.name), fps")
            expect(judged(false).checks.contains { $0.id == .size || $0.id == .bitrate }, false, "\(item.name), fixed")
        }

        // Every answer of the core has words in both languages
        let resources = URL(fileURLWithPath: "ios-companion/Resources")
        for language in ["en", "zh-Hans"] {
            let texts = NSDictionary(contentsOf: resources.appendingPathComponent("\(language).lproj/Localizable.strings")) as? [String: String] ?? [:]
            func isWorded(_ report: WallpaperReadinessReport, _ what: String) {
                for check in report.checks where texts[check.title] == nil || texts[check.detail] == nil {
                    expect("\(check.title), \(check.detail)", "a text", "\(language), \(what)")
                }
            }
            for item in spec.cases {
                for keepsOriginal in [true, false] {
                    var wake = ClipEdit(), turned = ClipEdit()
                    wake.wakeFit = .wake
                    turned.quarterTurns = 1
                    for edit in [ClipEdit(), wake, turned] {
                        isWorded(Rules.evaluate(
                            meta: video(item.width, item.height, fps: item.fps, mbps: item.mbps ?? 0), startSec: 0,
                            durationSec: item.duration_sec, keyframeSec: item.keyframe_sec, edit: edit, keepOriginal: keepsOriginal,
                            motion: FrameMotion(status: .warn, totalFrames: 75, frozenFrames: 9, jumps: 1, smoothed: nil, repeated: [])
                        ), item.name)
                    }
                }
            }
        }

        // Condensed clips are judged by what is written, and "Fix" changes only what misses the rules
        var condensed = ClipEdit()
        condensed.wakeFit = .clip
        let long = Rules.evaluate(meta: video(), startSec: 0, durationSec: 6, keyframeSec: 4.5, edit: condensed, keepOriginal: false)
        expect([long.ready, long.checks.contains { $0.id == .condense }], [true, true], "a condensed clip")
        expect(Rules.buildAutoAdjustPlan(meta: video(), startSec: 0, durationSec: 6, keyframeSec: 4.5, edit: condensed, keepOriginal: false).changes, [], "nothing to fix")
        let plan = Rules.buildAutoAdjustPlan(
            meta: video(3840, 2160, fps: 120, total: 9), startSec: 8, durationSec: 0.6, keyframeSec: 6.55, edit: ClipEdit(), keepOriginal: true
        )
        expect(plan.changes.map(\.id), ["duration", "keyframe", "size", "fps", "mode"], "everything to fix")
        expect([plan.targetStartSec, plan.targetDurationSec, plan.targetKeyframeSec], [6.5, 2.5, 8.375], "the fixed clip")

        // Small videos start with a motion curve
        expect(enlargedSize(width: 360, height: 480).map(PixelSize.init), PixelSize(width: 720, height: 960), "small video, enlarged")
        expect(enlargedSize(width: 1080, height: 1920), nil, "large video, not enlarged")

        // Framing, collage and motion: the same results as the other apps
        let shared = try JSONDecoder().decode(Adjustments.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2])))
        func sides(_ rect: CGRect) -> [CGFloat] { [rect.minX, rect.minY, rect.width, rect.height] }
        expect([ClipEdit.canvas.width, ClipEdit.canvas.height], shared.canvas, "canvas")
        for item in shared.curves {
            let timing = ClipTiming(
                duration: item.duration, cover: item.cover, curve: MotionCurve(name: item.curve), strength: item.strength, wakeFit: .off, wakeTargetSec: 1.5
            )
            let found = sourceMoments(timing: timing, times: item.samples.map { $0[0] })
            for (sample, moment) in zip(item.samples, found) {
                expect(abs(moment - sample[1]) < 1e-5, true, "\(item.curve) \(item.strength) at \(sample[0])")
            }
        }
        for item in shared.fit_wake {
            var wakeEdit = ClipEdit()
            wakeEdit.wakeFit = .clip
            wakeEdit.wakeTargetSec = 1.5
            let clip = timedClip(timing: wakeEdit.timing(duration: item.source_duration, cover: item.source_cover))
            expect(abs(clip.duration - item.output_duration) < 1e-5, true, "fit_wake duration \(item.source_duration)")
            expect(abs(clip.timeScale - item.time_scale) < 1e-5, true, "fit_wake scale \(item.source_duration)")
            expect(abs(clip.cover - item.output_cover) < 1e-5, true, "fit_wake cover \(item.source_duration)")
        }
        for item in shared.collage {
            var edit = ClipEdit()
            edit.panels = Array(repeating: Framing(), count: item.count)
            edit.columns = item.layout == "columns"
            expect(edit.panelRects.map(sides), item.panels, "\(item.layout) \(item.count)")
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
            let motion = analyzeMotion(changes: changes, fps: item.fps)
            expect(motion.repeated.map(Int.init), item.repeated, "motion, \(item.name)")
            expect(motion.status.name, item.status, "motion status, \(item.name)")
            let report = Rules.evaluate(meta: video(), startSec: 0, durationSec: 2.5, keyframeSec: 1.9, edit: ClipEdit(), keepOriginal: true, motion: motion)
            expect(100 - report.score, repairs.score_penalty[item.status]!, "motion score, \(item.name)")
            expect(motion.smoothed?.status.name, item.smoothed?.status, "smoothed status, \(item.name)")
            expect(abs((motion.smoothed?.fps ?? 0) - (item.smoothed?.fps ?? 0)) < 0.05, true, "smoothed fps, \(item.name)")
        }
        for item in repairs.received {
            let clip = receivedClip(total: item.total, cover: item.cover, fps: item.fps)
            expect([clip.start, clip.length, clip.cover].map { ($0 * 1e6).rounded() }, [item.start, item.length, item.used_cover].map { ($0 * 1e6).rounded() }, "received \(item.total) s")
        }
        for item in repairs.small {
            expect(enlargedSize(width: Int32(item.width), height: Int32(item.height)).map { [Int($0.width), Int($0.height)] }, item.enlarged, "small \(item.width)")
        }
        expect(ClipEdit.limits.smoothStrength, repairs.small_strength, "strength for small videos")
        let schedule = FrameSchedule(kept: [0, 0.1, 0.3, 0.4], cover: 0.3, length: 0.5)
        expect(schedule.times.map { ($0 * 1000).rounded() }, [0, 150, 300, 400], "frames are spaced evenly around the cover")
        expect(schedule.newTime(of: 0.2), nil, "a repeated frame is left out")

        // A finished Live Photo: the core judges its files (`live_audit.rs`), the app words the answer
        func finished(_ found: [String: CheckStatus], hasData: Bool = true) -> [String: String] {
            let names = [
                "invalid_time_range", "keyframe_oob", "frc_leadin", "metadata_integrity", "resolution_gating", "bitrate_gating",
                "duration_gating", "fps_gating", "video_quality_gating", "timestamp_integrity",
            ]
            let audit = LiveAudit(
                verdict: found.values.contains(.fail) ? .fail : found.isEmpty ? .pass : .risk, score: 100, stillSec: 1.9, leadInFrames: 57,
                hasLockScreenData: hasData,
                flags: names.map { AuditFlag(id: $0, name: $0, isApple: false, status: found[$0] ?? .pass, measured: "", expected: "") }
            )
            let report = Rules.report(on: audit, meta: video(), motion: nil)
            expect(report.verdict, audit.verdict, "finished, verdict")
            expect(report.ready, !report.checks.contains { $0.status == .fail }, "finished, ready")
            return notPassed(report)
        }
        expect(finished([:]), [:], "finished, complete")
        expect(finished(["invalid_time_range": .fail]), ["keyframe": "fail"], "finished, cover late")
        expect(finished(["invalid_time_range": .warn, "fps_gating": .warn]), ["keyframe": "warn", "fps": "warn"], "finished, taken with an iPhone")
        expect(finished(["keyframe_oob": .fail, "metadata_integrity": .fail], hasData: false), ["keyframe": "fail", "metadata": "fail"], "finished, no Lock Screen data")
        for (flag, check) in ["resolution_gating": "size", "bitrate_gating": "bitrate", "timestamp_integrity": "date", "frc_leadin": "leadin", "duration_gating": "duration"] {
            expect(finished([flag: .fail]), [check: "fail"], "finished, \(flag)")
        }

        // Received from Android: what the Lock Screen can play
        for (total, cover, fps) in [(2.37, 1.6, 30.0), (10, 9.9, 30), (6, 0, 30), (4, 2, 60), (1.6, 0.2, 24)] {
            let clip = receivedClip(total: total, cover: cover, fps: fps)
            let report = Rules.evaluate(
                meta: video(fps: fps, total: total), startSec: clip.start, durationSec: clip.length, keyframeSec: clip.cover,
                edit: ClipEdit(), keepOriginal: true
            )
            expect(report.ready, true, "received \(total) s, cover \(cover): \(clip)")
            expect(clip.start >= 0 && clip.start + clip.length <= total + 1e-9, true, "received \(total) s, inside the video")
        }
        expect(receivedClip(total: 2.37, cover: 1.6, fps: 30).cover, 1.6, "received, the chosen cover stays")

        // Trimmer: the rules are tested in trim.rs, this is the way the app calls them.
        let range = TrimRange(total: 60, minLength: 0.5, maxLength: 6, fps: 30)
        let clip = TrimClip(start: 10, end: 12.5, cover: 12)
        let view = trimOpeningView(clip: clip, total: range.total)
        expect(trimViewShowing(view: view, moment: 11, total: 60), view, "trimmer, the view stays where it is")
        for width in [230.0, 280, 600] { // the track on a small iPhone, a large one and an iPad
            let x = { (sec: Double) in width * (sec - view.start) / (view.end - view.start) }
            let places = TrimPlaces(start: x(clip.start), end: x(clip.end), cover: x(clip.cover))
            for part in [TrimPart.start, .end, .cover] {
                let touched = stride(from: -22, through: width + 22, by: 1).filter { trimPartAt(places: places, x: $0, onGrip: part == .cover) == part }
                expect(touched.count >= (part == .cover ? 44 : 22), true, "trimmer, \(part) can be taken at \(width)")
            }
        }
        expect(trimMoved(range: range, clip: clip, part: .window, by: 3), TrimClip(start: 13, end: 15.5, cover: 15), "trimmer, whole clip moves")
        expect(trimMoved(range: range, clip: clip, part: .end, by: 9).length, 6, "trimmer, longest clip")
        expect(trimStepped(range: range, clip: clip, part: .cover, frames: 1).time(of: .cover), 361.0 / 30, "trimmer, one frame")
        let packed = ClipEdit(wakeFit: .wake).timing(duration: 2.5, cover: 2)
        expect(wakeWindowSec(timing: packed, writtenFps: 24), 2, "trimmer, Wake plays everything before the main frame")
        expect(trimFeel(range: range, clip: clip, part: .end, timing: ClipEdit().timing(duration: 2.5, cover: 2), writtenFps: 30),
               TrimFeel(atLimit: false, idealLength: true, enoughLeadIn: true), "trimmer, feel")
        expect(ClipTrim.timeText(59.999), "01:00.00", "trimmer, time")
        expect([4.2, 64.2].map(ClipTrim.shortText), ["4.20s", "01:04.20"], "trimmer, short time")

        // Date and place of the video, the same cases as source_info.rs
        let tokyo = SourceInfo(created: "2026-05-01T18:30:00+0800", location: "+35.6595+139.7005+040.000/", make: " Apple ", model: "  ")
        expect(tokyo.moment?.exifDate, "2026:05:01 18:30:00", "source, local time")
        expect(tokyo.moment?.exifOffset, "+08:00", "source, time zone")
        expect(tokyo.moment?.movieDate, "2026-05-01T18:30:00+0800", "source, movie date")
        expect(tokyo.moment?.date, Date(timeIntervalSince1970: 1_777_631_400), "source, moment")
        expect([tokyo.place?.latitude, tokyo.place?.longitude, tokyo.place?.altitude], [35.6595, 139.7005, 40], "source, place")
        expect([tokyo.make, tokyo.model], ["Apple", nil], "source, camera")
        // Android and FFmpeg write these forms.
        let android = SourceInfo(created: "2026-05-01T10:30:00.000000Z", location: "-33.8568-070.2153/")
        expect(android.moment?.exifOffset, "+00:00", "source, UTC")
        expect([android.place?.latitude, android.place?.longitude, android.place?.altitude], [-33.8568, -70.2153, nil], "source, no height")
        expect(SourceInfo(created: "2026-05-01T18:30:00-03:30").moment?.movieDate, "2026-05-01T18:30:00-0330", "source, colon in the zone")
        for (date, place) in [
            ("1904-01-01T00:00:00Z", "+00.0000+000.0000/"), ("1970-01-01T00:00:00Z", "+91.0000+010.0000/"),
            ("2999-01-01T00:00:00Z", "somewhere"), ("yesterday", "+35.6595/"), ("2026-13-41T00:00:00Z", "+10.0+181.0/"),
            ("1989-12-31T23:59:59Z", "+1x+2/"), ("2026-05-01T18:30:00", ""),
            // Degrees and minutes: 0 degrees 30.5 minutes is not 30.5 degrees.
            ("", "+0030.5000+00059.5000/"),
        ] {
            expect(SourceInfo(created: date, location: place), SourceInfo(), "source, unknown: \(date) \(place)")
        }
        expect(SourceInfo(make: "Apple").hasDateOrPlace, false, "source, a camera alone")

        // The best moment of a long video
        let moments = try JSONDecoder().decode(Moments.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[4])))
        expect(moments.cases.isEmpty, false, "best moment, examples")
        for item in moments.cases {
            var frames: [ScannedFrame] = []
            for part in item.parts {
                for index in 0..<Int((part.seconds * moments.fps).rounded()) {
                    let cut = index == 0 ? part.cut : nil
                    frames.append(ScannedFrame(
                        time: Double(frames.count) / moments.fps, mean: cut ?? part.mean, peak: cut ?? part.peak, sharp: part.sharp
                    ))
                }
            }
            if let crisp = item.crisp {
                let index = Int((crisp * moments.fps).rounded()), old = frames[index]
                frames[index] = ScannedFrame(time: old.time, mean: old.mean, peak: old.peak, sharp: old.sharp * 2)
            }
            let found = bestMoment(frames: frames, videoSec: Double(frames.count) / moments.fps)
            let rounded = { (value: Double?) in value.map { ($0 * 1000).rounded() } }
            expect(rounded(found?.startSec), rounded(item.start), "best moment, \(item.name)")
            expect(rounded(found?.keyframeSec), rounded(item.keyframe), "best moment cover, \(item.name)")
        }
        expect(bestMoment(frames: [], videoSec: 10), nil, "best moment, no frames")

        // The preview: a Lock Screen slows down into the main frame and ends exactly on it
        func near(_ a: [Double], _ b: [Double]) -> Bool { a.count == b.count && zip(a, b).allSatisfy { abs($0 - $1) < 1e-9 } }
        let slowing = ClipTiming(duration: 2.5, cover: 2, curve: .easeOut, strength: 0.5, wakeFit: .off, wakeTargetSec: 1.5)
        let wake = PreviewPace(timing: slowing, wakes: true, window: 0.5)
        expect(near([wake.length, wake.steps.first!.clip, wake.steps.last!.clip, wake.steps.last!.source], [1.15, 1.5, 2, 2]), true, "preview, wakes")
        let speeds = zip(wake.steps, wake.steps.dropFirst()).map { ($1.source - $0.source) / ($1.shown - $0.shown) }
        expect(zip(speeds, speeds.dropFirst()).allSatisfy { $0 > $1 && $1 > 0 }, true, "preview, slows down all the way")
        let all = PreviewPace(timing: slowing, timeScale: 2, wakes: false, window: 0)
        expect(near([all.length, all.steps.last!.source, all.clipTime(at: 9), all.clipTime(at: -1), all.clipTime(at: 0.61)], [1.25, 2.5, 2.5, 0, 1.22]), true, "preview, the whole clip")

        // An export that was cut off is reported once, and only the app's own unfinished files are removed
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("journal-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("lp-studio-1"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        try Data().write(to: folder.appendingPathComponent("other.mov"))
        let journal = ExportJournal(folder: folder)
        journal.begin()
        journal.reached("Encoding")
        Thread.sleep(forTimeInterval: 0.1)
        let cutOff = ExportJournal(folder: folder).collectAfterLaunch()
        expect(cutOff?.step, "Encoding", "interrupted export, step")
        expect((cutOff?.peakMB ?? 0) > 0, true, "interrupted export, memory")
        expect(try FileManager.default.contentsOfDirectory(atPath: folder.path), ["other.mov"], "interrupted export, files")
        journal.end()
        journal.begin()
        journal.end()
        expect(ExportJournal(folder: folder).collectAfterLaunch(), nil, "finished export, no note")

        // How large a video is read: the same examples as in every other app
        struct Reading: Decodable {
            struct Case: Decodable { let name: String; let video, panel: [Double]; let zoom: Double; let divider: Int32 }
            let read_divider: [Case]
        }
        for item in try JSONDecoder().decode(Reading.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[5]))).read_divider {
            let divider = readDivider(
                videoWidth: item.video[0], videoHeight: item.video[1], panelWidth: item.panel[0], panelHeight: item.panel[1], zoom: item.zoom
            )
            expect(divider, item.divider, "read size, \(item.name)")
        }

        // What a newly opened video starts with, in the Studio and in the list of several videos
        expect([StartingClip(total: 9), StartingClip(total: 1)].map { [$0.start, $0.length, $0.cover] }, [[0, 2.5, 1.875], [0, 1, 0.75]], "starting clip")
        expect([ClipEdit.starting(width: 360, height: 480).settle, ClipEdit.starting(width: 1080, height: 1920).settle], [0.4, 0], "starting strength")

        // Direction
        for item in try JSONDecoder().decode(Adjustments.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2]))).playback {
            let plan = playbackPlan(playback: Playback(name: item.playback), times: item.times, length: item.length)
            let rounded = { (pair: [Double]) in pair.map { ($0 * 1e6).rounded() } }
            expect(plan.map { rounded([Double($0.index), $0.time]) }, item.plan.map(rounded), "direction, \(item.playback) \(item.length)")
        }
        let even = (0..<10).map { Double($0) / 10 }
        func main(_ playback: Playback, repeated: [Double] = [], _ wanted: Double = 0.7) -> [Double]? {
            FrameOrder(frames: even, repeated: repeated, length: 1, wantedCover: wanted, playback: playback)
                .map { [$0.cover, $0.sourceCover].map { ($0 * 1000).rounded() } }
        }
        expect(main(.forward), [700, 700], "main frame, forward")
        expect(main(.reverse), [700, 200], "main frame, reverse")
        expect(main(.boomerang), [700, 300], "main frame, bounce")
        // Spaced evenly the frames start at 0, 0.14, 0.28 … 0.7, 0.8, 0.9, so the third one (0.4) runs from 0.58 to 0.72.
        expect(main(.reverse, repeated: [0.1, 0.2]), [580, 400], "main frame, reverse without repeated frames")
        expect(FrameOrder(frames: [], repeated: [], length: 1, wantedCover: 0, playback: .reverse) == nil, true, "main frame, no frames")
        var turned = ClipEdit()
        turned.playback = .reverse
        expect([turned.isEdited, turned.isFramed], [true, false], "a direction is an edit, but keeps the shape")
        turned.panels.append(Framing())
        expect(turned.direction, .forward, "a collage plays forward")

        // Turned videos. The numbers are the EXIF orientations: where a point (x, y) of the source is drawn.
        let places: [UInt32: ([Double]) -> [Double]] = [
            1: { [$0[0], $0[1]] }, 2: { [1 - $0[0], $0[1]] }, 3: { [1 - $0[0], 1 - $0[1]] }, 4: { [$0[0], 1 - $0[1]] },
            5: { [$0[1], $0[0]] }, 6: { [1 - $0[1], $0[0]] }, 7: { [1 - $0[1], 1 - $0[0]] }, 8: { [$0[1], 1 - $0[0]] },
        ]
        for item in try JSONDecoder().decode(Adjustments.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2]))).turn {
            var edit = ClipEdit()
            (edit.quarterTurns, edit.mirrored) = (item.quarter_turns, item.mirrored)
            let name = "turned \(item.quarter_turns), mirrored \(item.mirrored)"
            let size = edit.turnedSize(width: 1920, height: 1080), place = places[edit.turn.rawValue]!
            expect([size.width, size.height], item.size, "\(name), size")
            expect(place([0.25, 0.25]), item.top_left, "\(name), top left")
            expect(place([0.75, 0.25]), item.top_right, "\(name), top right")
            expect([edit.isFramed, edit.isEdited], [false, item.quarter_turns != 0 || item.mirrored], "\(name), edit")
            // The buttons turn what is on the screen, also when it is mirrored.
            var next = edit
            next.rotateRight(source: size.cgSize)
            let (before, after) = (place([0.25, 0.4]), places[next.turn.rawValue]!([0.25, 0.4]))
            expect(after.map { ($0 * 100).rounded() }, [1 - before[1], before[0]].map { ($0 * 100).rounded() }, "\(name), Rotate")
        }
        // Each video of a collage turns by itself, with the same results.
        for item in try JSONDecoder().decode(Adjustments.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2]))).turn {
            var collage = ClipEdit()
            collage.panels = [Framing(), Framing(zoom: 1.5, offsetX: 0.1, coverSec: 0.7), Framing(zoom: 1.2)]
            (collage.panels[1].quarterTurns, collage.panels[1].mirrored) = (UInt8(item.quarter_turns), item.mirrored)
            let name = "panel turned \(item.quarter_turns), mirrored \(item.mirrored)"
            var alone = ClipEdit()
            (alone.quarterTurns, alone.mirrored) = (item.quarter_turns, item.mirrored)
            let source = CGSize(width: 1920, height: 1080), shown = collage.turnedSize(source, of: 1)
            expect(collage.turn(of: 1), alone.turn, name)
            expect([Int(shown.width), Int(shown.height)], item.size, "\(name), size")
            var next = collage
            next.rotateRight(source: shown, panel: 1)
            alone.rotateRight(source: shown)
            expect(next.turn(of: 1), alone.turn, "\(name), Rotate")
            expect([next.panels[1].offsetX, next.panels[1].zoom, next.panels[1].coverSec], [0, 1.5, 0.7], "\(name), Rotate keeps size and rest frame")
            next = collage
            next.flip(panel: 1)
            next.flip(panel: 1)
            expect(next, collage, "\(name), flipped twice")
            expect([next.panels[0], next.panels[2]], [Framing(), Framing(zoom: 1.2)], "\(name), the others stay")
            expect(next.isTurned, false, "\(name), the main video stays")
        }
        expect([ClipEdit.limits.maxClipSec, ClipEdit.limits.wakeMaxSourceSec], [6, 15], "longest clip")
        var whole = ClipEdit()
        whole.panels[0].zoom = Framing.fitZoom(source: CGSize(width: 1920, height: 1080), panel: ClipEdit.canvas)
        whole.rotateRight(source: CGSize(width: 1920, height: 1080))
        expect(abs(whole.panels[0].zoom - Framing.fitZoom(source: CGSize(width: 1080, height: 1920), panel: ClipEdit.canvas)) < 1e-9, true, "the whole video stays the whole video")
        whole.panels[0] = Framing(zoom: 2, offsetX: 0.3, offsetY: 0.1)
        whole.flip()
        expect(whole.panels[0], Framing(zoom: 2, offsetX: -0.3, offsetY: 0.1), "Flip keeps the part that is shown")

        // Moving photos for Android go from file to file
        let (jpeg, mp4) = (Data([0xFF, 0xD8, 0xFF, 0xDA, 0, 2, 1, 2, 3, 0xFF, 0xD9]), Data([0, 0, 0, 16] + Array("ftypisom".utf8) + [0, 0, 0, 0, 0, 0, 0, 12] + Array("mdatabcd".utf8)))
        let paths = ["photo.jpg", "video.mp4", "moving.jpg", "photo-out.jpg", "video-out.mp4"].map { folder.appendingPathComponent($0) }
        try jpeg.write(to: paths[0])
        try mp4.write(to: paths[1])
        let made = try writeMotionPhoto(photoPath: paths[0].path, videoPath: paths[1].path, keyframeSec: 1.5, dates: nil, outputPath: paths[2].path)
        let split = try splitMotionPhoto(path: paths[2].path, photoPath: paths[3].path, videoPath: paths[4].path)
        expect([made.presentationTimestampUs, split.presentationTimestampUs], [1_500_000, 1_500_000], "moving photo, main frame")
        expect(try Data(contentsOf: paths[4]), mp4, "moving photo, video")
        expect(isPlainMp4(path: paths[1].path), true, "moving photo, MP4")
        do {
            _ = try splitMotionPhoto(path: paths[1].path, photoPath: nil, videoPath: nil)
            expect(true, false, "a video is not a photo")
        } catch PhotoFileError.NotAJpeg {} // `LivePhotoAssembler` then takes it as a video

        // Undo, the same as tests/undo.test.mjs
        var undo = UndoSteps<String>()
        expect(undo.undo(), nil, "undo without a video")
        undo.reset("a")
        for step in ["b", "b", "c"] { undo.add(step) }
        expect([undo.undo(), undo.undo(), undo.undo()], ["b", "a", nil], "undo")
        expect(undo.canUndo, false, "undo at the start")
        expect(undo.redo(), "b", "redo")
        undo.add("d")
        expect(undo.canRedo, false, "redo after a new change")
        expect([undo.redo(), undo.undo()], [nil, "b"], "undo after a new change")
        var many = UndoSteps<Int>()
        many.reset(0)
        for step in 1...150 { many.add(step) }
        var last: Int?
        while let step = many.undo() { last = step }
        expect(last, 50, "very old steps are dropped")
        many.reset(0)
        expect(many.canUndo, false, "a new video starts without steps")

        print("\(spec.cases.count) clips checked, \(failures) differences")
        exit(failures == 0 ? 0 : 1)
    }
}
