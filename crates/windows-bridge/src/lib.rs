mod exif_apple;
mod quicktime_meta;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use livephoto_core::{
    ClipEdit, CollageLayout, ConversionResult, DeviceVideoItem, EditedClip, ImportOutcome,
    analyze_motion, FrameChange, MotionAnalysis, MotionCurve, PanelFraming, PermissionStatus, PulledVideo, VideoMetadata,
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

/// Filters that make an HDR video fit for ordinary colours, nothing for others. Without them the colours look washed out.
/// The curves were measured from macOS on 16 grey steps (28 December 2026): HLG light goes to the power of 0.402; PQ light
/// is a share of 205 nits with softer highlights, to the power of 0.51. FFmpeg has no such curves, so the light is stored
/// with gamma 2.2 in 16 bits and a table does the rest.
fn to_sdr(path: &str) -> String {
    match color_transfer(path).as_deref() {
        Some("arib-std-b67") => sdr_filter(1000, "pow(val/maxval,0.8844)"),
        Some("smpte2084") => {
            let light = "pow(val/maxval,2.2)*10000/205";
            sdr_filter(10_000, &format!("pow(if(lt({light},0.4),{light},1-0.6*exp((0.4-{light})/0.6)),0.51)"))
        }
        _ => String::new(),
    }
}

fn sdr_filter(brightest: u32, curve: &str) -> String {
    format!(
        "zscale=t=linear:npl={brightest},format=gbrpf32le,zscale=p=bt709:t=bt470m,format=gbrp16le,\
         lutrgb=r='maxval*{curve}':g='maxval*{curve}':b='maxval*{curve}',\
         setparams=color_trc=bt709,zscale=m=bt709:r=limited,format=yuv420p,"
    )
}

fn color_transfer(path: &str) -> Option<String> {
    let args = ["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=color_transfer", "-of", "default=nk=1:nw=1", path];
    let found = run_command_checked("ffprobe", &args, "probe_failed").ok()?;
    Some(String::from_utf8_lossy(&found).lines().next()?.trim().to_string())
}

/// [`to_sdr`] for the preview. The last answer is kept, because scrubbing asks for many frames of one video.
fn preview_to_sdr(path: &str) -> String {
    static LAST: Mutex<Option<(String, String)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match last.as_ref() {
        Some((known, filter)) if known == path => filter.clone(),
        _ => {
            let filter = to_sdr(path);
            *last = Some((path.to_string(), filter.clone()));
            filter
        }
    }
}

pub fn extract_frame_preview(
    path: &str,
    time_sec: f64,
    max_width: u32,
) -> Result<FramePreview, BridgeError> {
    let t = format!("{:.3}", time_sec.max(0.0));
    let scale = if max_width > 0 {
        format!("{}scale='min({max_width},iw)':-2", preview_to_sdr(path))
    } else {
        format!("{}null", preview_to_sdr(path))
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

/// Reads exact rational displayed frame presentation times (`pts * time_base`) and total packet count.
pub fn probe_frame_times(movie_path: &str) -> Result<(Vec<f64>, u32), BridgeError> {
    let times = frame_times(movie_path)?;
    Ok((times.shown, times.all_packets))
}

/// Scans the selected clip window at low resolution (80x45 grayscale) to measure frozen frames
/// and abrupt scene-cut spikes that cause iOS Lock Screen FRC settling to fail.
pub fn analyze_clip_motion(
    video_path: &str,
    start_sec: f64,
    duration_sec: f64,
) -> Result<MotionAnalysis, BridgeError> {
    Ok(measure_motion(video_path, start_sec, duration_sec)?.0)
}

/// Times, from the start of the clip, of frames that only repeat the one before. Leaving them out and
/// spacing the others evenly makes the motion smoother.
pub fn find_repeated_frames(video_path: &str, start_sec: f64, duration_sec: f64) -> Result<Vec<f64>, BridgeError> {
    let (_, repeated, times) = measure_motion(video_path, start_sec, duration_sec)?;
    Ok(repeated.into_iter().filter_map(|frame| times.get(frame).copied()).collect())
}

/// When the source frames of a clip are shown, from its start. FFmpeg seeks to the same rounded start.
fn clip_times(video_path: &str, start_sec: f64, duration_sec: f64) -> Result<Vec<f64>, BridgeError> {
    let start = (start_sec.max(0.0) * 1000.0).round() / 1000.0;
    let shown = frame_times(video_path)?.shown;
    Ok(shown.into_iter().map(|time| time - start).filter(|time| (-0.0005..duration_sec - 0.0005).contains(time)).collect())
}

/// The judged motion, the frames that repeat the one before, and when every frame is shown.
fn measure_motion(
    video_path: &str,
    start_sec: f64,
    duration_sec: f64,
) -> Result<(MotionAnalysis, Vec<usize>, Vec<f64>), BridgeError> {
    if !Path::new(video_path).exists() {
        return Err(BridgeError::native("file_missing", video_path));
    }
    let duration = duration_sec.clamp(0.2, 6.0);
    let start_str = format!("{:.3}", start_sec.max(0.0));
    let dur_str = format!("{duration:.3}");
    let raw = run_command_checked(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-ss",
            &start_str,
            "-i",
            video_path,
            "-t",
            &dur_str,
            "-vf",
            "scale=80:45:flags=area,format=gray",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-",
        ],
        "frame_failed",
    )?;
    let changes = frame_changes(&raw, 80 * 45);
    let times = clip_times(video_path, start_sec, duration)?;
    let shown_for = times.last().zip(times.first()).map_or(0.0, |(last, first)| last - first);
    let (mut analysis, mut repeated) = analyze_motion(&changes, changes.len() as f64 / shown_for.max(0.001));
    // Frames are left out by their number, so both lists must describe the same frames.
    if times.len() != changes.len() + 1 {
        analysis.smoothed = None;
        repeated.clear();
    }
    Ok((analysis, repeated, times))
}

/// Compares each 80x45 grayscale frame with the one before it.
fn frame_changes(raw_gray: &[u8], frame_bytes: usize) -> Vec<FrameChange> {
    let frames: Vec<&[u8]> = raw_gray.chunks_exact(frame_bytes.max(1)).collect();
    frames
        .windows(2)
        .map(|pair| {
            let moved = || pair[0].iter().zip(pair[1]).map(|(&a, &b)| a.abs_diff(b));
            FrameChange {
                mean: moved().map(u64::from).sum::<u64>() as f64 / frame_bytes.max(1) as f64,
                peak: f64::from(moved().max().unwrap_or(0)),
            }
        })
        .collect()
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
    let movie_str = movie_path.to_str().unwrap_or_default();

    let mut mode = if use_passthrough {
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
                "-g",
                "30",
                "-tag:v",
                "hvc1",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-map_metadata",
                "-1",
                "-movflags",
                "+use_metadata_tags",
                movie_str,
            ],
            "write_failed",
        )?;
        "hevc"
    };

