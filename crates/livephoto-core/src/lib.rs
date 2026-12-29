pub mod highlight;
pub mod live_audit;
pub mod models;
pub mod motion_photo;
pub mod source_info;
pub mod storage;
pub mod wallpaper;

pub use highlight::{best_moment, BestMoment, ScannedFrame, SCAN_FPS, SCAN_SECONDS, SCAN_SIZE};
pub use live_audit::{
    evaluate_official_live_audit, inspect_mov_atoms, inspect_still_asset_id, AppleAuditFlag,
    LiveAuditInput, LivePhotoAuditReport, MovAtomInspection, StillInspection,
};
pub use models::*;
pub use motion_photo::{
    build_android_motion_photo, extract_android_motion_photo, set_jpeg_dates_to_now, verify_android_motion_photo,
    ExtractedMotionPhoto, MotionPhotoError, MotionPhotoInfo,
};
pub use source_info::{SourceInfo, StoredInfo, WriteOptions};
pub use storage::{AppPaths, HistoryStore, SettingsStore, StorageError};
pub use wallpaper::{
    analyze_motion, enlarged_size, evaluate_edited_readiness, evaluate_fit_wake_readiness,
    evaluate_unedited_readiness,
    evaluate_wallpaper_readiness, finished_fps_status, is_too_heavy, high_res_cover_canvas, high_res_cover_size, lock_screen_fps, lock_screen_size,
    motion_size, received_clip, ReceivedClip, SMOOTH_STRENGTH,
};
