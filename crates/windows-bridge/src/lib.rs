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

fn run_command_checked(tool: &str, args: &[&str], err_code: &str) -> Result<Vec<u8>, BridgeError> {
    let bin = find_tool(tool);
    let output = Command::new(&bin).args(args).output().map_err(|e| {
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

    let duration_sec = report
        .pointer("/format/duration")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| {
            video_stream
                .get("duration")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<f64>().ok())
        })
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

    // 1. Extract exact keyframe cover image at maximum quality
    let kf_str = format!("{:.3}", keyframe_sec.max(0.0));
    run_command_checked(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-ss",
            &kf_str,
            "-i",
            video_path,
            "-frames:v",
            "1",
            "-q:v",
            "1",
            image_path.to_str().unwrap_or_default(),
        ],
        "frame_failed",
    )?;

    // Inject Apple MakerNote ContentIdentifier ("17") in pure Rust (zero external exiftool needed)
    exif_apple::inject_apple_content_identifier(&image_path, &asset_id)?;

    // 2. Write paired QuickTime .mov (lossless passthrough when H.264/HEVC)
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
                "-t",
                &dur_str,
                "-i",
                video_path,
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
                "-t",
                &dur_str,
                "-i",
                video_path,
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

    // 3. Reopen output movie with ffprobe to measure actual frame count & duration
    let frame_count = count_output_frames(movie_str)?;
    let out_meta = probe_video(movie_str)?;
    let expected = (out_meta.duration_sec * out_meta.fps).round() as u32;
    let dropped_frames = expected.saturating_sub(frame_count);
    let keyframe_offset = (keyframe_sec - start_sec).clamp(0.0, out_meta.duration_sec);

    // 4. Inject proven iOS 17+ Lock Screen Live Wallpaper metadata tracks into .mov
    //    (still-image-time, live-photo-still-image-transform, and per-frame live-photo-info)
    quicktime_meta::inject_lock_screen_metadata(
        &movie_path,
        &asset_id,
        (out_meta.width, out_meta.height),
        out_meta.duration_sec,
        out_meta.fps,
        frame_count,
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
        duration_sec: out_meta.duration_sec,
        keyframe_offset_sec: keyframe_offset,
        width: out_meta.width,
        height: out_meta.height,
        fps: out_meta.fps,
        frame_count,
        dropped_frames,
    })
}

/// Renders the framing and settling choices into a phone-shaped movie at `output_path` using FFmpeg,
/// matching the macOS `render_wallpaper_edit` contract.
pub fn render_wallpaper_edit(
    video_path: &str,
    output_path: &str,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    edit: &ClipEdit,
) -> Result<EditedClip, BridgeError> {
    let edit = edit.sanitized();
    let (cw, ch) = ClipEdit::CANVAS;
    let start_str = format!("{:.3}", start_sec.max(0.0));
    let dur = duration_sec.max(0.5);
    let dur_str = format!("{dur:.3}");
    let zoom = edit.zoom;
    let ox = edit.offset_x;
    let oy = edit.offset_y;

    let filter = if edit.blurred_background {
        format!(
            "[0:v]split=2[bg][fg];\
             [bg]scale={cw}:{ch}:force_original_aspect_ratio=increase,crop={cw}:{ch},gblur=sigma=28[b];\
             [fg]scale=iw*{zoom}:ih*{zoom},scale={cw}:{ch}:force_original_aspect_ratio=decrease[f];\
             [b][f]overlay=(W-w)/2+({ox}*W*0.5):(H-h)/2+({oy}*H*0.5)[out]"
        )
    } else {
        format!(
            "[0:v]scale={cw}:{ch}:force_original_aspect_ratio=increase,\
             scale=iw*{zoom}:ih*{zoom},\
             crop={cw}:{ch}:(iw-{cw})/2+({ox}*(iw-{cw})/2):(ih-{ch})/2+({oy}*(ih-{ch})/2)[out]"
        )
    };

    run_command_checked(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-ss",
            &start_str,
            "-t",
            &dur_str,
            "-i",
            video_path,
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

    let out_meta = probe_video(output_path)?;
    let kf_offset = (keyframe_sec - start_sec).clamp(0.0, out_meta.duration_sec);
    Ok(EditedClip {
        video_path: output_path.to_string(),
        duration_sec: out_meta.duration_sec,
        keyframe_sec: kf_offset,
    })
}

fn count_output_frames(movie_path: &str) -> Result<u32, BridgeError> {
    let stdout = run_command_checked(
        "ffprobe",
        &[
            "-v",
            "error",
            "-count_packets",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=nb_read_packets",
            "-of",
            "csv=p=0",
            movie_path,
        ],
        "write_failed",
    )?;
    let text = String::from_utf8_lossy(&stdout).trim().to_string();
    let count = text
        .parse::<u32>()
        .map_err(|e| BridgeError::native("write_failed", format!("Could not count output frames: {e}")))?;
    if count == 0 {
        return Err(BridgeError::native("write_failed", "Output movie has 0 frames"));
    }
    Ok(count)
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
    Command::new("cmd")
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
}
