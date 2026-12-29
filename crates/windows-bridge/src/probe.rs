use std::fs;
use std::path::Path;
use std::sync::Mutex;

use livephoto_core::{
    analyze_motion, FrameChange, MotionAnalysis, ScannedFrame, SourceInfo, VideoMetadata,
    SCAN_FPS, SCAN_SECONDS, SCAN_SIZE,
};
use serde_json::Value;

use crate::{base64_encode, find_tool, hidden_command, run_command_checked, BridgeError, FramePreview};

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

/// The date, place and camera the video names. Missing ones stay empty.
pub fn read_source_info(path: &str) -> Result<SourceInfo, BridgeError> {
    let stdout = run_command_checked(
        "ffprobe",
        &["-v", "quiet", "-print_format", "json", "-show_format", path],
        "read_failed",
    )?;
    let report: Value = serde_json::from_slice(&stdout).map_err(|e| BridgeError::native("read_failed", e))?;
    Ok(source_info_of(&report))
}

fn source_info_of(report: &Value) -> SourceInfo {
    let tag = |names: &[&str]| {
        names.iter().find_map(|name| Some(report["format"]["tags"].get(name)?.as_str()?.to_string()))
    };
    SourceInfo {
        created: tag(&["com.apple.quicktime.creationdate", "creation_time"]),
        location: tag(&["com.apple.quicktime.location.ISO6709", "location"]),
        make: tag(&["com.apple.quicktime.make", "com.android.manufacturer", "make"]),
        model: tag(&["com.apple.quicktime.model", "com.android.model", "model"]),
    }
}

/// Whether the pictures stored in `output` are byte for byte those of the clip in `source`.
pub fn copied_exactly(source: &str, output: &str, start_sec: f64, duration_sec: f64) -> Result<bool, BridgeError> {
    let hashes = |path: &str, range: &[&str]| {
        let mut args = vec!["-v", "error"];
        args.extend(range);
        args.extend(["-i", path, "-map", "0:v:0", "-c", "copy", "-f", "framehash", "-hash", "sha256", "-"]);
        run_command_checked("ffmpeg", &args, "read_failed").map(|out| picture_hashes(&String::from_utf8_lossy(&out)))
    };
    let (start, length) = (format!("{:.3}", start_sec.max(0.0)), format!("{:.3}", duration_sec + 1.0));
    let source = hashes(source, &["-ss", &start, "-t", &length])?;
    let output = hashes(output, &[])?;
    Ok(!output.is_empty() && source.windows(output.len()).any(|run| run == output))
}

/// The last column of FFmpeg's `framehash` list.
fn picture_hashes(list: &str) -> Vec<String> {
    list.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| Some(line.rsplit(',').next()?.trim().to_string()))
        .collect()
}

