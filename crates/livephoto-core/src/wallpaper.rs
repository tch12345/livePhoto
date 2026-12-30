use crate::models::{
    CheckStatus, ClipEdit, FrameChange, MotionAnalysis, SmoothedMotion, VideoMetadata, WakeFit, WallpaperCheckItem,
    WallpaperReadiness,
};
use crate::timing::ClipTiming;

/// The longest side Apple's frame interpolation accepts. A longer one is refused with "does not support
/// resolution >= 4K". Measured with the iPhone's own code (iPhone 17 Pro Max, iOS 27.3.1, 28 December 2026).
const LOCK_SCREEN_MAX_SIDE: u32 = 2208;
/// The greatest height for a picture narrower than 3:4. Taller ones are accepted, but then nearly always fail
/// Apple's motion check (`settlingEffectFRCGatingFailure`): 38 of 44 test clips. See `3-traps.md`.
const LOCK_SCREEN_MAX_TALL_HEIGHT: u32 = 1920;

/// The longest side the Lock Screen can move for a picture of this shape.
pub fn lock_screen_max_side(width: u32, height: u32) -> u32 {
    if u64::from(width) * 4 < u64::from(height) * 3 {
        LOCK_SCREEN_MAX_TALL_HEIGHT
    } else {
        LOCK_SCREEN_MAX_SIDE
    }
}

/// The length a Lock Screen clip should have.
pub const IDEAL_MIN_SEC: f64 = 1.5;
pub const IDEAL_MAX_SEC: f64 = 3.0;

pub fn is_ideal_length(seconds: f64) -> bool {
    (IDEAL_MIN_SEC - ROUNDING..=IDEAL_MAX_SEC + ROUNDING).contains(&seconds)
}

const LOCK_SCREEN_MIN_FPS: f64 = 24.0;
/// How many frames before the cover are enough for the motion of the Lock Screen: 14, and one may be rounded away.
pub(crate) const ENOUGH_LEAD_IN: f64 = 13.5;
/// Times from a page or a slider are rounded.
const ROUNDING: f64 = 0.001;
/// How far a frame rate may lie outside the range: a short clip can hold one frame more or less.
const FPS_MARGIN: f64 = 0.5;
pub const LOCK_SCREEN_MAX_FPS: f64 = 60.0;
const LOCK_SCREEN_TARGET_FPS: f64 = 30.0;

/// iOS makes a movie of 2.27 s from every Lock Screen clip and refuses to load one above 10 MB (10,485,760 bytes), which
/// is 37 Mbit/s. That movie gets the data rate of the clip. Measured on an iPhone 17 Pro Max, 29 December 2026:
/// 25 Mbit/s became 7 MB and moved, 43 became more than 10 MB and showed "Motion Not Available".
pub const LOCK_SCREEN_MAX_BIT_RATE: f64 = 32_000_000.0;
/// What a clip is encoded with, so that an encoder may go over it. The Swift and FFmpeg renderers copy it.
pub const LOCK_SCREEN_ENCODED_BIT_RATE: f64 = 24_000_000.0;

/// Whether iOS would refuse the movie it makes from this video. A video that does not tell its size is
/// not blamed, nor one in a format that is always encoded.
pub fn is_too_heavy(meta: &VideoMetadata) -> bool {
    meta.is_passthrough_compatible
        && meta.duration_sec > 0.0
        && meta.file_size_bytes as f64 * 8.0 / meta.duration_sec > LOCK_SCREEN_MAX_BIT_RATE
}

/// Below this, no part of the picture moved: what is left is compression noise. Calm but real movement
/// changes some block by 2 or more.
const STILL_PEAK: f64 = 1.5;

/// Judges the change between neighbouring frames. Long freezes and hard cuts are what Lock Screen motion
/// handles badly. An empty list means that there were not two frames to compare.
fn classify_motion(changes: &[FrameChange]) -> MotionAnalysis {
    const FROZEN: f64 = 0.15;
    if changes.is_empty() {
        return MotionAnalysis {
            status: CheckStatus::Fail, total_frames: 1, frozen_frames: 0, jump_spikes: 0, smoothed: None, penalty: 0,
        };
    }
    let (mut frozen, mut run, mut longest_run) = (0u32, 0u32, 0u32);
    for change in changes {
        run = if change.mean < FROZEN && change.peak < STILL_PEAK { run + 1 } else { 0 };
        frozen += u32::from(run > 0);
        longest_run = longest_run.max(run);
    }
    let mut sorted: Vec<f64> = changes.iter().map(|change| change.mean).collect();
    sorted.sort_by(f64::total_cmp);
    let cut = (sorted[sorted.len() / 2] * 4.5).max(8.0);
    let jumps = changes.iter().filter(|change| change.mean > cut).count() as u32;
    let frozen_share = f64::from(frozen) / changes.len() as f64;
    let status = if frozen_share > 0.35 || jumps >= 2 || longest_run >= 12 {
        CheckStatus::Fail
    } else if frozen_share > 0.12 || jumps >= 1 || longest_run >= 6 {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };
    MotionAnalysis {
        status,
        total_frames: changes.len() as u32 + 1,
        frozen_frames: frozen,
        jump_spikes: jumps,
        smoothed: None,
        penalty: 0,
    }
}

/// Frames that only repeat the one before, as when 24 or 54 pictures a second are stored as 60. Each is
/// far more alike than its neighbours are. A longer still moment belongs to the video and is kept.
fn repeated_frames(changes: &[FrameChange]) -> Vec<usize> {
    const NEIGHBOURS: usize = 8;
    const LONGEST_RUN: usize = 5;
    const FEWEST: usize = 3;
    /// Film grain and compression differ a little even between two copies of a picture.
    const COPY_PEAK: f64 = 2.5;
    /// Even spacing may move a picture by this share of the clip at most (0.1 s in 2.5 s).
    const MOST_SHIFT: f64 = 0.04;

    let usual = |values: &mut Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values[values.len() * 85 / 100]
    };
    let repeats = |index: usize| {
        // The same number of neighbours at the ends of the clip as in the middle.
        let from = index.saturating_sub(NEIGHBOURS).min(changes.len().saturating_sub(2 * NEIGHBOURS + 1));
        let near = &changes[from..(from + 2 * NEIGHBOURS + 1).min(changes.len())];
        let mean = usual(&mut near.iter().map(|change| change.mean).collect());
        let peak = usual(&mut near.iter().map(|change| change.peak).collect());
        let change = changes[index];
        change.peak < COPY_PEAK && change.mean < mean * 0.45 && change.peak < peak * 0.35
    };
    let alike: Vec<bool> = (0..changes.len()).map(repeats).collect();
    let mut found = Vec::new();
    let mut index = 0;
    while index < alike.len() {
        let run = alike[index..].iter().take_while(|&&same| same).count();
        if run <= LONGEST_RUN {
            // changes[i] compares frame i + 1 with frame i.
            found.extend(index + 1..index + 1 + run);
        }
        index += run + 1;
    }

    let total = changes.len() + 1;
    let kept = (0..total).filter(|frame| found.binary_search(frame).is_err());
    let kept_count = (total - found.len()) as f64;
    let shift = kept
        .enumerate()
        .map(|(place, frame)| (place as f64 / kept_count - frame as f64 / total as f64).abs())
        .fold(0.0, f64::max);
    if found.len() < FEWEST || shift > MOST_SHIFT { Vec::new() } else { found }
}

