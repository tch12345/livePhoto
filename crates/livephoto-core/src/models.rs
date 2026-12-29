use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionRequest {
    pub video_path: String,
    pub start_sec: f64,
    pub duration_sec: f64,
    pub keyframe_sec: f64,
    pub lossless_passthrough: bool,
    pub output_dir: Option<String>,
    #[serde(default)]
    pub edit: Option<ClipEdit>,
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
}

fn default_panel_zoom() -> f64 {
    1.0
}

impl Default for PanelFraming {
    fn default() -> Self {
        Self { zoom: 1.0, offset_x: 0.0, offset_y: 0.0 }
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
    #[serde(default)]
    pub motion_curve: MotionCurve,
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
        motion_curve: MotionCurve::EaseOut,
        collage_videos: Vec::new(),
        collage_layout: CollageLayout::Rows,
        collage_panels: Vec::new(),
    };

    /// iPhone screen shape, at the greatest height that passes the iPhone's motion check for this shape.
    pub const CANVAS: (u32, u32) = (884, 1920);

    /// Whether anything differs from the video as it is.
    pub fn is_edited(&self) -> bool {
        let edit = self.sanitized();
        edit.zoom != 1.0
            || edit.offset_x != 0.0
            || edit.offset_y != 0.0
            || edit.changes_speed()
            || !edit.collage_videos.is_empty()
    }

    /// Whether the picture is placed on the phone-shaped canvas. A changed speed alone keeps the shape of the video.
    pub fn is_framed(&self) -> bool {
        Self { settle: 0.0, ..self.clone() }.is_edited()
    }

    /// Whether the motion curve changes the speed. Such a clip is written at 60 fps.
    pub fn changes_speed(&self) -> bool {
        self.settle > 0.001
    }

    pub fn sanitized(&self) -> Self {
        let within = |value: f64, min: f64, max: f64, fallback: f64| {
            if value.is_finite() { value.clamp(min, max) } else { fallback }
        };
        let collage_videos = self
            .collage_videos
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .take(2)
            .map(ToString::to_string)
            .collect();
        let collage_panels = self
            .collage_panels
            .iter()
            .take(3)
            .map(|panel| PanelFraming {
                zoom: within(panel.zoom, 0.5, 4.0, 1.0),
                offset_x: within(panel.offset_x, -1.0, 1.0, 0.0),
                offset_y: within(panel.offset_y, -1.0, 1.0, 0.0),
            })
            .collect();
        Self {
            zoom: within(self.zoom, 0.1, 4.0, 1.0),
            offset_x: within(self.offset_x, -4.0, 4.0, 0.0),
            offset_y: within(self.offset_y, -4.0, 4.0, 0.0),
            blurred_background: self.blurred_background,
            settle: within(self.settle, 0.0, 0.8, 0.0),
            motion_curve: self.motion_curve,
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
}

impl Default for AppSettings {
    fn default() -> Self {
        Self { schema_version: 1, export_dir: None }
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
