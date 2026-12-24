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
    pub label: String,
    pub detail: String,
    pub status: CheckStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallpaperReadiness {
    pub ready: bool,
    pub score: u8,
    pub summary: String,
    pub recommended_start_sec: f64,
    pub recommended_duration_sec: f64,
    pub recommended_keyframe_sec: f64,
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
    pub imported_to_photos: bool,
    #[serde(default)]
    pub files_missing: bool,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportOutcome {
    pub success: bool,
    pub channel: String,
    pub message: String,
}
