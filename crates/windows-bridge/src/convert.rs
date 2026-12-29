use std::fs;
use std::path::Path;

use livephoto_core::{ConversionResult, WriteOptions};
use uuid::Uuid;

use crate::exif_apple;
use crate::probe::{ensure_complete, frame_times, probe_video, to_sdr};
use crate::quicktime_meta;
use crate::{run_command_checked, BridgeError};

/// `LOCK_SCREEN_ENCODED_BIT_RATE` in crates/livephoto-core. The buffer is short, or a clip of 2 s could hold much more.
pub(crate) const MAX_RATE: [&str; 4] = ["-maxrate", "24M", "-bufsize", "8M"];

/// Writes the clip as a movie, copying the pictures when `copy` is set and encoding them once otherwise.
fn write_clip(video: &str, start: &str, length: &str, copy: bool, mute: bool, output: &str) -> Result<(), BridgeError> {
    let mut args = vec!["-y", "-v", "error", "-ss", start, "-i", video, "-t", length];
    if copy {
        args.extend(["-c", "copy"]);
    } else {
        args.extend(["-c:v", "libx265", "-crf", "16", "-g", "30", "-tag:v", "hvc1", "-c:a", "aac", "-b:a", "192k"]);
        args.extend(MAX_RATE);
    }
    if mute {
        args.push("-an");
    }
    // What the video says about itself is written by quicktime_meta.rs, and only what the user wants to keep.
    args.extend(["-map_metadata", "-1", "-movflags", "+use_metadata_tags", output]);
    run_command_checked("ffmpeg", &args, "write_failed").map(drop)
}

pub fn convert_video_to_live_photo(
    video_path: &str,
    output_dir: &str,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    options: impl Into<WriteOptions>,
) -> Result<ConversionResult, BridgeError> {
    let options = options.into();
    let info = options.info.stored();
    let meta = probe_video(video_path)?;
    let out_dir = Path::new(output_dir);
    fs::create_dir_all(out_dir).map_err(|e| BridgeError::native("storage_failed", e))?;

    let asset_id = Uuid::new_v4().to_string().to_uppercase();
    let stem = Path::new(video_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("LivePhoto");

    let image_path = out_dir.join(format!("{stem}.jpg"));
    let movie_path = out_dir.join(format!("{stem}.mov"));
    let pvt_path = out_dir.join(format!("{stem}.pvt"));

    // 1. Write paired QuickTime .mov (lossless passthrough when H.264/HEVC)
    let start_str = format!("{:.3}", start_sec.max(0.0));
    let dur_str = format!("{:.3}", duration_sec.clamp(0.5, meta.duration_sec.max(0.5)));
    let movie_str = movie_path.to_str().unwrap_or_default();
    let mut copied = options.passthrough && meta.is_passthrough_compatible;
    write_clip(video_path, &start_str, &dur_str, copied, options.mute, movie_str)?;

    // 2. Reopen the movie and measure what was really written.
    let mut times = frame_times(movie_str)?;
    // When trimming from a non-zero start time with `-c copy`, FFmpeg must copy discarded
    // pre-roll packets from the previous IDR keyframe (often 30-150 negative-PTS frames with
    // zero keyframes inside the visible window). iOS Lock Screen Live Wallpapers reject movies
    // whose visible window lacks a clean starting keyframe, so re-encode cleanly when mid-GOP
    // passthrough is impossible.
    if copied && start_sec > 0.05 && times.all_packets > times.shown.len() as u32 + 4 {
        write_clip(video_path, &start_str, &dur_str, false, options.mute, movie_str)?;
        copied = false;
        times = frame_times(movie_str)?;
    }
    let out_meta = probe_video(movie_str)?;
    ensure_complete(&times, duration_sec.min(meta.duration_sec - start_sec.max(0.0)))?;
    let frame_count = times.all_packets;
    let duration = times.duration();
    let expected = (duration * meta.fps).round() as u32;
    let dropped_frames = expected.saturating_sub(times.shown.len() as u32);

    // 3. Take the cover out of the finished movie, so it is exactly the frame marked as the still.
    // Keep the still frame strictly inside the movie (never past the last frame) so iOS Lock Screen
    // still-image-time stays valid.
    let max_cover_sec = (duration - times.frame_length()).max(0.0);
    let cover = times.at((keyframe_sec - start_sec).clamp(0.0, max_cover_sec));
    let keyframe_offset = times.shown[cover];
    let seek = match cover {
        0 => 0.0,
        n => (times.shown[n - 1] + times.shown[n]) / 2.0,
    };
    run_command_checked(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-ss",
            &format!("{seek:.4}"),
            "-i",
            movie_str,
            "-vf",
            &format!("{}null", to_sdr(movie_str)),
            "-frames:v",
            "1",
            "-q:v",
            "1",
            image_path.to_str().unwrap_or_default(),
        ],
        "frame_failed",
    )?;
    exif_apple::inject_apple_content_identifier(&image_path, &asset_id, &info)?;

    // 4. Add the Lock Screen metadata tracks (see quicktime_meta.rs)
    quicktime_meta::inject_lock_screen_metadata(
        &movie_path,
        &asset_id,
        (out_meta.width, out_meta.height),
        duration,
        &times.shown,
        keyframe_offset,
        &info,
    )?;

    // 5. Write .pvt bundle
    write_pvt_bundle(&image_path, &movie_path, &pvt_path)?;

    Ok(ConversionResult {
        asset_id,
        image_path: image_path.to_string_lossy().into_owned(),
        video_path: movie_path.to_string_lossy().into_owned(),
        pvt_path: pvt_path.to_string_lossy().into_owned(),
        mode: if copied { "passthrough" } else { "hevc" }.to_string(),
        duration_sec: duration,
        keyframe_offset_sec: keyframe_offset,
        width: out_meta.width,
        height: out_meta.height,
        fps: 1.0 / times.frame_length(),
        frame_count,
        dropped_frames,
        copied_exactly: None,
    })
}


fn write_pvt_bundle(image_path: &Path, movie_path: &Path, pvt_path: &Path) -> Result<(), BridgeError> {
    if pvt_path.exists() {
        let _ = fs::remove_dir_all(pvt_path);
    }
    fs::create_dir_all(pvt_path).map_err(|e| BridgeError::native("storage_failed", e))?;
    if let Some(name) = image_path.file_name() {
        fs::copy(image_path, pvt_path.join(name))
            .map_err(|e| BridgeError::native("storage_failed", e))?;
    }
    if let Some(name) = movie_path.file_name() {
        fs::copy(movie_path, pvt_path.join(name))
            .map_err(|e| BridgeError::native("storage_failed", e))?;
    }
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>PFVideoComplementMetadataVersionKey</key>
    <string>1</string>
</dict>
</plist>
"#;
    fs::write(pvt_path.join("metadata.plist"), plist)
        .map_err(|e| BridgeError::native("storage_failed", e))?;
    Ok(())
}
