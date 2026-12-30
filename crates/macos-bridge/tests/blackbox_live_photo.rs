use std::path::Path;

use livephoto_core::{evaluate_wallpaper_readiness, CheckStatus, ClipEdit, CollageLayout, MotionCurve, PanelFraming, Playback};
use macos_bridge::{
    convert_video_to_live_photo, extract_frame_preview, image_thumbnail, probe_video, render_wallpaper_edit,
};

/// End-to-end black-box integration test for the Live Photo conversion pipeline.
///
/// Set `LP_BLACKBOX_VIDEO` to a real `.mov`/`.mp4` input path (e.g. a 3.5s 1080x1920 30fps H.264 clip)
/// and optionally `LP_BLACKBOX_OUT` to the output directory to run the full pipeline.
/// When `LP_BLACKBOX_VIDEO` is unset, this test gracefully skips so `cargo test --workspace` stays green.
#[test]
fn blackbox_end_to_end_live_photo_conversion() {
    let Ok(video_path) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_end_to_end_live_photo_conversion (LP_BLACKBOX_VIDEO not set)");
        return;
    };

    let output_dir = std::env::var("LP_BLACKBOX_OUT")
        .unwrap_or_else(|_| "/tmp/lp-blackbox/out".to_string());
    std::fs::create_dir_all(&output_dir).expect("create output directory");

    // 1. Probe video
    let meta = probe_video(&video_path).expect("probe_video should succeed");
    println!("PROBED_META={meta:#?}");
    assert_eq!(meta.width, 1080, "expected 1080 width");
    assert_eq!(meta.height, 1920, "expected 1920 height");
    assert!(
        (meta.duration_sec - 3.5).abs() < 0.15,
        "expected ~3.5s duration, got {}",
        meta.duration_sec
    );
    assert!(
        (meta.fps - 30.0).abs() < 1.0,
        "expected ~30fps, got {}",
        meta.fps
    );
    assert!(
        meta.is_passthrough_compatible,
        "expected H.264/HEVC test video to be passthrough compatible"
    );

    // 2. Evaluate iOS 17+ Lock Screen Live Wallpaper readiness
    let start_sec = 0.5;
    let duration_sec = 2.5;
    let keyframe_sec = 2.2;
    let readiness = evaluate_wallpaper_readiness(&meta, start_sec, duration_sec, keyframe_sec);
    println!("WALLPAPER_READINESS={readiness:#?}");
    assert!(readiness.ready, "expected clip to be wallpaper ready");
    assert_eq!(readiness.score, 100, "expected perfect 100 readiness score");
    assert!(
        readiness.checks.iter().all(|c| c.status == CheckStatus::Pass),
        "expected all wallpaper checks to pass"
    );

    // 3. Extract frame preview at keyframe
    let preview =
        extract_frame_preview(&video_path, keyframe_sec, 640).expect("extract_frame_preview failed");
    println!(
        "PREVIEW actual_time_sec={}, data_url_len={}",
        preview.actual_time_sec,
        preview.data_url.len()
    );
    assert!(
        preview.data_url.starts_with("data:image/"),
        "expected image data URL"
    );
    assert!(
        preview.data_url.len() > 500,
        "expected non-trivial preview payload"
    );
    assert!(
        (preview.actual_time_sec - keyframe_sec).abs() < 0.2,
        "expected actual preview time near {keyframe_sec}s, got {}s",
        preview.actual_time_sec
    );

    // 4. Convert video to Live Photo (lossless passthrough)
    let result = convert_video_to_live_photo(
        &video_path,
        &output_dir,
        start_sec,
        duration_sec,
        keyframe_sec,
        true,
    )
    .expect("convert_video_to_live_photo should succeed");
    println!("CONVERSION_RESULT={result:#?}");

    assert!(!result.asset_id.is_empty(), "asset_id must not be empty");
    assert_eq!(result.mode, "passthrough", "expected passthrough mode");
    // 2.5s at 30 fps is 75 frames; passthrough may keep a few earlier ones so decoding can start.
    assert!((75..=105).contains(&result.frame_count), "unexpected frame count {}", result.frame_count);
    assert_eq!(result.dropped_frames, 0, "expected 0 dropped frames");
    let output = probe_video(&result.video_path).expect("probe finished movie");
    assert_eq!((output.width, output.height), (1080, 1920));
    assert_eq!(output.has_audio, meta.has_audio, "audio must be kept");
    assert_eq!(result.width, 1080);
    assert_eq!(result.height, 1920);
    assert!(
        (result.duration_sec - duration_sec).abs() < 0.25,
        "expected ~{duration_sec}s output duration, got {}",
        result.duration_sec
    );

    assert_lock_screen_metadata(&result.video_path, (1080, 1920), 75);

    // Verify files exist
    let image_path = Path::new(&result.image_path);
    let out_video_path = Path::new(&result.video_path);
    let pvt_path = Path::new(&result.pvt_path);

    assert!(image_path.is_file(), "HEIC output missing: {}", result.image_path);
    assert!(out_video_path.is_file(), "MOV output missing: {}", result.video_path);
    assert!(pvt_path.is_dir(), "PVT bundle missing: {}", result.pvt_path);

    // Verify .pvt bundle contents: <stem>.heic, <stem>.mov, metadata.plist
    let stem = image_path
        .file_stem()
        .and_then(|s| s.to_str())
        .expect("image file stem");
    let pvt_heic = pvt_path.join(format!("{stem}.heic"));
    let pvt_mov = pvt_path.join(format!("{stem}.mov"));
    let pvt_plist = pvt_path.join("metadata.plist");

    assert!(pvt_heic.is_file(), "PVT missing {}.heic", stem);
    assert!(pvt_mov.is_file(), "PVT missing {}.mov", stem);
    assert!(pvt_plist.is_file(), "PVT missing metadata.plist");
}

