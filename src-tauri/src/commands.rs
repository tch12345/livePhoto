use std::fs;
use std::path::{Path, PathBuf};

use livephoto_core::{
    evaluate_wallpaper_readiness, ConnectedDevice, ConversionRequest, ConversionResult,
    HistoryRecord, ImportOutcome, VideoMetadata, WallpaperReadiness,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::error::CommandError;
use crate::state::AppState;

#[derive(Debug, Serialize)]
pub struct ProbeResponse {
    pub metadata: VideoMetadata,
    pub readiness: WallpaperReadiness,
}

#[derive(Debug, Serialize)]
pub struct FramePreviewResponse {
    pub data_url: String,
    pub actual_time_sec: f64,
}

#[derive(Debug, Serialize)]
pub struct ConvertResponse {
    pub result: ConversionResult,
    pub history_record: HistoryRecord,
}

/// Opens a native macOS file picker for a source video. The UI passes its text already translated.
#[tauri::command]
pub async fn pick_video_file(title: String, filter_name: String) -> Result<Option<String>, CommandError> {
    let handle = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(filter_name, &["mov", "mp4", "m4v"])
        .pick_file()
        .await;

    Ok(handle.map(|f| f.path().to_string_lossy().into_owned()))
}

/// Probes a video via AVFoundation and evaluates initial iOS 17+ Lock Screen Wallpaper readiness.
#[tauri::command]
pub async fn probe_video(path: String, app: AppHandle) -> Result<ProbeResponse, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let metadata = macos_bridge::probe_video(&path).map_err(CommandError::from)?;
        // Lets the preview play this one video; the page can read no other file.
        app.asset_protocol_scope().allow_file(&path).map_err(CommandError::internal)?;
        let rec_duration = metadata.duration_sec.clamp(0.5, 2.5);
        let rec_start = 0.0;
        let rec_keyframe = (rec_start + rec_duration * 0.75).min(metadata.duration_sec.max(0.0));
        let readiness =
            evaluate_wallpaper_readiness(&metadata, rec_start, rec_duration, rec_keyframe);
        Ok(ProbeResponse {
            metadata,
            readiness,
        })
    })
    .await
    .map_err(CommandError::internal)?
}

/// Pure, synchronous-fast readiness evaluation when the user scrubs the timeline.
#[tauri::command]
pub fn evaluate_wallpaper(
    metadata: VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
) -> WallpaperReadiness {
    evaluate_wallpaper_readiness(&metadata, start_sec, duration_sec, keyframe_sec)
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
        let preview = macos_bridge::extract_frame_preview(&path, time_sec, width)
            .map_err(CommandError::from)?;
        Ok(FramePreviewResponse {
            data_url: preview.data_url,
            actual_time_sec: preview.actual_time_sec,
        })
    })
    .await
    .map_err(CommandError::internal)?
}

/// Moves a file or directory (such as a `.pvt` bundle) from staging to final export directory.
/// Uses atomic `fs::rename` first, falling back to recursive copy + remove on cross-device moves.
fn move_entry_atomic(src: &Path, dst: &Path) -> Result<(), CommandError> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_recursive(src, dst)?;
    if src.is_dir() {
        fs::remove_dir_all(src).map_err(CommandError::storage)?;
    } else {
        fs::remove_file(src).map_err(CommandError::storage)?;
    }
    Ok(())
}

fn copy_recursive(src: &Path, dst: &Path) -> Result<(), CommandError> {
    if src.is_dir() {
        fs::create_dir_all(dst).map_err(CommandError::storage)?;
        let entries = fs::read_dir(src).map_err(CommandError::storage)?;
        for entry in entries {
            let entry = entry.map_err(CommandError::storage)?;
            let child_src = entry.path();
            let child_dst = dst.join(entry.file_name());
            copy_recursive(&child_src, &child_dst)?;
        }
    } else {
        fs::copy(src, dst).map_err(CommandError::storage)?;
    }
    Ok(())
}

fn move_staged_artifact(staged_path: &str, export_dir: &Path) -> Result<String, CommandError> {
    let src = PathBuf::from(staged_path);
    if !src.exists() {
        return Err(CommandError::storage(format!("missing {}", src.display())));
    }
    let file_name = src
        .file_name()
        .ok_or_else(|| CommandError::storage(format!("invalid path {}", src.display())))?;
    let dst = export_dir.join(file_name);
    move_entry_atomic(&src, &dst)?;
    Ok(dst.to_string_lossy().into_owned())
}

