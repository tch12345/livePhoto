use serde::{Deserialize, Serialize};

use crate::timing::ClipTiming;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoMetadata {
    pub path: String,
    pub file_name: String,
    pub file_size_bytes: u64,
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    pub is_passthrough_compatible: bool,
    pub is_hdr: bool,
    pub rotation_degrees: i32,
    pub has_audio: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallpaperCheckItem {
    pub id: String,
    pub status: CheckStatus,
}

/// Measured pixel motion continuity for a clip window.
/// `total_frames == 0` means pixel scanning was not run on this platform.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionAnalysis {
    pub status: CheckStatus,
    pub total_frames: u32,
    pub frozen_frames: u32,
    pub jump_spikes: u32,
    /// What it becomes when repeated frames are left out. `None` when there is nothing to leave out.
    #[serde(default)]
    pub smoothed: Option<SmoothedMotion>,
    /// What uneven motion takes off the readiness score.
    #[serde(default)]
    pub penalty: u8,
}

/// The motion after repeated frames are removed and the real ones are spaced evenly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmoothedMotion {
    pub status: CheckStatus,
    #[serde(default)]
    pub penalty: u8,
    pub fps: f64,
}

/// How much a frame differs from the one before it, in brightness (0-255) over an 80x45 grid.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct FrameChange {
    /// Averaged over the whole picture.
    pub mean: f64,
    /// In the block that changed most.
    pub peak: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallpaperReadiness {
    pub ready: bool,
    pub score: u8,
    pub recommended_start_sec: f64,
    pub recommended_duration_sec: f64,
    pub recommended_keyframe_sec: f64,
    /// Size and frame rate of the video that will be exported.
    pub output_width: u32,
    pub output_height: u32,
    pub output_fps: f64,
    pub checks: Vec<WallpaperCheckItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConversionRequest {
    pub video_path: String,
    pub start_sec: f64,
    pub duration_sec: f64,
    pub keyframe_sec: f64,
    pub lossless_passthrough: bool,
    pub output_dir: Option<String>,
    #[serde(default)]
    pub edit: Option<ClipEdit>,
    /// Leave the sound out.
    #[serde(default)]
    pub mute: bool,
    /// Give the Live Photo the date, place and camera of the video instead of today's date.
    #[serde(default)]
    pub keep_info: bool,
}

/// How the videos of a collage are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollageLayout {
    /// One above the other.
    #[default]
    Rows,
    /// Side by side, from left to right.
    Columns,
}

/// How one video is placed in its part of a collage.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PanelFraming {
    /// 1 fills the panel.
    #[serde(default = "default_panel_zoom")]
    pub zoom: f64,
    /// Movement from the centre, as a share of the panel width and height. Positive is right and down.
    /// The renderers stop at the edge of the picture, so a panel never shows an empty strip.
    #[serde(default)]
    pub offset_x: f64,
    #[serde(default)]
    pub offset_y: f64,
    /// Optional resting/cover frame inside this panel's own video (in seconds). When set, this panel
    /// plays the full clip duration starting from a phase offset so it lands on `cover_sec` at the
    /// Live Photo's `still-image-time`.
    #[serde(default)]
    pub cover_sec: Option<f64>,
    /// The video of this panel is first turned clockwise this many quarter turns, then `mirrored` left to right.
    /// Zoom and position count from the turned picture. The apps keep the turn of the main video in [`ClipEdit`].
    #[serde(default)]
    pub quarter_turns: u8,
    #[serde(default)]
    pub mirrored: bool,
}

/// Computes the start phase offset (in seconds, `[0, video_duration)`) for a collage panel so that
/// playing the panel continuously for the full clip lands on `cover_sec` at `clip_cover`.
pub fn panel_start_offset(cover_sec: f64, clip_cover: f64, video_duration: f64) -> f64 {
    let duration = video_duration.max(0.05);
    // Clamp slightly inside the end so picking the final second (e.g. 2.00s on a 2.00s video)
    // lands on the final frame rather than wrapping modulo `duration` back to 0.00s.
    let target = cover_sec.clamp(0.0, (duration - 0.05).max(0.0));
    (target - clip_cover.max(0.0)).rem_euclid(duration)
}

fn default_panel_zoom() -> f64 {
    1.0
}

fn default_wake_target_sec() -> f64 {
    ClipEdit::WAKE_DURATION_SEC
}

impl Default for PanelFraming {
    fn default() -> Self {
        Self { zoom: 1.0, offset_x: 0.0, offset_y: 0.0, cover_sec: None, quarter_turns: 0, mirrored: false }
    }
}

/// How the speed changes on the way into the cover frame. `ClipEdit::settle` says how much; 0 is linear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionCurve {
    /// Starts fast and slows down into the cover.
    #[default]
    EaseOut,
    /// Starts slowly and arrives at the cover fast.
    EaseIn,
    /// Slow at both ends, fast in the middle.
    EaseInOut,
}

