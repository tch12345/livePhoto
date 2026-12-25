mod exif_apple;
mod quicktime_meta;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use livephoto_core::{
    ClipEdit, ConversionResult, DeviceVideoItem, EditedClip, ImportOutcome, PermissionStatus,
    PulledVideo, VideoMetadata,
};
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("{code}: {detail}")]
    Native { code: String, detail: String },
}

impl BridgeError {
    pub fn native(code: &str, detail: impl ToString) -> Self {
        Self::Native {
            code: code.to_string(),
            detail: detail.to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct FramePreview {
    pub data_url: String,
    pub actual_time_sec: f64,
}

fn find_tool(name: &str) -> PathBuf {
    let exe_name = if cfg!(target_os = "windows") && !name.ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    // 1. Check alongside current executable (bundled Tauri sidecar / portable dir)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(&exe_name);
            if candidate.exists() {
                return candidate;
            }
            let sidecar = dir.join("binaries").join(&exe_name);
            if sidecar.exists() {
                return sidecar;
            }
        }
    }

    // 2. Fall back to system PATH
    PathBuf::from(exe_name)
}

#[cfg(target_os = "windows")]
fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(not(target_os = "windows"))]
fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    Command::new(program)
}

fn run_command_checked(tool: &str, args: &[&str], err_code: &str) -> Result<Vec<u8>, BridgeError> {
    let bin = find_tool(tool);
    let output = hidden_command(&bin).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            BridgeError::native("ffmpeg_missing", format!("{tool} not found on PATH"))
        } else {
            BridgeError::native(err_code, e)
        }
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(BridgeError::native(err_code, stderr));
    }
    Ok(output.stdout)
}

pub fn probe_video(path: &str) -> Result<VideoMetadata, BridgeError> {
    let file_path = Path::new(path);
    if !file_path.exists() {
        return Err(BridgeError::native("file_missing", path));
    }
    let file_size_bytes = fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("video")
        .to_string();

    let stdout = run_command_checked(
        "ffprobe",
        &[
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            path,
        ],
        "read_failed",
    )?;

    let report: Value = serde_json::from_slice(&stdout)
        .map_err(|e| BridgeError::native("read_failed", e))?;

    parse_ffprobe_report(&report, path, &file_name, file_size_bytes)
}

fn parse_ffprobe_report(
    report: &Value,
    path: &str,
    file_name: &str,
    file_size_bytes: u64,
) -> Result<VideoMetadata, BridgeError> {
    let streams = report
        .get("streams")
        .and_then(Value::as_array)
        .ok_or_else(|| BridgeError::native("no_video", "No media streams in file"))?;

    let video_stream = streams
        .iter()
        .find(|s| s.get("codec_type").and_then(Value::as_str) == Some("video"))
        .ok_or_else(|| BridgeError::native("no_video", "No video stream in file"))?;

    let has_audio = streams
        .iter()
        .any(|s| s.get("codec_type").and_then(Value::as_str) == Some("audio"));

    // The picture's own length: the sound can be longer.
    let seconds = |value: Option<&Value>| value?.as_str()?.parse::<f64>().ok();
    let duration_sec = seconds(video_stream.get("duration"))
        .or_else(|| seconds(report.pointer("/format/duration")))
        .unwrap_or(0.0);

    let raw_w = video_stream.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
    let raw_h = video_stream.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;

    let rotation_degrees = video_stream
        .pointer("/tags/rotate")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i32>().ok())
        .or_else(|| {
            video_stream
                .get("side_data_list")
                .and_then(Value::as_array)
                .and_then(|list| {
                    list.iter()
                        .find_map(|item| item.get("rotation").and_then(Value::as_i64))
                })
                .map(|r| r as i32)
        })
        .map(|deg| deg.rem_euclid(360))
        .unwrap_or(0);

    let (width, height) = if rotation_degrees == 90 || rotation_degrees == 270 {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };

    let fps = video_stream
        .get("avg_frame_rate")
        .and_then(Value::as_str)
        .and_then(parse_fraction)
        .or_else(|| {
            video_stream
                .get("r_frame_rate")
                .and_then(Value::as_str)
                .and_then(parse_fraction)
        })
        .filter(|&f| f > 0.0)
        .unwrap_or(30.0);

    let codec = video_stream
        .get("codec_name")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_lowercase();
    let is_passthrough_compatible = matches!(codec.as_str(), "h264" | "hevc");

    let transfer = video_stream
        .get("color_transfer")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    let is_hdr = matches!(transfer.as_str(), "arib-std-b67" | "smpte2084");

    Ok(VideoMetadata {
        path: path.to_string(),
        file_name: file_name.to_string(),
        file_size_bytes,
        duration_sec,
        width,
        height,
        fps,
        codec,
        is_passthrough_compatible,
        is_hdr,
        rotation_degrees,
        has_audio,
    })
}

