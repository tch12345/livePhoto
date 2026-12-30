use std::fs;
use std::path::Path;

use livephoto_core::{
    analyze_motion, CheckStatus, ClipEdit, CollageLayout, MotionCurve, PanelFraming, Playback,
    SourceInfo, WriteOptions, GIF_FPS,
};
use serde_json::Value;

use super::*;
use crate::edit::{collage_filter, edit_filter, even_times, playback_filter, sdr_for_panel, settle_filter, Repair};
use crate::probe::{
    ensure_complete, frame_changes, parse_ffprobe_report, parse_frame_times, parse_frame_times_json,
    waveform_peaks, FrameTimes,
};
use serde_json::json;

#[test]
fn parses_portrait_rotated_hdr_ffprobe_json() {
    let report = json!({
        "format": { "duration": "3.500000" },
        "streams": [
            {
                "codec_type": "video",
                "codec_name": "hevc",
                "width": 1920,
                "height": 1080,
                "avg_frame_rate": "60/1",
                "color_transfer": "arib-std-b67",
                "tags": { "rotate": "90" }
            },
            { "codec_type": "audio", "codec_name": "aac" }
        ]
    });
    let meta = parse_ffprobe_report(&report, "C:\\demo.mov", "demo.mov", 12345).unwrap();
    assert_eq!(meta.width, 1080);
    assert_eq!(meta.height, 1920);
    assert_eq!(meta.fps, 60.0);
    assert!(meta.is_passthrough_compatible);
    assert!(meta.is_hdr);
    assert!(meta.has_audio);
}

#[test]
fn base64_encodes_rfc4648_vectors() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
}

fn edit(zoom: f64, blurred_background: bool, settle: f64) -> ClipEdit {
    ClipEdit { zoom, offset_x: 0.1, offset_y: -0.1, blurred_background, settle, ..ClipEdit::UNCHANGED }
}

/// The numbers in the filter must show the same frames as `Playback::plan`.
#[test]
fn playback_filter_follows_the_shared_plan() {
    assert_eq!(playback_filter(Playback::Forward, 30.0, 2.5), "");
    for (fps, duration) in [(30.0, 2.5), (29.97, 2.4), (60.0, 1.5), (24.0, 3.0)] {
        let times = even_times(fps, duration);
        let shown = |playback: Playback| -> Vec<usize> {
            playback.plan(&times, duration).into_iter().filter(|(_, time)| *time < duration - 0.001).map(|(frame, _)| frame).collect()
        };
        let number = |filter: &str| -> usize {
            filter.split("trim=end_frame=").nth(1).unwrap().split(',').next().unwrap().parse().unwrap()
        };
        let count = number(&playback_filter(Playback::Reverse, fps, duration));
        assert_eq!((0..count).rev().collect::<Vec<_>>(), shown(Playback::Reverse), "{fps} {duration}");
        let turn = number(&playback_filter(Playback::Boomerang, fps, duration));
        let there_and_back: Vec<usize> = (0..turn).chain((0..turn - 1).rev()).collect();
        let wanted = shown(Playback::Boomerang);
        assert_eq!(there_and_back[..wanted.len()], wanted, "{fps} {duration}");
    }
}

#[test]
fn collage_filter_builds_exact_even_triptych_panels() {
    let f3 = collage_filter(ClipEdit::CANVAS, 3, 30.0, 2.4, 1.8, &ClipEdit::UNCHANGED, &[], &[]);
    assert!(f3.contains("scale=884:632:force_original_aspect_ratio=increase,crop=884:632"), "{f3}");
    assert!(f3.contains("pad=884:644:0:0:black"), "{f3}");
    assert!(f3.contains("[p0][p1][p2]vstack=inputs=3:shortest=1,scale=884:1920"), "{f3}");

    let f2 = collage_filter(ClipEdit::CANVAS, 2, 30.0, 2.4, 1.8, &edit(1.0, true, 0.35), &[], &[]);
    assert!(f2.contains("scale=884:954:force_original_aspect_ratio=increase,crop=884:954"), "{f2}");
    assert!(f2.contains("[p0][p1]vstack=inputs=2:shortest=1,scale=884:1920"), "{f2}");
    assert!(f2.contains("setpts=") && f2.contains("fps=60"), "{f2}");
}

/// Works out an FFmpeg expression with the few functions that the filters use.
fn evaluate(text: &str, t: f64) -> f64 {
    struct Parser<'a>(&'a [u8], usize, f64);
    impl Parser<'_> {
        fn next_is(&mut self, byte: u8) -> bool {
            let found = self.0.get(self.1) == Some(&byte);
            self.1 += usize::from(found);
            found
        }
        fn sum(&mut self) -> f64 {
            let mut value = self.product();
            loop {
                if self.next_is(b'+') { value += self.product() }
                else if self.next_is(b'-') { value -= self.product() }
                else { return value }
            }
        }
        fn product(&mut self) -> f64 {
            let mut value = self.single();
            loop {
                if self.next_is(b'*') { value *= self.single() }
                else if self.next_is(b'/') { value /= self.single() }
                else { return value }
            }
        }
        fn single(&mut self) -> f64 {
            if self.next_is(b'(') {
                let value = self.sum();
                assert!(self.next_is(b')'), "missing ) at {}", self.1);
                return value;
            }
            let start = self.1;
            while self.0.get(self.1).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'.') { self.1 += 1 }
            let word = std::str::from_utf8(&self.0[start..self.1]).unwrap().to_owned();
            if word == "T" { return self.2 }
            if let Ok(number) = word.parse() { return number }
            assert!(self.next_is(b'('), "unknown word {word:?}");
            let mut given = vec![self.sum()];
            while self.next_is(b',') { given.push(self.sum()) }
            assert!(self.next_is(b')'), "missing ) after {word}");
            match (word.as_str(), given.as_slice()) {
                ("sqrt", [a]) => a.sqrt(),
                ("max", [a, b]) => a.max(*b),
                ("lt", [a, b]) => f64::from(a < b),
                ("if", [test, a, b]) => if *test != 0.0 { *a } else { *b },
                _ => panic!("unknown function {word}"),
            }
        }
    }
    let mut parser = Parser(text.as_bytes(), 0, t);
    let value = parser.sum();
    assert_eq!(parser.1, text.len(), "not read to the end: {text}");
    value
}