/// Judges a clip shown at `fps`, and lists the frames that can be left out to make it smoother.
pub fn analyze_motion(changes: &[FrameChange], fps: f64) -> (MotionAnalysis, Vec<usize>) {
    /// A picture held twice this often is visible as a regular stutter.
    const STUTTER: f64 = 0.05;
    let mut analysis = classify_motion(changes);
    let repeated = repeated_frames(changes);
    if !repeated.is_empty() {
        analysis.frozen_frames = analysis.frozen_frames.max(repeated.len() as u32);
        if analysis.status == CheckStatus::Pass && repeated.len() as f64 > changes.len() as f64 * STUTTER {
            analysis.status = CheckStatus::Warn;
        }
        let real: Vec<FrameChange> = changes
            .iter()
            .enumerate()
            .filter(|(index, _)| repeated.binary_search(&(index + 1)).is_err())
            .map(|(_, change)| *change)
            .collect();
        let rate = fps * (real.len() + 1) as f64 / (changes.len() + 1) as f64;
        let status = classify_motion(&real).status;
        analysis.smoothed = Some(SmoothedMotion {
            status,
            penalty: motion_penalty(status),
            fps: if rate < LOCK_SCREEN_MIN_FPS - FPS_MARGIN { LOCK_SCREEN_TARGET_FPS } else { rate.min(LOCK_SCREEN_MAX_FPS) },
        });
    }
    analysis.penalty = motion_penalty(analysis.status);
    (analysis, repeated)
}

/// What uneven motion takes off the readiness score, so that a warning never stands beside 100 points.
pub fn motion_penalty(status: CheckStatus) -> u8 {
    match status {
        CheckStatus::Pass => 0,
        CheckStatus::Warn => 15,
        CheckStatus::Fail => 40,
    }
}

/// How a finished movie's average frame rate is judged. An iPhone's own Live Photos average below 24 fps
/// (22.6 measured on an iPhone 17 Pro Max), so a low rate is a warning, not a refusal.
pub fn finished_fps_status(fps: f64) -> CheckStatus {
    if !fps.is_finite() || fps > LOCK_SCREEN_MAX_FPS + 0.5 {
        CheckStatus::Fail
    } else if fps < LOCK_SCREEN_MIN_FPS - FPS_MARGIN {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    }
}

/// The frame rate a clip is adjusted to for smooth Lock Screen playback, or `None` when it is
/// already within the 24–60 fps range (with a small 0.5 fps margin for VFR 60 fps recordings).
pub fn lock_screen_fps(fps: f64) -> Option<f64> {
    if !fps.is_finite() || fps < LOCK_SCREEN_MIN_FPS {
        Some(LOCK_SCREEN_TARGET_FPS)
    } else if fps > LOCK_SCREEN_MAX_FPS + 0.5 {
        Some(LOCK_SCREEN_MAX_FPS)
    } else {
        None
    }
}

/// High-resolution portrait cover canvas matching `ClipEdit::CANVAS` (884:1920), scaled up to
/// match the source video's resolution (up to 2x = 1768x3840 for 4K clips) so the still cover
/// keeps 4K sharpness while the paired `.mov` stays at a size the Lock Screen accepts.
pub fn high_res_cover_canvas(source_width: u32, source_height: u32) -> (u32, u32) {
    let source_long = f64::from(source_width.max(source_height));
    let scale = (source_long / f64::from(ClipEdit::CANVAS.1)).clamp(1.0, 2.0);
    let even = |side: u32| ((f64::from(side) * scale / 2.0).round() as u32 * 2).max(2);
    (even(ClipEdit::CANVAS.0), even(ClipEdit::CANVAS.1))
}

/// The size of the large cover of an edited clip: phone-shaped when the picture was placed there, otherwise the
/// full size of the turned video.
pub fn high_res_cover_size(edit: &ClipEdit, width: u32, height: u32) -> (u32, u32) {
    if edit.is_framed() { high_res_cover_canvas(width, height) } else { edit.turned_size(width, height) }
}

/// The size a video must shrink to before the Lock Screen can play it, or `None` when it already fits.
/// The whole picture is kept, in the same shape.
pub fn lock_screen_size(width: u32, height: u32) -> Option<(u32, u32)> {
    let long = width.max(height);
    let limit = lock_screen_max_side(width, height);
    if long <= limit {
        return None;
    }
    let scale = f64::from(limit) / f64::from(long);
    // Video encoders need even sizes.
    let even = |side: u32| ((f64::from(side) * scale / 2.0).round() as u32 * 2).max(2);
    Some((even(width), even(height)))
}

/// Slowing into the cover that small or shaky videos start with, as `ClipEdit::settle`. Without it the Lock Screen
/// refuses most of them; see "Asking the iPhone" in `3-traps.md`.
pub const SMOOTH_STRENGTH: f64 = 0.4;

/// The enlarged size for a video that is too small for a smooth Lock Screen motion, or `None` when it is large enough.
pub fn enlarged_size(width: u32, height: u32) -> Option<(u32, u32)> {
    const SMALLEST_LONG_SIDE: u32 = 960;
    let long = width.max(height);
    if long == 0 || long >= SMALLEST_LONG_SIDE {
        return None;
    }
    let scale = f64::from(SMALLEST_LONG_SIDE) / f64::from(long);
    let even = |side: u32| ((f64::from(side) * scale / 2.0).round() as u32 * 2).max(2);
    Some((even(width), even(height)))
}

/// The size of a clip whose speed changes but whose picture does not: its own shape, within the Lock Screen's limits.
pub fn motion_size(width: u32, height: u32) -> (u32, u32) {
    lock_screen_size(width, height).or_else(|| enlarged_size(width, height)).unwrap_or((width, height))
}

/// The part of a received Android video that the Lock Screen can play. The cover stays where the sender chose it when
/// enough frames lie before it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReceivedClip {
    pub start: f64,
    pub length: f64,
    pub cover: f64,
}

pub fn received_clip(total: f64, cover: f64, fps: f64) -> ReceivedClip {
    let length = total.min(IDEAL_MAX_SEC);
    // Most of the clip plays before the cover, as in the Studio.
    let start = (cover - length * 0.75).max(0.0).min(total - length);
    let lead_in = 15.0 / fps.clamp(1.0, LOCK_SCREEN_MAX_FPS);
    ReceivedClip { start, length, cover: if cover - start >= lead_in { cover } else { start + length * 0.75 } }
}

/// Judges a clip that is written as it is. The UI words each check from its id and status (`check.*` in the locales).
pub fn evaluate_wallpaper_readiness(
    meta: &VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
) -> WallpaperReadiness {
    judge(meta, start_sec, duration_sec, keyframe_sec, false)
}