    // 2. Reopen the movie and measure what was really written.
    let mut times = frame_times(movie_str)?;
    // When trimming from a non-zero start time with `-c copy`, FFmpeg must copy discarded
    // pre-roll packets from the previous IDR keyframe (often 30-150 negative-PTS frames with
    // zero keyframes inside the visible window). iOS Lock Screen Live Wallpapers reject movies
    // whose visible window lacks a clean starting keyframe, so re-encode cleanly when mid-GOP
    // passthrough is impossible.
    if mode == "passthrough"
        && start_sec > 0.05
        && times.all_packets > times.shown.len() as u32 + 4
    {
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
                "-g",
                "30",
                "-tag:v",
                "hvc1",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-map_metadata",
                "-1",
                "-movflags",
                "+use_metadata_tags",
                movie_str,
            ],
            "write_failed",
        )?;
        mode = "hevc";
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
    repair: Option<&Repair>,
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
    let timing = if edit.changes_speed() {
        format!(",{},{}", settle_filter(duration, cover, edit.settle, edit.motion_curve), blended(60))
    } else if let Some(target_fps) = livephoto_core::lock_screen_fps(source_fps + if repair.is_some() { 0.5 } else { 0.0 }) {
        let rate = target_fps.round() as u32;
        // Filling up a slow video by repeating frames would stutter, so frames in between are mixed.
        if target_fps > source_fps { format!(",{}", blended(rate)) } else { format!(",fps={rate}") }
    } else if let Some(repair) = repair {
        format!(",fps={:.6}", repair.fps)
    } else {
        String::new()
    };
    format!(
        "[0:v]{}format=yuv420p,split=2[bg][fg];\
         [bg]scale={cw}:{ch}:force_original_aspect_ratio=increase,crop={cw}:{ch},{background}[b];\
         [fg]scale={front_w}:{front_h}[f];\
         [b][f]overlay={x}:{y},setsar=1{timing}[out]",
        repair.map(|repair| format!("{},", repair.filter)).unwrap_or_default(),
    )
}