fn parse_fraction(s: &str) -> Option<f64> {
    if let Some((num, den)) = s.split_once('/') {
        let n = num.parse::<f64>().ok()?;
        let d = den.parse::<f64>().ok()?;
        if d > 0.0 { Some(n / d) } else { None }
    } else {
        s.parse::<f64>().ok()
    }
}

pub fn extract_frame_preview(
    path: &str,
    time_sec: f64,
    max_width: u32,
) -> Result<FramePreview, BridgeError> {
    let t = format!("{:.3}", time_sec.max(0.0));
    let scale = if max_width > 0 {
        format!("scale='min({max_width},iw)':-2")
    } else {
        "null".to_string()
    };

    let bytes = run_command_checked(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-ss",
            &t,
            "-i",
            path,
            "-frames:v",
            "1",
            "-vf",
            &scale,
            "-f",
            "image2pipe",
            "-vcodec",
            "mjpeg",
            "-q:v",
            "3",
            "-",
        ],
        "frame_failed",
    )?;

    if bytes.is_empty() {
        return Err(BridgeError::native("frame_failed", "Empty preview frame"));
    }

    Ok(FramePreview {
        data_url: format!("data:image/jpeg;base64,{}", base64_encode(&bytes)),
        actual_time_sec: time_sec.max(0.0),
    })
}

/// A small JPEG data URL of an image file, no longer than `max_size` pixels on its long side.
pub fn image_thumbnail(path: &str, max_size: u32) -> Result<String, BridgeError> {
    if !Path::new(path).is_file() {
        return Err(BridgeError::native("file_missing", path));
    }
    let scale = format!("scale={max_size}:{max_size}:force_original_aspect_ratio=decrease");
    let bytes = run_command_checked(
        "ffmpeg",
        &["-v", "error", "-i", path, "-frames:v", "1", "-vf", &scale, "-f", "image2pipe", "-vcodec", "mjpeg", "-"],
        "frame_failed",
    )?;
    Ok(format!("data:image/jpeg;base64,{}", base64_encode(&bytes)))
}

pub fn convert_video_to_live_photo(
    video_path: &str,
    output_dir: &str,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    lossless_passthrough: bool,
) -> Result<ConversionResult, BridgeError> {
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
    let use_passthrough = lossless_passthrough && meta.is_passthrough_compatible;
    let start_str = format!("{:.3}", start_sec.max(0.0));
    let dur_str = format!("{:.3}", duration_sec.clamp(0.5, meta.duration_sec.max(0.5)));
    let id_meta = format!("com.apple.quicktime.content.identifier={asset_id}");
    let movie_str = movie_path.to_str().unwrap_or_default();

    let mode = if use_passthrough {
        run_command_checked(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-ss",
                &start_str,
                "-i",
                video_path,
                "-t",
                &dur_str,
                "-c",
                "copy",
                "-map_metadata",
                "0",
                "-metadata",
                &id_meta,
                "-movflags",
                "+use_metadata_tags",
                movie_str,
            ],
            "write_failed",
        )?;
        "passthrough"
    } else {
        run_command_checked(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-ss",
                &start_str,
                "-i",
                video_path,
                "-t",
                &dur_str,
                "-c:v",
                "libx265",
                "-crf",
                "16",
                "-tag:v",
                "hvc1",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-metadata",
                &id_meta,
                "-movflags",
                "+use_metadata_tags",
                movie_str,
            ],
            "write_failed",
        )?;
        "hevc"
    };

    // 2. Reopen the movie and measure what was really written.
    let times = frame_times(movie_str)?;
    let out_meta = probe_video(movie_str)?;
    ensure_complete(&times, duration_sec.min(meta.duration_sec - start_sec.max(0.0)))?;
    let frame_count = times.all_packets;
    let duration = times.duration();
    let expected = (duration * meta.fps).round() as u32;
    let dropped_frames = expected.saturating_sub(times.shown.len() as u32);

    // 3. Take the cover out of the finished movie, so it is exactly the frame marked as the still.
    let cover = times.at(keyframe_sec - start_sec);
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
            "-frames:v",
            "1",
            "-q:v",
            "1",
            image_path.to_str().unwrap_or_default(),
        ],
        "frame_failed",
    )?;
    exif_apple::inject_apple_content_identifier(&image_path, &asset_id)?;

    // 4. Add the Lock Screen metadata tracks (see quicktime_meta.rs)
    quicktime_meta::inject_lock_screen_metadata(
        &movie_path,
        &asset_id,
        (out_meta.width, out_meta.height),
        duration,
        &times.shown,
        keyframe_offset,
    )?;

    // 5. Write .pvt bundle
    write_pvt_bundle(&image_path, &movie_path, &pvt_path)?;

    Ok(ConversionResult {
        asset_id,
        image_path: image_path.to_string_lossy().into_owned(),
        video_path: movie_path.to_string_lossy().into_owned(),
        pvt_path: pvt_path.to_string_lossy().into_owned(),
        mode: mode.to_string(),
        duration_sec: duration,
        keyframe_offset_sec: keyframe_offset,
        width: out_meta.width,
        height: out_meta.height,
        fps: 1.0 / times.frame_length(),
        frame_count,
        dropped_frames,
    })
}