fn judge(meta: &VideoMetadata, start_sec: f64, duration_sec: f64, keyframe_sec: f64, for_android: bool) -> WallpaperReadiness {
    // A photo made on Android moves there in any size, so what stops only the iPhone is a warning.
    let (beyond_limit, limit_penalty) = if for_android { (CheckStatus::Warn, 15) } else { (CheckStatus::Fail, 50) };
    let mut checks = Vec::with_capacity(5);
    let mut score: u8 = 100;

    // 1. Duration sweet spot: iOS Lock Screen Live Wallpaper works best at 1.5s - 3.0s
    let dur_check = if (IDEAL_MIN_SEC..=IDEAL_MAX_SEC).contains(&duration_sec) {
        WallpaperCheckItem {
            id: "duration".into(),
            status: CheckStatus::Pass,
        }
    } else if (1.0..=3.5).contains(&duration_sec) {
        score = score.saturating_sub(15);
        WallpaperCheckItem {
            id: "duration".into(),
            status: CheckStatus::Warn,
        }
    } else {
        score = score.saturating_sub(40);
        WallpaperCheckItem {
            id: "duration".into(),
            status: CheckStatus::Fail,
        }
    };
    checks.push(dur_check);

    // 2. Lossless passthrough codec compatibility
    let codec_check = if meta.is_passthrough_compatible {
        WallpaperCheckItem {
            id: "codec".into(),
            status: CheckStatus::Pass,
        }
    } else {
        score = score.saturating_sub(10);
        WallpaperCheckItem {
            id: "codec".into(),
            status: CheckStatus::Warn,
        }
    };
    checks.push(codec_check);

    // 3. Frame rate & motion continuity (24–60 fps is ideal for iOS Lock Screen motion)
    let fps_check = if (LOCK_SCREEN_MIN_FPS..=LOCK_SCREEN_MAX_FPS + 0.5).contains(&meta.fps) {
        WallpaperCheckItem {
            id: "fps".into(),
            status: CheckStatus::Pass,
        }
    } else if meta.fps > LOCK_SCREEN_MAX_FPS + 0.5 {
        score = score.saturating_sub(10);
        WallpaperCheckItem {
            id: "fps".into(),
            status: CheckStatus::Warn,
        }
    } else {
        score = score.saturating_sub(25);
        WallpaperCheckItem {
            id: "fps".into(),
            status: CheckStatus::Warn,
        }
    };
    checks.push(fps_check);

    // 4. Keyframe placement inside selected clip
    let rel_kf = keyframe_sec - start_sec;
    let kf_inside = (-ROUNDING..=duration_sec + ROUNDING).contains(&rel_kf);
    let kf_check = if kf_inside {
        WallpaperCheckItem {
            id: "keyframe".into(),
            status: CheckStatus::Pass,
        }
    } else {
        score = score.saturating_sub(35);
        WallpaperCheckItem {
            id: "keyframe".into(),
            status: CheckStatus::Fail,
        }
    };
    checks.push(kf_check);

    // 4b. Apple Lock Screen FRC settling needs ~13–14 source frames before the still cover
    // so all 12 video-to-video pairs + the final video-to-still pair can interpolate.
    if kf_inside {
        let pre_frames = rel_kf.max(0.0) * meta.fps.max(1.0);
        let leadin_status = if pre_frames >= ENOUGH_LEAD_IN {
            CheckStatus::Pass
        } else if pre_frames >= 8.0 {
            score = score.saturating_sub(15);
            CheckStatus::Warn
        } else {
            score = score.saturating_sub(40);
            CheckStatus::Fail
        };
        checks.push(WallpaperCheckItem {
            id: "leadin".into(),
            status: leadin_status,
        });
    }

    // 5. Screen orientation is informational (iPhone Lock Screen is portrait, iPad Lock Screen
    // is landscape; Apple Lock Screen motion works on both without rejecting landscape clips).
    // Do NOT deduct Lock Screen readiness score for landscape orientation.
    let is_portrait = meta.height >= meta.width;
    checks.push(WallpaperCheckItem {
        id: "aspect".into(),
        status: if is_portrait { CheckStatus::Pass } else { CheckStatus::Warn },
    });

    // 6. Resolution gating (the limit depends on the shape, see `lock_screen_max_side`).
    // Always listed explicitly so the user can see every iOS Lock Screen condition at a glance.
    if lock_screen_size(meta.width, meta.height).is_some() {
        score = score.saturating_sub(limit_penalty);
        checks.push(WallpaperCheckItem { id: "size".into(), status: beyond_limit });
    } else {
        checks.push(WallpaperCheckItem { id: "size".into(), status: CheckStatus::Pass });
    }

    // 7. Data rate: the movie iOS makes from the clip must stay below 10 MB.
    let heavy = is_too_heavy(meta);
    if heavy {
        score = score.saturating_sub(limit_penalty);
    }
    checks.push(WallpaperCheckItem {
        id: "bitrate".into(),
        status: if heavy { beyond_limit } else { CheckStatus::Pass },
    });

    let has_fail = checks.iter().any(|c| c.status == CheckStatus::Fail);
    let ready = !has_fail && (score >= 70 || for_android);

    let recommended_duration_sec = meta.duration_sec.clamp(0.5, 2.5);
    let recommended_start_sec = 0.0;
    // iOS Lock Screen plays motion leading into the still photo; ~75% is a great default landing frame.
    let recommended_keyframe_sec = (recommended_start_sec + recommended_duration_sec * 0.75)
        .min(meta.duration_sec.max(0.0));

    WallpaperReadiness {
        ready,
        score,
        recommended_start_sec,
        recommended_duration_sec,
        recommended_keyframe_sec,
        output_width: meta.width,
        output_height: meta.height,
        output_fps: meta.fps,
        checks,
    }
}

/// What the user chose for an export, as far as it matters for the Lock Screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportChoices {
    /// Copy the video as it is. Not possible for a clip that was changed.
    pub keep_original: bool,
    /// The picture or its motion was changed.
    pub edited: bool,
    /// The picture was placed on the phone-shaped canvas.
    pub framed: bool,
    pub changes_speed: bool,
    pub wake_fit: WakeFit,
    pub wake_target_sec: f64,
    /// The photo is made for Android, where a copied video of any size moves.
    pub for_android: bool,
}

impl Default for ExportChoices {
    fn default() -> Self {
        Self {
            keep_original: false, edited: false, framed: false, changes_speed: false, wake_fit: WakeFit::Off,
            wake_target_sec: ClipEdit::WAKE_DURATION_SEC, for_android: false,
        }
    }
}

impl ExportChoices {
    fn timing(&self, duration: f64, cover: f64) -> ClipTiming {
        ClipTiming {
            duration, cover, curve: Default::default(), strength: 0.0, wake_fit: self.wake_fit, wake_target_sec: self.wake_target_sec,
        }
    }

    fn is_edited(&self) -> bool {
        self.edited || self.framed || self.changes_speed || self.wake_fit.is_active()
    }
}

/// What has to change before the Lock Screen can move a video. `None` and `false` for what already fits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Adaptation {
    pub size: Option<(u32, u32)>,
    pub fps: Option<f64>,
    pub lighter: bool,
}

impl Adaptation {
    pub fn of(meta: &VideoMetadata) -> Self {
        Self { size: lock_screen_size(meta.width, meta.height), fps: lock_screen_fps(meta.fps), lighter: is_too_heavy(meta) }
    }

    pub fn is_needed(&self) -> bool {
        self.size.is_some() || self.fps.is_some() || self.lighter
    }
}

