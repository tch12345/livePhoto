use std::fs;
use std::path::Path;

use livephoto_core::{
    evaluate_wallpaper_readiness, inspect_still_asset_id, is_plain_mp4, is_too_heavy, lock_screen_size,
    split_motion_photo_file, CheckStatus, ClipEdit, ConversionRequest, ConversionResult,
    LivePhotoAuditReport, Playback, SourceInfo, WriteOptions, SMOOTH_STRENGTH,
};
use uuid::Uuid;

use super::*;
use crate::{platform, transfer};
use livephoto_core::{CollageLayout, PanelFraming};

/// Marks a movie as recorded sideways, the way iPhones store vertical videos.
fn mark_as_rotated(movie: &str, width: u32, height: u32) {
    let mut bytes = fs::read(movie).unwrap();
    let shown_size = [(width << 16).to_be_bytes(), (height << 16).to_be_bytes()].concat();
    let header = (0..bytes.len() - 88)
        .find(|&at| &bytes[at..at + 4] == b"tkhd" && bytes[at + 80..at + 88] == shown_size[..])
        .expect("the video track header");
    let quarter_turn = [0, 1 << 16, 0, -(1 << 16), 0, 0, (height << 16) as i32, 0, 1 << 30];
    let matrix: Vec<u8> = quarter_turn.iter().flat_map(|v: &i32| v.to_be_bytes()).collect();
    bytes[header + 44..header + 80].copy_from_slice(&matrix);
    fs::write(movie, bytes).unwrap();
}

