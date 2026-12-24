use std::path::Path;

use livephoto_core::{evaluate_wallpaper_readiness, CheckStatus, ClipEdit};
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

#[test]
fn blackbox_framing_and_settling_give_a_phone_shaped_live_photo() {
    let Ok(video_path) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_framing_and_settling (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let dir = std::env::temp_dir().join(format!("lp-edit-{}", std::process::id()));
    let has_audio = probe_video(&video_path).expect("probe source").has_audio;

    // Framing alone keeps the 75 source frames; settling is always written at 60 fps.
    for (name, zoom, settle, frames) in [("framed", 0.7, 0.0, 75), ("settled", 1.0, 0.6, 150)] {
        let out = dir.join(name);
        std::fs::create_dir_all(&out).unwrap();
        let movie = out.join("edited.mov");
        let edit = ClipEdit { zoom, offset_x: 0.1, offset_y: 0.0, blurred_background: true, settle };
        let edited = render_wallpaper_edit(&video_path, movie.to_str().unwrap(), 0.5, 2.5, 2.4, &edit)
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
        assert_eq!((result.width, result.height), ClipEdit::CANVAS);
        assert!((frames - 2..=frames + 2).contains(&result.frame_count), "{name}: {} frames", result.frame_count);
        assert!((result.duration_sec - 2.5).abs() < 0.1, "{name}: {}s", result.duration_sec);
        assert_eq!(probe_video(&result.video_path).unwrap().has_audio, has_audio, "{name}: sound");
        assert_lock_screen_metadata(&result.video_path, ClipEdit::CANVAS, result.frame_count as usize);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