/// Judges the clip as it will be written with these choices. `meta` describes the video, turned as the user turned it.
pub fn evaluate_clip(
    meta: &VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    choices: &ExportChoices,
) -> WallpaperReadiness {
    if choices.for_android && meta.fps <= 0.0 {
        // The file does not say its frame rate. It is not blamed for that, and 30 is the usual one.
        let mut report = evaluate_clip(&VideoMetadata { fps: LOCK_SCREEN_TARGET_FPS, ..meta.clone() }, start_sec, duration_sec, keyframe_sec, choices);
        report.checks.retain(|check| check.id != "fps");
        return report;
    }
    let timing = choices.timing(duration_sec, keyframe_sec - start_sec);
    let adaptation = Adaptation::of(meta);
    let even_fps = adaptation.fps.unwrap_or(meta.fps);
    let (size, fps, reason) = if choices.is_edited() {
        let size = if choices.framed { ClipEdit::CANVAS } else { motion_size(meta.width, meta.height) };
        let fps = if timing.condenses() {
            ClipEdit::WAKE_FPS
        } else if choices.changes_speed {
            LOCK_SCREEN_MAX_FPS
        } else {
            even_fps
        };
        (size, fps, "edit")
    } else if adaptation.is_needed() && !choices.keep_original {
        let reason = match adaptation {
            Adaptation { size: Some(_), .. } => "resize",
            Adaptation { fps: Some(_), .. } => "autofix",
            _ => "lighter",
        };
        (adaptation.size.unwrap_or((meta.width, meta.height)), even_fps, reason)
    } else {
        return judge(meta, start_sec, duration_sec, keyframe_sec, choices.for_android);
    };

    // The encoder keeps to `LOCK_SCREEN_ENCODED_BIT_RATE`, whatever the size of the source file is.
    let written = VideoMetadata {
        width: size.0, height: size.1, fps, is_passthrough_compatible: true, file_size_bytes: 0, ..meta.clone()
    };
    // A cover outside the clip must be reported, so it is moved only when the clip is condensed.
    let (length, keyframe) = if choices.wake_fit.is_active() {
        (timing.output_duration(), start_sec + timing.output_cover())
    } else {
        (duration_sec, keyframe_sec)
    };
    let mut report = judge(&written, start_sec, length, keyframe, choices.for_android);
    for check in report.checks.iter_mut().filter(|check| check.id == "codec") {
        check.id = reason.into();
    }
    if choices.wake_fit.is_active() {
        let speed = timing.condensed_speed();
        let status = if speed > 8.0 {
            CheckStatus::Fail
        } else if speed > 4.0 {
            CheckStatus::Warn
        } else {
            CheckStatus::Pass
        };
        report.add("condense", status);
        report.ready = report.ready && (report.score >= 70 || choices.for_android);
    }
    report
}

/// The clip after "Fix for Lock Screen". What already fits stays as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipFix {
    pub start_sec: f64,
    pub duration_sec: f64,
    pub keyframe_sec: f64,
    /// What an encoded copy of the video gets. Nothing for a clip that is encoded anyway because it was changed.
    pub adaptation: Adaptation,
}

pub fn fix_for_lock_screen(
    meta: &VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    choices: &ExportChoices,
) -> ClipFix {
    /// A smaller change is not worth showing.
    const VISIBLE: f64 = 0.05;
    let choices = ExportChoices { keep_original: false, ..*choices };
    let total = meta.duration_sec.max(0.1);
    let fits = (IDEAL_MIN_SEC..=IDEAL_MAX_SEC).contains(&choices.timing(duration_sec, 0.0).output_duration());
    let wanted = total.min(2.5);
    let duration = if fits || (wanted - duration_sec).abs() < VISIBLE { duration_sec } else { wanted };
    let start = start_sec.clamp(0.0, (total - duration).max(0.0));

    let report = evaluate_clip(meta, start, duration, keyframe_sec, &choices);
    let is_good = |id: &str| report.checks.iter().any(|check| check.id == id && check.status == CheckStatus::Pass);
    let wanted = (start + duration * 0.75).min(total);
    let keyframe = if (is_good("keyframe") && is_good("leadin")) || (wanted - keyframe_sec).abs() < VISIBLE {
        keyframe_sec
    } else {
        wanted
    };
    ClipFix {
        start_sec: start,
        duration_sec: duration,
        keyframe_sec: keyframe,
        adaptation: if choices.is_edited() {
            Adaptation { size: None, fps: None, lighter: false }
        } else if choices.for_android && meta.fps <= 0.0 {
            Adaptation { fps: None, ..Adaptation::of(meta) }
        } else {
            Adaptation::of(meta)
        },
    }
}

/// The answer to "will it move?", from a [`WallpaperReadiness`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// It should move, but something is not ideal.
    Risk,
    Fail,
}

impl WallpaperReadiness {
    fn add(&mut self, id: &str, status: CheckStatus) {
        self.score = self.score.saturating_sub(motion_penalty(status));
        self.ready = self.ready && status != CheckStatus::Fail;
        self.checks.push(WallpaperCheckItem { id: id.into(), status });
    }

    /// Adds how evenly the clip moves. `is_repaired` clips are written without their repeated frames.
    pub fn add_motion(&mut self, motion: &MotionAnalysis, is_repaired: bool) {
        let smoothed = motion.smoothed.as_ref().filter(|_| is_repaired);
        self.add("motion", smoothed.map_or(motion.status, |left| left.status));
    }