/// The FFmpeg filter for a `ClipEdit`. It must place the picture exactly like `FrameComposer` and time it
/// like `SettleCurve` in macos-bridge/swift/WallpaperEdit.swift, because the preview shows that.
fn edit_filter(
    source: (u32, u32),
    (cw, ch): (u32, u32),
    source_fps: f64,
    duration: f64,
    cover: f64,
    edit: &ClipEdit,
) -> String {
    let (width, height) = (f64::from(cw), f64::from(ch));
    let (source_w, source_h) = (f64::from(source.0.max(1)), f64::from(source.1.max(1)));
    let scale = (width / source_w).max(height / source_h) * edit.zoom;
    let even = |value: f64| ((value / 2.0).round() * 2.0).max(2.0);
    let (front_w, front_h) = (even(source_w * scale), even(source_h * scale));
    let x = ((width - front_w) / 2.0 + edit.offset_x * width).round();
    let y = ((height - front_h) / 2.0 + edit.offset_y * height).round();

    // Darkened in video levels, where black is 16 and "no colour" is 128.
    let background = if edit.blurred_background {
        "gblur=sigma=44,lutyuv=y='16+(val-16)*0.8':u='128+(val-128)*0.8':v='128+(val-128)*0.8'"
    } else {
        "drawbox=color=black:t=fill"
    };
    let timing = if edit.settle > 0.001 {
        format!(",{},fps=60", settle_filter(duration, cover, edit.settle))
    } else if let Some(target_fps) = livephoto_core::lock_screen_fps(source_fps) {
        format!(",fps={}", target_fps.round() as u32)
    } else {
        String::new()
    };
    format!(
        "[0:v]format=yuv420p,split=2[bg][fg];\
         [bg]scale={cw}:{ch}:force_original_aspect_ratio=increase,crop={cw}:{ch},{background}[b];\
         [fg]scale={front_w}:{front_h}[f];\
         [b][f]overlay={x}:{y},setsar=1{timing}[out]"
    )
}

/// `SettleCurve` maps output time to source time. FFmpeg needs the opposite: when to show each source frame.
fn settle_filter(duration: f64, cover: f64, strength: f64) -> String {
    let rest = (duration - cover).max(0.001);
    let (k, fast, slow) = (strength, 1.0 + strength, 1.0 - strength);
    let after = format!(
        "{cover:.6}+{rest:.6}*(sqrt({slow:.6}*{slow:.6}+4*{k:.6}*max(0,T-{cover:.6})/{rest:.6})-{slow:.6})/(2*{k:.6})"
    );
    if cover < 0.001 {
        return format!("setpts='({after})/TB'");
    }
    let before = format!(
        "{cover:.6}*({fast:.6}-sqrt(max(0,{fast:.6}*{fast:.6}-4*{k:.6}*T/{cover:.6})))/(2*{k:.6})"
    );
    format!("setpts='if(lt(T,{cover:.6}),{before},{after})/TB'")
}