/// Converts a video clip into a lossless Apple Live Photo (`.heic` + `.mov` + `.pvt`).
///
/// Stages output inside `~/Library/Caches/com.livephotostudio.app/staging/<uuid>/`,
/// verifies all artifacts, then atomically moves them into a collision-safe export folder
/// and records the entry in `HistoryStore`.
#[tauri::command]
pub async fn convert_video(
    request: ConversionRequest,
    state: State<'_, AppState>,
) -> Result<ConvertResponse, CommandError> {
    let paths = state.paths.clone();
    let history = state.history.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let staging_dir = paths
            .create_staging_dir()
            .map_err(CommandError::from)?;
        let staging_str = staging_dir.to_string_lossy().into_owned();

        let staged_result = macos_bridge::convert_video_to_live_photo(
            &request.video_path,
            &staging_str,
            request.start_sec,
            request.duration_sec,
            request.keyframe_sec,
            request.lossless_passthrough,
        );

        let mut result = match staged_result {
            Ok(res) => res,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(err.into());
            }
        };

        let source_path = Path::new(&request.video_path);
        let source_name = source_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("LivePhoto")
            .to_string();
        let stem = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("LivePhoto");

        let base_export_dir = request.output_dir.as_deref().map(Path::new);
        let export_dir = match paths.next_export_folder(base_export_dir, stem) {
            Ok(dir) => dir,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(err.into());
            }
        };

        let publish_outcome = (|| -> Result<(), CommandError> {
            result.image_path = move_staged_artifact(&result.image_path, &export_dir)?;
            result.video_path = move_staged_artifact(&result.video_path, &export_dir)?;
            result.pvt_path = move_staged_artifact(&result.pvt_path, &export_dir)?;
            Ok(())
        })();

        let _ = fs::remove_dir_all(&staging_dir);
        if let Err(err) = publish_outcome {
            let _ = fs::remove_dir_all(&export_dir);
            return Err(err);
        }

        let output_meta = macos_bridge::probe_video(&result.video_path).ok();
        let wallpaper_ready = output_meta
            .as_ref()
            .map(|meta| {
                evaluate_wallpaper_readiness(meta, 0.0, result.duration_sec, result.keyframe_offset_sec)
                    .ready
            })
            .unwrap_or(false);

        let history_record = HistoryRecord {
            id: Uuid::new_v4().to_string(),
            asset_id: result.asset_id.clone(),
            created_at: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
            source_name,
            source_path: request.video_path,
            image_path: result.image_path.clone(),
            video_path: result.video_path.clone(),
            pvt_path: result.pvt_path.clone(),
            mode: result.mode.clone(),
            duration_sec: result.duration_sec,
            width: result.width,
            height: result.height,
            fps: result.fps,
            wallpaper_ready,
            imported_to_photos: false,
            files_missing: false,
        };

        {
            let store = history
                .lock()
                .map_err(CommandError::internal)?;
            store
                .append(history_record.clone())
                .map_err(CommandError::from)?;
        }

        Ok(ConvertResponse {
            result,
            history_record,
        })
    })
    .await
    .map_err(CommandError::internal)?
}

/// Imports a generated Live Photo pair into macOS Photos via PhotoKit and marks history.
#[tauri::command]
pub async fn import_to_photos(
    image_path: String,
    video_path: String,
    asset_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<ImportOutcome, CommandError> {
    let history = state.history.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let outcome = device_sync::import_via_photos(&image_path, &video_path)
            .map_err(CommandError::from)?;

        if outcome.success {
            if let Some(ref aid) = asset_id {
                if let Ok(store) = history.lock() {
                    let _ = store.mark_imported_to_photos(aid);
                }
            }
        }

        Ok(outcome)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Opens the macOS AirDrop sharing service picker for the generated Live Photo.
#[tauri::command]
pub async fn airdrop_live_photo(
    image_path: String,
    video_path: String,
    pvt_path: String,
) -> Result<ImportOutcome, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        device_sync::send_via_airdrop(&image_path, &video_path, &pvt_path)
            .map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Reveals a file or `.pvt` bundle in macOS Finder.
#[tauri::command]
pub async fn reveal_in_finder(path: String) -> Result<ImportOutcome, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        macos_bridge::reveal_in_finder(&path).map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Launches or focuses the macOS Photos application.
#[tauri::command]
pub fn open_photos_app() -> Result<(), CommandError> {
    device_sync::open_photos_app().map_err(CommandError::from)
}

/// Lists USB-connected iPhones/iPads via `system_profiler` off the UI thread.
#[tauri::command]
pub async fn list_connected_iphones() -> Result<Vec<ConnectedDevice>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        device_sync::list_connected_iphones().map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Loads all persisted conversion history records (auto-flagging missing files).
#[tauri::command]
pub fn get_history(state: State<'_, AppState>) -> Result<Vec<HistoryRecord>, CommandError> {
    let store = state
        .history
        .lock()
        .map_err(CommandError::internal)?;
    store.load().map_err(CommandError::from)
}

/// Removes a history entry by ID and returns the updated list.
#[tauri::command]
pub fn delete_history_record(
    id: String,
    state: State<'_, AppState>,
) -> Result<Vec<HistoryRecord>, CommandError> {
    let store = state
        .history
        .lock()
        .map_err(CommandError::internal)?;
    store
        .remove(&id)
        .map_err(CommandError::from)
}