/// iOS answers "Motion Not Available" when any of this is missing, although Photos still plays the file.
fn assert_lock_screen_metadata(movie: &str, size: (u32, u32), frames: usize) {
    let bytes = std::fs::read(movie).expect("read finished movie");
    let count = |needle: &[u8]| bytes.windows(needle.len()).filter(|w| *w == needle).count();

    for key in ["still-image-time", "live-photo-still-image-transform", "live-photo-info"] {
        assert!(count(format!("com.apple.quicktime.{key}").as_bytes()) > 0, "{key} is missing");
    }
    assert!(count(b"CMCaptureCore") > 0, "the version record is missing");
    let dimensions = [&b"dims"[..], &size.0.to_be_bytes(), &size.1.to_be_bytes()].concat();
    assert_eq!(count(&dimensions), 1, "the frame size is missing");

    // Each entry: 144-byte item, local key 1, then a 136-byte version 3 record.
    let header = [0, 0, 0, 144, 0, 0, 0, 1, 3, 0, 0, 0];
    let entries: Vec<&[u8]> = bytes.windows(144).filter(|w| w.starts_with(&header)).map(|w| &w[8..]).collect();
    assert!(
        (frames..=frames + 1).contains(&entries.len()),
        "expected one entry per frame ({frames}), got {}",
        entries.len()
    );
    let mut previous = None;
    for entry in entries {
        assert_eq!(entry[0x40], 0b111, "transform and times must be marked as present");
        assert_ne!(entry[0x2A] & 0b1000, 0, "motion blur must be marked as present");
        let time = u64::from_le_bytes(entry[0x68..0x70].try_into().unwrap());
        assert!(previous.is_some() || time == 0, "the first frame must be described from the start, not {time}");
        assert!(previous < Some(time), "frame times must increase");
        previous = Some(time);
    }
}