/// Raises the frame rate by mixing neighbouring frames. A moment close to a real frame shows that frame.
fn blended(rate: u32) -> String {
    format!("framerate=fps={rate}:scene=100")
}

/// Repeated frames taken out of a clip and the others spaced evenly.
struct Repair {
    filter: String,
    fps: f64,
    /// When the main frame is shown afterwards.
    cover: f64,
}

impl Repair {
    /// `None` when nothing is left out.
    /// `loops` is for a video that starts again: its frame numbers go on counting.
    fn new(times: &[f64], repeated: &[f64], wanted_cover: f64, length: f64, loops: bool) -> Option<Self> {
        let number = if loops { format!("mod(n,{})", times.len()) } else { "n".to_string() };
        let left_out = |time: &f64| repeated.iter().any(|repeat| (repeat - time).abs() < 0.001);
        let numbers: Vec<String> =
            (0..times.len()).filter(|&frame| left_out(&times[frame])).map(|frame| format!("eq({number},{frame})")).collect();
        let kept: Vec<f64> = times.iter().copied().filter(|time| !left_out(time)).collect();
        if numbers.is_empty() || kept.is_empty() {
            return None;
        }
        let main = kept.iter().rposition(|&time| time <= wanted_cover + 0.001).unwrap_or(0);
        let step = length / kept.len() as f64;
        Some(Self {
            filter: format!("select='not({})',setpts='N*{step:.9}/TB'", numbers.join("+")),
            fps: 1.0 / step,
            cover: main as f64 * step,
        })
    }
}

/// `MotionCurve::source_time` maps output time to source time. FFmpeg needs the opposite: when to show each source frame.
fn settle_filter(duration: f64, cover: f64, strength: f64, curve: MotionCurve) -> String {
    let rest = (duration - cover).max(0.001);
    let after = format!(
        "{cover:.6}+{rest:.6}*({})",
        time_share(curve.after_cover(), strength, &format!("max(0,T-{cover:.6})/{rest:.6}"))
    );
    if cover < 0.001 {
        return format!("setpts='({after})/TB'");
    }
    let before = format!("{cover:.6}*({})", time_share(curve, strength, &format!("T/{cover:.6}")));
    format!("setpts='if(lt(T,{cover:.6}),{before},{after})/TB'")
}

/// `MotionCurve::progress` turned round, as an FFmpeg expression: the share of the time for `share` of the way.
fn time_share(curve: MotionCurve, k: f64, share: &str) -> String {
    let (fast, slow) = (1.0 + k, 1.0 - k);
    match curve {
        MotionCurve::EaseOut => {
            format!("({fast:.6}-sqrt(max(0,{fast:.6}*{fast:.6}-4*{k:.6}*({share}))))/(2*{k:.6})")
        }
        MotionCurve::EaseIn => format!("(sqrt({slow:.6}*{slow:.6}+4*{k:.6}*({share}))-{slow:.6})/(2*{k:.6})"),
        MotionCurve::EaseInOut => format!(
            "if(lt({share},0.5),({})/2,0.5+({})/2)",
            time_share(MotionCurve::EaseIn, k, &format!("2*({share})")),
            time_share(MotionCurve::EaseOut, k, &format!("2*({share})-1")),
        ),
    }
}

/// Places one video in its collage panel. The movement stops at the edge of the picture, so the crop always
/// lies inside it. A positive offset moves the picture right and down, which moves the crop left and up.
fn panel_filter((pw, ph): (u32, u32), framing: PanelFraming) -> String {
    let PanelFraming { zoom, offset_x, offset_y } = framing;
    let zoomed = |side: u32| ((f64::from(side) * zoom / 2.0).round() as u32 * 2).max(2);
    let (dx, dy) = (offset_x * f64::from(pw), offset_y * f64::from(ph));
    // Smaller than the panel: black around it first.
    let pad = if zoom < 1.0 {
        format!(
            "pad=w='max(iw,{pw})':h='max(ih,{ph})':x='clip((ow-iw)/2+({dx:.2}),0,ow-iw)':y='clip((oh-ih)/2+({dy:.2}),0,oh-ih)':color=black,"
        )
    } else {
        String::new()
    };
    format!(
        "scale={}:{}:force_original_aspect_ratio=increase,{pad}\
         crop={pw}:{ph}:x='clip((iw-ow)/2-({dx:.2}),0,iw-ow)':y='clip((ih-oh)/2-({dy:.2}),0,ih-oh)'",
        zoomed(pw),
        zoomed(ph),
    )
}