/// Whatever size the user opens, clicking Create must give a size the Lock Screen can move.
#[test]
fn blackbox_every_video_size_is_exported_at_a_lock_screen_size() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_every_video_size (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-sizes-{}", std::process::id()));
    // Stored size, recorded sideways, exported size
    for ((width, height), rotated, expected) in [
        ((720, 1280), false, (720, 1280)),
        ((1080, 1920), false, (1080, 1920)),
        ((1920, 1080), true, (1080, 1920)),
        ((1206, 2622), false, (884, 1920)),
        ((1440, 2560), false, (1080, 1920)),
        ((2160, 3840), false, (1080, 1920)),
        ((3840, 2160), true, (1080, 1920)),
        ((3840, 2160), false, (2208, 1242)),
        ((1440, 1440), false, (1440, 1440)),
        ((2880, 2160), false, (2208, 1656)),
        // The shape of iPhone and iPad photos, and iPad screens
        ((3024, 4032), false, (1656, 2208)),
        ((4032, 3024), true, (1656, 2208)),
        ((1440, 1920), false, (1440, 1920)),
        ((1668, 2388), false, (1342, 1920)),
        ((2064, 2752), false, (1656, 2208)),
        // The largest size that is copied, not made smaller
        ((2208, 2208), false, (2208, 2208)),
    ] {
        let name = format!("{width}x{height}{}", if rotated { " rotated" } else { "" });
        let folder = dir.join(&name);
        fs::create_dir_all(&folder).unwrap();
        let source = folder.join("source.mov").to_string_lossy().into_owned();
        platform::render_wallpaper_edit(&clip, &source, 0.0, 2.0, 1.0, &ClipEdit::UNCHANGED, (width, height), &[])
            .expect(&name);
        if rotated {
            mark_as_rotated(&source, width, height);
        }
        let request = ConversionRequest {
            video_path: source,
            start_sec: 0.0,
            duration_sec: 1.5,
            keyframe_sec: 1.0,
            // What the app sends when the user changes nothing
            lossless_passthrough: lock_screen_size(width, height).is_none(),
            output_dir: None,
            edit: None,
            ..Default::default()
        };
        let result = convert_into_staging(&request, &folder).expect(&name);
        let movie = platform::probe_video(&result.video_path).expect(&name);
        assert_eq!((result.width, result.height), expected, "{name}");
        assert_eq!((movie.width, movie.height), expected, "{name}: reopened movie");
        assert!((45..=48).contains(&result.frame_count), "{name}: {} frames", result.frame_count);
        assert!((movie.duration_sec - 1.5).abs() < 0.04, "{name}: {}s", movie.duration_sec);
        assert!(evaluate_wallpaper_readiness(&movie, 0.0, movie.duration_sec, 1.0).ready, "{name}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_gives_its_videos_without_finished_live_photos() {
    let dir = std::env::temp_dir().join(format!("lp-folder-{}", Uuid::new_v4()));
    fs::create_dir_all(dir.join("deeper")).unwrap();
    for name in ["b.MP4", "a.mov", "IMG_1.HEIC", "IMG_1.mov", ".hidden.mov", "notes.txt", "deeper/c.mov"] {
        fs::write(dir.join(name), "").unwrap();
    }
    let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let found = find_videos(&[dir.to_string_lossy().into_owned(), path("IMG_1.mov"), path("notes.txt")]).unwrap();
    // A movie that was chosen by itself is wanted, even when it belongs to a Live Photo.
    assert_eq!(found, FoundVideos { videos: vec![path("a.mov"), path("b.MP4"), path("IMG_1.mov")], live_photos: 1 });
    fs::remove_dir_all(dir).unwrap();
}

fn audit(path: &str) -> LivePhotoAuditReport {
    super::audit(path).unwrap()
}

/// Whatever moment is chosen as the cover, the finished file must mark a real frame, carry a date and
/// become a real MP4 for Android.
#[test]
fn blackbox_exports_pass_the_audit_and_become_android_photos() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_exports (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-audit-{}", std::process::id()));
    // The last two covers lie between two frames of the 30 fps clip.
    for (index, (start, cover, passthrough)) in
        [(0.0, 1.8, true), (0.75, 2.55, true), (0.4, 2.013, false)].into_iter().enumerate()
    {
        let out = dir.join(index.to_string()).to_string_lossy().into_owned();
        let made = platform::convert_video_to_live_photo(&clip, &out, start, 2.5, cover, passthrough).unwrap();
        let report = audit(&made.pvt_path);
        assert!(report.can_enable_settling, "{}", report.apple_status_dump);
        assert!((-1_700_000..=0).contains(&report.timing_delta_ns.unwrap()), "{:?}", report.timing_delta_ns);
        let status = |id: &str| report.flags.iter().find(|f| f.id == id).unwrap().status;
        assert_eq!(status("timestamp_integrity"), livephoto_core::CheckStatus::Pass);
        assert_eq!(status("video_quality_gating"), livephoto_core::CheckStatus::Pass);

        let (photo, mp4) = (dir.join(format!("{index}.jpg")), dir.join(format!("{index}.mp4")));
        transfer::write_android_motion_photo(
            Path::new(&made.image_path), Path::new(&made.video_path), made.keyframe_offset_sec, &photo).unwrap();
        split_motion_photo_file(&photo, None, Some(&mp4)).unwrap();
        assert!(is_plain_mp4(&mp4), "Android shows a QuickTime file as a still");
        let copy = platform::probe_video(&mp4.to_string_lossy()).unwrap();
        assert_eq!((copy.width, copy.height, copy.has_audio), (made.width, made.height, true));
        assert!((copy.duration_sec - made.duration_sec).abs() < 0.1, "{} s", copy.duration_sec);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A video whose every fifth or second picture is a repeat must come out moving evenly, with the cover, the
/// length and the sound unchanged. `keep original` still copies it as it is.
#[test]
#[cfg(target_os = "macos")]
fn blackbox_repeated_frames_are_left_out() {
    if std::env::var("LP_BLACKBOX_VIDEO").is_err() {
        eprintln!("Skipping blackbox_repeated_frames (LP_BLACKBOX_VIDEO not set)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("lp-smooth-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../.github/scripts/make-test-clip.swift");
    let clip_path = |every: &str| dir.join(format!("every-{every}.mov")).to_string_lossy().into_owned();
    let making: Vec<_> = ["5", "2"]
        .map(|every| std::process::Command::new("swift").args([script, &clip_path(every), every]).spawn().unwrap())
        .into();
    for mut process in making {
        assert!(process.wait().unwrap().success());
    }
    // 30 fps with 1 repeat in 5 holds 24 pictures a second; with 1 in 2 only 15, which are filled up to 30.
    for (every, fps, frames, settle) in [("5", 24.0, 60, 0.0), ("2", 30.0, 75, 0.0), ("5", 60.0, 150, 0.5)] {
        let folder = dir.join(format!("{every}-{settle}"));
        fs::create_dir_all(&folder).unwrap();
        let clip = clip_path(every);
        let request = |keep: bool| ConversionRequest {
            video_path: clip.clone(),
            start_sec: 0.5,
            duration_sec: 2.5,
            keyframe_sec: 2.4,
            lossless_passthrough: keep,
            output_dir: None,
            edit: (settle > 0.0).then_some(ClipEdit { settle, ..ClipEdit::UNCHANGED }),
            ..Default::default()
        };
        let motion = |made: &ConversionResult| {
            let report = audit(&made.pvt_path);
            assert!(report.timing_delta_ns.unwrap() <= 0, "{}", report.apple_status_dump);
            report.flags.iter().find(|f| f.id == "video_quality_gating").unwrap().status
        };
        if settle == 0.0 {
            let copied = convert_into_staging(&request(true), &folder.join("copied")).unwrap();
            assert_ne!(motion(&copied), livephoto_core::CheckStatus::Pass, "{every}: the test clip must stutter");
        }
        let made = convert_into_staging(&request(false), &folder.join("smooth")).unwrap();
        assert_eq!(motion(&made), livephoto_core::CheckStatus::Pass, "{every}/{settle}");
        assert!((made.fps - fps).abs() < 1.0, "{every}/{settle}: {} fps", made.fps);
        assert!((frames - 2..=frames + 2).contains(&made.frame_count), "{every}/{settle}: {}", made.frame_count);
        assert!((made.duration_sec - 2.5).abs() < 0.05, "{every}/{settle}: {} s", made.duration_sec);
        assert!((made.keyframe_offset_sec - 1.9).abs() < 0.07, "{every}/{settle}: {}", made.keyframe_offset_sec);
        assert!(platform::probe_video(&made.video_path).unwrap().has_audio);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// iOS refuses to load the movie it makes from a clip above about 37 Mbit/s, and a curve at 60 fps once had 41.
/// An original that is already too heavy is encoded again, unless the user keeps it.
#[test]
#[cfg(target_os = "macos")]
fn blackbox_a_finished_clip_is_light_enough_for_the_lock_screen() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_a_finished_clip_is_light (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-light-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../.github/scripts/make-test-clip.swift");
    let heavy = dir.join("heavy.mov").to_string_lossy().into_owned();
    assert!(std::process::Command::new("swift").args(["-O", script, &heavy, "heavy"]).status().unwrap().success());
    let source = platform::probe_video(&heavy).unwrap();
    assert!(is_too_heavy(&source), "the test clip must be heavy: {} bytes", source.file_size_bytes);

    let curve = ClipEdit { settle: 0.8, ..ClipEdit::UNCHANGED };
    for (name, video, keep, edit) in [
        ("curve", &heavy, false, Some(curve)),
        ("light source, curve", &clip, false, Some(ClipEdit { settle: 0.8, ..ClipEdit::UNCHANGED })),
        ("unedited", &heavy, false, None),
        ("kept", &heavy, true, None),
    ] {
        let folder = dir.join(name);
        fs::create_dir_all(&folder).unwrap();
        let request = ConversionRequest {
            video_path: video.clone(),
            start_sec: 0.0,
            duration_sec: 2.5,
            keyframe_sec: 1.9,
            lossless_passthrough: keep,
            output_dir: None,
            edit,
            ..Default::default()
        };
        let made = convert_into_staging(&request, &folder).expect(name);
        let movie = platform::probe_video(&made.video_path).expect(name);
        let mbps = movie.file_size_bytes as f64 * 8e-6 / movie.duration_sec;
        eprintln!("{name}: {mbps:.1} Mbit/s, {}x{}, {} frames", movie.width, movie.height, made.frame_count);
        assert_eq!(is_too_heavy(&movie), keep, "{name}: {mbps:.1} Mbit/s");
        let size = if video == &heavy { (1440, 1920) } else { (1080, 1920) };
        assert_eq!((movie.width, movie.height), size, "{name}");
        assert!((movie.duration_sec - 2.5).abs() < 0.05, "{name}: {} s", movie.duration_sec);
        let flag = audit(&made.pvt_path).flags.into_iter().find(|flag| flag.id == "bitrate_gating").unwrap();
        assert_eq!(flag.value, u8::from(keep), "{name}: {}", flag.measured);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Only the picture's framing makes a clip phone-shaped. A motion curve keeps the shape and enlarges small videos.
#[test]
fn blackbox_a_motion_curve_keeps_the_shape_of_the_video() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_motion_shape (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-shape-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    for ((width, height), zoom, expected) in [
        ((360, 480), 1.0, (720, 960)),
        ((1920, 1080), 1.0, (1920, 1080)),
        ((3840, 2160), 1.0, (2208, 1242)),
        ((1920, 1080), 1.5, ClipEdit::CANVAS),
    ] {
        let name = format!("{width}x{height} {zoom}");
        let source = dir.join(format!("{name}.mov")).to_string_lossy().into_owned();
        platform::render_wallpaper_edit(&clip, &source, 0.0, 2.0, 1.0, &ClipEdit::UNCHANGED, (width, height), &[]).unwrap();
        let request = ConversionRequest {
            video_path: source,
            start_sec: 0.0,
            duration_sec: 2.0,
            keyframe_sec: 1.5,
            lossless_passthrough: false,
            output_dir: None,
            edit: Some(ClipEdit { settle: SMOOTH_STRENGTH, zoom, ..ClipEdit::UNCHANGED }),
            ..Default::default()
        };
        let made = convert_into_staging(&request, &dir.join(&name)).unwrap();
        assert_eq!((made.width, made.height), expected, "{name}");
        assert!((made.fps - 60.0).abs() < 1.0, "{name}: {} fps", made.fps);
        let report = audit(&made.pvt_path);
        assert!(report.can_enable_settling, "{name}: {}", report.apple_status_dump);
    }
    let _ = fs::remove_dir_all(&dir);
}

/// HDR is written as an ordinary video. The movie and the cover must show the same colours, or iOS refuses the pair.
// The clip is made with Swift. windows-bridge has the same test with FFmpeg.
#[cfg(target_os = "macos")]
#[test]
fn blackbox_hdr_keeps_its_brightness() {
    if std::env::var("LP_BLACKBOX_VIDEO").is_err() {
        eprintln!("Skipping blackbox_hdr (LP_BLACKBOX_VIDEO not set)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("lp-hdr-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("hdr.mov").to_string_lossy().into_owned();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../.github/scripts/make-hdr-clip.swift");
    assert!(std::process::Command::new("swift").args([script, &source]).status().unwrap().success());
    assert!(platform::probe_video(&source).unwrap().is_hdr);
    for (name, zoom) in [("motion", 1.0), ("framed", 1.2)] {
        let request = ConversionRequest {
            video_path: source.clone(),
            start_sec: 0.0,
            duration_sec: 2.5,
            keyframe_sec: 1.5,
            lossless_passthrough: false,
            output_dir: None,
            edit: Some(ClipEdit { settle: SMOOTH_STRENGTH, zoom, ..ClipEdit::UNCHANGED }),
            ..Default::default()
        };
        let made = convert_into_staging(&request, &dir.join(name)).unwrap();
        assert!(!platform::probe_video(&made.video_path).unwrap().is_hdr, "{name}");
        if let Ok(out) = std::env::var("LP_HDR_OUT") {
            fs::copy(&made.video_path, format!("{out}/{name}.mov")).unwrap();
            fs::copy(&made.image_path, format!("{out}/{name}.heic")).unwrap();
            println!("{name} main frame {}", made.keyframe_offset_sec);
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A stuttering video must not stutter inside a collage either, and the smooth one beside it stays smooth.
// The clip is made with Swift. windows-bridge has the same test with FFmpeg.
#[cfg(target_os = "macos")]
#[test]
fn blackbox_a_collage_leaves_out_repeated_frames() {
    let Ok(smooth) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_collage_repair (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-collage-repair-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let uneven = dir.join("uneven.mov").to_string_lossy().into_owned();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../.github/scripts/make-test-clip.swift");
    assert!(std::process::Command::new("swift").args([script, &uneven, "5"]).status().unwrap().success());
    for (name, main, other) in [("both", &uneven, &uneven), ("added", &smooth, &uneven)] {
        let request = ConversionRequest {
            video_path: main.clone(),
            start_sec: 0.0,
            duration_sec: 2.5,
            keyframe_sec: 1.88,
            lossless_passthrough: false,
            output_dir: None,
            edit: Some(ClipEdit { collage_videos: vec![other.clone()], ..ClipEdit::UNCHANGED }),
            ..Default::default()
        };
        let made = convert_into_staging(&request, &dir.join(name)).unwrap();
        assert!((made.fps - 60.0).abs() < 1.0 && (made.duration_sec - 2.5).abs() < 0.05, "{name}: {made:?}");
        let after = platform::analyze_clip_motion(&made.video_path, 0.0, 2.5).unwrap();
        assert!(after.frozen_frames <= 2 && after.status == CheckStatus::Pass, "{name}: {after:?}");
        assert!(audit(&made.pvt_path).can_enable_settling, "{name}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// The Live Photo carries what the video says about itself and nothing else, and can be silent.
#[test]
fn blackbox_keeps_date_place_and_camera_and_can_be_silent() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_keeps_date (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-info-{}", std::process::id()));
    let info = SourceInfo {
        created: Some("2024-05-01T18:30:00+0800".into()),
        location: Some("-33.8568+151.2153+004.500/".into()),
        make: Some("Google".into()),
        model: Some("Pixel 9".into()),
    };
    let options = WriteOptions { passthrough: true, mute: false, info: info.clone() };
    let source = platform::convert_video_to_live_photo(
        &clip, &dir.join("source").to_string_lossy(), 0.0, 3.0, 1.5, options).unwrap().video_path;
    assert_eq!(platform::read_source_info(&source).unwrap().stored(), info.stored());

    let year = chrono::Local::now().format("%Y:").to_string();
    for (name, keep_info, mute, edit) in [
        ("copied", true, false, None),
        ("silent", true, true, None),
        ("framed", true, true, Some(ClipEdit { zoom: 1.4, ..ClipEdit::UNCHANGED })),
        ("today", false, false, None),
    ] {
        let request = ConversionRequest {
            video_path: source.clone(),
            duration_sec: 2.5,
            keyframe_sec: 1.8,
            lossless_passthrough: true,
            edit: edit.clone(),
            mute,
            keep_info,
            ..Default::default()
        };
        let made = convert_into_staging(&request, &dir.join(name)).unwrap();
        assert_eq!(made.copied_exactly, edit.is_none().then_some(true), "{name}");
        assert_eq!(platform::probe_video(&made.video_path).unwrap().has_audio, !mute, "{name}");
        let written = platform::read_source_info(&made.video_path).unwrap();
        let photo = inspect_still_asset_id(&fs::read(&made.image_path).unwrap());
        assert_eq!(photo.asset_id.as_deref(), Some(made.asset_id.as_str()), "{name}");
        let taken = photo.exif_date.unwrap();
        if keep_info {
            assert_eq!(written.stored(), info.stored(), "{name}");
            assert_eq!(taken, "2024:05:01 18:30:00", "{name}");
        } else {
            assert!(written.location.is_none() && written.make.is_none(), "{name}: {written:?}");
            assert!(taken.starts_with(&year), "{name}: {taken}");
        }
        assert!(audit(&made.pvt_path).can_enable_settling, "{name}");
    }
    // An encoded movie is not a copy, and the check must notice.
    let encoded = platform::convert_video_to_live_photo(
        &source, &dir.join("encoded").to_string_lossy(), 0.0, 2.5, 1.8, false).unwrap();
    assert!(!platform::copied_exactly(&source, &encoded.video_path, 0.0, 2.5).unwrap());
    if std::env::var_os("LP_KEEP_INFO").is_none() {
        let _ = fs::remove_dir_all(&dir);
    }
}

/// The suggestion lies inside the video and leaves enough frames before the cover.
#[test]
fn blackbox_best_moment_fits_the_video() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_best_moment (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let found = tauri::async_runtime::block_on(find_best_moment(clip.clone())).unwrap().unwrap();
    let length = platform::probe_video(&clip).unwrap().duration_sec;
    assert!(found.start_sec >= 0.0 && found.start_sec + found.duration_sec <= length + 0.01, "{found:?}");
    let lead = found.keyframe_sec - found.start_sec;
    assert!((1.4..=2.2).contains(&lead), "{found:?}");
    let frames = platform::scan_frames(&clip).unwrap();
    assert!((frames.len() as f64 / length - 30.0).abs() < 1.0, "{} frames in {length} s", frames.len());
    assert!(frames.iter().skip(1).any(|frame| frame.mean > 0.05) && frames.iter().all(|frame| frame.sharp > 0.0));
}

/// Length, main frame and frame count stay as chosen, and there is no sound. The macos-bridge tests check the order.
#[test]
fn blackbox_a_turned_video_has_its_corners_in_the_right_place() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_turned (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-turned-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let render = |from: &str, to: &str, edit: &ClipEdit, size| {
        platform::render_wallpaper_edit(from, to, 0.0, 0.5, 0.25, edit, size, &[]).unwrap();
    };
    // Black movies with a bright picture in one corner only.
    for (name, x) in [("top_left", -0.25), ("top_right", 0.25)] {
        let corner = ClipEdit { zoom: 0.5, offset_x: x, offset_y: -0.25, ..ClipEdit::UNCHANGED };
        render(&clip, &file(&format!("{name}.mov")), &corner, (360, 640));
    }
    let spec: serde_json::Value = serde_json::from_str(include_str!("../../../spec/adjustments.json")).unwrap();
    for case in spec["turn"].as_array().unwrap() {
        for name in ["top_left", "top_right"] {
            let edit = ClipEdit {
                // Twice the size shows a quarter of the picture: the one where the corner must be now.
                zoom: 2.0,
                offset_x: 1.0 - 2.0 * case[name][0].as_f64().unwrap(),
                offset_y: 1.0 - 2.0 * case[name][1].as_f64().unwrap(),
                quarter_turns: case["quarter_turns"].as_u64().unwrap() as u8,
                mirrored: case["mirrored"] == true,
                ..ClipEdit::UNCHANGED
            };
            let movie = file("turned.mov");
            let _ = fs::remove_file(&movie);
            render(&file(&format!("{name}.mov")), &movie, &edit, edit.turned_size(360, 640));
            let seen = platform::scan_frames(&movie).unwrap();
            let light = seen.iter().map(|frame| frame.mean).sum::<f64>() / seen.len() as f64;
            let whole = platform::scan_frames(&clip).unwrap()[0].mean;
            assert!(light > whole * 0.8, "{name} {case}: {light} of {whole}");
        }
    }

    // The whole conversion: another shape, encoded once, with sound, and a cover of the same shape.
    let request = ConversionRequest {
        video_path: clip.clone(),
        start_sec: 0.0,
        duration_sec: 2.0,
        keyframe_sec: 1.5,
        lossless_passthrough: true,
        output_dir: None,
        edit: Some(ClipEdit { quarter_turns: 1, ..ClipEdit::UNCHANGED }),
        mute: false,
        keep_info: false,
    };
    let source = platform::probe_video(&clip).unwrap();
    let made = convert_into_staging(&request, &dir.join("out")).unwrap();
    assert_eq!((made.width, made.height), (source.height, source.width));
    assert_eq!((made.mode.as_str(), made.frame_count), ("hevc", 60));
    assert_eq!(platform::probe_video(&made.video_path).unwrap().has_audio, source.has_audio);
    let report = super::audit(&made.pvt_path).unwrap();
    assert!(report.can_enable_settling, "{:?}", report.flags);

    // A cover larger than the movie takes another way.
    platform::write_high_res_cover(&clip, 1.5, &made.asset_id, request.edit.as_ref(), &made.image_path, &made.pvt_path, &SourceInfo::default())
        .unwrap();
    let report = super::audit(&made.pvt_path).unwrap();
    assert!(report.can_enable_settling, "{:?}", report.flags);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn blackbox_a_clip_can_play_backwards_and_there_and_back() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_playback (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-playback-{}", Uuid::new_v4()));
    for (playback, settle) in [(Playback::Reverse, 0.0), (Playback::Boomerang, 0.0), (Playback::Reverse, 0.5)] {
        let out = dir.join(format!("{playback:?}{settle}"));
        fs::create_dir_all(&out).unwrap();
        let request = ConversionRequest {
            video_path: clip.clone(),
            start_sec: 0.5,
            duration_sec: 2.0,
            keyframe_sec: 2.0,
            edit: Some(ClipEdit { playback, settle, ..ClipEdit::UNCHANGED }),
            ..Default::default()
        };
        let made = convert_into_staging(&request, &out).unwrap();
        let movie = platform::probe_video(&made.video_path).unwrap();
        assert!((movie.duration_sec - 2.0).abs() < 0.04, "{playback:?}: {} s", movie.duration_sec);
        assert!((made.keyframe_offset_sec - 1.5).abs() < 0.04, "{playback:?}: {}", made.keyframe_offset_sec);
        assert_eq!(made.frame_count, if settle > 0.0 { 120 } else { 60 }, "{playback:?}");
        assert!(!movie.has_audio, "{playback:?}");
        assert!(audit(&made.pvt_path).timing_delta_ns.unwrap() <= 0);
    }
    let small = render_playback_preview(&dir, &clip, 0.5, 2.0, 0.5, &ClipEdit { playback: Playback::Reverse, ..ClipEdit::UNCHANGED }).unwrap();
    let small = platform::probe_video(&small).unwrap();
    assert!(small.width.max(small.height) <= 960 && (small.duration_sec - 2.0).abs() < 0.04);
    // A collage is one movie, with the videos where the export puts them.
    let collage = ClipEdit { collage_videos: vec![clip.clone(), clip.clone()], ..ClipEdit::UNCHANGED };
    let whole = render_playback_preview(&dir, &clip, 0.5, 2.0, 2.0, &collage).unwrap();
    let whole = platform::probe_video(&whole).unwrap();
    assert!((whole.width, whole.height) == ClipEdit::CANVAS && (whole.duration_sec - 2.0).abs() < 0.04);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn blackbox_fit_wake_passes_full_apple_audit() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_fit_wake_passes_full_apple_audit (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-fit-wake-audit-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    for (name, wake_fit, settle) in [
        ("clip", livephoto_core::WakeFit::Clip, 0.0),
        ("wake_linear", livephoto_core::WakeFit::Wake, 0.0),
        ("wake_curved", livephoto_core::WakeFit::Wake, 0.5),
    ] {
        let out = dir.join(name);
        fs::create_dir_all(&out).unwrap();
        let request = ConversionRequest {
            video_path: clip.clone(),
            start_sec: 0.0,
            duration_sec: 3.0,
            keyframe_sec: 2.25,
            lossless_passthrough: false,
            output_dir: None,
            edit: Some(ClipEdit {
                wake_fit,
                settle,
                motion_curve: livephoto_core::MotionCurve::EaseInOut,
                ..ClipEdit::UNCHANGED
            }),
            mute: false,
            keep_info: false,
        };
        let made = convert_into_staging(&request, &out).unwrap();
        let report = super::audit(&made.pvt_path).unwrap();
        eprintln!(
            "fit_wake[{name}] audit: can_enable_settling={}, score={}, dur={:.3}s, fps={:.2}, delta_ns={:?}",
            report.can_enable_settling, report.score, report.duration_sec, report.fps, report.timing_delta_ns
        );
        assert!(report.can_enable_settling, "{name}: Apple audit refused: {:?}", report.flags);
        assert!(report.timing_delta_ns.unwrap_or(1) <= 0, "{name}: elst late: {:?}", report.timing_delta_ns);
        assert!(
            report.flags.iter().all(|f| f.status != CheckStatus::Fail),
            "{name}: failed Apple audit flags: {:?}",
            report.flags
        );
        if wake_fit == livephoto_core::WakeFit::Clip {
            assert_eq!(report.score, 100, "{name}: expected 100/100 Apple audit score: {:?}", report.flags);
        } else {
            assert!(report.score >= 90, "{name}: expected >=90 Apple audit score: {:?}", report.flags);
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn blackbox_collage_stacks_and_repeats_videos() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_collage (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-collage-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    // Shorter than the clip, so it has to start again once. That jump is only a warning.
    let short = platform::convert_video_to_live_photo(
        &clip, &dir.join("short").to_string_lossy(), 1.0, 1.5, 1.8, false).unwrap().video_path;
    let framed = PanelFraming { zoom: 1.6, offset_x: 0.2, offset_y: -0.1, ..PanelFraming::default() };
    for (name, settle, extras, collage_layout, collage_panels) in [
        ("two", 0.0, vec![short.clone()], CollageLayout::Rows, vec![]),
        ("three", 0.5, vec![short.clone(), clip.clone()], CollageLayout::Rows, vec![framed]),
        ("columns", 0.5, vec![short, clip.clone()], CollageLayout::Columns, vec![PanelFraming::default(), framed]),
    ] {
        let request = ConversionRequest {
            video_path: clip.clone(),
            start_sec: 0.5,
            duration_sec: 2.5,
            keyframe_sec: 2.4,
            lossless_passthrough: true,
            output_dir: None,
            edit: Some(ClipEdit { settle, collage_videos: extras, collage_layout, collage_panels, ..ClipEdit::UNCHANGED }),
            ..Default::default()
        };
        let staging = dir.join(name);
        let made = convert_into_staging(&request, &staging).unwrap();
        assert_eq!((made.width, made.height), ClipEdit::CANVAS);
        assert!((made.duration_sec - 2.5).abs() < 0.05, "{name}: {} s", made.duration_sec);
        let report = audit(&made.pvt_path);
        assert!(report.can_enable_settling, "{name}: {}", report.apple_status_dump);
    }
    let missing = ClipEdit { collage_videos: vec!["/nowhere/gone.mov".into()], ..ClipEdit::UNCHANGED };
    let error = platform::render_wallpaper_edit(
        &clip, &dir.join("x.mov").to_string_lossy(), 0.0, 2.0, 1.0, &missing, ClipEdit::CANVAS, &[]).unwrap_err();
    assert!(error.to_string().starts_with("file_missing"), "{error}");
    if std::env::var_os("LP_KEEP_COLLAGE").is_none() {
        let _ = fs::remove_dir_all(&dir);
    }
}