#[test]
fn blackbox_reencoding_keeps_every_frame() {
    let Ok(video_path) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_reencoding_keeps_every_frame (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let out = std::env::temp_dir().join(format!("lp-reencode-{}", std::process::id()));
    let result = convert_video_to_live_photo(&video_path, out.to_str().unwrap(), 0.5, 2.5, 1.0, false)
        .expect("re-encode should succeed");
    let _ = std::fs::remove_dir_all(&out);
    assert_eq!(result.mode, "hevc");
    assert!((74..=76).contains(&result.frame_count), "unexpected frame count {}", result.frame_count);
    assert_eq!(result.dropped_frames, 0);
}

#[test]
fn blackbox_truncated_video_is_an_error() {
    let Ok(video_path) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_truncated_video_is_an_error (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-truncated-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = std::fs::read(&video_path).unwrap();
    let cut = dir.join("cut.mov");
    std::fs::write(&cut, &bytes[..bytes.len() * 6 / 10]).unwrap();

    // It still opens, so only checking the read itself can catch the missing part.
    let cut = cut.to_str().unwrap();
    let opened = probe_video(cut);
    let result = convert_video_to_live_photo(cut, dir.join("out").to_str().unwrap(), 0.0, 3.0, 0.1, true);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(opened.is_ok(), "the cut file should still open: {opened:?}");
    assert!(result.is_err(), "a partly read video must not succeed: {result:?}");
}

/// Many downloaded videos store their frames later than they are shown. A trimmed export does too.
#[test]
fn blackbox_videos_with_shifted_frame_times_start_at_once() {
    let Ok(video_path) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_videos_with_shifted_frame_times (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-shifted-{}", std::process::id()));
    let out = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let shifted = convert_video_to_live_photo(&video_path, &out("source"), 0.75, 2.5, 1.0, true).expect("trim");

    let copied = convert_video_to_live_photo(&shifted.video_path, &out("copied"), 0.0, 2.0, 1.0, true).expect("copy");
    assert_lock_screen_metadata(&copied.video_path, (1080, 1920), 60);
    assert!((copied.duration_sec - 2.0).abs() < 0.04, "copied: {}s", copied.duration_sec);

    let movie = out("smaller.mov");
    let smaller = render_wallpaper_edit(&shifted.video_path, &movie, 0.0, 2.0, 1.0, &ClipEdit::UNCHANGED, (720, 1280), &[])
        .expect("render");
    let result = convert_video_to_live_photo(&movie, &out("smaller"), 0.0, smaller.duration_sec, smaller.keyframe_sec, true)
        .expect("convert the smaller movie");
    assert_lock_screen_metadata(&result.video_path, (720, 1280), 60);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn blackbox_framing_and_settling_give_a_phone_shaped_live_photo() {
    let Ok(video_path) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_framing_and_settling (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-edit-{}", std::process::id()));
    let has_audio = probe_video(&video_path).expect("probe source").has_audio;

    let framed = |zoom, settle| ClipEdit { zoom, offset_x: 0.1, offset_y: 0.0, blurred_background: true, settle, ..ClipEdit::UNCHANGED };
    // Framing and resizing keep the 75 source frames; settling is always written at 60 fps.
    for (name, edit, size, frames) in [
        ("framed", framed(0.7, 0.0), ClipEdit::CANVAS, 75),
        ("settled", framed(1.0, 0.6), ClipEdit::CANVAS, 150),
        ("resized", ClipEdit::UNCHANGED, (720, 1280), 75),
    ] {
        let out = dir.join(name);
        std::fs::create_dir_all(&out).unwrap();
        let movie = out.join("edited.mov");
        let edited = render_wallpaper_edit(&video_path, movie.to_str().unwrap(), 0.5, 2.5, 2.4, &edit, size, &[])
            .expect("render the edit");
        // The cover stays at its place in the clip, whatever happens to the speed.
        assert!((edited.keyframe_sec - 1.9).abs() < 0.04, "{name}: cover at {}", edited.keyframe_sec);

        let result = convert_video_to_live_photo(
            &edited.video_path,
            out.join("export").to_str().unwrap(),
            0.0,
            edited.duration_sec,
            edited.keyframe_sec,
            true,
        )
        .expect("convert the edited movie");
        assert_eq!(result.mode, "passthrough", "{name}: must not be encoded twice");
        let thumbnail = image_thumbnail(&result.image_path, 148).expect("thumbnail of the cover");
        assert!(thumbnail.starts_with("data:image/jpeg;base64,/9j/"), "{name}: not a JPEG");
        assert!(thumbnail.len() < 40_000, "{name}: {} bytes is not a thumbnail", thumbnail.len());
        assert_eq!((result.width, result.height), size);
        assert!((frames - 2..=frames + 2).contains(&result.frame_count), "{name}: {} frames", result.frame_count);
        assert!((result.duration_sec - 2.5).abs() < 0.1, "{name}: {}s", result.duration_sec);
        assert_eq!(probe_video(&result.video_path).unwrap().has_audio, has_audio, "{name}: sound");
        assert_lock_screen_metadata(&result.video_path, size, result.frame_count as usize);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 29.97 fps does not fit the writer's usual 600 units a second, so copied frames used to be rounded.
#[test]
fn blackbox_copied_frames_keep_their_exact_times() {
    if std::env::var("LP_BLACKBOX_VIDEO").is_err() {
        eprintln!("Skipping blackbox_copied_frames_keep_their_exact_times (LP_BLACKBOX_VIDEO not set)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("lp-ntsc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let clip = dir.join("ntsc.mov").to_string_lossy().into_owned();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/scripts/make-test-clip.swift");
    assert!(std::process::Command::new("swift").args([script, &clip, "ntsc"]).status().unwrap().success());
    let out = dir.join("out").to_string_lossy().into_owned();
    let made = macos_bridge::convert_video_to_live_photo(&clip, &out, 0.0, 2.5, 1.88, true).unwrap();
    let (times, _) = macos_bridge::probe_frame_times(&made.video_path).unwrap();
    assert_eq!(times.len(), 75);
    for (frame, time) in times.iter().enumerate() {
        let wanted = frame as f64 * 1001.0 / 30_000.0;
        assert!((time - wanted).abs() < 1e-6, "frame {frame} is at {time}, not {wanted}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Brightness of every pixel of a picture, read through an uncompressed copy made by macOS.
fn brightness(image: &str, copy: &std::path::Path) -> (usize, usize, Vec<f64>) {
    let made = std::process::Command::new("sips").args(["-s", "format", "bmp", image, "--out"]).arg(copy).output().unwrap();
    assert!(made.status.success(), "sips: {}", String::from_utf8_lossy(&made.stderr));
    let bytes = std::fs::read(copy).unwrap();
    let number = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let (start, width, height) = (number(10) as usize, number(18) as usize, number(22));
    let step = usize::from(bytes[28]) / 8;
    let row = (width * step).div_ceil(4) * 4;
    let rows = height.unsigned_abs() as usize;
    let mut pixels = Vec::with_capacity(width * rows);
    for y in 0..rows {
        // A positive height means the last row comes first.
        let stored = if height > 0 { rows - 1 - y } else { y };
        for x in 0..width {
            let at = start + stored * row + x * step;
            pixels.push(bytes[at..at + 3].iter().map(|&value| f64::from(value)).sum::<f64>() / 3.0);
        }
    }
    (width, rows, pixels)
}

#[test]
fn blackbox_collage_columns_frame_each_video_by_itself() {
    let Ok(video) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_collage_columns (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-columns-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The same video three times: as it is, moved right and down, and moved further than it can go.
    let edit = ClipEdit {
        collage_videos: vec![video.clone(), video.clone()],
        collage_layout: CollageLayout::Columns,
        collage_panels: vec![
            PanelFraming { zoom: 1.5, ..PanelFraming::default() },
            PanelFraming { zoom: 1.5, offset_x: 0.2, offset_y: 0.1, ..PanelFraming::default() },
            PanelFraming { zoom: 1.0, offset_x: 0.0, offset_y: 1.0, ..PanelFraming::default() },
        ],
        ..ClipEdit::UNCHANGED
    };
    let movie = dir.join("columns.mov");
    // The added videos play from their start, so the main one has to start there too.
    let edited = render_wallpaper_edit(&video, movie.to_str().unwrap(), 0.0, 2.5, 1.9, &edit, ClipEdit::CANVAS, &[]).unwrap();
    let made = convert_video_to_live_photo(
        &edited.video_path, dir.join("out").to_str().unwrap(), 0.0, edited.duration_sec, edited.keyframe_sec, true).unwrap();
    assert_eq!((made.width, made.height), ClipEdit::CANVAS);
    assert_eq!(made.frame_count, 75);
    assert_lock_screen_metadata(&made.video_path, ClipEdit::CANVAS, 75);

    let (width, height, pixels) = brightness(&made.image_path, &dir.join("cover.bmp"));
    assert_eq!((width, height), (884, 1920));
    let at = |x: usize, y: usize| pixels[y * width + x];
    // Columns of 290, 290 and 292 pixels with black bars of 6 between them. Encoding blurs the edges a little.
    for y in (0..height).step_by(97) {
        assert!(at(292, y) < 25.0 && at(588, y) < 25.0, "no divider in row {y}: {} {}", at(292, y), at(588, y));
        for x in [10, 280, 306, 576, 602, 874] {
            assert!(at(x, y) > 40.0, "empty at {x},{y}: {}", at(x, y));
        }
    }
    // Middle against left: the same picture, 58 pixels further right and 192 further down.
    let difference = |dx: i64, dy: i64| {
        let points = (300..1600).step_by(3).flat_map(|y| (80..200).map(move |x| (x, y)));
        let sum: f64 = points.map(|(x, y): (i64, i64)| (at(x as usize, y as usize) - at((296 + x + dx) as usize, (y + dy) as usize)).abs()).sum();
        sum / (434.0 * 120.0)
    };
    let (right, wrong) = (difference(58, 192), difference(-58, -192).min(difference(0, 0)));
    assert!(right < wrong * 0.6, "moved the wrong way or not at all: {right} against {wrong}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn blackbox_collage_turns_each_video_by_itself() {
    let Ok(video) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_collage_turns (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-turns-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The same video three times: the main one turned, an added one turned the same way, and one as it is.
    for (quarter_turns, mirrored) in [(1, true), (2, false)] {
        let edit = ClipEdit {
            quarter_turns,
            mirrored,
            collage_videos: vec![video.clone(), video.clone()],
            collage_panels: vec![
                PanelFraming::default(),
                PanelFraming { quarter_turns, mirrored, ..PanelFraming::default() },
                PanelFraming::default(),
            ],
            ..ClipEdit::UNCHANGED
        };
        let movie = dir.join(format!("turned{quarter_turns}.mov"));
        let edited = render_wallpaper_edit(&video, movie.to_str().unwrap(), 0.0, 1.5, 1.0, &edit, ClipEdit::CANVAS, &[]).unwrap();
        let made = convert_video_to_live_photo(
            &edited.video_path, dir.join("out").to_str().unwrap(), 0.0, edited.duration_sec, edited.keyframe_sec, true).unwrap();
        assert_eq!((made.width, made.height, made.frame_count), (884, 1920, 45));
        assert_lock_screen_metadata(&made.video_path, ClipEdit::CANVAS, 45);

        let (width, _, pixels) = brightness(&made.image_path, &dir.join("cover.bmp"));
        // The three panels are 632 high, with bars of 12 between them.
        let apart = |a: usize, b: usize| {
            let points = (20..612).step_by(4).flat_map(|y| (20..864).step_by(4).map(move |x| (x, y)));
            let (sum, count) = points.fold((0.0, 0), |(sum, count), (x, y)| {
                let at = |panel: usize| pixels[(panel * 644 + y) * width + x];
                (sum + (at(a) - at(b)).abs(), count + 1)
            });
            sum / f64::from(count)
        };
        let (same, other) = (apart(0, 1), apart(1, 2));
        assert!(same < 4.0 && same < other * 0.4, "{quarter_turns} {mirrored}: {same} against {other}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The picture at a moment of a movie, as its average brightness. The test clip gets brighter with every frame.
fn brightness_at(movie: &str, time: f64, dir: &std::path::Path) -> f64 {
    let preview = extract_frame_preview(movie, time, 400).unwrap().data_url;
    let (mut bytes, mut bits, mut held) = (Vec::new(), 0u32, 0);
    for letter in preview.split_once(',').unwrap().1.bytes() {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => break,
        };
        bits = bits << 6 | u32::from(value);
        held += 6;
        if held >= 8 {
            held -= 8;
            bytes.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    let picture = dir.join("frame.jpg");
    std::fs::write(&picture, bytes).unwrap();
    let (_, _, pixels) = brightness(picture.to_str().unwrap(), &dir.join("frame.bmp"));
    pixels.iter().sum::<f64>() / pixels.len() as f64
}

#[test]
fn blackbox_motion_curves_show_the_right_moments() {
    let Ok(video) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_motion_curves (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-curves-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let render = |name: &str, settle: f64, motion_curve: MotionCurve| {
        let edit = ClipEdit { settle, motion_curve, ..ClipEdit::UNCHANGED };
        let movie = dir.join(name);
        render_wallpaper_edit(&video, movie.to_str().unwrap(), 0.5, 2.5, 2.4, &edit, ClipEdit::CANVAS, &[]).unwrap()
    };
    // Brightness as a clock: the linear movie tells which moment a picture shows.
    let linear = render("linear.mov", 0.0, MotionCurve::EaseOut);
    let clock: Vec<(f64, f64)> = [0.1, 0.6, 1.2, 1.8, 2.4]
        .map(|time| (time, brightness_at(&linear.video_path, time, &dir)))
        .to_vec();
    let moment = |bright: f64| {
        let pair = clock.windows(2).find(|pair| bright <= pair[1].1).unwrap_or(&clock[clock.len() - 2..]);
        pair[0].0 + (bright - pair[0].1) / (pair[1].1 - pair[0].1) * (pair[1].0 - pair[0].0)
    };
    for (name, curve) in [("out", MotionCurve::EaseOut), ("in", MotionCurve::EaseIn), ("both", MotionCurve::EaseInOut)] {
        let made = render(&format!("{name}.mov"), 0.8, curve);
        let cover = made.keyframe_sec;
        assert!((cover - 1.9).abs() < 0.04 && (made.duration_sec - 2.5).abs() < 0.01, "{name}: cover at {cover}");
        for time in [0.45, 0.95, 1.4, cover + 0.004, 2.2] {
            let wanted = curve.source_time(0.8, 2.5, cover, time);
            let shown = moment(brightness_at(&made.video_path, time, &dir));
            assert!((shown - wanted).abs() < 0.07, "{name} at {time}: shows {shown}, not {wanted}");
        }
        let photo = convert_video_to_live_photo(
            &made.video_path, dir.join(name).to_str().unwrap(), 0.0, made.duration_sec, cover, true).unwrap();
        assert!((photo.fps - 60.0).abs() < 0.5 && (149..=151).contains(&photo.frame_count), "{name}: {}", photo.frame_count);
        assert_lock_screen_metadata(&photo.video_path, ClipEdit::CANVAS, photo.frame_count as usize);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Reversed and there-and-back movies must show the frames in the shared order, also with a speed curve on top.
#[test]
fn blackbox_playback_shows_the_frames_in_the_new_order() {
    let Ok(video) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_playback (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let render = |name: &str, playback: Playback, settle: f64| {
        let edit = ClipEdit { playback, settle, ..ClipEdit::UNCHANGED };
        let movie = dir.join(name);
        render_wallpaper_edit(&video, movie.to_str().unwrap(), 0.5, 2.0, 2.0, &edit, (360, 640), &[]).unwrap()
    };
    let forward = render("forward.mov", Playback::Forward, 0.0);
    let look = |movie: &str, frame: usize| brightness_at(movie, frame as f64 / 30.0 + 0.01, &dir);
    let clock: Vec<f64> = (0..60).map(|frame| look(&forward.video_path, frame)).collect();
    let nearest = |bright: f64| {
        (0..60usize).min_by(|&a, &b| (clock[a] - bright).abs().total_cmp(&(clock[b] - bright).abs())).unwrap()
    };
    for playback in [Playback::Reverse, Playback::Boomerang] {
        let made = render(&format!("{playback:?}.mov"), playback, 0.0);
        let expected = |frame: usize| if playback == Playback::Reverse { 59 - frame } else { frame.min(60 - frame) };
        for frame in (0..60).step_by(4).chain([29, 30, 31, 59]) {
            let shown = nearest(look(&made.video_path, frame));
            assert!(shown.abs_diff(expected(frame)) <= 1, "{playback:?} {frame}: shows {shown}, not {}", expected(frame));
        }
        // The cover is asked for at 1.5 s, frame 45.
        assert!((made.keyframe_sec - 1.5).abs() < 0.001, "{playback:?}: {made:?}");
        assert!((made.source_keyframe_sec - expected(45) as f64 / 30.0).abs() < 0.002, "{playback:?}: {made:?}");

        let curved = render(&format!("{playback:?}-curve.mov"), playback, 0.8);
        for time in [0.4, 0.9, 1.5, 1.8] {
            let wanted = expected((MotionCurve::EaseOut.source_time(0.8, 2.0, 1.5, time) * 30.0).round() as usize);
            let shown = nearest(brightness_at(&curved.video_path, time + 0.004, &dir));
            assert!(shown.abs_diff(wanted) <= 2, "{playback:?} at {time}: shows {shown}, not {wanted}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn blackbox_audio_waveform_reads_normalized_peaks() {
    let Ok(video) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_audio_waveform_reads_normalized_peaks (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let peaks = macos_bridge::audio_waveform(&video, 80).expect("waveform from real clip");
    assert_eq!(peaks.len(), 80);
    assert!(peaks.iter().all(|&p| (0.0..=1.0).contains(&p)), "peaks out of range: {peaks:?}");
    let max_peak = peaks.iter().copied().fold(0.0f32, f32::max);
    assert!(max_peak > 0.5, "expected audible peaks from test clip, max={max_peak}");
}

#[test]
fn blackbox_fit_wake_condenses_3s_to_1_5s_at_30fps() {
    let Ok(video) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_fit_wake_condenses_3s_to_1_5s_at_30fps (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let meta = probe_video(&video).expect("probe blackbox video");
    let source_len = meta.duration_sec.min(3.0);
    if source_len < 2.0 {
        eprintln!("Skipping blackbox_fit_wake (clip shorter than 2.0s)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("lp-fit-wake-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let movie = dir.join("wake.mov");
    let edit = ClipEdit { wake_fit: livephoto_core::WakeFit::Clip, ..ClipEdit::UNCHANGED };
    let size = livephoto_core::motion_size(meta.width, meta.height);
    let wanted_cover = source_len * 0.75;
    let edited = render_wallpaper_edit(&video, movie.to_str().unwrap(), 0.0, source_len, wanted_cover, &edit, size, &[])
        .expect("render fit_wake edit");
    assert!((edited.duration_sec - 1.5).abs() < 0.05, "expected ~1.5s output, got {}", edited.duration_sec);
    assert!((edited.keyframe_sec - 1.125).abs() < 0.05, "expected ~1.125s cover, got {}", edited.keyframe_sec);
    assert!((edited.source_keyframe_sec - wanted_cover).abs() < 0.06, "source cover mismatch: {}", edited.source_keyframe_sec);

    let result = convert_video_to_live_photo(
        &edited.video_path,
        dir.join("export").to_str().unwrap(),
        0.0,
        edited.duration_sec,
        edited.keyframe_sec,
        true,
    )
    .expect("convert fit_wake movie");
    assert_eq!(result.mode, "passthrough");
    assert!((result.duration_sec - 1.5).abs() < 0.08, "duration {}", result.duration_sec);
    assert!((34..=38).contains(&result.frame_count), "expected ~36 frames (24fps * 1.5s), got {}", result.frame_count);
    assert!(!probe_video(&result.video_path).unwrap().has_audio, "condensed clip should omit audio");
    assert_lock_screen_metadata(&result.video_path, size, result.frame_count as usize);
    let _ = std::fs::remove_dir_all(&dir);
}