/// Renders the framing and settling choices into a movie of the given size at `output_path` using FFmpeg,
/// matching the macOS `render_wallpaper_edit` contract.
pub fn render_wallpaper_edit(
    video_path: &str,
    output_path: &str,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    edit: &ClipEdit,
    (width, height): (u32, u32),
) -> Result<EditedClip, BridgeError> {
    let source = probe_video(video_path)?;
    let start = start_sec.max(0.0);
    let length = duration_sec.min(source.duration_sec - start).max(0.5);
    let start_str = format!("{start:.3}");
    let dur_str = format!("{length:.3}");
    // Slow down into a real frame, not a moment between two.
    let cover = (((keyframe_sec - start).clamp(0.0, length) + 0.001) * source.fps).floor() / source.fps;
    let filter = edit_filter(
        (source.width, source.height),
        (width, height),
        source.fps,
        length,
        cover,
        &edit.sanitized(),
    );

    run_command_checked(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-ss",
            &start_str,
            "-i",
            video_path,
            "-t",
            &dur_str,
            "-filter_complex",
            &filter,
            "-map",
            "[out]",
            "-map",
            "0:a?",
            "-c:v",
            "libx265",
            "-crf",
            "16",
            "-tag:v",
            "hvc1",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            output_path,
        ],
        "write_failed",
    )?;

    let times = frame_times(output_path)?;
    ensure_complete(&times, length)?;
    // Settling writes 60 frames a second, so the cover can land up to half a frame later.
    Ok(EditedClip {
        video_path: output_path.to_string(),
        duration_sec: times.duration(),
        keyframe_sec: times.shown[times.at(cover + times.frame_length() / 2.0)],
    })
}

/// Extracts a full-resolution still cover (native 4K when uncropped, or up to 1768x3840 portrait
/// when framed) from the original source video at `time_sec`, injects the shared Apple `asset_id`,
/// and updates both the standalone image and the copy inside the `.pvt` bundle.
pub fn write_high_res_cover(
    source_video_path: &str,
    time_sec: f64,
    asset_id: &str,
    edit: Option<&ClipEdit>,
    output_image_path: &str,
    pvt_path: &str,
) -> Result<(), BridgeError> {
    let source = probe_video(source_video_path)?;
    let seek = format!("{:.4}", time_sec.max(0.0));
    let out_img = Path::new(output_image_path);

    if let Some(clip_edit) = edit {
        let canvas = livephoto_core::high_res_cover_canvas(source.width, source.height);
        let static_edit = ClipEdit { settle: 0.0, ..clip_edit.sanitized() };
        let filter = edit_filter((source.width, source.height), canvas, 30.0, 1.0, 0.5, &static_edit);
        run_command_checked(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-ss",
                &seek,
                "-i",
                source_video_path,
                "-filter_complex",
                &filter,
                "-map",
                "[out]",
                "-frames:v",
                "1",
                "-q:v",
                "1",
                output_image_path,
            ],
            "frame_failed",
        )?;
    } else {
        run_command_checked(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-ss",
                &seek,
                "-i",
                source_video_path,
                "-frames:v",
                "1",
                "-q:v",
                "1",
                output_image_path,
            ],
            "frame_failed",
        )?;
    }

    exif_apple::inject_apple_content_identifier(out_img, asset_id)?;
    if let Some(name) = out_img.file_name() {
        let pvt_img = Path::new(pvt_path).join(name);
        if Path::new(pvt_path).is_dir() {
            fs::copy(out_img, pvt_img).map_err(|e| BridgeError::native("storage_failed", e))?;
        }
    }
    Ok(())
}

/// When each frame of a movie is shown, in order.
struct FrameTimes {
    shown: Vec<f64>,
    /// Includes frames that are only needed for decoding the first shown one.
    all_packets: u32,
}

impl FrameTimes {
    fn frame_length(&self) -> f64 {
        match self.shown.len() {
            0 | 1 => 1.0 / 30.0,
            n => (self.shown[n - 1] - self.shown[0]) / (n - 1) as f64,
        }
    }

