use std::fs;
use std::path::{Path, PathBuf};

use livephoto_core::{
    best_moment, enlarged_size, evaluate_edited_readiness, evaluate_official_live_audit,
    evaluate_unedited_readiness, inspect_mov_atoms, inspect_still_asset_id, BestMoment, ClipEdit,
    LiveAuditInput, LivePhotoAuditReport, MotionAnalysis, Playback, VideoMetadata,
    WallpaperReadiness, SMOOTH_STRENGTH,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::error::CommandError;
use crate::platform;
use crate::state::AppState;
use crate::transfer;

#[derive(Debug, Serialize)]
pub struct ProbeResponse {
    pub metadata: VideoMetadata,
    pub readiness: WallpaperReadiness,
    /// Strength of the motion curve a small video starts with; 0 for others.
    pub starting_settle: f64,
    /// Whether the video names its date, place or camera.
    pub has_date: bool,
    pub has_place: bool,
}

#[derive(Debug, Serialize)]
pub struct FramePreviewResponse {
    pub data_url: String,
    pub actual_time_sec: f64,
}

/// Opens a native file picker for a source video. The UI passes its text already translated.
#[tauri::command]
pub async fn pick_video_file(title: String, filter_name: String) -> Result<Option<String>, CommandError> {
    let handle = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(filter_name, &VIDEO_EXTENSIONS)
        .pick_file()
        .await;

    Ok(handle.map(|f| f.path().to_string_lossy().into_owned()))
}

/// Opens a native file picker for several source videos. Empty when the user cancels.
#[tauri::command]
pub async fn pick_video_files(title: String, filter_name: String) -> Result<Vec<String>, CommandError> {
    let files = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(filter_name, &VIDEO_EXTENSIONS)
        .pick_files()
        .await;
    Ok(files.unwrap_or_default().iter().map(|f| f.path().to_string_lossy().into_owned()).collect())
}

/// Opens a native folder picker for a folder of videos. `None` when the user cancels.
#[tauri::command]
pub async fn pick_video_folder(title: String) -> Result<Option<String>, CommandError> {
    let folder = rfd::AsyncFileDialog::new().set_title(title).pick_folder().await;
    Ok(folder.map(|f| f.path().to_string_lossy().into_owned()))
}

const VIDEO_EXTENSIONS: [&str; 3] = ["mov", "mp4", "m4v"];

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct FoundVideos {
    pub videos: Vec<String>,
    /// Movies left out because they are one half of a Live Photo.
    pub live_photos: usize,
}

/// The videos among chosen files and folders. A folder is not searched any deeper.
#[tauri::command]
pub async fn list_videos(paths: Vec<String>) -> Result<FoundVideos, CommandError> {
    tauri::async_runtime::spawn_blocking(move || find_videos(&paths)).await.map_err(CommandError::internal)?
}

pub(super) fn find_videos(paths: &[String]) -> Result<FoundVideos, CommandError> {
    let has_extension = |path: &Path, wanted: &[&str]| {
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| wanted.iter().any(|w| e.eq_ignore_ascii_case(w)))
    };
    let mut found = FoundVideos::default();
    for path in paths.iter().map(Path::new) {
        if !path.is_dir() {
            if has_extension(path, &VIDEO_EXTENSIONS) {
                found.videos.push(path.to_string_lossy().into_owned());
            }
            continue;
        }
        let mut files: Vec<PathBuf> = fs::read_dir(path)
            .map_err(CommandError::storage)?
            .flatten()
            .map(|entry| entry.path())
            .filter(|file| file.is_file() && !file.file_name().unwrap_or_default().to_string_lossy().starts_with('.'))
            .collect();
        files.sort();
        let photos: std::collections::HashSet<_> = files
            .iter()
            .filter(|file| has_extension(file, &["heic", "heif", "jpg", "jpeg"]))
            .filter_map(|file| file.file_stem())
            .collect();
        for file in files.iter().filter(|file| has_extension(file, &VIDEO_EXTENSIONS)) {
            if has_extension(file, &["mov"]) && file.file_stem().is_some_and(|stem| photos.contains(stem)) {
                found.live_photos += 1;
            } else {
                found.videos.push(file.to_string_lossy().into_owned());
            }
        }
    }
    Ok(found)
}

/// Opens a native file picker for an existing iOS Live Photo (either half of a paired still + .mov).
#[tauri::command]
pub async fn pick_live_photo_file(title: String, filter_name: String) -> Result<Option<String>, CommandError> {
    let handle = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(filter_name, &["heic", "heif", "jpg", "jpeg", "mov", "pvt"])
        .pick_file()
        .await;

    Ok(handle.map(|f| f.path().to_string_lossy().into_owned()))
}