#[test]
fn motion_curves_match_the_shared_ones() {
    for curve in [MotionCurve::EaseOut, MotionCurve::EaseIn, MotionCurve::EaseInOut] {
        for (strength, cover) in [(0.05, 1.9), (0.5, 1.9), (0.8, 0.4), (0.8, 0.0)] {
            let filter = settle_filter(2.5, cover, strength, curve);
            let expression = filter.strip_prefix("setpts='").unwrap().strip_suffix("/TB'").unwrap();
            for i in 0..=100 {
                let shown_at = f64::from(i) * 0.025;
                let source = curve.source_time(strength, 2.5, cover, shown_at);
                let found = evaluate(expression, source);
                assert!((found - shown_at).abs() < 1e-3, "{curve:?} {strength} {cover}: {found} instead of {shown_at}");
            }
        }
    }
}

#[test]
fn collage_columns_have_even_widths_and_a_divider() {
    let columns = ClipEdit { collage_layout: CollageLayout::Columns, ..ClipEdit::UNCHANGED };
    let f3 = collage_filter(ClipEdit::CANVAS, 3, 30.0, 2.4, 1.8, &columns, &[], &[]);
    assert!(f3.contains("[1:v]format=yuv420p,scale=290:1920:force_original_aspect_ratio=increase,crop=290:1920:"), "{f3}");
    assert!(f3.contains("pad=296:1920:0:0:black"), "{f3}");
    assert!(f3.contains("crop=292:1920:"), "the last column takes the rest: {f3}");
    assert!(f3.contains("[p0][p1][p2]hstack=inputs=3:shortest=1,scale=884:1920"), "{f3}");
    assert!(!f3.contains("vstack"), "{f3}");
    let f2 = collage_filter(ClipEdit::CANVAS, 2, 30.0, 2.4, 1.8, &columns, &[], &[]);
    assert!(f2.contains("crop=438:1920:") && f2.contains("pad=444:1920:") && f2.contains("crop=440:1920:"), "{f2}");
}

#[test]
fn repeats_are_left_out_of_each_video_of_a_collage() {
    let times: Vec<f64> = (0..45).map(|frame| f64::from(frame) / 30.0).collect();
    let repair = Repair::new(&times, &[times[5], times[10], times[15]], 0.0, 1.5, true);
    let filter = collage_filter(ClipEdit::CANVAS, 2, 30.0, 2.4, 1.8, &ClipEdit::UNCHANGED, &[None, repair], &[]);
    assert!(filter.contains("[0:v]framerate=fps=60"), "{filter}");
    assert!(filter.contains("[1:v]select='not(eq(mod(n,45),5)+eq(mod(n,45),10)+"), "{filter}");
    assert!(filter.ends_with(",fps=60[out]"), "{filter}");
}

#[test]
fn collage_panels_have_the_sizes_shared_by_all_apps() {
    let spec: Value = serde_json::from_str(include_str!("../../../spec/adjustments.json")).unwrap();
    for case in spec["collage"].as_array().unwrap() {
        let edit = ClipEdit {
            collage_layout: serde_json::from_value(case["layout"].clone()).unwrap(),
            ..ClipEdit::UNCHANGED
        };
        let panels: Vec<[u32; 4]> = serde_json::from_value(case["panels"].clone()).unwrap();
        let filter = collage_filter(ClipEdit::CANVAS, panels.len(), 30.0, 2.4, 1.8, &edit, &[], &[]);
        for (part, [_, _, width, height]) in filter.split(';').zip(panels) {
            assert!(part.contains(&format!(",crop={width}:{height}:")), "{case}: {part}");
        }
    }
}

#[test]
fn each_collage_panel_has_its_own_size_and_position() {
    let framed = ClipEdit {
        collage_layout: CollageLayout::Columns,
        collage_panels: vec![
            PanelFraming { zoom: 2.0, offset_x: 0.25, offset_y: -0.1, ..PanelFraming::default() },
            PanelFraming { zoom: 0.5, ..PanelFraming::default() },
        ],
        ..ClipEdit::UNCHANGED
    };
    let filter = collage_filter(ClipEdit::CANVAS, 3, 30.0, 2.4, 1.8, &framed, &[], &[]);
    let panels: Vec<&str> = filter.split(';').collect();
    // Moving the picture right (+) moves the crop left (-), always inside the picture.
    assert!(panels[0].contains("scale=580:3840:force_original_aspect_ratio=increase,crop=290:1920:"), "{filter}");
    assert!(panels[0].contains("x='clip((iw-ow)/2-(72.50),0,iw-ow)'"), "{filter}");
    assert!(panels[0].contains("y='clip((ih-oh)/2-(-192.00),0,ih-oh)'"), "{filter}");
    assert!(panels[1].contains("scale=146:960:") && panels[1].contains("pad=w='max(iw,290)'"), "{filter}");
    assert!(panels[2].contains("scale=292:1920:") && panels[2].contains("(iw-ow)/2-(0.00)"), "{filter}");
}

#[test]
fn each_collage_panel_is_turned_by_itself() {
    let turned = |quarter_turns, mirrored| PanelFraming { quarter_turns, mirrored, ..PanelFraming::default() };
    let filters = |edit: &ClipEdit| {
        let filter = collage_filter(ClipEdit::CANVAS, 3, 30.0, 2.4, 1.8, edit, &[], &[]);
        filter.split(';').take(3).map(ToString::to_string).collect::<Vec<_>>()
    };
    let edit = ClipEdit {
        quarter_turns: 1,
        collage_videos: vec!["a.mov".into(), "b.mov".into()],
        collage_panels: vec![turned(0, false), turned(3, true), turned(0, true)],
        ..ClipEdit::UNCHANGED
    };
    // The turn comes first, so size and position count from the turned picture.
    let parts = filters(&edit.sanitized());
    assert!(parts[0].starts_with("[0:v]transpose=clock,format="), "{parts:?}");
    assert!(parts[1].starts_with("[1:v]transpose=cclock,hflip,format="), "{parts:?}");
    assert!(parts[2].starts_with("[2:v]hflip,format="), "{parts:?}");
    // A turn of the first panel adds to the one of the main video, and nothing is turned without a choice.
    let first = ClipEdit { collage_panels: vec![turned(1, false)], ..edit };
    let parts = filters(&first.sanitized());
    assert!(parts[0].starts_with("[0:v]hflip,vflip,format="), "{parts:?}");
    assert!(parts[1].starts_with("[1:v]format=") && parts[2].starts_with("[2:v]format="), "{parts:?}");
}