/// Builds an FFmpeg `filter_complex` string that puts 2 or 3 videos one above the other or side by side
/// in an iPhone Lock Screen collage (`cw × ch`, black dividers), each with its own size and position.
/// The same panels as `collagePanels` in WallpaperEdit.swift.
fn collage_filter(
    (cw, ch): (u32, u32),
    panel_count: usize,
    source_fps: f64,
    duration: f64,
    cover: f64,
    edit: &ClipEdit,
    repairs: &[Option<Repair>],
) -> String {
    // The videos have different frame times once repeats are left out, so they meet at 60 fps.
    let meets = repairs.iter().any(Option::is_some);
    let n = panel_count.clamp(2, 3) as u32;
    let columns = edit.collage_layout == CollageLayout::Columns;
    // Even sizes everywhere, because YUV420p needs them.
    let (side, bar) = if columns { (cw, 0.008) } else { (ch, 0.00625) };
    let gap = (((f64::from(side) * bar).round() as u32) / 2 * 2).max(4);
    let usable = side.saturating_sub(gap * (n - 1));
    let base = (usable / n) & !1;
    let last = usable.saturating_sub(base * (n - 1)) & !1;

    let mut parts = Vec::new();
    let mut stack_inputs = String::new();
    for i in 0..n {
        let length = if i + 1 == n { last } else { base };
        let (pw, ph) = if columns { (length, ch) } else { (cw, length) };
        let divider = match (i + 1 < n, columns) {
            (false, _) => String::new(),
            (true, true) => format!(",pad={}:{ph}:0:0:black", pw + gap),
            (true, false) => format!(",pad={pw}:{}:0:0:black", ph + gap),
        };
        let framing = edit.collage_panels.get(i as usize).copied().unwrap_or_default();
        let even = repairs.get(i as usize).and_then(Option::as_ref).map(|repair| format!("{},", repair.filter)).unwrap_or_default();
        let even = if meets { format!("{even}{},", blended(60)) } else { even };
        parts.push(format!("[{i}:v]{even}format=yuv420p,{},setsar=1{divider}[p{i}]", panel_filter((pw, ph), framing)));
        stack_inputs.push_str(&format!("[p{i}]"));
    }
    let stack = if columns { "hstack" } else { "vstack" };

    let timing = if edit.changes_speed() {
        format!(",{},{}", settle_filter(duration, cover, edit.settle, edit.motion_curve), blended(60))
    } else if meets {
        ",fps=60".to_string()
    } else if let Some(target_fps) = livephoto_core::lock_screen_fps(source_fps) {
        format!(",fps={}", target_fps.round() as u32)
    } else {
        ",fps=30".to_string()
    };

    parts.push(format!(
        "{stack_inputs}{stack}=inputs={n}:shortest=1,scale={cw}:{ch},setsar=1{timing}[out]"
    ));
    parts.join(";")
}

