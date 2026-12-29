// Checks the iPhone app's Lock Screen rules against spec/wallpaper-rules.json. Runs on a Mac:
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
        expect([Rules.idealMinDuration, Rules.idealMaxDuration, Rules.warnMinDuration, Rules.warnMaxDuration],
               [limits.ideal_min_sec, limits.ideal_max_sec, limits.usable_min_sec, limits.usable_max_sec], "lengths")
        expect([Rules.lockScreenMinFPS, Rules.lockScreenMaxFPS, Rules.lockScreenTargetFPS],
               [limits.min_fps, limits.max_fps, limits.low_fps_becomes], "frame rates")
        expect([Rules.lockScreenMaxSide(width: 1080, height: 1920), Rules.lockScreenMaxSide(width: 1920, height: 1080)],
               [limits.tall_max_side, limits.other_max_side], "sizes")

        expect([Rules.lockScreenMaxBitRate, Rules.encodedBitRate], [limits.max_mbps * 1e6, limits.encoded_mbps * 1e6], "data rates")

        for item in spec.cases {
            let meta = StudioVideoMetadata(
                url: URL(fileURLWithPath: "/clip.mov"), fileName: "clip.mov",
                fileSizeBytes: Int64((item.mbps ?? 0) * 1e6 / 8 * 10), durationSec: 10,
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
            let fixed = Rules.evaluateUnedited(
                meta: meta, startSec: 0, durationSec: item.duration_sec, keyframeSec: item.keyframe_sec, keepOriginal: false
            )
            expect(fixed.checks.contains { ($0.id == .size || $0.id == .bitrate) && $0.status == .fail }, false, "\(item.name), fixed")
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
        for item in shared.fit_wake {
            var wakeEdit = ClipEdit()
            wakeEdit.wakeFit = .clip
            wakeEdit.wakeTargetSec = 1.5
            expect(abs(wakeEdit.outputDuration(for: item.source_duration) - item.output_duration) < 1e-5, true, "fit_wake duration \(item.source_duration)")
            expect(abs(wakeEdit.timeScale(for: item.source_duration) - item.time_scale) < 1e-5, true, "fit_wake scale \(item.source_duration)")
            expect(abs(wakeEdit.outputCover(for: item.source_duration, relCover: item.source_cover) - item.output_cover) < 1e-5, true, "fit_wake cover \(item.source_duration)")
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
            let found = BestMoment.find(in: frames, videoSec: Double(frames.count) / moments.fps)
            let rounded = { (value: Double?) in value.map { ($0 * 1000).rounded() } }
            expect(rounded(found?.start), rounded(item.start), "best moment, \(item.name)")
            expect(rounded(found?.cover), rounded(item.keyframe), "best moment cover, \(item.name)")
        }
        expect(BestMoment.find(in: [], videoSec: 10), nil, "best moment, no frames")

        // What a newly opened video starts with, in the Studio and in the list of several videos
        expect([StartingClip(total: 9), StartingClip(total: 1)].map { [$0.start, $0.length, $0.cover] }, [[0, 2.5, 1.875], [0, 1, 0.75]], "starting clip")
        expect([SmoothMotion.startingStrength(width: 360, height: 480), SmoothMotion.startingStrength(width: 1080, height: 1920)], [0.4, 0], "starting strength")

        // Direction
        for item in try JSONDecoder().decode(Adjustments.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[2]))).playback {
            let plan = Playback(rawValue: item.playback)?.plan(item.times, length: item.length) ?? []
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
        var whole = ClipEdit()
        whole.panels[0].zoom = Framing.fitZoom(source: CGSize(width: 1920, height: 1080), panel: ClipEdit.canvas)
        whole.rotateRight(source: CGSize(width: 1920, height: 1080))
        expect(abs(whole.panels[0].zoom - Framing.fitZoom(source: CGSize(width: 1080, height: 1920), panel: ClipEdit.canvas)) < 1e-9, true, "the whole video stays the whole video")
        whole.panels[0] = Framing(zoom: 2, offsetX: 0.3, offsetY: 0.1)
        whole.flip()
        expect(whole.panels[0], Framing(zoom: 2, offsetX: -0.3, offsetY: 0.1), "Flip keeps the part that is shown")

        // Marks for other Android brands
        struct Brands: Decodable {
            struct Case: Decodable { let name: String; let before: String; let after: String }
            let xmp: String
            let exif: [Case]
        }
        let brands = try JSONDecoder().decode(Brands.self, from: Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[5])))
        func bytes(_ hex: String) -> [UInt8] {
            stride(from: 0, to: hex.count, by: 2).map { at in
                let start = hex.index(hex.startIndex, offsetBy: at)
                return UInt8(hex[start..<hex.index(start, offsetBy: 2)], radix: 16)!
            }
        }
        func photo(_ tiff: [UInt8]) -> [UInt8] {
            let length = tiff.count + 8
            let exif = tiff.isEmpty ? [] : [0xFF, 0xE1, UInt8(length >> 8), UInt8(length & 0xFF)] + Array("Exif\0\0".utf8) + tiff
            return [0xFF, 0xD8] + exif + [0xFF, 0xDA, 0, 2, 1, 2, 3, 0xFF, 0xD9]
        }
        expect(brands.exif.isEmpty, false, "brand marks, examples")
        for item in brands.exif {
            expect(AndroidBrands.addExif(to: photo(bytes(item.before))), photo(bytes(item.after)), "brand marks, \(item.name)")
            // Cut off anywhere, it must not crash.
            let whole = photo(bytes(item.after))
            for length in 0..<whole.count { _ = AndroidBrands.addExif(to: Array(whole[..<length])) }
        }
        expect(AndroidBrands.xmp(ptsUs: 1_900_000, videoLength: 1234),
               brands.xmp.replacingOccurrences(of: "{pts}", with: "1900000").replacingOccurrences(of: "{length}", with: "1234"), "brand marks, XMP")
        let broken = photo([0x49, 0x49, 0x2A, 0, 0xFF, 0xFF, 0, 0])
        expect(AndroidBrands.addExif(to: broken), broken, "brand marks, damaged photo")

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