/// A GIF is large for what it shows, so it has fewer and smaller pictures than the movie.
pub const GIF_FPS: f64 = 15.0;
pub const GIF_SIDE: u32 = 640;

/// In which direction the clip plays. The clip keeps its length and the time of its cover, without its sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Playback {
    #[default]
    Forward,
    Reverse,
    /// Forward through the first half of the clip, then the same way back.
    Boomerang,
}

impl Playback {
    /// Which frame is shown when: pairs of (index in `times`, time in the new clip). `times` are the moments at
    /// which the frames of a clip of `length` seconds are shown, in order.
    pub fn plan(self, times: &[f64], length: f64) -> Vec<(usize, f64)> {
        let forward = |count: usize| times.iter().copied().enumerate().take(count);
        match self {
            Self::Forward => forward(times.len()).collect(),
            // A frame starts, counted from the end, when it used to make way for the next one.
            Self::Reverse => (0..times.len())
                .rev()
                .map(|index| (index, (length - times.get(index + 1).copied().unwrap_or(length)).max(0.0)))
                .collect(),
            // Turns on a real frame, which is shown only once, so the turn does not stutter.
            Self::Boomerang => {
                let Some(turn) = times.iter().rposition(|&time| time <= length / 2.0 + 0.001) else {
                    return Vec::new();
                };
                let back = (0..turn).rev().map(|index| (index, 2.0 * times[turn] - times[index]));
                forward(turn + 1).chain(back).collect()
            }
        }
    }
}

/// How a longer clip is condensed for the iPhone Lock Screen's short wake animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeFit {
    /// Original speed and length (regular Live Photo).
    #[default]
    Off,
    /// Condenses the entire selected clip (green box) into 1.5 s at 30 fps.
    Clip,
    /// Packs 100% of the selected clip (start to cover, with curve) into the ~15-frame yellow Lock Screen window before the cover.
    Wake,
}

impl WakeFit {
    pub fn is_active(self) -> bool {
        self != Self::Off
    }
}

/// How the user placed the video on the phone screen, and how its motion settles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipEdit {
    /// 1 fills the screen; smaller shows more of the video.
    pub zoom: f64,
    /// Movement from the centre, as a share of the screen width and height. Positive is right and down.
    pub offset_x: f64,
    pub offset_y: f64,
    /// Fill empty space with a blurred copy of the video instead of black.
    pub blurred_background: bool,
    /// Strength of the motion curve. 0 keeps the original speed.
    pub settle: f64,
    /// How longer clips are condensed for the iPhone Lock Screen (`off`, `clip` = full target, `wake` = yellow ~14-frame window).
    #[serde(default)]
    pub wake_fit: WakeFit,
    /// Target output duration in seconds when `wake_fit` is active (1.5–3.0 s; default 1.5 s).
    #[serde(default = "default_wake_target_sec")]
    pub wake_target_sec: f64,
    /// The main video is first turned clockwise this many quarter turns, then `mirrored` left to right.
    #[serde(default)]
    pub quarter_turns: u8,
    #[serde(default)]
    pub mirrored: bool,
    #[serde(default)]
    pub motion_curve: MotionCurve,
    /// Only for a single video: the videos of a collage always play forward.
    #[serde(default)]
    pub playback: Playback,
    /// Optional 1–2 extra video paths shown with the main video in a 2- or 3-panel iPhone
    /// Lock Screen collage (`884×1920`). Empty means standard single-video framing.
    #[serde(default)]
    pub collage_videos: Vec<String>,
    #[serde(default)]
    pub collage_layout: CollageLayout,
    /// One entry per collage panel, the main video first. A missing entry fills its panel.
    #[serde(default)]
    pub collage_panels: Vec<PanelFraming>,
}

impl ClipEdit {
    /// The picture and speed as they are, for a clip that only has to become smaller.
    pub const UNCHANGED: Self = Self {
        zoom: 1.0,
        offset_x: 0.0,
        offset_y: 0.0,
        blurred_background: false,
        settle: 0.0,
        wake_fit: WakeFit::Off,
        wake_target_sec: Self::WAKE_DURATION_SEC,
        quarter_turns: 0,
        mirrored: false,
        motion_curve: MotionCurve::EaseOut,
        playback: Playback::Forward,
        collage_videos: Vec::new(),
        collage_layout: CollageLayout::Rows,
        collage_panels: Vec::new(),
    };