    /// Measured from the frames, because a copied clip can report the length of its hidden frames too.
    fn duration(&self) -> f64 {
        self.shown.last().copied().unwrap_or(0.0) + self.frame_length()
    }

    /// The frame on screen at `time`.
    fn at(&self, time: f64) -> usize {
        self.shown.iter().rposition(|&shown| shown <= time + 0.001).unwrap_or(0)
    }
}

fn frame_times(movie_path: &str) -> Result<FrameTimes, BridgeError> {
    let stdout = run_command_checked(
        "ffprobe",
        &[
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "packet=pts_time,flags",
            "-of",
            "csv=p=0",
            movie_path,
        ],
        "write_failed",
    )?;
    parse_frame_times(&String::from_utf8_lossy(&stdout))
}

/// Reads lines such as `0.033333,K__`. A `D` marks a frame that is decoded but never shown.
fn parse_frame_times(text: &str) -> Result<FrameTimes, BridgeError> {
    let mut shown = Vec::new();
    let mut all_packets = 0;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let (time, flags) = line.trim().split_once(',').unwrap_or((line.trim(), ""));
        let Ok(time) = time.parse::<f64>() else { continue };
        all_packets += 1;
        if time > -0.001 && !flags.contains('D') {
            shown.push(time.max(0.0));
        }
    }
    if shown.is_empty() {
        return Err(BridgeError::native("write_failed", "Output movie has 0 frames"));
    }
    shown.sort_by(f64::total_cmp);
    Ok(FrameTimes { shown, all_packets })
}

