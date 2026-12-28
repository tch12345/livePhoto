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

        print("\(spec.cases.count) clips checked, \(failures) differences")
        exit(failures == 0 ? 0 : 1)
    }
}