    /// iPhone screen shape, at the greatest height that passes the iPhone's motion check for this shape.
    pub const CANVAS: (u32, u32) = (884, 1920);
    /// Default output length when `wake_fit` condenses a clip for the iPhone Lock Screen wake window.
    pub const WAKE_DURATION_SEC: f64 = 1.5;
    /// Maximum output length for `wake_fit` (iOS Lock Screen ideal upper bound).
    pub const WAKE_MAX_TARGET_SEC: f64 = 3.0;
    /// Frame rate for `wake_fit` (24 fps = exact 25 ticks/frame on 600 Hz clock, giving the widest 0.583 s 14-frame wake window).
    pub const WAKE_FPS: f64 = 24.0;
    /// Duration of the 14-frame yellow Lock Screen wake window at 24 fps (`14 / 24 = 0.583333 s`).
    pub const WAKE_WINDOW_SEC: f64 = 14.0 / 24.0;
    /// The strongest motion curve.
    pub const MAX_STRENGTH: f64 = 0.8;
    /// The longest clip the phone apps let the user choose without `wake_fit`. The Lock Screen itself wants a shorter one.
    pub const MAX_CLIP_SEC: f64 = 6.0;
    /// Longest source span allowed when `wake_fit` is active.
    pub const WAKE_MAX_SOURCE_SEC: f64 = 15.0;

    /// Target output duration in seconds, within its limits (`1.5..=3.0`).
    pub fn clamped_wake_target(target: f64) -> f64 {
        if target.is_finite() { target.clamp(Self::WAKE_DURATION_SEC, Self::WAKE_MAX_TARGET_SEC) } else { Self::WAKE_DURATION_SEC }
    }

    /// How a clip of this length with its cover at `cover` runs with this edit.
    pub fn timing(&self, duration: f64, cover: f64) -> ClipTiming {
        ClipTiming {
            duration,
            cover,
            curve: self.motion_curve,
            strength: self.settle,
            wake_fit: self.wake_fit,
            wake_target_sec: self.wake_target_sec,
        }
    }

    /// Output clip length in seconds for this edit.
    pub fn output_duration(&self, source_duration: f64) -> f64 {
        self.timing(source_duration, 0.0).output_duration()
    }

    /// Speed factor (`source / output`) for this edit.
    pub fn time_scale(&self, source_duration: f64) -> f64 {
        self.timing(source_duration, 0.0).time_scale()
    }

    /// Relative cover offset in the output clip, preserving the same source frame.
    pub fn output_cover(&self, source_duration: f64, rel_cover: f64) -> f64 {
        self.timing(source_duration, rel_cover).output_cover()
    }

    /// Whether anything differs from the video as it is.
    pub fn is_edited(&self) -> bool {
        let edit = self.sanitized();
        edit.zoom != 1.0
            || edit.offset_x != 0.0
            || edit.offset_y != 0.0
            || edit.changes_speed()
            || edit.wake_fit.is_active()
            || edit.playback != Playback::Forward
            || edit.is_turned()
            || !edit.collage_videos.is_empty()
    }

    /// Whether the picture is placed on the phone-shaped canvas. A changed speed, wake condensation or a turned video keeps the shape of the video.
    pub fn is_framed(&self) -> bool {
        Self { settle: 0.0, wake_fit: WakeFit::Off, playback: Playback::Forward, quarter_turns: 0, mirrored: false, ..self.clone() }.is_edited()
    }

    pub fn is_turned(&self) -> bool {
        !self.quarter_turns.is_multiple_of(4) || self.mirrored
    }

    /// The size of the main video after it was turned.
    pub fn turned_size(&self, width: u32, height: u32) -> (u32, u32) {
        if self.quarter_turns % 2 == 1 { (height, width) } else { (width, height) }
    }

    /// How the video of a collage panel is turned: quarter turns clockwise, then mirrored. 0 is the main video.
    /// Meant for an edit after [`Self::sanitized`], which keeps the whole turn of the main video in one place.
    pub fn panel_turn(&self, panel: usize) -> (u8, bool) {
        if panel == 0 {
            return (self.quarter_turns % 4, self.mirrored);
        }
        self.collage_panels.get(panel).map_or((0, false), |framing| (framing.quarter_turns % 4, framing.mirrored))
    }

    /// Whether the motion curve changes the speed. Such a clip is written at 60 fps.
    pub fn changes_speed(&self) -> bool {
        self.settle > 0.001
    }