/// Renders the framing and settling choices into a movie of the given size at `output_path` using FFmpeg,
/// matching the macOS `render_wallpaper_edit` contract. Supports 2- or 3-video vertical Lock Screen
/// collages when `edit.collage_videos` is non-empty.
#[allow(clippy::too_many_arguments)]
pub fn render_wallpaper_edit(
    video_path: &str,
    output_path: &str,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    edit: &ClipEdit,
    (width, height): (u32, u32),
    repeated_frames: &[Vec<f64>],
) -> Result<EditedClip, BridgeError> {
    let source = probe_video(video_path)?;
    let start = start_sec.max(0.0);
    let length = duration_sec.min(source.duration_sec - start).max(0.5);
    let start_str = format!("{start:.3}");
    let dur_str = format!("{length:.3}");
    let sanitized = edit.sanitized();
    let wanted_cover = (keyframe_sec - start).clamp(0.0, length);
    let repair = match repeated_frames.first() {
        Some(own) if !own.is_empty() => Repair::new(&clip_times(video_path, start, length)?, own, wanted_cover, length, false),
        _ => None,
    };
    let source_fps = repair.as_ref().map_or(source.fps, |repair| repair.fps);
    // Slow down into a real frame, not a moment between two.
    let cover = repair.as_ref().map_or_else(
        || ((wanted_cover + 0.001) * source.fps).floor() / source.fps,
        |repair| repair.cover,
    );

    if !sanitized.collage_videos.is_empty() {
        for extra in &sanitized.collage_videos {
            if !Path::new(extra).is_file() {
                return Err(BridgeError::native("file_missing", extra));
            }
        }
        let panel_count = 1 + sanitized.collage_videos.len();
        let mut repairs = vec![repair];
        for (index, extra) in sanitized.collage_videos.iter().enumerate() {
            repairs.push(match repeated_frames.get(index + 1) {
                Some(own) if !own.is_empty() => {
                    let used = probe_video(extra)?.duration_sec.min(length);
                    Repair::new(&clip_times(extra, 0.0, used)?, own, 0.0, used, true)
                }
                _ => None,
            });
        }
        let mut filter = collage_filter((width, height), panel_count, source.fps, length, cover, &sanitized, &repairs);
        for (index, video) in std::iter::once(video_path).chain(sanitized.collage_videos.iter().map(String::as_str)).enumerate() {
            filter = filter.replace(&format!("[{index}:v]"), &format!("[{index}:v]{}", to_sdr(video)));
        }
        let mut args: Vec<String> = vec![
            "-y".into(),
            "-v".into(),
            "error".into(),
            "-ss".into(),
            start_str,
            "-t".into(),
            dur_str.clone(),
            "-i".into(),
            video_path.to_string(),
        ];
        for extra in &sanitized.collage_videos {
            args.push("-stream_loop".into());
            args.push("-1".into());
            args.push("-t".into());
            args.push(dur_str.clone());
            args.push("-i".into());
            args.push(extra.clone());
        }
        args.extend([
            "-filter_complex".into(),
            filter,
            "-map".into(),
            "[out]".into(),
            "-map".into(),
            "0:a?".into(),
            "-t".into(),
            dur_str,
            "-c:v".into(),
            "libx265".into(),
            "-crf".into(),
            "16".into(),
            "-g".into(),
            "30".into(),
            "-tag:v".into(),
            "hvc1".into(),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "192k".into(),
            "-map_metadata".into(),
            "-1".into(),
            output_path.to_string(),
        ]);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        run_command_checked("ffmpeg", &arg_refs, "write_failed")?;
    } else {
        let filter = edit_filter(
            (source.width, source.height),
            (width, height),
            source_fps,
            length,
            cover,
            &sanitized,
            repair.as_ref(),
        )
        .replace("[0:v]", &format!("[0:v]{}", to_sdr(video_path)));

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
                "-g",
                "30",
                "-tag:v",
                "hvc1",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-map_metadata",
                "-1",
                output_path,
            ],
            "write_failed",
        )?;
    }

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
        let filter = edit_filter((source.width, source.height), canvas, 30.0, 1.0, 0.5, &static_edit, None)
            .replace("[0:v]", &format!("[0:v]{}", to_sdr(source_video_path)));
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
                "-vf",
                &format!("{}null", to_sdr(source_video_path)),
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
            "stream=time_base:packet=pts,pts_time,flags",
            "-of",
            "json",
            movie_path,
        ],
        "write_failed",
    )?;
    parse_frame_times_json(&stdout)
}

