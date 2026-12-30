//! Whether the Lock Screen will move a clip. The apps only word the answers.

use std::path::Path;

use livephoto_core::{Adaptation, CheckStatus, ExportChoices, MotionAnalysis, Verdict, VideoMetadata, WakeFit, WallpaperReadiness};

use crate::photo::PhotoFileError;
use crate::FrameMotion;

#[derive(uniffi::Record)]
pub struct VideoSize {
    pub width: i32,
    pub height: i32,
}

impl VideoSize {
    fn from((width, height): (u32, u32)) -> Self {
        Self { width: width as i32, height: height as i32 }
    }
}

/// What the platform knows about a video. The size is the one that is shown, after every turn.
#[derive(uniffi::Record)]
pub struct ClipFacts {
    pub width: i32,
    pub height: i32,
    pub fps: f64,
    pub duration_sec: f64,
    pub file_size_bytes: i64,
    /// Whether it can be copied into a Live Photo without encoding it.
    pub is_passthrough_compatible: bool,
}

impl From<ClipFacts> for VideoMetadata {
    fn from(clip: ClipFacts) -> Self {
        Self {
            path: String::new(),
            file_name: String::new(),
            file_size_bytes: clip.file_size_bytes.max(0) as u64,
            duration_sec: clip.duration_sec,
            width: clip.width.max(0) as u32,
            height: clip.height.max(0) as u32,
            fps: clip.fps,
            codec: String::new(),
            is_passthrough_compatible: clip.is_passthrough_compatible,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: false,
        }
    }
}

/// What the user chose, as far as it matters for the Lock Screen.
#[uniffi::remote(Record)]
pub struct ExportChoices {
    #[uniffi(default = false)]
    pub keep_original: bool,
    #[uniffi(default = false)]
    pub edited: bool,
    #[uniffi(default = false)]
    pub framed: bool,
    #[uniffi(default = false)]
    pub changes_speed: bool,
    pub wake_fit: WakeFit,
    pub wake_target_sec: f64,
    #[uniffi(default = false)]
    pub for_android: bool,
}

#[uniffi::remote(Enum)]
pub enum Verdict {
    Pass,
    Risk,
    Fail,
}

/// The apps have a text for every `id` and `status`.
#[derive(uniffi::Record)]
pub struct RuleCheck {
    pub id: String,
    pub status: CheckStatus,
}

#[derive(uniffi::Record)]
pub struct RuleReport {
    pub ready: bool,
    pub verdict: Verdict,
    pub score: i32,
    pub output_size: VideoSize,
    pub output_fps: f64,
    pub checks: Vec<RuleCheck>,
}

/// What an encoded copy of a video gets, so that the Lock Screen can move it. Nothing for what already fits.
#[derive(uniffi::Record)]
pub struct VideoAdaptation {
    pub size: Option<VideoSize>,
    pub fps: Option<f64>,
    pub lighter: bool,
}

impl From<Adaptation> for VideoAdaptation {
    fn from(needed: Adaptation) -> Self {
        Self { size: needed.size.map(VideoSize::from), fps: needed.fps, lighter: needed.lighter }
    }
}

/// The clip after "Fix for Lock Screen".
#[derive(uniffi::Record)]
pub struct FixedClip {
    pub start_sec: f64,
    pub duration_sec: f64,
    pub keyframe_sec: f64,
    pub adaptation: VideoAdaptation,
}

/// The part of a received video that is used.
#[derive(uniffi::Record)]
pub struct ReceivedPart {
    pub start: f64,
    pub length: f64,
    pub cover: f64,
}

#[derive(uniffi::Record)]
pub struct LockScreenLimits {
    pub ideal_min_sec: f64,
    pub ideal_max_sec: f64,
    pub max_fps: f64,
    /// A video above this is too heavy, in bits a second.
    pub max_bit_rate: f64,
    pub encoded_bit_rate: f64,
}

#[uniffi::export]
fn lock_screen_limits() -> LockScreenLimits {
    use livephoto_core::wallpaper::*;
    LockScreenLimits {
        ideal_min_sec: IDEAL_MIN_SEC,
        ideal_max_sec: IDEAL_MAX_SEC,
        max_fps: LOCK_SCREEN_MAX_FPS,
        max_bit_rate: LOCK_SCREEN_MAX_BIT_RATE,
        encoded_bit_rate: LOCK_SCREEN_ENCODED_BIT_RATE,
    }
}

/// The measured motion for the rules, which count without a sign.
fn measured(motion: &FrameMotion) -> MotionAnalysis {
    let penalty = livephoto_core::motion_penalty;
    MotionAnalysis {
        status: motion.status,
        total_frames: motion.total_frames.max(0) as u32,
        frozen_frames: motion.frozen_frames.max(0) as u32,
        jump_spikes: motion.jumps.max(0) as u32,
        smoothed: motion.smoothed.as_ref().map(|left| livephoto_core::SmoothedMotion {
            status: left.status,
            penalty: penalty(left.status),
            fps: left.fps,
        }),
        penalty: penalty(motion.status),
    }
}

/// Judges a clip as it will be written. `motion` is added once it was measured.
#[uniffi::export]
fn evaluate_clip(
    video: ClipFacts,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    choices: ExportChoices,
    motion: Option<FrameMotion>,
) -> RuleReport {
    let mut report = livephoto_core::evaluate_clip(&video.into(), start_sec, duration_sec, keyframe_sec, &choices);
    if let Some(motion) = motion {
        // A copied video keeps its repeated frames.
        report.add_motion(&measured(&motion), !choices.keep_original);
    }
    report.into()
}