pub(crate) fn parse_ffprobe_report(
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
pub(crate) fn to_sdr(path: &str) -> String {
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
pub(crate) fn clip_times(video_path: &str, start_sec: f64, duration_sec: f64) -> Result<Vec<f64>, BridgeError> {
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

/// Looks quickly through the beginning of a video, for `livephoto_core::best_moment`.
/// An even rate gives each frame its time, so nothing else has to be read.
pub fn scan_frames(video_path: &str) -> Result<Vec<ScannedFrame>, BridgeError> {
    let (width, height) = SCAN_SIZE;
    let filter = format!("fps={SCAN_FPS},scale={width}:{height}:flags=area,format=gray");
    let seconds = SCAN_SECONDS.to_string();
    let raw = run_command_checked(
        "ffmpeg",
        &["-v", "error", "-t", &seconds, "-i", video_path, "-an", "-vf", &filter, "-f", "rawvideo", "-"],
        "read_failed",
    )?;
    let frames = scanned_frames(&raw, width, height);
    if frames.is_empty() {
        return Err(BridgeError::native("read_failed", "No frame could be read"));
    }
    Ok(frames)
}

/// Mono peak amplitude envelope across the full video duration (0..1), or empty when the source has no audio.
pub fn audio_waveform(video_path: &str, buckets: usize) -> Result<Vec<f32>, BridgeError> {
    let count = buckets.clamp(16, 360);
    let output = hidden_command(find_tool("ffmpeg"))
        .args(["-v", "error", "-i", video_path, "-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"])
        .output();
    let Ok(output) = output else {
        return Ok(Vec::new());
    };
    if !output.status.success() || output.stdout.len() < 2 {
        return Ok(Vec::new());
    }
    Ok(waveform_peaks(&output.stdout, count))
}

pub(crate) fn waveform_peaks(raw_s16le: &[u8], buckets: usize) -> Vec<f32> {
    let count = buckets.clamp(16, 360);
    let samples = raw_s16le.len() / 2;
    if samples == 0 {
        return Vec::new();
    }
    let mut peaks = vec![0.0f32; count];
    for (i, &chunk) in raw_s16le.as_chunks::<2>().0.iter().enumerate() {
        let sample = i16::from_le_bytes(chunk);
        let idx = ((i * count) / samples).min(count - 1);
        let mag = (i32::from(sample).abs() as f32) / 32768.0;
        if mag > peaks[idx] {
            peaks[idx] = mag;
        }
    }
    let max_peak = peaks.iter().copied().fold(0.0f32, f32::max);
    if max_peak > 0.001 {
        let scale = max_peak.max(0.05);
        for peak in &mut peaks {
            *peak = (*peak / scale).min(1.0);
        }
    }
    peaks
}

/// The same measures as `lp_scan_frames` in ClipAnalysis.swift.
fn scanned_frames(raw: &[u8], width: usize, height: usize) -> Vec<ScannedFrame> {
    let mut previous: Option<Vec<f64>> = None;
    raw.chunks_exact(width * height)
        .enumerate()
        .map(|(index, pixels)| {
            let at = |x: usize, y: usize| i32::from(pixels[y * width + x]);
            let mut detail = 0i64;
            for y in 1..height - 1 {
                for x in 1..width - 1 {
                    let around = at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1);
                    detail += i64::from((4 * at(x, y) - around).abs());
                }
            }
            let (columns, rows) = (width / 3, height / 3);
            let mut blocks = vec![0.0; columns * rows];
            for y in 0..rows * 3 {
                for x in 0..columns * 3 {
                    blocks[y / 3 * columns + x / 3] += f64::from(at(x, y)) / 9.0;
                }
            }
            let moved: Vec<f64> = previous
                .as_ref()
                .map(|before| before.iter().zip(&blocks).map(|(a, b): (&f64, &f64)| (a - b).abs()).collect())
                .unwrap_or_else(|| vec![0.0]);
            previous = Some(blocks);
            ScannedFrame {
                time: index as f64 / SCAN_FPS,
                mean: moved.iter().sum::<f64>() / moved.len() as f64,
                peak: moved.iter().copied().fold(0.0, f64::max),
                sharp: detail as f64 / ((width - 2) * (height - 2)) as f64,
            }
        })
        .collect()
}

/// Compares each 80x45 grayscale frame with the one before it.
pub(crate) fn frame_changes(raw_gray: &[u8], frame_bytes: usize) -> Vec<FrameChange> {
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

/// When each frame of a movie is shown, in order.
pub(crate) struct FrameTimes {
    pub(crate) shown: Vec<f64>,
    /// Includes frames that are only needed for decoding the first shown one.
    pub(crate) all_packets: u32,
}

impl FrameTimes {
    pub(crate) fn frame_length(&self) -> f64 {
        match self.shown.len() {
            0 | 1 => 1.0 / 30.0,
            n => (self.shown[n - 1] - self.shown[0]) / (n - 1) as f64,
        }
    }

    /// Measured from the frames, because a copied clip can report the length of its hidden frames too.
    pub(crate) fn duration(&self) -> f64 {
        self.shown.last().copied().unwrap_or(0.0) + self.frame_length()
    }

    /// The frame on screen at `time`.
    pub(crate) fn at(&self, time: f64) -> usize {
        self.shown.iter().rposition(|&shown| shown <= time + 0.001).unwrap_or(0)
    }
}

pub(crate) fn frame_times(movie_path: &str) -> Result<FrameTimes, BridgeError> {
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
pub(crate) fn parse_frame_times_json(json_bytes: &[u8]) -> Result<FrameTimes, BridgeError> {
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
pub(crate) fn parse_frame_times(text: &str) -> Result<FrameTimes, BridgeError> {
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
pub(crate) fn ensure_complete(times: &FrameTimes, wanted_sec: f64) -> Result<(), BridgeError> {
    let end = times.duration();
    if end + (3.0 * times.frame_length()).max(0.25) < wanted_sec {
        return Err(BridgeError::native(
            "read_failed",
            format!("The source ended early: {end:.2} of {wanted_sec:.2} seconds"),
        ));
    }
    Ok(())
}