#[test]
fn an_added_video_is_turned_like_the_main_one() {
    if hidden_command(find_tool("ffmpeg")).arg("-version").output().is_err() {
        eprintln!("Skipping an_added_video_is_turned_like_the_main_one (FFmpeg not installed)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("lp-collage-turn-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    // Every corner has its own brightness.
    let clip = path("corners.mov");
    run_command_checked("ffmpeg", &["-y", "-v", "error", "-f", "lavfi", "-i",
        "color=black:size=320x240:rate=30:duration=1,format=yuv420p,geq=lum='40+60*gt(X,160)+120*gt(Y,120)':cb=128:cr=128",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "12", &clip], "write_failed").unwrap();
    for (quarter_turns, mirrored) in [(1, false), (3, true), (2, false)] {
        let edit = ClipEdit {
            quarter_turns,
            mirrored,
            collage_videos: vec![clip.clone(), clip.clone()],
            collage_panels: vec![
                PanelFraming::default(),
                PanelFraming { quarter_turns, mirrored, ..PanelFraming::default() },
                PanelFraming::default(),
            ],
            ..ClipEdit::UNCHANGED
        };
        let movie = path("turned.mov");
        render_wallpaper_edit(&clip, &movie, 0.0, 1.0, 0.5, &edit, ClipEdit::CANVAS, &[]).unwrap();
        let gray = run_command_checked("ffmpeg", &["-v", "error", "-i", &movie, "-frames:v", "1", "-vf", "format=gray",
            "-f", "rawvideo", "-"], "read_failed").unwrap();
        // The three panels are 632 high, with bars of 12 between them.
        let corners = |panel: usize| {
            [(200, 100), (684, 100), (200, 532), (684, 532)].map(|(x, y)| i32::from(gray[(panel * 644 + y) * 884 + x]))
        };
        let apart = |a: [i32; 4], b: [i32; 4]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).max().unwrap();
        let (main, added, plain) = (corners(0), corners(1), corners(2));
        assert!(apart(main, added) < 8, "{quarter_turns} {mirrored}: {main:?} {added:?}");
        assert!(apart(added, plain) > 40, "{quarter_turns} {mirrored}: not turned {added:?} {plain:?}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn size_and_position_match_the_preview() {
    // 1920x1080 filling 884x1920 is 3413 wide. At half size it is 1706x960, moved 88 right and 192 up.
    for blurred in [true, false] {
        let filter = edit_filter((1920, 1080), ClipEdit::CANVAS, 30.0, 2.5, 1.8, &edit(0.5, blurred, 0.0), None);
        assert!(filter.contains("[fg]scale=1706:960[f]"), "{filter}");
        assert!(filter.contains("overlay=-323:288"), "{filter}");
        assert_eq!(filter.contains("gblur"), blurred);
        assert!(!filter.contains("setpts"), "no settling was asked for");
        assert!(!filter.contains("fps="), "30 fps needs no frame-rate change");
    }
    let full = edit_filter((1920, 1080), ClipEdit::CANVAS, 30.0, 2.5, 1.8, &edit(1.0, true, 0.6), None);
    assert!(full.contains("[fg]scale=3414:1920[f]"), "{full}");
    assert!(full.contains("setpts=") && full.contains("fps=60"), "{full}");
    // Only made smaller: the whole picture, nothing cut off.
    let smaller = edit_filter((1440, 2560), (1080, 1920), 30.0, 2.5, 1.8, &ClipEdit::UNCHANGED, None);
    assert!(smaller.contains("[fg]scale=1080:1920[f]") && smaller.contains("overlay=0:0"), "{smaller}");
    // Low fps (< 24) raises to 30 fps; high fps (> 60) normalizes to 60 fps.
    let boosted = edit_filter((1920, 1080), (1920, 1080), 23.976, 2.5, 1.8, &ClipEdit::UNCHANGED, None);
    assert!(boosted.contains(",framerate=fps=30:scene=100[out]") && !boosted.contains("setpts"), "{boosted}");
    let capped = edit_filter((1080, 1920), (1080, 1920), 120.0, 2.5, 1.8, &ClipEdit::UNCHANGED, None);
    assert!(capped.contains(",fps=60[out]") && !capped.contains("setpts"), "{capped}");
    // WakeFit::Clip condenses a 3.0s clip to 1.5s at 30fps (2x speed); WakeFit::Wake packs 0->cover into yellow 0.5s window.
    let clip_wake = edit_filter(
        (1080, 1920),
        (1080, 1920),
        60.0,
        3.0,
        2.25,
        &ClipEdit { wake_fit: livephoto_core::WakeFit::Clip, ..ClipEdit::UNCHANGED },
        None,
    );
    assert!(clip_wake.contains(",setpts=PTS/2.000000,framerate=fps=24:scene=100[out]"), "{clip_wake}");
    let pack_wake = edit_filter(
        (1080, 1920),
        (1080, 1920),
        60.0,
        6.0,
        5.0,
        &ClipEdit { wake_fit: livephoto_core::WakeFit::Wake, ..ClipEdit::UNCHANGED },
        None,
    );
    assert!(
        !pack_wake.contains("tpad=start_duration=")
            && pack_wake.contains("framerate=fps=24:scene=100,tpad=stop_duration=0.12:stop_mode=clone[out]"),
        "{pack_wake}"
    );
}

#[test]
fn repeated_frames_are_left_out_and_the_rest_spaced_evenly() {
    // 30 fps in which every fifth frame is a copy: 24 real pictures a second.
    let times: Vec<f64> = (0..75).map(|frame| f64::from(frame) / 30.0).collect();
    let repeated: Vec<f64> = times.iter().copied().skip(5).step_by(5).collect();
    let repair = Repair::new(&times, &repeated, 1.9, 2.5, false).unwrap();
    assert!((repair.fps - 24.4).abs() < 1e-9, "{}", repair.fps);
    assert!((repair.cover - 1.9).abs() < 0.05, "{}", repair.cover);
    assert!(repair.filter.starts_with("select='not(eq(n,5)+eq(n,10)+"), "{}", repair.filter);
    let filter = edit_filter((1080, 1920), (1080, 1920), repair.fps, 2.5, repair.cover, &ClipEdit::UNCHANGED, Some(&repair));
    assert!(filter.starts_with("[0:v]select=") && filter.ends_with(",fps=24.400000[out]"), "{filter}");
    // 15 pictures a second are too few and are filled up to 30 by mixing.
    let filter = edit_filter((1080, 1920), (1080, 1920), 15.2, 2.5, 1.8, &ClipEdit::UNCHANGED, Some(&repair));
    assert!(filter.contains("framerate=fps=30"), "{filter}");
    assert!(Repair::new(&times, &[], 1.9, 2.5, false).is_none());
}

#[test]
fn many_repeated_frames_use_a_balanced_select_expression_ffmpeg_can_parse() {
    // 5 seconds at 60 fps where every even frame (150 frames!) is a copy of the previous one.
    // A flat `eq(n,2)+eq(n,4)+...` chain of 100+ terms crashes FFmpeg's eval.c parser with ENOMEM.
    let times: Vec<f64> = (0..300).map(|frame| f64::from(frame) / 60.0).collect();
    let repeated: Vec<f64> = (1..=150).map(|i| times[i * 2 - 1]).collect();
    let repair = Repair::new(&times, &repeated, 2.5, 5.0, false).unwrap();
    assert!(repair.filter.contains('(') && repair.filter.contains("eq(n,1)"), "{}", repair.filter);
    assert!((repair.fps - 30.0).abs() < 1e-6, "{}", repair.fps);

    // Consecutive dropped frames collapse into `between(n,start,end)`.
    let run_repair = Repair::new(&times[..20], &[times[5], times[6], times[7], times[10]], 0.2, 0.33, false).unwrap();
    assert!(run_repair.filter.starts_with("select='not(between(n,5,7)+eq(n,10))'"), "{}", run_repair.filter);

    // Per-panel resting cover alignment: 3 videos of 2.0s landing on 0.5s, 0.9s, and 2.0s at cover=1.5s.
    let o0 = livephoto_core::panel_start_offset(0.5, 1.5, 2.0);
    let o1 = livephoto_core::panel_start_offset(0.9, 1.5, 2.0);
    let o2 = livephoto_core::panel_start_offset(2.0, 1.5, 2.0);
    assert!((o0 - 1.0).abs() < 1e-6, "o0={o0}");
    assert!((o1 - 1.4).abs() < 1e-6, "o1={o1}");
    assert!((o2 - 0.45).abs() < 1e-6, "o2={o2}");
    let phase_filter = collage_filter(
        ClipEdit::CANVAS,
        3,
        30.0,
        2.0,
        1.5,
        &ClipEdit::UNCHANGED,
        &[],
        &[Some(o0), Some(o1), Some(o2)],
    );
    assert!(phase_filter.contains("trim=start=1.0000:duration=2.0000,setpts=PTS-STARTPTS"), "{phase_filter}");
    assert!(phase_filter.contains("trim=start=1.4000:duration=2.0000,setpts=PTS-STARTPTS"), "{phase_filter}");
    assert!(phase_filter.contains("trim=start=0.4500:duration=2.0000,setpts=PTS-STARTPTS"), "{phase_filter}");

    // Verify with real FFmpeg when available (the old flat chain exited with ENOMEM / -12).
    if hidden_command(find_tool("ffmpeg")).arg("-version").output().is_ok() {
        let out = hidden_command(find_tool("ffmpeg"))
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=64x64:r=60:d=5",
                "-vf",
                &repair.filter,
                "-f",
                "null",
                "-",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "FFmpeg failed to parse balanced select filter: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn a_source_that_ends_early_is_an_error() {
    let times = |count: u32| FrameTimes {
        shown: (0..count).map(|i| f64::from(i) / 30.0).collect(),
        all_packets: count,
    };
    assert!(ensure_complete(&times(75), 2.5).is_ok());
    assert!(ensure_complete(&times(40), 2.5).is_err());
}

#[test]
fn exact_rational_pts_never_rounds_late_past_video_frame() {
    // Real FFmpeg 30fps HEVC stream (time_base 1/15360, 512 ticks/frame):
    // Frame #56 has exact PTS = 28672 / 15360 = 56/30 = 1.8666666666666667s,
    // whereas ffprobe's rounded pts_time string is "1.866667" (+333ns late!).
    let sample_json = serde_json::json!({
        "streams": [{ "time_base": "1/15360" }],
        "packets": [
            { "pts": 0, "pts_time": "0.000000", "flags": "K__" },
            { "pts": 28672, "pts_time": "1.866667", "flags": "___" },
            { "pts": 34816, "pts_time": "2.266667", "flags": "___" },
            { "pts": -512, "pts_time": "-0.033333", "flags": "__D" }
        ]
    });
    let times = parse_frame_times_json(sample_json.to_string().as_bytes()).unwrap();
    assert_eq!(times.all_packets, 4);
    assert_eq!(times.shown.len(), 3);
    // Must match exact rational 56/30 and 68/30, strictly <= exact ticks on 11,289,600 Hz mvhd clock
    let mvhd_ts = 11_289_600.0_f64;
    assert_eq!((times.shown[1] * mvhd_ts).floor() as u32, 21_073_920);
    assert_eq!((times.shown[2] * mvhd_ts).floor() as u32, 25_589_760);
}

#[test]
fn encodes_at_the_rate_the_lock_screen_can_load() {
    let rate = format!("{:.0}M", livephoto_core::wallpaper::LOCK_SCREEN_ENCODED_BIT_RATE / 1e6);
    assert_eq!(crate::convert::MAX_RATE[..2], ["-maxrate", rate.as_str()]);
}

#[test]
fn frames_that_are_never_shown_are_not_timed() {
    let times = parse_frame_times("-0.066667,KD_\n0.033333,__\n0.000000,___\n0.066667,___\n").unwrap();
    assert_eq!(times.shown, [0.0, 0.033333, 0.066667]);
    assert_eq!(times.all_packets, 4);
    assert_eq!(times.at(0.05), 1);
    assert!(parse_frame_times("").is_err());
}

#[test]
fn classifies_frozen_and_jumpy_frames_for_lock_screen_motion() {
    let frame_size = 16;
    let judged = |raw: &[u8]| analyze_motion(&frame_changes(raw, frame_size), 30.0).0;
    // 1. Smooth continuous motion: luminance steps by 2 per frame -> Pass
    let mut smooth = Vec::new();
    for i in 0..30u8 {
        smooth.extend(std::iter::repeat_n(i.saturating_mul(2), frame_size));
    }
    let s = judged(&smooth);
    assert_eq!(s.status, CheckStatus::Pass);
    assert_eq!((s.total_frames, s.frozen_frames, s.jump_spikes), (30, 0, 0));

    // 2. Long frozen run (15 identical frames out of 30) -> Fail
    let mut frozen = Vec::new();
    for i in 0..30u8 {
        let val = if i < 16 { 40 } else { 40 + (i - 15) * 2 };
        frozen.extend(std::iter::repeat_n(val, frame_size));
    }
    let f = judged(&frozen);
    assert_eq!(f.status, CheckStatus::Fail);
    assert!(f.frozen_frames >= 15);

    // 3. Two hard scene cuts -> Fail
    let mut jumpy = Vec::new();
    for i in 0..30u8 {
        let val = match i {
            0..=9 => 20 + i * 2,
            10..=19 => 180 + (i - 10) * 2,
            _ => 30 + (i - 20) * 2,
        };
        jumpy.extend(std::iter::repeat_n(val, frame_size));
    }
    let j = judged(&jumpy);
    assert_eq!(j.status, CheckStatus::Fail);
    assert_eq!(j.jump_spikes, 2);
}

/// Needs FFmpeg and a clip, so it skips itself without them.
/// Copies in the source must be gone, the rest must move evenly, and the cover, length and sound must stay.
#[test]
fn blackbox_ffmpeg_leaves_out_repeated_frames() {
    if std::env::var_os("LP_BLACKBOX_VIDEO").is_none()
        || hidden_command(find_tool("ffmpeg")).arg("-version").output().is_err()
    {
        eprintln!("Skipping blackbox_ffmpeg_repair (LP_BLACKBOX_VIDEO not set or FFmpeg not installed)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("lp-ffmpeg-repair-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // Real pictures a second stored at a higher rate; the finished rate; the motion curve.
    for (real, stored, wanted, settle) in
        [(24, 30, 24.0, 0.0), (54, 60, 54.0, 0.0), (24, 60, 24.0, 0.0), (15, 30, 30.0, 0.0), (24, 30, 60.0, 0.5)]
    {
        let name = format!("{real} in {stored}, curve {settle}");
        let source = dir.join(format!("{real}-{stored}-{settle}.mp4")).to_string_lossy().into_owned();
        let picture = format!("testsrc2=size=720x1280:rate={real}:duration=4,fps={stored}");
        run_command_checked("ffmpeg", &["-y", "-v", "error", "-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i",
            "sine=duration=4", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac", &source], "write_failed").unwrap();
        let before = analyze_clip_motion(&source, 0.5, 2.5).unwrap();
        assert!(before.frozen_frames >= 5 && before.smoothed.is_some(), "{name}: {before:?}");
        let repeated = find_repeated_frames(&source, 0.5, 2.5).unwrap();
        let movie = dir.join("repaired.mov").to_string_lossy().into_owned();
        let change = ClipEdit { settle, ..ClipEdit::UNCHANGED };
        let clip = render_wallpaper_edit(&source, &movie, 0.5, 2.5, 2.4, &change, (720, 1280), &[repeated]).unwrap();
        let made = probe_video(&movie).unwrap();
        assert!((made.fps - wanted).abs() < 1.0, "{name}: {} fps", made.fps);
        assert!((clip.duration_sec - 2.5).abs() < 0.06, "{name}: {} s", clip.duration_sec);
        assert!((clip.keyframe_sec - 1.9).abs() < 0.1, "{name}: main frame at {}", clip.keyframe_sec);
        assert!(made.has_audio, "{name}");
        let after = analyze_clip_motion(&movie, 0.0, 2.5).unwrap();
        assert!(after.frozen_frames <= 2, "{name}: {after:?}");
    }
    // Inside a collage, for the main video and for one that is added.
    let source = dir.join("24-30-0.mp4").to_string_lossy().into_owned();
    let movie = dir.join("collage.mov").to_string_lossy().into_owned();
    let collage = ClipEdit { collage_videos: vec![source.clone()], ..ClipEdit::UNCHANGED };
    let repeats = [find_repeated_frames(&source, 0.0, 2.5).unwrap(), find_repeated_frames(&source, 0.0, 2.5).unwrap()];
    let clip = render_wallpaper_edit(&source, &movie, 0.0, 2.5, 1.9, &collage, ClipEdit::CANVAS, &repeats).unwrap();
    assert!((clip.duration_sec - 2.5).abs() < 0.06, "collage: {} s", clip.duration_sec);
    let after = analyze_clip_motion(&movie, 0.0, 2.5).unwrap();
    assert!(after.frozen_frames <= 2, "collage: {after:?}");
    let _ = fs::remove_dir_all(&dir);
}

/// HDR must come out as bright as on the Mac, in the movie, the cover and the preview.
#[test]
fn blackbox_ffmpeg_hdr_is_as_bright_as_on_the_mac() {
    if std::env::var_os("LP_BLACKBOX_VIDEO").is_none()
        || hidden_command(find_tool("ffmpeg")).arg("-version").output().is_err()
    {
        eprintln!("Skipping blackbox_ffmpeg_hdr (LP_BLACKBOX_VIDEO not set or FFmpeg not installed)");
        return;
    }
    // What the Mac app writes for 16 grey steps from black to the brightest HLG white.
    const MAC: [i32; 16] = [0, 9, 22, 32, 42, 52, 62, 72, 83, 95, 110, 129, 152, 180, 214, 255];
    let dir = std::env::temp_dir().join(format!("lp-ffmpeg-hdr-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let source = path("hdr.mov");
    run_command_checked("ffmpeg", &["-y", "-v", "error", "-f", "lavfi", "-i",
        "color=black:size=720x1280:rate=30:duration=3,format=yuv420p10le,geq=lum='64+876*floor(Y/80)/15':cb=512:cr=512,\
         setparams=range=tv:color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc",
        "-c:v", "libx265", "-crf", "10", "-tag:v", "hvc1", "-color_primaries", "bt2020", "-color_trc", "arib-std-b67",
        "-colorspace", "bt2020nc", "-x265-params", "colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc", &source],
        "write_failed").unwrap();
    assert!(probe_video(&source).unwrap().is_hdr);

    let check = |name: &str, picture: &str| {
        let greys = run_command_checked("ffmpeg", &["-v", "error", "-i", picture, "-frames:v", "1", "-vf",
            "scale=720:1280,format=rgb24", "-f", "rawvideo", "-"], "frame_failed").unwrap();
        for (step, wanted) in MAC.iter().enumerate() {
            let green = i32::from(greys[((step * 80 + 40) * 720 + 360) * 3 + 1]);
            assert!((green - wanted).abs() <= 6, "{name}, step {step}: {green} instead of {wanted}");
        }
    };
    let movie = path("sdr.mov");
    let edit = ClipEdit { settle: 0.5, ..ClipEdit::UNCHANGED };
    let clip = render_wallpaper_edit(&source, &movie, 0.0, 2.5, 1.5, &edit, (720, 1280), &[]).unwrap();
    assert!(!probe_video(&movie).unwrap().is_hdr);
    check("movie", &movie);
    let made = convert_video_to_live_photo(&movie, &path("out"), 0.0, clip.duration_sec, clip.keyframe_sec, true).unwrap();
    check("cover", &made.image_path);
    write_high_res_cover(&source, 1.5, &made.asset_id, None, &made.image_path, &made.pvt_path, &Default::default()).unwrap();
    check("large cover", &made.image_path);
    assert!(extract_frame_preview(&source, 1.0, 360).unwrap().data_url.len() > 1000);

    // A collage takes the same way for each of its videos.
    let collage = ClipEdit { collage_videos: vec![source.clone()], ..ClipEdit::UNCHANGED };
    render_wallpaper_edit(&source, &movie, 0.0, 2.5, 1.5, &collage, ClipEdit::CANVAS, &[]).unwrap();
    assert!(!probe_video(&movie).unwrap().is_hdr);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn blackbox_ffmpeg_makes_complete_live_photos() {
    let Ok(video) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_ffmpeg (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    if hidden_command(find_tool("ffmpeg")).arg("-version").output().is_err() {
        eprintln!("Skipping blackbox_ffmpeg (FFmpeg not installed)");
        return;
    }
    // LP_BLACKBOX_OUT keeps the results, so they can be tried on an iPhone.
    let keep = std::env::var_os("LP_BLACKBOX_OUT").map(|dir| PathBuf::from(dir).join("windows"));
    let dir = keep.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("lp-ffmpeg-{}", std::process::id()))
    });
    fs::create_dir_all(&dir).unwrap();
    let out = |name: &str| dir.join(name).to_string_lossy().into_owned();

    // The options of a conversion, read back from the finished file.
    let info = SourceInfo { location: Some("-33.8568+151.2153/".into()), make: Some("Maker".into()), ..Default::default() };
    let silent = convert_video_to_live_photo(
        &video, &out("silent"), 0.0, 2.5, 1.9, WriteOptions { passthrough: true, mute: true, info },
    ).unwrap();
    assert!(!probe_video(&silent.video_path).unwrap().has_audio);
    let read = read_source_info(&silent.video_path).unwrap();
    assert!(read.location.unwrap().starts_with("-33.8568+151.2153") && read.make.as_deref() == Some("Maker"));
    assert!(copied_exactly(&video, &silent.video_path, 0.0, 2.5).unwrap());

    // Which source frame is on screen, asked by comparing small gray pictures.
    let look = |movie: &str, time: f64| {
        let seek = format!("{time:.4}");
        run_command_checked("ffmpeg", &["-v", "error", "-ss", &seek, "-i", movie, "-frames:v", "1", "-vf",
            "scale=72:128,format=gray", "-f", "rawvideo", "-"], "read_failed").unwrap()
    };
    let source_frames: Vec<Vec<u8>> = (0..60).map(|frame| look(&video, 0.5 + f64::from(frame) / 30.0 - 0.01)).collect();
    for playback in [Playback::Reverse, Playback::Boomerang] {
        let movie = out(&format!("{playback:?}.mov"));
        let turned = ClipEdit { playback, ..ClipEdit::UNCHANGED };
        let clip = render_wallpaper_edit(&video, &movie, 0.5, 2.0, 2.0, &turned, (720, 1280), &[]).unwrap();
        assert!((clip.duration_sec - 2.0).abs() < 0.05 && (clip.keyframe_sec - 1.5).abs() < 0.04, "{clip:?}");
        assert!(!probe_video(&movie).unwrap().has_audio);
        assert!(!copied_exactly(&video, &movie, 0.5, 2.0).unwrap(), "encoded pictures are not the original ones");
        for frame in [1usize, 10, 29, 31, 45, 58] {
            let shown = look(&movie, frame as f64 / 30.0 - 0.01);
            let apart = |other: &Vec<u8>| shown.iter().zip(other).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>();
            let nearest = (0..60).min_by_key(|&index| apart(&source_frames[index])).unwrap();
            let wanted = if playback == Playback::Reverse { 59 - frame } else { frame.min(60 - frame) };
            assert!(nearest.abs_diff(wanted) <= 1, "{playback:?} {frame}: shows {nearest}, not {wanted}");
        }
    }

    // A turned picture looks like the right one of all eight ways to turn it.
    let turned_by_hand = |pixels: &[u8], turns: u8, mirrored: bool| {
        let (width, height) = if turns % 2 == 1 { (128usize, 72usize) } else { (72, 128) };
        let from = |x: usize, y: usize| match turns {
            0 => y * 72 + x,
            1 => (127 - x) * 72 + y,
            2 => (127 - y) * 72 + (71 - x),
            _ => x * 72 + (71 - y),
        };
        let at = |x: usize, y: usize| pixels[from(if mirrored { width - 1 - x } else { x }, y)];
        (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect::<Vec<u8>>()
    };
    let upright = look(&video, 1.0);
    for (turns, mirrored) in [(1, false), (2, false), (3, false), (0, true), (1, true)] {
        let movie = out(&format!("turned{turns}{mirrored}.mov"));
        let edit = ClipEdit { quarter_turns: turns, mirrored, ..ClipEdit::UNCHANGED };
        let size = edit.turned_size(720, 1280);
        render_wallpaper_edit(&video, &movie, 1.0, 1.0, 1.5, &edit, size, &[]).unwrap();
        let shape = if turns % 2 == 1 { "scale=128:72,format=gray" } else { "scale=72:128,format=gray" };
        let shown = run_command_checked("ffmpeg", &["-v", "error", "-i", &movie, "-frames:v", "1", "-vf", shape,
            "-f", "rawvideo", "-"], "read_failed").unwrap();
        let apart = |way: &(u8, bool)| {
            let other = turned_by_hand(&upright, way.0, way.1);
            shown.iter().zip(&other).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>()
        };
        let ways: Vec<(u8, bool)> = (0..4).flat_map(|turn| [(turn, false), (turn, true)]).filter(|way| way.0 % 2 == turns % 2).collect();
        assert_eq!(*ways.iter().min_by_key(|way| apart(way)).unwrap(), (turns, mirrored), "turned the wrong way");
    }

    let pictures = out("frames");
    fs::create_dir_all(&pictures).unwrap();
    assert!((74..=78).contains(&export_frames(&silent.video_path, &pictures).unwrap()));
    let gif = export_gif(&silent.video_path, &out("small.gif")).unwrap();
    assert!((f64::from(gif) - silent.duration_sec * GIF_FPS).abs() <= 2.0, "{gif} pictures for {} s", silent.duration_sec);
    let cover = out("cover.jpg");
    let picture = Path::new(&pictures).join("frame_010.jpg").to_string_lossy().into_owned();
    write_cover_from_picture(&picture, (1000, 1000), &silent.asset_id, &SourceInfo::default(), &cover).unwrap();
    let still = livephoto_core::live_audit::inspect_still_asset_id(&fs::read(&cover).unwrap());
    assert_eq!(still.asset_id.as_deref(), Some(silent.asset_id.as_str()));
    assert_eq!(probe_video(&cover).map(|cover| (cover.width, cover.height)).unwrap(), (1080, 1080));
    assert!(!scan_frames(&video).unwrap().is_empty());

    for passthrough in [true, false] {
        let result =
            convert_video_to_live_photo(&video, &out("plain"), 0.5, 2.5, 2.4, passthrough).unwrap();
        // Stream copy cuts on DTS, so B-frame reordering can leave a P-frame a few frames past 2.5s
        // (matching the 0.25s tolerance in macos-bridge's blackbox test).
        let tolerance = if passthrough { 0.25 } else { 0.1 };
        assert!((result.duration_sec - 2.5).abs() < tolerance, "{}s", result.duration_sec);
        assert!((result.keyframe_offset_sec - 1.9).abs() < 0.04, "{}", result.keyframe_offset_sec);
        assert!(image_thumbnail(&result.image_path, 148).unwrap().starts_with("data:image/jpeg;base64,/9j/"));

        // Reopen the real finished files and verify all official Apple Settling Effect flags = 0!
        let mov_bytes = fs::read(&result.video_path).unwrap();
        let img_bytes = fs::read(&result.image_path).unwrap();
        let atoms = livephoto_core::inspect_mov_atoms(&mov_bytes);
        let still = livephoto_core::inspect_still_asset_id(&img_bytes);
        let out_meta = probe_video(&result.video_path).unwrap();
        let (shown, all_pkts) = probe_frame_times(&result.video_path).unwrap();
        let audit = livephoto_core::evaluate_official_live_audit(livephoto_core::LiveAuditInput {
            mov_path: result.video_path.clone(),
            still_path: Some(result.image_path.clone()),
            metadata: out_meta,
            mov_atoms: atoms,
            still_info: Some(still),
            shown_frame_times: shown,
            all_packet_count: all_pkts,
            motion: None,
        });
        assert!(
            audit.can_enable_settling,
            "passthrough={passthrough} failed official Apple Live Audit:\n{}",
            audit.apple_status_dump
        );
    }
    for (name, zoom, blurred, settle) in
        [("blur", 0.5, true, 0.0), ("black", 0.5, false, 0.0), ("settled", 1.2, true, 0.6)]
    {
        let movie = out(&format!("{name}.mov"));
        let clip = render_wallpaper_edit(&video, &movie, 0.5, 2.5, 2.4, &edit(zoom, blurred, settle), ClipEdit::CANVAS, &[]).unwrap();
        assert!((clip.keyframe_sec - 1.9).abs() < 0.04, "{name}: cover at {}", clip.keyframe_sec);
        let result =
            convert_video_to_live_photo(&movie, &out(name), 0.0, clip.duration_sec, clip.keyframe_sec, true)
                .unwrap();
        assert_eq!((result.width, result.height), ClipEdit::CANVAS);
        assert!((result.keyframe_offset_sec - clip.keyframe_sec).abs() < 0.002, "{name}");
    }

    // 3-video vertical Lock Screen triptych collage -> must fill the canvas and pass Official Apple Audit!
    let collage_edit = ClipEdit {
        collage_videos: vec![video.clone(), video.clone()],
        settle: 0.35,
        ..ClipEdit::UNCHANGED
    };
    let collage_movie = out("collage3.mov");
    let collage_clip = render_wallpaper_edit(&video, &collage_movie, 0.0, 2.4, 1.8, &collage_edit, ClipEdit::CANVAS, &[]).unwrap();
    let collage_res = convert_video_to_live_photo(
        &collage_movie,
        &out("collage3"),
        0.0,
        collage_clip.duration_sec,
        collage_clip.keyframe_sec,
        true,
    )
    .unwrap();
    assert_eq!((collage_res.width, collage_res.height), ClipEdit::CANVAS);
    let c_mov_bytes = fs::read(&collage_res.video_path).unwrap();
    let c_img_bytes = fs::read(&collage_res.image_path).unwrap();
    let c_meta = probe_video(&collage_res.video_path).unwrap();
    let (c_shown, c_all) = probe_frame_times(&collage_res.video_path).unwrap();
    let c_audit = livephoto_core::evaluate_official_live_audit(livephoto_core::LiveAuditInput {
        mov_path: collage_res.video_path.clone(),
        still_path: Some(collage_res.image_path.clone()),
        metadata: c_meta,
        mov_atoms: livephoto_core::inspect_mov_atoms(&c_mov_bytes),
        still_info: Some(livephoto_core::inspect_still_asset_id(&c_img_bytes)),
        shown_frame_times: c_shown,
        all_packet_count: c_all,
        motion: None,
    });
    assert!(
        c_audit.can_enable_settling,
        "3-video collage failed official Apple Live Audit:\n{}",
        c_audit.apple_status_dump
    );

    // Its index is at the front, so a cut-off copy still opens and claims its full length.
    let whole = out("whole.mov");
    run_command_checked("ffmpeg", &["-y", "-v", "error", "-i", &video, "-c", "copy", "-movflags", "+faststart", &whole], "write_failed").unwrap();
    let bytes = fs::read(&whole).unwrap();
    let cut = out("cut.mov");
    fs::write(&cut, &bytes[..bytes.len() / 3]).unwrap();
    assert!(convert_video_to_live_photo(&cut, &out("cut"), 0.5, 2.5, 2.4, true).is_err());
    if keep.is_none() {
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn waveform_peaks_buckets_and_normalizes_pcm_samples() {
    let mut raw = Vec::new();
    for i in 0..32 {
        let amp: i16 = if i < 16 { 8192 } else { -16384 };
        raw.extend_from_slice(&amp.to_le_bytes());
    }
    let peaks = waveform_peaks(&raw, 16);
    assert_eq!(peaks.len(), 16);
    assert!((peaks[0] - 0.5).abs() < 0.01);
    assert!((peaks[15] - 1.0).abs() < 0.01);
}

#[test]
fn collage_with_per_panel_resting_frames_lands_on_each_chosen_moment() {
    if hidden_command(find_tool("ffmpeg")).arg("-version").output().is_err() {
        eprintln!("Skipping collage_with_per_panel_resting_frames (FFmpeg not installed)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("lp-collage-cover-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let clip = path("ramp.mov");

    // 2.0s 30fps clip whose brightness rises linearly with time: ~20 at 0.0s, ~70 at 0.5s, ~110 at 0.9s, ~218 at 1.98s.
    run_command_checked(
        "ffmpeg",
        &[
            "-y", "-v", "error", "-f", "lavfi", "-i",
            "color=black:size=320x240:rate=30:duration=2,format=yuv420p,geq=lum='20+100*T':cb=128:cr=128",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "16", &clip,
        ],
        "write_failed",
    )
    .unwrap();

    let edit = ClipEdit {
        collage_videos: vec![clip.clone(), clip.clone()],
        collage_layout: CollageLayout::Rows,
        collage_panels: vec![
            PanelFraming { cover_sec: Some(0.5), ..PanelFraming::default() },
            PanelFraming { cover_sec: Some(0.9), ..PanelFraming::default() },
            PanelFraming { cover_sec: Some(2.0), ..PanelFraming::default() },
        ],
        ..ClipEdit::UNCHANGED
    };
    let movie = path("collage.mov");
    let rendered = render_wallpaper_edit(&clip, &movie, 0.0, 2.0, 1.5, &edit, ClipEdit::CANVAS, &[]).unwrap();
    assert!((rendered.duration_sec - 2.0).abs() < 0.08, "duration: {}", rendered.duration_sec);
    assert!((rendered.keyframe_sec - 1.5).abs() < 0.08, "keyframe: {}", rendered.keyframe_sec);

    let out_dir = path("out");
    let res = convert_video_to_live_photo(&movie, &out_dir, 0.0, rendered.duration_sec, rendered.keyframe_sec, true).unwrap();
    assert_eq!((res.width, res.height), ClipEdit::CANVAS);

    let mov_bytes = fs::read(&res.video_path).unwrap();
    let img_bytes = fs::read(&res.image_path).unwrap();
    let meta = probe_video(&res.video_path).unwrap();
    let (shown, all) = probe_frame_times(&res.video_path).unwrap();
    let audit = livephoto_core::evaluate_official_live_audit(livephoto_core::LiveAuditInput {
        mov_path: res.video_path.clone(),
        still_path: Some(res.image_path.clone()),
        metadata: meta,
        mov_atoms: livephoto_core::inspect_mov_atoms(&mov_bytes),
        still_info: Some(livephoto_core::inspect_still_asset_id(&img_bytes)),
        shown_frame_times: shown,
        all_packet_count: all,
        motion: None,
    });
    assert!(audit.can_enable_settling, "failed Apple Live Audit:\n{}", audit.apple_status_dump);

    // Sample the cover JPEG at the center of Top (y=320), Middle (y=960), Bottom (y=1600).
    let gray = run_command_checked(
        "ffmpeg",
        &["-v", "error", "-i", &res.image_path, "-frames:v", "1", "-vf", "format=gray", "-f", "rawvideo", "-"],
        "read_failed",
    )
    .unwrap();
    let sample = |y: usize| i32::from(gray[y * 884 + 442]);
    let (top, mid, bot) = (sample(320), sample(960), sample(1600));
    assert!((top - 70).abs() <= 18, "top panel should rest near 0.50s (~70), got {top}");
    assert!((mid - 110).abs() <= 18, "middle panel should rest near 0.90s (~110), got {mid}");
    assert!((bot - 218).abs() <= 20, "bottom panel should rest near 2.00s (~218), got {bot}");
    assert!(top < mid && mid < bot, "panels must rest at distinct times: top={top} mid={mid} bot={bot}");

    // Now verify Lock Fit = Wake (2.0s target, cover at 2.0s) on BOTH single video and 3-panel collage:
    // the full 2.0s motion must play inside the wake window instead of being shifted past the end or cut off.
    let wake_single = ClipEdit {
        wake_fit: livephoto_core::WakeFit::Wake,
        wake_target_sec: 2.0,
        ..ClipEdit::UNCHANGED
    };
    let wake_movie = path("wake_single.mov");
    let wake_rendered = render_wallpaper_edit(&clip, &wake_movie, 0.0, 2.0, 2.0, &wake_single, (320, 240), &[]).unwrap();
    assert!((wake_rendered.duration_sec - 2.0).abs() < 0.08, "wake single duration: {}", wake_rendered.duration_sec);
    let sample_at = |movie_path: &str, sec: f64| -> i32 {
        let s = format!("{sec:.3}");
        let raw = run_command_checked(
            "ffmpeg",
            &["-v", "error", "-ss", &s, "-i", movie_path, "-frames:v", "1", "-vf", "scale=1:1,format=gray", "-f", "rawvideo", "-"],
            "read_failed",
        )
        .unwrap();
        i32::from(raw[0])
    };
    let lead_px = sample_at(&wake_movie, 1.33);
    let mid_px = sample_at(&wake_movie, 1.62);
    let cover_px = sample_at(&wake_movie, wake_rendered.keyframe_sec);
    assert!(
        lead_px < 60 && mid_px > 95 && mid_px < 175 && cover_px > 180,
        "wake single must progress smoothly across wake window: lead={lead_px} mid={mid_px} cover={cover_px}"
    );

    let wake_collage = ClipEdit {
        wake_fit: livephoto_core::WakeFit::Wake,
        wake_target_sec: 2.0,
        ..edit
    };
    let wake_collage_movie = path("wake_collage.mov");
    let wc_rendered = render_wallpaper_edit(&clip, &wake_collage_movie, 0.0, 2.0, 2.0, &wake_collage, ClipEdit::CANVAS, &[]).unwrap();
    assert!((wc_rendered.duration_sec - 2.0).abs() < 0.08, "wake collage duration: {}", wc_rendered.duration_sec);
    let wc_out = path("wake_collage_out");
    let wc_res = convert_video_to_live_photo(&wake_collage_movie, &wc_out, 0.0, wc_rendered.duration_sec, wc_rendered.keyframe_sec, true).unwrap();
    let wc_gray = run_command_checked(
        "ffmpeg",
        &["-v", "error", "-i", &wc_res.image_path, "-frames:v", "1", "-vf", "format=gray", "-f", "rawvideo", "-"],
        "read_failed",
    )
    .unwrap();
    let wc_sample = |y: usize| i32::from(wc_gray[y * 884 + 442]);
    let (wtop, wmid, wbot) = (wc_sample(320), wc_sample(960), wc_sample(1600));
    assert!((wtop - 70).abs() <= 25, "wake collage top near 0.50s (~70), got {wtop}");
    assert!((wmid - 110).abs() <= 25, "wake collage mid near 0.90s (~110), got {wmid}");
    assert!((wbot - 218).abs() <= 25, "wake collage bot near 2.00s (~218), got {wbot}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hdr_is_halved_before_the_conversion_only_when_the_panel_is_small() {
    let (video, row) = ((3840, 2160), (884, 632));
    assert_eq!(sdr_for_panel("sdr,", video, row, 1.0), "scale=trunc(iw/4)*2:trunc(ih/4)*2,sdr,");
    assert_eq!(sdr_for_panel("sdr,", video, row, 3.0), "sdr,", "a zoomed panel needs every pixel");
    assert_eq!(sdr_for_panel("", video, row, 1.0), "", "a normal video is only scaled once");
}