/// Judges a movie that was written, from what was measured in it. `is_repaired` when its repeated frames were left out.
#[uniffi::export]
fn evaluate_finished(
    movie: ClipFacts,
    keyframe_sec: f64,
    motion: Option<FrameMotion>,
    is_repaired: bool,
    for_android: bool,
) -> RuleReport {
    let (length, choices) = (movie.duration_sec, ExportChoices { keep_original: true, for_android, ..Default::default() });
    let mut report = livephoto_core::evaluate_clip(&movie.into(), 0.0, length, keyframe_sec, &choices);
    if let Some(motion) = motion {
        report.add_motion(&measured(&motion), is_repaired);
    }
    report.into()
}

impl From<WallpaperReadiness> for RuleReport {
    fn from(report: WallpaperReadiness) -> Self {
        Self {
            ready: report.ready,
            verdict: report.verdict(),
            score: report.score.into(),
            output_size: VideoSize::from((report.output_width, report.output_height)),
            output_fps: report.output_fps,
            checks: report.checks.into_iter().map(|check| RuleCheck { id: check.id, status: check.status }).collect(),
        }
    }
}

#[uniffi::export]
fn fix_for_lock_screen(
    video: ClipFacts,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    choices: ExportChoices,
) -> FixedClip {
    let fix = livephoto_core::fix_for_lock_screen(&video.into(), start_sec, duration_sec, keyframe_sec, &choices);
    FixedClip {
        start_sec: fix.start_sec,
        duration_sec: fix.duration_sec,
        keyframe_sec: fix.keyframe_sec,
        adaptation: fix.adaptation.into(),
    }
}

/// What has to change before the Lock Screen can move this video.
#[uniffi::export]
fn needed_adaptation(video: ClipFacts) -> VideoAdaptation {
    Adaptation::of(&video.into()).into()
}

/// The size a changed clip of a small video gets, or nothing when the video is large enough.
#[uniffi::export]
fn enlarged_size(width: i32, height: i32) -> Option<VideoSize> {
    livephoto_core::enlarged_size(width.max(0) as u32, height.max(0) as u32).map(VideoSize::from)
}

/// The part of a received video that the Lock Screen can play.
#[uniffi::export]
fn received_clip(total: f64, cover: f64, fps: f64) -> ReceivedPart {
    let clip = livephoto_core::received_clip(total, cover, fps);
    ReceivedPart { start: clip.start, length: clip.length, cover: clip.cover }
}

/// One check of a finished Live Photo. `measured` and `expected` are technical and in English.
#[derive(uniffi::Record)]
pub struct AuditFlag {
    pub id: String,
    pub name: String,
    /// The name comes from Apple's own analyzer.
    pub is_apple: bool,
    pub status: CheckStatus,
    pub measured: String,
    pub expected: String,
}

/// What was found in the two files of a finished Live Photo.
#[derive(uniffi::Record)]
pub struct LiveAudit {
    pub verdict: Verdict,
    pub score: i32,
    pub still_sec: Option<f64>,
    pub lead_in_frames: Option<i32>,
    pub has_lock_screen_data: bool,
    pub flags: Vec<AuditFlag>,
}

/// Reads the movie's tables and the photo, and judges them with what the platform measured: the clip, the times of its
/// shown frames and its motion. An empty `photo_path` means that there is no photo.
#[uniffi::export]
fn audit_live_photo(
    movie_path: String,
    photo_path: String,
    movie: ClipFacts,
    frame_times: Vec<f64>,
    motion: Option<FrameMotion>,
) -> Result<LiveAudit, PhotoFileError> {
    let packets = frame_times.len() as u32;
    let motion = motion.as_ref().map(measured);
    let photo = Some(Path::new(&photo_path)).filter(|path| !path.as_os_str().is_empty());
    let report = livephoto_core::audit_live_photo_files(
        movie_path.as_ref(), photo, movie.into(), frame_times, packets, motion)?;
    Ok(LiveAudit {
        verdict: report.verdict(),
        score: report.score.into(),
        still_sec: report.still_time_sec,
        lead_in_frames: report.pre_cover_frames.map(|frames| frames as i32),
        has_lock_screen_data: report.has_lock_screen_data,
        flags: report
            .flags
            .into_iter()
            .map(|flag| AuditFlag {
                id: flag.id,
                name: flag.flag_name,
                is_apple: flag.is_apple,
                status: flag.status,
                measured: flag.measured,
                expected: flag.expected,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_photo_path_means_no_photo() {
        let movie = std::env::temp_dir().join(format!("lp-no-photo-{}.mov", std::process::id()));
        std::fs::write(&movie, b"\0\0\0\x08free").unwrap();
        let facts = || ClipFacts {
            width: 1080, height: 1920, fps: 30.0, duration_sec: 2.0, file_size_bytes: 8, is_passthrough_compatible: true,
        };
        let times: Vec<f64> = (0..60).map(|frame| f64::from(frame) / 30.0).collect();
        let path = movie.to_string_lossy().into_owned();
        let found = audit_live_photo(path, String::new(), facts(), times.clone(), None).unwrap();
        let wanted =
            livephoto_core::audit_live_photo_files(&movie, None, facts().into(), times, 60, None).unwrap();
        std::fs::remove_file(&movie).unwrap();
        let found: Vec<_> = found.flags.iter().map(|flag| (&flag.id, flag.status, &flag.measured)).collect();
        let wanted: Vec<_> = wanted.flags.iter().map(|flag| (&flag.id, flag.status, &flag.measured)).collect();
        assert_eq!(found, wanted);
    }
}