/// FFmpeg reports success for a source that ends early, so compare what was written with what was asked for.
fn ensure_complete(times: &FrameTimes, wanted_sec: f64) -> Result<(), BridgeError> {
    let end = times.duration();
    if end + (3.0 * times.frame_length()).max(0.25) < wanted_sec {
        return Err(BridgeError::native(
            "read_failed",
            format!("The source ended early: {end:.2} of {wanted_sec:.2} seconds"),
        ));
    }
    Ok(())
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

pub fn import_to_macos_photos(_image_path: &str, _video_path: &str) -> Result<ImportOutcome, BridgeError> {
    Err(BridgeError::native(
        "windows_photos_unsupported",
        "Apple Photos PhotoKit is only available on macOS",
    ))
}

pub fn airdrop_live_photo(
    _image_path: &str,
    _video_path: &str,
    _pvt_path: &str,
) -> Result<ImportOutcome, BridgeError> {
    Err(BridgeError::native(
        "windows_airdrop_unsupported",
        "AirDrop is only available on macOS",
    ))
}

pub fn reveal_in_finder(path: &str) -> Result<ImportOutcome, BridgeError> {
    Command::new("explorer.exe")
        .arg(format!("/select,{path}"))
        .spawn()
        .map_err(|e| BridgeError::native("storage_failed", e))?;
    Ok(ImportOutcome {
        success: true,
        channel: "finder".to_string(),
    })
}

pub fn list_iphone_videos() -> Result<Vec<DeviceVideoItem>, BridgeError> {
    Err(BridgeError::native(
        "windows_mtp_hint",
        "Open This PC > Apple iPhone > Internal Storage > DCIM in Explorer to pick videos",
    ))
}

pub fn pull_iphone_video(_item_name: &str, _dest_dir: &str) -> Result<PulledVideo, BridgeError> {
    Err(BridgeError::native(
        "windows_mtp_hint",
        "Copy the video from Apple iPhone in Windows Explorer and drop it into Studio",
    ))
}

pub fn check_permissions() -> Result<PermissionStatus, BridgeError> {
    Ok(PermissionStatus {
        photos: "not_applicable".to_string(),
        photos_ready: true,
        requires_gate: false,
    })
}

pub fn request_photos_permission() -> Result<PermissionStatus, BridgeError> {
    check_permissions()
}

pub fn open_privacy_settings() -> Result<ImportOutcome, BridgeError> {
    hidden_command("cmd")
        .args(["/C", "start", "", "ms-settings:privacy"])
        .spawn()
        .map_err(|e| BridgeError::native("internal", e))?;
    Ok(ImportOutcome {
        success: true,
        channel: "settings".to_string(),
    })
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((triple >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(triple & 0x3F) as usize] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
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
        ClipEdit { zoom, offset_x: 0.1, offset_y: -0.1, blurred_background, settle }
    }

    #[test]
    fn size_and_position_match_the_preview() {
        // 1920x1080 filling 884x1920 is 3413 wide. At half size it is 1706x960, moved 88 right and 192 up.
        for blurred in [true, false] {
            let filter = edit_filter((1920, 1080), ClipEdit::CANVAS, 30.0, 2.5, 1.8, &edit(0.5, blurred, 0.0));
            assert!(filter.contains("[fg]scale=1706:960[f]"), "{filter}");
            assert!(filter.contains("overlay=-323:288"), "{filter}");
            assert_eq!(filter.contains("gblur"), blurred);
            assert!(!filter.contains("setpts"), "no settling was asked for");
            assert!(!filter.contains("fps="), "30 fps needs no frame-rate change");
        }
        let full = edit_filter((1920, 1080), ClipEdit::CANVAS, 30.0, 2.5, 1.8, &edit(1.0, true, 0.6));
        assert!(full.contains("[fg]scale=3414:1920[f]"), "{full}");
        assert!(full.contains("setpts=") && full.contains("fps=60"), "{full}");
        // Only made smaller: the whole picture, nothing cut off.
        let smaller = edit_filter((1440, 2560), (1080, 1920), 30.0, 2.5, 1.8, &ClipEdit::UNCHANGED);
        assert!(smaller.contains("[fg]scale=1080:1920[f]") && smaller.contains("overlay=0:0"), "{smaller}");
        // Low fps (< 24) raises to 30 fps; high fps (> 60) normalizes to 60 fps.
        let boosted = edit_filter((1920, 1080), (1920, 1080), 23.976, 2.5, 1.8, &ClipEdit::UNCHANGED);
        assert!(boosted.contains(",fps=30[out]") && !boosted.contains("setpts"), "{boosted}");
        let capped = edit_filter((1080, 1920), (1080, 1920), 120.0, 2.5, 1.8, &ClipEdit::UNCHANGED);
        assert!(capped.contains(",fps=60[out]") && !capped.contains("setpts"), "{capped}");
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
    fn frames_that_are_never_shown_are_not_timed() {
        let times = parse_frame_times("-0.066667,KD_\n0.033333,__\n0.000000,___\n0.066667,___\n").unwrap();
        assert_eq!(times.shown, [0.0, 0.033333, 0.066667]);
        assert_eq!(times.all_packets, 4);
        assert_eq!(times.at(0.05), 1);
        assert!(parse_frame_times("").is_err());
    }

    /// Needs FFmpeg and a clip, so it skips itself without them.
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

        for passthrough in [true, false] {
            let result =
                convert_video_to_live_photo(&video, &out("plain"), 0.5, 2.5, 2.4, passthrough).unwrap();
            // Stream copy cuts on DTS, so B-frame reordering can leave a P-frame a few frames past 2.5s
            // (matching the 0.25s tolerance in macos-bridge's blackbox test).
            let tolerance = if passthrough { 0.25 } else { 0.1 };
            assert!((result.duration_sec - 2.5).abs() < tolerance, "{}s", result.duration_sec);
            assert!((result.keyframe_offset_sec - 1.9).abs() < 0.04, "{}", result.keyframe_offset_sec);
            assert!(image_thumbnail(&result.image_path, 148).unwrap().starts_with("data:image/jpeg;base64,/9j/"));
        }
        for (name, zoom, blurred, settle) in
            [("blur", 0.5, true, 0.0), ("black", 0.5, false, 0.0), ("settled", 1.2, true, 0.6)]
        {
            let movie = out(&format!("{name}.mov"));
            let clip = render_wallpaper_edit(&video, &movie, 0.5, 2.5, 2.4, &edit(zoom, blurred, settle), ClipEdit::CANVAS).unwrap();
            assert!((clip.keyframe_sec - 1.9).abs() < 0.04, "{name}: cover at {}", clip.keyframe_sec);
            let result =
                convert_video_to_live_photo(&movie, &out(name), 0.0, clip.duration_sec, clip.keyframe_sec, true)
                    .unwrap();
            assert_eq!((result.width, result.height), ClipEdit::CANVAS);
            assert!((result.keyframe_offset_sec - clip.keyframe_sec).abs() < 0.002, "{name}");
        }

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
}