    pub fn sanitized(&self) -> Self {
        let within = |value: f64, min: f64, max: f64, fallback: f64| {
            if value.is_finite() { value.clamp(min, max) } else { fallback }
        };
        let collage_videos: Vec<String> = self
            .collage_videos
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .take(2)
            .map(ToString::to_string)
            .collect();
        let (mut quarter_turns, mut mirrored) = (self.quarter_turns % 4, self.mirrored);
        let mut collage_panels: Vec<PanelFraming> = self
            .collage_panels
            .iter()
            .take(3)
            .map(|panel| PanelFraming {
                zoom: within(panel.zoom, 0.5, 4.0, 1.0),
                offset_x: within(panel.offset_x, -1.0, 1.0, 0.0),
                offset_y: within(panel.offset_y, -1.0, 1.0, 0.0),
                cover_sec: panel.cover_sec.filter(|v| v.is_finite() && *v >= 0.0),
                quarter_turns: panel.quarter_turns % 4,
                mirrored: panel.mirrored,
            })
            .collect();
        // A turn given to the first panel comes after the one of the main video. A mirrored picture turns the other way
        // underneath.
        if let Some(first) = collage_panels.first_mut() {
            if !collage_videos.is_empty() {
                quarter_turns = (quarter_turns + if mirrored { 4 - first.quarter_turns } else { first.quarter_turns }) % 4;
                mirrored ^= first.mirrored;
            }
            (first.quarter_turns, first.mirrored) = (0, false);
        }
        Self {
            zoom: within(self.zoom, 0.1, 4.0, 1.0),
            offset_x: within(self.offset_x, -4.0, 4.0, 0.0),
            offset_y: within(self.offset_y, -4.0, 4.0, 0.0),
            blurred_background: self.blurred_background,
            settle: within(self.settle, 0.0, Self::MAX_STRENGTH, 0.0),
            wake_fit: self.wake_fit,
            wake_target_sec: Self::clamped_wake_target(self.wake_target_sec),
            quarter_turns,
            mirrored,
            motion_curve: self.motion_curve,
            playback: if collage_videos.is_empty() { self.playback } else { Playback::Forward },
            collage_videos,
            collage_layout: self.collage_layout,
            collage_panels,
        }
    }
}

/// The movie rendered from a `ClipEdit`, before it becomes a Live Photo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditedClip {
    pub video_path: String,
    pub duration_sec: f64,
    pub keyframe_sec: f64,
    /// The moment of the source clip, counted from its start, that is shown as the cover.
    pub source_keyframe_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionResult {
    pub asset_id: String,
    pub image_path: String,
    pub video_path: String,
    pub pvt_path: String,
    pub mode: String,
    pub duration_sec: f64,
    pub keyframe_offset_sec: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// Video frames counted in the finished file.
    pub frame_count: u32,
    /// Frames read from the source that are missing from the finished file.
    pub dropped_frames: u32,
    /// For a copied video: whether every stored picture is byte for byte the one in the source.
    /// `None` when it was encoded or could not be compared.
    #[serde(default)]
    pub copied_exactly: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryRecord {
    pub id: String,
    pub asset_id: String,
    pub created_at: String,
    pub source_name: String,
    pub source_path: String,
    pub image_path: String,
    pub video_path: String,
    pub pvt_path: String,
    pub mode: String,
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub wallpaper_ready: bool,
    #[serde(default)]
    pub wallpaper_score: Option<u8>,
    pub imported_to_photos: bool,
    #[serde(default)]
    pub copied_exactly: Option<bool>,
    /// The user gave it another cover. Whether the Lock Screen takes that is not known.
    #[serde(default)]
    pub new_cover: bool,
    #[serde(default)]
    pub files_missing: bool,
    /// The video it was made from is gone, so it cannot be edited again.
    #[serde(default)]
    pub source_missing: bool,
}

/// What the user chose in Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub schema_version: u32,
    /// `None` means the standard folder in Pictures.
    #[serde(default)]
    pub export_dir: Option<String>,
    #[serde(default)]
    pub folder_name: FolderName,
    /// Ask for a newer version when the app starts. Off until the user turns it on, because it goes over the Internet.
    #[serde(default)]
    pub check_updates: bool,
}

/// How the folder of a new Live Photo is named. A number is added when the name is taken.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderName {
    /// `Kyoto_20261229_101500`
    #[default]
    NameFirst,
    /// `20261229_101500_Kyoto`, so a file list is in the order of time.
    DateFirst,
    /// `Kyoto`
    NameOnly,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self { schema_version: 1, export_dir: None, folder_name: FolderName::default(), check_updates: false }
    }
}

/// Space used by temporary files. Exports and the user's own videos are never counted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheSummary {
    pub total_bytes: u64,
    pub imports_bytes: u64,
    pub staging_bytes: u64,
    pub file_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedDevice {
    pub id: String,
    pub name: String,
    pub model: String,
    pub connection: String,
    pub serial: String,
    pub vendor_id: String,
    pub product_id: String,
    #[serde(default)]
    pub ios_version: Option<String>,
    #[serde(default)]
    pub marketing_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceVideoItem {
    pub id: String,
    pub name: String,
    pub size_bytes: u64,
    pub duration_sec: f64,
    pub created_at: String,
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PulledVideo {
    pub local_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportOutcome {
    pub success: bool,
    pub channel: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionStatus {
    /// "authorized" | "limited" | "not_determined" | "denied" | "restricted" | "not_applicable"
    pub photos: String,
    pub photos_ready: bool,
    pub requires_gate: bool,
}