/// Computes exact IEEE-754 presentation times from integer `packet.pts * stream.time_base`
/// rather than `ffprobe`'s 6-decimal rounded `pts_time` string. Rounding `.x666666...` up
/// by +333ns causes `still-image-time`'s `elst` to land +4 ticks past the video frame on
/// FFmpeg's 11,289,600 Hz `mvhd` timescale, making iOS `VCPSettlingEffectAnalyzer` abort
/// the final cover-still interpolation pair with `Missing settling effect video results`.
fn parse_frame_times_json(json_bytes: &[u8]) -> Result<FrameTimes, BridgeError> {
    let parsed: serde_json::Value =
        serde_json::from_slice(json_bytes).map_err(|e| BridgeError::native("write_failed", e))?;

    let (tb_num, tb_den) = parsed
        .get("streams")
        .and_then(|s| s.as_array())
        .and_then(|a| a.first())
        .and_then(|s| s.get("time_base"))
        .and_then(|v| v.as_str())
        .and_then(|tb| tb.split_once('/'))
        .and_then(|(n, d)| Some((n.parse::<f64>().ok()?, d.parse::<f64>().ok()?)))
        .filter(|(_, d)| *d > 0.0)
        .unwrap_or((1.0, 1.0));
    let has_tb = parsed
        .get("streams")
        .and_then(|s| s.as_array())
        .and_then(|a| a.first())
        .and_then(|s| s.get("time_base"))
        .and_then(|v| v.as_str())
        .is_some();

    let packets = parsed
        .get("packets")
        .and_then(|p| p.as_array())
        .ok_or_else(|| BridgeError::native("write_failed", "Output movie has no packets"))?;

    let mut shown = Vec::with_capacity(packets.len());
    let mut all_packets = 0u32;
    for pkt in packets {
        let flags = pkt.get("flags").and_then(|v| v.as_str()).unwrap_or("");
        let exact_time = if has_tb {
            pkt.get("pts").and_then(|v| v.as_i64()).map(|pts| (pts as f64) * tb_num / tb_den)
        } else {
            None
        }
        .or_else(|| {
            pkt.get("pts_time").and_then(|v| v.as_str()).and_then(|s| s.parse::<f64>().ok())
        });
        let Some(time) = exact_time else { continue };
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

/// Reads lines such as `0.033333,K__`. A `D` marks a frame that is decoded but never shown.
#[cfg(test)]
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
    use livephoto_core::CheckStatus;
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

    #[test]
    fn collage_filter_builds_exact_even_triptych_panels() {
        let f3 = collage_filter(ClipEdit::CANVAS, 3, 30.0, 2.4, 1.8, &ClipEdit::UNCHANGED, &[]);
        assert!(f3.contains("scale=884:632:force_original_aspect_ratio=increase,crop=884:632"), "{f3}");
        assert!(f3.contains("pad=884:644:0:0:black"), "{f3}");
        assert!(f3.contains("[p0][p1][p2]vstack=inputs=3:shortest=1,scale=884:1920"), "{f3}");

        let f2 = collage_filter(ClipEdit::CANVAS, 2, 30.0, 2.4, 1.8, &edit(1.0, true, 0.35), &[]);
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
        let f3 = collage_filter(ClipEdit::CANVAS, 3, 30.0, 2.4, 1.8, &columns, &[]);
        assert!(f3.contains("[1:v]format=yuv420p,scale=290:1920:force_original_aspect_ratio=increase,crop=290:1920:"), "{f3}");
        assert!(f3.contains("pad=296:1920:0:0:black"), "{f3}");
        assert!(f3.contains("crop=292:1920:"), "the last column takes the rest: {f3}");
        assert!(f3.contains("[p0][p1][p2]hstack=inputs=3:shortest=1,scale=884:1920"), "{f3}");
        assert!(!f3.contains("vstack"), "{f3}");
        let f2 = collage_filter(ClipEdit::CANVAS, 2, 30.0, 2.4, 1.8, &columns, &[]);
        assert!(f2.contains("crop=438:1920:") && f2.contains("pad=444:1920:") && f2.contains("crop=440:1920:"), "{f2}");
    }

    #[test]
    fn repeats_are_left_out_of_each_video_of_a_collage() {
        let times: Vec<f64> = (0..45).map(|frame| f64::from(frame) / 30.0).collect();
        let repair = Repair::new(&times, &[times[5], times[10], times[15]], 0.0, 1.5, true);
        let filter = collage_filter(ClipEdit::CANVAS, 2, 30.0, 2.4, 1.8, &ClipEdit::UNCHANGED, &[None, repair]);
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
            let filter = collage_filter(ClipEdit::CANVAS, panels.len(), 30.0, 2.4, 1.8, &edit, &[]);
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
                PanelFraming { zoom: 2.0, offset_x: 0.25, offset_y: -0.1 },
                PanelFraming { zoom: 0.5, ..PanelFraming::default() },
            ],
            ..ClipEdit::UNCHANGED
        };
        let filter = collage_filter(ClipEdit::CANVAS, 3, 30.0, 2.4, 1.8, &framed, &[]);
        let panels: Vec<&str> = filter.split(';').collect();
        // Moving the picture right (+) moves the crop left (-), always inside the picture.
        assert!(panels[0].contains("scale=580:3840:force_original_aspect_ratio=increase,crop=290:1920:"), "{filter}");
        assert!(panels[0].contains("x='clip((iw-ow)/2-(72.50),0,iw-ow)'"), "{filter}");
        assert!(panels[0].contains("y='clip((ih-oh)/2-(-192.00),0,ih-oh)'"), "{filter}");
        assert!(panels[1].contains("scale=146:960:") && panels[1].contains("pad=w='max(iw,290)'"), "{filter}");
        assert!(panels[2].contains("scale=292:1920:") && panels[2].contains("(iw-ow)/2-(0.00)"), "{filter}");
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
        write_high_res_cover(&source, 1.5, &made.asset_id, None, &made.image_path, &made.pvt_path).unwrap();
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
}