/// Opens a native file picker for an Android Motion Photo (`MVIMG_*.jpg`, `PXL_*.MP.jpg`, etc.).
#[tauri::command]
pub async fn pick_android_motion_photo(
    title: String,
    filter_name: String,
) -> Result<Option<String>, CommandError> {
    let handle = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(filter_name, &["jpg", "jpeg"])
        .pick_file()
        .await;

    Ok(handle.map(|f| f.path().to_string_lossy().into_owned()))
}

/// Probes a video via AVFoundation and evaluates initial iOS 17+ Lock Screen Wallpaper readiness.
#[tauri::command]
pub async fn probe_video(
    path: String,
    collage: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ProbeResponse, CommandError> {
    let open_video = state.open_video.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let metadata = platform::probe_video(&path).map_err(CommandError::from)?;
        // Lets the preview play this one video; the page can read no other file.
        app.asset_protocol_scope().allow_file(&path).map_err(CommandError::internal)?;
        // A collage video is shown next to the open one and does not replace it.
        if !collage.unwrap_or(false) {
            *open_video.lock().map_err(CommandError::internal)? = Some(PathBuf::from(&path));
        }
        let rec_duration = metadata.duration_sec.clamp(0.5, 2.5);
        let rec_start = 0.0;
        let rec_keyframe = (rec_start + rec_duration * 0.75).min(metadata.duration_sec.max(0.0));
        let readiness =
            evaluate_unedited_readiness(&metadata, rec_start, rec_duration, rec_keyframe, false);
        let small = enlarged_size(metadata.width, metadata.height).is_some();
        let info = platform::read_source_info(&path).unwrap_or_default().stored();
        Ok(ProbeResponse {
            has_date: info.exif_date.is_some(),
            has_place: info.latitude.is_some(),
            starting_settle: if small { SMOOTH_STRENGTH } else { 0.0 },
            metadata,
            readiness,
        })
    })
    .await
    .map_err(CommandError::internal)?
}

/// Pure, synchronous-fast readiness evaluation when the user scrubs the timeline.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn evaluate_wallpaper(
    metadata: VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    edited: bool,
    framed: bool,
    keep_original: bool,
    wake_fit: Option<livephoto_core::WakeFit>,
    wake_target_sec: Option<f64>,
) -> WallpaperReadiness {
    let mode = wake_fit.unwrap_or(livephoto_core::WakeFit::Off);
    if mode.is_active() {
        livephoto_core::evaluate_fit_wake_readiness(
            &metadata,
            framed,
            start_sec,
            duration_sec,
            keyframe_sec,
            mode,
            wake_target_sec.unwrap_or(ClipEdit::WAKE_DURATION_SEC),
        )
    } else if edited {
        evaluate_edited_readiness(&metadata, framed, start_sec, duration_sec, keyframe_sec)
    } else {
        evaluate_unedited_readiness(&metadata, start_sec, duration_sec, keyframe_sec, keep_original)
    }
}

/// Measures frame-to-frame motion continuity (frozen frames and hard scene cuts) on the selected window.
#[tauri::command]
pub async fn analyze_clip_motion(
    path: String,
    start_sec: f64,
    duration_sec: f64,
) -> Result<MotionAnalysis, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        platform::analyze_clip_motion(&path, start_sec, duration_sec).map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// The files opened from Finder or Explorer since the page last asked.
#[tauri::command]
pub fn take_opened_files(state: State<'_, AppState>) -> Result<Vec<String>, CommandError> {
    Ok(std::mem::take(&mut *state.opened.lock().map_err(CommandError::internal)?))
}

/// Suggests a clip and a cover from the first minute of the video. `None` when it is too short to choose.
#[tauri::command]
pub async fn find_best_moment(path: String) -> Result<Option<BestMoment>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let metadata = platform::probe_video(&path)?;
        Ok(best_moment(&platform::scan_frames(&path)?, metadata.duration_sec))
    })
    .await
    .map_err(CommandError::internal)?
}