    pub fn verdict(&self) -> Verdict {
        // The Lock Screen moves landscape as well, so `aspect` is only information.
        let warns = self.checks.iter().any(|check| check.status == CheckStatus::Warn && check.id != "aspect");
        match (self.ready, self.score < 85 || warns) {
            (false, _) => Verdict::Fail,
            (true, true) => Verdict::Risk,
            (true, false) => Verdict::Pass,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CollageLayout, MotionCurve, PanelFraming};

    /// A clip whose picture was placed on the screen.
    const FRAMED: ExportChoices = ExportChoices {
        keep_original: false, edited: true, framed: true, changes_speed: false, wake_fit: WakeFit::Off,
        wake_target_sec: ClipEdit::WAKE_DURATION_SEC, for_android: false,
    };

    fn condensed(meta: &VideoMetadata, duration: f64, cover: f64, wake_fit: WakeFit) -> WallpaperReadiness {
        let choices = ExportChoices { edited: true, wake_fit, wake_target_sec: 2.3, ..Default::default() };
        evaluate_clip(meta, 0.0, duration, cover, &choices)
    }

    fn unedited(meta: &VideoMetadata, start: f64, duration: f64, cover: f64, keep_original: bool) -> WallpaperReadiness {
        evaluate_clip(meta, start, duration, cover, &ExportChoices { keep_original, ..Default::default() })
    }

    fn video(width: u32, height: u32, fps: f64) -> VideoMetadata {
        VideoMetadata {
            path: String::new(), file_name: String::new(), file_size_bytes: 4_000_000, duration_sec: 10.0, width, height, fps,
            codec: "hevc".into(), is_passthrough_compatible: true, is_hdr: false, rotation_degrees: 0, has_audio: true,
        }
    }

    fn status(report: &WallpaperReadiness, id: &str) -> Option<CheckStatus> {
        report.checks.iter().find(|check| check.id == id).map(|check| check.status)
    }

    #[test]
    fn a_curve_is_judged_at_the_rate_it_is_written_with() {
        // 0.4 s are 12 pictures of the video, but 24 of the clip that is written at 60 a second.
        let meta = video(1080, 1920, 30.0);
        let choices = ExportChoices { edited: true, changes_speed: true, ..Default::default() };
        let report = evaluate_clip(&meta, 0.0, 2.5, 0.4, &choices);
        assert_eq!((report.score, report.output_fps, status(&report, "leadin")), (100, 60.0, Some(CheckStatus::Pass)));
        assert_eq!(status(&evaluate_clip(&meta, 0.0, 2.5, 0.4, &FRAMED), "leadin"), Some(CheckStatus::Warn));
        // The cover sits exactly on the end of the clip, as a slider rounds it.
        assert_eq!(status(&unedited(&meta, 0.1, 2.5, 2.6000001, true), "keyframe"), Some(CheckStatus::Pass));
    }

    #[test]
    fn a_copied_video_on_android_only_warns_about_the_iphone() {
        let android = ExportChoices { keep_original: true, for_android: true, ..Default::default() };
        let mut large = video(3840, 2160, 30.0);
        large.file_size_bytes = 100_000_000;
        let report = evaluate_clip(&large, 0.0, 2.5, 1.9, &android);
        assert_eq!((status(&report, "size"), status(&report, "bitrate")), (Some(CheckStatus::Warn), Some(CheckStatus::Warn)));
        assert_eq!((report.score, report.ready, report.verdict()), (70, true, Verdict::Risk));
        assert!(!unedited(&large, 0.0, 2.5, 1.9, true).ready, "the iPhone app must refuse the same clip");
        // Several warnings are still no refusal.
        large.fps = 15.0;
        assert_eq!(evaluate_clip(&large, 0.0, 1.2, 1.0, &android).verdict(), Verdict::Risk);
        // A file that does not say its frame rate is counted at 30 and not blamed.
        let unknown = evaluate_clip(&video(1080, 1920, 0.0), 0.0, 2.5, 1.9, &android);
        assert_eq!((unknown.score, status(&unknown, "fps"), unknown.verdict()), (100, None, Verdict::Pass));
        assert_eq!(evaluate_clip(&video(1080, 1920, 30.0), 0.0, 0.7, 0.6, &android).verdict(), Verdict::Fail);
    }

    #[test]
    fn uneven_motion_lowers_the_score_and_a_repair_counts() {
        let mut motion = MotionAnalysis {
            status: CheckStatus::Warn, total_frames: 75, frozen_frames: 12, jump_spikes: 0, penalty: 15,
            smoothed: Some(SmoothedMotion { status: CheckStatus::Pass, penalty: 0, fps: 54.0 }),
        };
        let with = |motion: &MotionAnalysis, is_repaired| {
            let mut report = unedited(&video(1080, 1920, 60.0), 0.0, 2.5, 1.9, false);
            report.add_motion(motion, is_repaired);
            (report.score, report.ready, report.verdict())
        };
        assert_eq!(with(&motion, true), (100, true, Verdict::Pass));
        assert_eq!(with(&motion, false), (85, true, Verdict::Risk));
        motion.status = CheckStatus::Fail;
        assert_eq!(with(&motion, false), (60, false, Verdict::Fail));
        assert_eq!(unedited(&video(1920, 1080, 30.0), 0.0, 2.5, 1.9, false).verdict(), Verdict::Pass, "landscape is no risk");
    }

    #[test]
    fn a_fix_changes_only_what_misses_the_rules() {
        let fix = |meta: &VideoMetadata, start, duration, cover, choices: &ExportChoices| {
            let fix = fix_for_lock_screen(meta, start, duration, cover, choices);
            let report = evaluate_clip(meta, fix.start_sec, fix.duration_sec, fix.keyframe_sec, &ExportChoices { keep_original: false, ..*choices });
            assert!(report.ready, "{report:?}");
            (fix.start_sec, fix.duration_sec, fix.keyframe_sec, fix.adaptation)
        };
        let kept = ExportChoices { keep_original: true, ..Default::default() };
        let nothing = Adaptation { size: None, fps: None, lighter: false };
        let fine = video(1080, 1920, 30.0);
        assert_eq!(fix(&fine, 1.0, 2.0, 2.6, &kept), (1.0, 2.0, 2.6, nothing));
        assert_eq!(fix(&fine, 1.0, 6.0, 2.6, &kept), (1.0, 2.5, 2.6, nothing));
        assert_eq!(fix(&fine, 9.5, 0.5, 9.6, &kept), (7.5, 2.5, 9.6, nothing), "the end of the video");
        assert_eq!(fix(&fine, 1.0, 2.0, 1.1, &kept), (1.0, 2.0, 2.5, nothing), "too few frames before the cover");
        let (.., adaptation) = fix(&video(3840, 2160, 120.0), 0.0, 2.0, 1.5, &kept);
        assert_eq!(adaptation, Adaptation { size: Some((2208, 1242)), fps: Some(60.0), lighter: false });
        // A long clip that is condensed already fits, and a framed one is encoded anyway.
        let clip = ExportChoices { edited: true, wake_fit: WakeFit::Clip, wake_target_sec: 2.3, ..Default::default() };
        assert_eq!(fix(&fine, 0.0, 6.0, 4.5, &clip), (0.0, 6.0, 4.5, nothing));
        assert_eq!(fix(&video(3840, 2160, 120.0), 0.0, 2.0, 1.5, &FRAMED).3, nothing);
    }

    #[test]
    fn ideal_hevc_clip_is_wallpaper_ready() {
        let meta = VideoMetadata {
            path: "/tmp/demo.mov".into(),
            file_name: "demo.mov".into(),
            file_size_bytes: 4_000_000,
            duration_sec: 5.0,
            width: 1080,
            height: 1920,
            fps: 60.0,
            codec: "hevc".into(),
            is_passthrough_compatible: true,
            is_hdr: true,
            rotation_degrees: 0,
            has_audio: true,
        };
        let report = evaluate_wallpaper_readiness(&meta, 0.5, 2.5, 2.2);
        assert!(report.ready);
        assert_eq!(report.score, 100);
    }

    #[test]
    fn a_video_too_heavy_for_the_lock_screen_is_encoded_again() {
        let meta = VideoMetadata {
            path: "/tmp/heavy.mov".into(),
            file_name: "heavy.mov".into(),
            file_size_bytes: 54_000_000,
            duration_sec: 10.0,
            width: 1920,
            height: 1080,
            fps: 60.0,
            codec: "hevc".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: true,
        };
        let kept = unedited(&meta, 0.0, 2.5, 1.9, true);
        assert!(!kept.ready);
        assert!(kept.checks.iter().any(|check| check.id == "bitrate" && check.status == CheckStatus::Fail));
        let lighter = unedited(&meta, 0.0, 2.5, 1.9, false);
        assert_eq!((lighter.ready, lighter.score), (true, 100));
        assert_eq!((lighter.output_width, lighter.output_height, lighter.output_fps), (1920, 1080, 60.0));
        assert!(lighter.checks.iter().any(|check| check.id == "lighter"));
        assert!(evaluate_clip(&meta, 0.0, 2.5, 1.9, &ExportChoices { framed: false, ..FRAMED }).ready);
    }

    #[test]
    fn a_video_too_large_for_the_lock_screen_is_made_smaller() {
        assert_eq!(lock_screen_size(1080, 1920), None);
        assert_eq!(lock_screen_size(1920, 1080), None);
        assert_eq!(lock_screen_size(1440, 2560), Some((1080, 1920)));
        assert_eq!(lock_screen_size(3840, 2160), Some((2208, 1242)));
        assert_eq!(lock_screen_size(1206, 2622), Some((884, 1920)));
        assert_eq!(lock_screen_size(1440, 1920), None);
        assert_eq!(lock_screen_size(3024, 4032), Some((1656, 2208)));
        assert_eq!(lock_screen_size(2208, 2208), None);
        assert_eq!(lock_screen_size(2208, 1242), None);
        assert_eq!(lock_screen_size(1656, 2208), None);
        // Refused by the motion check on an iPhone, although Apple accepts the size
        assert_eq!(lock_screen_size(1242, 2208), Some((1080, 1920)));
        assert_eq!(lock_screen_size(1500, 2208), Some((1304, 1920)));
        assert_eq!(lock_screen_size(ClipEdit::CANVAS.0, ClipEdit::CANVAS.1), None);
        assert_eq!(high_res_cover_canvas(1080, 1920), (884, 1920));
        assert_eq!(high_res_cover_canvas(3840, 2160), (1768, 3840));
        assert_eq!(high_res_cover_canvas(2160, 3840), (1768, 3840));
        assert_eq!(high_res_cover_canvas(1440, 2560), (1178, 2560));

        let meta = VideoMetadata {
            path: "/tmp/big.mp4".into(),
            file_name: "big.mp4".into(),
            file_size_bytes: 7_900_000,
            duration_sec: 10.0,
            width: 1440,
            height: 2560,
            fps: 31.58,
            codec: "h264".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: false,
        };
        // An iPhone refused this very clip while the app called it ready.
        let kept = unedited(&meta, 0.0, 2.5, 1.88, true);
        assert!(!kept.ready);
        assert!(kept.checks.iter().any(|c| c.id == "size" && c.status == CheckStatus::Fail));

        let resized = unedited(&meta, 0.0, 2.5, 1.88, false);
        assert!(resized.ready);
        assert_eq!((resized.output_width, resized.output_height), (1080, 1920));
        assert!(resized.checks.iter().any(|c| c.id == "resize"));
        assert!(!resized.checks.iter().any(|c| c.id == "codec"), "it must not promise the original stream");
    }

    #[test]
    fn overly_long_clip_warns_or_fails() {
        let meta = VideoMetadata {
            path: "/tmp/long.mp4".into(),
            file_name: "long.mp4".into(),
            file_size_bytes: 10_000_000,
            duration_sec: 12.0,
            width: 1080,
            height: 1920,
            fps: 30.0,
            codec: "h264".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: true,
        };
        let report = evaluate_wallpaper_readiness(&meta, 0.0, 8.0, 4.0);
        assert!(!report.ready);
    }

    #[test]
    fn landscape_clip_is_warned_about_but_still_usable() {
        let meta = VideoMetadata {
            path: "/tmp/wide.mp4".into(),
            file_name: "wide.mp4".into(),
            file_size_bytes: 2_700_000,
            duration_sec: 5.7,
            width: 1920,
            height: 1080,
            fps: 30.0,
            codec: "h264".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: true,
        };
        let report = evaluate_wallpaper_readiness(&meta, 0.0, 2.5, 1.8);
        let aspect = report.checks.iter().find(|c| c.id == "aspect").unwrap();
        assert_eq!(aspect.status, CheckStatus::Warn);
        assert!(report.ready);
        // Landscape is valid on iPad Lock Screen and still plays on iPhone Lock Screen,
        // so orientation alone does not penalize the Lock Screen motion score.
        assert_eq!(report.score, 100);

        // Once framed for the phone nothing is cropped, and the report must not promise passthrough.
        let edited = evaluate_clip(&meta, 0.0, 2.5, 1.8, &FRAMED);
        assert_eq!((edited.score, edited.output_width, edited.output_height), (100, 884, 1920));
        assert!(edited.checks.iter().any(|c| c.id == "edit"));
        assert!(!edited.checks.iter().any(|c| c.id == "codec"));
    }

    #[test]
    fn broken_edit_values_fall_back_to_safe_ones() {
        let edit = ClipEdit {
            zoom: f64::NAN,
            offset_x: f64::INFINITY,
            offset_y: -90.0,
            blurred_background: true,
            settle: 5.0,
            wake_fit: WakeFit::Off,
            wake_target_sec: 1.5,
            quarter_turns: 5,
            mirrored: false,
            motion_curve: MotionCurve::EaseIn,
            playback: crate::Playback::Reverse,
            collage_videos: vec![" ".into(), "a.mov".into(), "b.mov".into(), "c.mov".into()],
            collage_layout: CollageLayout::Columns,
            collage_panels: vec![
                PanelFraming { zoom: f64::NAN, offset_x: f64::INFINITY, offset_y: -9.0, cover_sec: Some(-1.0), quarter_turns: 4, mirrored: false },
                PanelFraming { zoom: 0.1, offset_x: 0.25, offset_y: 9.0, cover_sec: Some(0.9), quarter_turns: 7, mirrored: true },
                PanelFraming { zoom: 90.0, ..PanelFraming::default() },
                PanelFraming::default(),
            ],
        }
        .sanitized();
        assert_eq!((edit.zoom, edit.offset_x, edit.offset_y, edit.settle), (1.0, 0.0, -4.0, 0.8));
        assert_eq!(edit.collage_videos, vec!["a.mov".to_string(), "b.mov".to_string()]);
        assert_eq!(edit.collage_layout, CollageLayout::Columns);
        let panel = |zoom, offset_x, offset_y, cover_sec| PanelFraming { zoom, offset_x, offset_y, cover_sec, ..Default::default() };
        assert_eq!(
            edit.collage_panels,
            [
                panel(1.0, 0.0, -1.0, None),
                PanelFraming { quarter_turns: 3, mirrored: true, ..panel(0.5, 0.25, 1.0, Some(0.9)) },
                panel(4.0, 0.0, 0.0, None),
            ]
        );
        assert_eq!([0, 1, 2, 3].map(|panel| edit.panel_turn(panel)), [(1, false), (3, true), (0, false), (0, false)]);
    }

    #[test]
    fn a_turn_of_the_first_panel_is_added_to_the_main_video_once() {
        // A corner of the picture, (0, 0) to (1, 1), after turning clockwise and then mirroring.
        let place = |(turns, mirrored): (u8, bool)| {
            let (x, y) = (0..turns).fold((0, 0), |(x, y), _| (1 - y, x));
            let (right_x, right_y) = (0..turns).fold((1, 0), |(x, y), _| (1 - y, x));
            let flip = |x: i32| if mirrored { 1 - x } else { x };
            [(flip(x), y), (flip(right_x), right_y)]
        };
        let after = |corners: [(i32, i32); 2], (turns, mirrored): (u8, bool)| {
            corners.map(|corner| {
                let (x, y) = (0..turns).fold(corner, |(x, y), _| (1 - y, x));
                (if mirrored { 1 - x } else { x }, y)
            })
        };
        let turns = || (0..4u8).flat_map(|turn| [(turn, false), (turn, true)]);
        for main in turns() {
            for own in turns() {
                let edit = ClipEdit {
                    quarter_turns: main.0,
                    mirrored: main.1,
                    collage_videos: vec!["a.mov".into()],
                    collage_panels: vec![PanelFraming { quarter_turns: own.0, mirrored: own.1, ..Default::default() }],
                    ..ClipEdit::UNCHANGED
                };
                let once = edit.sanitized();
                assert_eq!(place(once.panel_turn(0)), after(place(main), own), "{main:?} then {own:?}");
                assert_eq!(once.collage_panels, [PanelFraming::default()]);
                assert_eq!(once.sanitized().panel_turn(0), once.panel_turn(0), "turned twice");
                // Without a collage there are no panels.
                assert_eq!(ClipEdit { collage_videos: vec![], ..edit }.sanitized().panel_turn(0), main);
            }
        }
    }

    #[test]
    fn edits_give_the_results_shared_by_all_apps() {
        let spec: serde_json::Value = serde_json::from_str(include_str!("../../../spec/adjustments.json")).unwrap();
        for case in spec["turn"].as_array().unwrap() {
            let quarter_turns = case["quarter_turns"].as_u64().unwrap() as u8;
            let edit = ClipEdit { quarter_turns, mirrored: case["mirrored"] == true, ..ClipEdit::UNCHANGED };
            let (width, height) = edit.turned_size(1920, 1080);
            assert_eq!(serde_json::json!([width, height]), case["size"], "{case}");
            assert!(!edit.is_framed(), "a turned video keeps its own shape");
            assert_eq!(edit.is_edited(), quarter_turns != 0 || edit.mirrored);
        }
        for case in spec["playback"].as_array().unwrap() {
            let playback: crate::Playback = serde_json::from_value(case["playback"].clone()).unwrap();
            let times: Vec<f64> = serde_json::from_value(case["times"].clone()).unwrap();
            let wanted: Vec<(usize, f64)> = serde_json::from_value(case["plan"].clone()).unwrap();
            let plan = playback.plan(&times, case["length"].as_f64().unwrap());
            assert_eq!(plan.len(), wanted.len(), "{case}");
            for (got, want) in plan.iter().zip(&wanted) {
                assert!(got.0 == want.0 && (got.1 - want.1).abs() < 1e-9, "{case}: {plan:?}");
            }
        }
        let canvas: (u32, u32) = serde_json::from_value(spec["canvas"].clone()).unwrap();
        assert_eq!(canvas, ClipEdit::CANVAS);
        for case in spec["curves"].as_array().unwrap() {
            let curve: MotionCurve = serde_json::from_value(case["curve"].clone()).unwrap();
            let number = |name: &str| case[name].as_f64().unwrap();
            let samples: Vec<(f64, f64)> = serde_json::from_value(case["samples"].clone()).unwrap();
            for (time, wanted) in samples {
                let found = curve.source_time(number("strength"), number("duration"), number("cover"), time);
                assert!((found - wanted).abs() < 1e-5, "{case}: {found} at {time}");
            }
        }
    }

    #[test]
    fn only_a_real_change_counts_as_edited() {
        assert!(!ClipEdit::UNCHANGED.is_edited());
        // Any curve without strength is linear.
        assert!(!ClipEdit { motion_curve: MotionCurve::EaseIn, ..ClipEdit::UNCHANGED }.is_edited());
        assert!(!ClipEdit { settle: f64::NAN, ..ClipEdit::UNCHANGED }.is_edited());
        assert!(ClipEdit { settle: 0.3, motion_curve: MotionCurve::EaseInOut, ..ClipEdit::UNCHANGED }.is_edited());
        assert!(ClipEdit { zoom: 1.2, ..ClipEdit::UNCHANGED }.is_edited());
    }

    #[test]
    fn an_edit_without_the_newer_collage_fields_still_loads() {
        let old = r#"{"zoom":1,"offset_x":0,"offset_y":0,"blurred_background":true,"settle":0,"collage_videos":["a.mov"]}"#;
        let edit: ClipEdit = serde_json::from_str(old).unwrap();
        assert_eq!((edit.collage_layout, edit.collage_panels.len()), (CollageLayout::Rows, 0));
        assert_eq!(edit.motion_curve, MotionCurve::EaseOut);
        assert_eq!(serde_json::to_string(&MotionCurve::EaseInOut).unwrap(), r#""ease_in_out""#);
        let new = old.replace("\"zoom\":1", r#""zoom":1,"collage_layout":"columns","collage_panels":[{"offset_x":0.2}]"#);
        let edit: ClipEdit = serde_json::from_str(&new).unwrap();
        assert_eq!(edit.collage_layout, CollageLayout::Columns);
        assert_eq!(edit.collage_panels, [PanelFraming { offset_x: 0.2, ..PanelFraming::default() }]);
        let turned = new.replace(r#"{"offset_x":0.2}"#, r#"{},{"quarter_turns":1,"mirrored":true}"#);
        assert_eq!(serde_json::from_str::<ClipEdit>(&turned).unwrap().panel_turn(1), (1, true));
    }

    #[test]
    fn frame_rate_outside_lock_screen_range_is_adjusted_automatically() {
        assert_eq!(lock_screen_fps(23.976), Some(30.0));
        assert_eq!(lock_screen_fps(15.0), Some(30.0));
        assert_eq!(lock_screen_fps(24.0), None);
        assert_eq!(lock_screen_fps(30.0), None);
        assert_eq!(lock_screen_fps(60.0), None);
        assert_eq!(lock_screen_fps(60.2), None);
        assert_eq!(lock_screen_fps(120.0), Some(60.0));

        // 1920x1080 23.976 fps landscape: fails readiness if kept as-is (75 with low fps warning?
        // wait: 100 - 25 = 75, ready when auto-adjusted to 30 fps -> 100).
        let low_fps = VideoMetadata {
            path: "/tmp/cinema.mp4".into(),
            file_name: "cinema.mp4".into(),
            file_size_bytes: 5_000_000,
            duration_sec: 10.0,
            width: 1920,
            height: 1080,
            fps: 23.976,
            codec: "h264".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: true,
        };
        let kept = unedited(&low_fps, 0.0, 2.5, 1.88, true);
        assert_eq!(kept.score, 75);
        assert!(kept.checks.iter().any(|c| c.id == "fps" && c.status == CheckStatus::Warn));

        let auto = unedited(&low_fps, 0.0, 2.5, 1.88, false);
        assert!(auto.ready);
        assert_eq!(auto.score, 100);
        assert_eq!(auto.output_fps, 30.0);
        assert!(auto.checks.iter().any(|c| c.id == "autofix" && c.status == CheckStatus::Pass));
        assert!(auto.checks.iter().any(|c| c.id == "fps" && c.status == CheckStatus::Pass));
        assert!(!auto.checks.iter().any(|c| c.id == "codec"));

        // Framed portrait edit also boosts low fps to 30 and reaches 100.
        let edited = evaluate_clip(&low_fps, 0.0, 2.5, 1.88, &FRAMED);
        assert!(edited.ready);
        assert_eq!(edited.score, 100);
        assert_eq!(edited.output_fps, 30.0);

        // 120 fps slow-mo normalizes down to 60 fps when auto-adjusted.
        let high_fps = VideoMetadata { fps: 120.0, width: 1080, height: 1920, ..low_fps };
        let capped = unedited(&high_fps, 0.0, 2.5, 1.88, false);
        assert!(capped.ready);
        assert_eq!(capped.output_fps, 60.0);
        assert!(capped.checks.iter().any(|c| c.id == "autofix"));
    }

    #[test]
    fn cover_too_close_to_start_fails_leadin_check() {
        let meta = VideoMetadata {
            path: "/tmp/demo.mov".into(),
            file_name: "demo.mov".into(),
            file_size_bytes: 4_000_000,
            duration_sec: 5.0,
            width: 1080,
            height: 1920,
            fps: 30.0,
            codec: "hevc".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: false,
        };
        let too_early = evaluate_wallpaper_readiness(&meta, 0.0, 2.5, 0.10);
        assert!(!too_early.ready);
        assert!(too_early.checks.iter().any(|c| c.id == "leadin" && c.status == CheckStatus::Fail));

        let tight = evaluate_wallpaper_readiness(&meta, 0.0, 2.5, 0.35);
        assert!(tight.ready);
        assert_eq!(tight.score, 85);
        assert!(tight.checks.iter().any(|c| c.id == "leadin" && c.status == CheckStatus::Warn));

        let enough = evaluate_wallpaper_readiness(&meta, 0.0, 2.5, 0.50);
        assert!(enough.ready);
        assert_eq!(enough.score, 100);
        assert!(enough.checks.iter().any(|c| c.id == "leadin" && c.status == CheckStatus::Pass));
    }

    /// 150 frames at 60 fps in which only `moves` says when a new picture appears.
    fn changes(moves: impl Fn(usize) -> bool) -> Vec<FrameChange> {
        (1..150)
            .map(|frame| {
                let wobble = (frame % 3) as f64 * 0.04;
                if moves(frame) {
                    FrameChange { mean: 0.18 + wobble, peak: 4.0 + wobble }
                } else {
                    FrameChange { mean: 0.03 + wobble / 4.0, peak: 0.5 }
                }
            })
            .collect()
    }

    #[test]
    fn repairs_follow_the_shared_examples() {
        let spec: serde_json::Value =
            serde_json::from_str(include_str!("../../../spec/clip-repair.json")).unwrap();
        let number = |value: &serde_json::Value| value.as_f64().unwrap();
        let size = |value: &serde_json::Value| value[0].as_u64().map(|w| (w as u32, value[1].as_u64().unwrap() as u32));
        for case in spec["motion"].as_array().unwrap() {
            let changes: Vec<FrameChange> = case["changes"].as_str().unwrap().chars().map(|moved| {
                let change = &spec[if moved == '1' { "moved" } else { "copied" }];
                FrameChange { mean: number(&change["mean"]), peak: number(&change["peak"]) }
            }).collect();
            let (motion, repeated) = analyze_motion(&changes, number(&case["fps"]));
            assert_eq!(serde_json::json!(repeated), case["repeated"], "{}", case["name"]);
            assert_eq!(serde_json::json!(motion.status), case["status"], "{}", case["name"]);
            assert_eq!(serde_json::json!(motion.penalty), spec["score_penalty"][case["status"].as_str().unwrap()], "{}", case["name"]);
            assert_eq!(motion.smoothed.is_some(), !case["smoothed"].is_null(), "{}", case["name"]);
            if let Some(smoothed) = motion.smoothed {
                assert_eq!(serde_json::json!(smoothed.status), case["smoothed"]["status"], "{}", case["name"]);
                assert!((smoothed.fps - number(&case["smoothed"]["fps"])).abs() < 0.05, "{}: {}", case["name"], smoothed.fps);
            }
        }
        for case in spec["received"].as_array().unwrap() {
            let clip = received_clip(number(&case["total"]), number(&case["cover"]), number(&case["fps"]));
            for (value, key) in [(clip.start, "start"), (clip.length, "length"), (clip.cover, "used_cover")] {
                assert!((value - number(&case[key])).abs() < 1e-9, "{key} {value} in {case}");
            }
        }
        for case in spec["small"].as_array().unwrap() {
            let side = |key: &str| case[key].as_u64().unwrap() as u32;
            assert_eq!(enlarged_size(side("width"), side("height")), size(&case["enlarged"]), "{case}");
        }
        assert_eq!(number(&spec["small_strength"]), SMOOTH_STRENGTH);
    }

    #[test]
    fn repeated_frames_are_found_and_left_out() {
        // One repeat in ten, as in a real downloaded 4K 60 fps clip.
        let (motion, repeated) = analyze_motion(&changes(|frame| frame % 10 != 0), 60.0);
        assert_eq!(repeated, (1..15).map(|n| n * 10).collect::<Vec<_>>());
        assert_eq!((motion.status, motion.frozen_frames), (CheckStatus::Warn, 14));
        let smoothed = motion.smoothed.unwrap();
        assert_eq!(smoothed.status, CheckStatus::Pass);
        assert!((smoothed.fps - 54.4).abs() < 0.1, "{}", smoothed.fps);

        // A 24 fps film stored as 60 fps goes back to 24.
        let (motion, _) = analyze_motion(&changes(|frame| matches!(frame % 5, 0 | 3)), 60.0);
        assert_eq!(motion.status, CheckStatus::Fail);
        let smoothed = motion.smoothed.unwrap();
        assert_eq!(smoothed.status, CheckStatus::Pass);
        assert!((smoothed.fps - 24.0).abs() < 0.5, "{}", smoothed.fps);

        // 12 pictures a second are too few, so the export fills them up to 30.
        let (motion, _) = analyze_motion(&changes(|frame| frame % 5 == 0), 60.0);
        assert_eq!(motion.smoothed.unwrap().fps, 30.0);
    }

    #[test]
    fn a_still_moment_and_calm_movement_are_not_repeats() {
        let (motion, repeated) = analyze_motion(&changes(|frame| !(60..90).contains(&frame)), 60.0);
        assert!(repeated.is_empty() && motion.smoothed.is_none());
        assert_eq!(motion.status, CheckStatus::Fail);

        // Little brightness changes in total, but something clearly moves.
        let calm = vec![FrameChange { mean: 0.12, peak: 3.0 }; 100];
        let (motion, repeated) = analyze_motion(&calm, 60.0);
        assert_eq!((motion.status, motion.frozen_frames), (CheckStatus::Pass, 0));
        assert!(repeated.is_empty());

        // Repeats in one part only cannot be spread over the clip without bending its speed.
        let (_, repeated) = analyze_motion(&changes(|frame| frame > 75 || frame % 3 == 0), 60.0);
        assert!(repeated.is_empty());
    }

    #[test]
    fn fit_wake_matches_shared_spec_and_readiness() {
        let spec: serde_json::Value =
            serde_json::from_str(include_str!("../../../spec/adjustments.json")).unwrap();
        for case in spec["fit_wake"].as_array().unwrap() {
            let source = case["source_duration"].as_f64().unwrap();
            let cover = case["source_cover"].as_f64().unwrap();
            let edit = ClipEdit { wake_fit: WakeFit::Clip, ..ClipEdit::UNCHANGED };
            assert!((edit.output_duration(source) - case["output_duration"].as_f64().unwrap()).abs() < 1e-6);
            assert!((edit.time_scale(source) - case["time_scale"].as_f64().unwrap()).abs() < 1e-6);
            assert!((edit.output_cover(source, cover) - case["output_cover"].as_f64().unwrap()).abs() < 1e-6);
        }

        let meta = VideoMetadata {
            path: "/tmp/demo.mov".into(),
            file_name: "demo.mov".into(),
            file_size_bytes: 12_000_000,
            duration_sec: 15.0,
            width: 1080,
            height: 1920,
            fps: 60.0,
            codec: "hevc".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: true,
        };
        assert!(!evaluate_wallpaper_readiness(&meta, 0.0, 4.5, 3.375).ready);
        let clip_mode = condensed(&meta, 4.5, 3.375, WakeFit::Clip);
        assert!(clip_mode.ready && clip_mode.score == 100 && clip_mode.output_fps == 24.0);
        // 15s packed into 0.583s yellow window is ~20x speed -> honestly flagged Fail so iPhone won't silently reject.
        let wake_too_fast = condensed(&meta, 15.0, 12.0, WakeFit::Wake);
        assert!(!wake_too_fast.ready);
        assert!(wake_too_fast.checks.iter().any(|c| c.id == "condense" && c.status == CheckStatus::Fail));
        // 2.2s packed into 0.583s yellow window is ~3.8x speed -> safe Pass (100/100).
        let wake_safe = condensed(&meta, 2.5, 2.2, WakeFit::Wake);
        assert!(wake_safe.ready && wake_safe.score == 100 && wake_safe.output_fps == 24.0);
    }
}
