use tauri::State;
use uuid::Uuid;

use livephoto_core::{ConnectedDevice, DeviceVideoItem, ImportOutcome, PermissionStatus, PulledVideo};

use crate::error::CommandError;
use crate::platform;
use crate::state::AppState;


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
        platform::reveal_in_finder(&path).map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Launches or focuses the macOS Photos application.
#[tauri::command]
pub fn open_photos_app() -> Result<(), CommandError> {
    device_sync::open_photos_app().map_err(CommandError::from)
}

/// Checks current OS permission status (macOS Photos add-only authorization) without prompting.
#[tauri::command]
pub async fn check_permissions() -> Result<PermissionStatus, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        platform::check_permissions().map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Requests macOS Photos add-only authorization via the native OS prompt.
#[tauri::command]
pub async fn request_photos_permission() -> Result<PermissionStatus, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        platform::request_photos_permission().map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Opens System Settings directly to Privacy & Security > Photos.
#[tauri::command]
pub async fn open_privacy_settings() -> Result<ImportOutcome, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        platform::open_privacy_settings().map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Launches or focuses the macOS Image Capture application.
#[tauri::command]
pub fn open_image_capture_app() -> Result<(), CommandError> {
    device_sync::open_image_capture_app().map_err(CommandError::from)
}

/// Lists videos on the connected iPhone via macOS ImageCaptureCore off the UI thread.
#[tauri::command]
pub async fn list_iphone_videos() -> Result<Vec<DeviceVideoItem>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        device_sync::list_iphone_videos().map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Downloads a video from the connected iPhone into the local cache without erasing it from the phone.
#[tauri::command]
pub async fn pull_iphone_video(
    item_name: String,
    state: State<'_, AppState>,
) -> Result<PulledVideo, CommandError> {
    let dest_dir = state.paths.imports_dir().join(Uuid::new_v4().to_string());
    let dest_str = dest_dir.to_string_lossy().into_owned();
    let cache_use = state.cache_use.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        device_sync::pull_iphone_video(&item_name, &dest_str).map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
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
