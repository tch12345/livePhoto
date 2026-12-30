pub mod framing;
pub mod highlight;
pub mod live_audit;
pub mod models;
pub mod motion_photo;
pub mod read_size;
pub mod source_info;
pub mod storage;
pub mod timing;
pub mod trim;
pub mod wallpaper;

pub use framing::{drawn_rect, fit_zoom, limited_framing, panel_rects, panel_spans, PixelRect, MAX_ZOOM};
pub use highlight::{best_moment, BestMoment, ScannedFrame, SCAN_FPS, SCAN_SECONDS, SCAN_SIZE};
pub use live_audit::{
    audit_live_photo_files, evaluate_official_live_audit, inspect_mov_atoms, inspect_mov_file, inspect_still_asset_id, AppleAuditFlag,
    LiveAuditInput, LivePhotoAuditReport, MovAtomInspection, StillInspection,
};
pub use models::*;
pub use motion_photo::{
    inspect_motion_photo, inspect_motion_photo_file, is_plain_mp4, set_photo_file_dates, split_motion_photo_file,
    write_motion_photo, write_motion_photo_file, MotionPhotoError, MotionPhotoInfo, PhotoDates,
};
pub use read_size::read_divider;
pub use source_info::{SourceInfo, StoredInfo, WriteOptions};
pub use storage::{AppPaths, HistoryStore, SettingsStore, StorageError};
pub use timing::ClipTiming;
pub use trim::{lead_in_share, wake_window_sec, TrimClip, TrimFeel, TrimPart, TrimPlaces, TrimRange, TrimView};
pub use wallpaper::{
    analyze_motion, enlarged_size, evaluate_clip, evaluate_wallpaper_readiness, fix_for_lock_screen, motion_penalty,
    Adaptation, ClipFix, ExportChoices, Verdict, finished_fps_status, is_too_heavy, high_res_cover_canvas, high_res_cover_size, lock_screen_fps, lock_screen_size,
    motion_size, received_clip, ReceivedClip, SMOOTH_STRENGTH,
};