/// Lightweight mono peak amplitudes across the video for the timeline waveform strip.
#[tauri::command]
pub async fn get_audio_waveform(path: String, buckets: Option<u32>) -> Result<Vec<f32>, CommandError> {
    let count = buckets.unwrap_or(140) as usize;
    tauri::async_runtime::spawn_blocking(move || {
        platform::audio_waveform(&path, count).map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Reopens an exported Live Photo (`.pvt`, `.mov`, or paired `.jpg`/`.heic`) and runs the full
/// official Apple `VCPSettlingEffectAnalyzer` / QuickTime binary atom / EXIF / FRC audit.
#[tauri::command]
pub async fn audit_live_photo(input_path: String) -> Result<LivePhotoAuditReport, CommandError> {
    tauri::async_runtime::spawn_blocking(move || audit(&input_path)).await.map_err(CommandError::internal)?
}

pub(crate) fn audit(input_path: &str) -> Result<LivePhotoAuditReport, CommandError> {
    let path = Path::new(input_path);
    if !path.exists() {
        return Err(CommandError::new("file_missing", input_path));
    }
    let (still_path, mov_path) = match transfer::resolve_live_photo_pair(path) {
        Ok((img, mov)) => (Some(img), mov),
        Err(_) if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("mov")) => {
            (None, path.to_path_buf())
        }
        Err(err) => return Err(err),
    };

    let mov_bytes = fs::read(&mov_path).map_err(CommandError::storage)?;
    let mov_atoms = inspect_mov_atoms(&mov_bytes);
    let still_info = match &still_path {
        Some(sp) => fs::read(sp).ok().map(|b| inspect_still_asset_id(&b)),
        None => None,
    };

    let mov_str = mov_path.to_string_lossy().into_owned();
    let metadata = platform::probe_video(&mov_str).map_err(CommandError::from)?;
    let (shown_frame_times, all_packet_count) =
        platform::probe_frame_times(&mov_str).unwrap_or_default();
    let motion = platform::analyze_clip_motion(&mov_str, 0.0, metadata.duration_sec.max(0.5)).ok();

    Ok(evaluate_official_live_audit(LiveAuditInput {
        mov_path: mov_str,
        still_path: still_path.map(|p| p.to_string_lossy().into_owned()),
        metadata,
        mov_atoms,
        still_info,
        shown_frame_times,
        all_packet_count,
        motion,
    }))
}

/// A small movie of a clip that was turned, condensed, or does not play forward, for the preview: a page plays a file as it is.
/// It starts at 0 and replaces the one before it.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn preview_playback(
    path: String,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: Option<f64>,
    playback: Playback,
    quarter_turns: u8,
    mirrored: bool,
    wake_fit: Option<livephoto_core::WakeFit>,
    wake_target_sec: Option<f64>,
    settle: Option<f64>,
    motion_curve: Option<livephoto_core::MotionCurve>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, CommandError> {
    let paths = state.paths.clone();
    let cache_use = state.cache_use.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let edit = ClipEdit {
            playback,
            quarter_turns,
            mirrored,
            wake_fit: wake_fit.unwrap_or(livephoto_core::WakeFit::Off),
            wake_target_sec: wake_target_sec.unwrap_or(ClipEdit::WAKE_DURATION_SEC),
            settle: settle.unwrap_or(0.0),
            motion_curve: motion_curve.unwrap_or(livephoto_core::MotionCurve::EaseOut),
            ..ClipEdit::UNCHANGED
        };
        let kf = keyframe_sec.unwrap_or(start_sec);
        let movie = render_playback_preview(&paths.preview_dir()?, &path, start_sec, duration_sec, kf, &edit)?;
        app.asset_protocol_scope().allow_file(&movie).map_err(CommandError::internal)?;
        Ok(movie)
    })
    .await
    .map_err(CommandError::internal)?
}

pub(super) fn render_playback_preview(
    dir: &Path,
    path: &str,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    edit: &ClipEdit,
) -> Result<String, CommandError> {
    let source = platform::probe_video(path)?;
    let scale = (960.0 / f64::from(source.width.max(source.height).max(1))).min(1.0);
    let even = |side: u32| ((f64::from(side) * scale / 2.0).round() as u32 * 2).max(2);
    // A new name each time, or the page would show the movie it already knows.
    let movie = dir.join(format!("{}.mov", Uuid::new_v4())).to_string_lossy().into_owned();
    let size = edit.turned_size(even(source.width), even(source.height));
    Ok(platform::render_wallpaper_edit(path, &movie, start_sec, duration_sec, keyframe_sec, edit, size, &[])?.video_path)
}

/// Extracts a preview JPEG data URL for the requested timestamp.
#[tauri::command]
pub async fn extract_frame_preview(
    path: String,
    time_sec: f64,
    max_width: Option<u32>,
) -> Result<FramePreviewResponse, CommandError> {
    let width = max_width.unwrap_or(1200);
    tauri::async_runtime::spawn_blocking(move || {
        let preview = platform::extract_frame_preview(&path, time_sec, width)
            .map_err(CommandError::from)?;
        Ok(FramePreviewResponse {
            data_url: preview.data_url,
            actual_time_sec: preview.actual_time_sec,
        })
    })
    .await
    .map_err(CommandError::internal)?
}
