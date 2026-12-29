use livephoto_core::{AppPaths, AppSettings, CacheSummary, FolderName, HistoryRecord};
use serde::Serialize;
use tauri::State;

use crate::error::CommandError;
use crate::platform;
use crate::state::AppState;
use crate::transfer;

/// Loads all persisted conversion history records (auto-flagging missing files).
#[tauri::command]
pub async fn get_history(state: State<'_, AppState>) -> Result<Vec<HistoryRecord>, CommandError> {
    let history = state.history.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let store = history.lock().map_err(CommandError::internal)?;
        store.load().map_err(CommandError::from)
    })
    .await
    .map_err(CommandError::internal)?
}

/// A small JPEG of an exported cover, as a data URL. WebKit on macOS 13 cannot show HEIC itself.
/// It takes a history ID, not a path, so the page cannot ask for other files.
#[tauri::command]
pub async fn get_history_thumbnail(id: String, state: State<'_, AppState>) -> Result<String, CommandError> {
    let history = state.history.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let records = history.lock().map_err(CommandError::internal)?.load()?;
        let record = records
            .iter()
            .find(|record| record.id == id)
            .ok_or_else(|| CommandError::new("file_missing", &id))?;
        // Twice the size it is shown at, for Retina screens.
        Ok(platform::image_thumbnail(&record.image_path, 148)?)
    })
    .await
    .map_err(CommandError::internal)?
}

#[derive(Debug, Serialize)]
pub struct SettingsResponse {
    #[serde(flatten)]
    pub settings: AppSettings,
    /// Shown while `export_dir` is not set.
    pub default_export_dir: String,
}

fn settings_response(settings: AppSettings, paths: &AppPaths) -> SettingsResponse {
    SettingsResponse {
        settings,
        default_export_dir: paths.default_export_dir.to_string_lossy().into_owned(),
    }
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<SettingsResponse, CommandError> {
    let (store, paths) = (state.settings.clone(), state.paths.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let settings = store.lock().map_err(CommandError::internal)?.load()?;
        Ok(settings_response(settings, &paths))
    })
    .await
    .map_err(CommandError::internal)?
}

/// Lets the user choose where new Live Photos go. Returns `None` when they cancel.
#[tauri::command]
pub async fn pick_export_dir(
    title: String,
    state: State<'_, AppState>,
) -> Result<Option<String>, CommandError> {
    let store = state.settings.clone();
    let Some(folder) = rfd::AsyncFileDialog::new().set_title(title).pick_folder().await else {
        return Ok(None);
    };
    let dir = folder.path().to_string_lossy().into_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let store = store.lock().map_err(CommandError::internal)?;
        Ok(store.set_export_dir(Some(dir))?.export_dir)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn reset_export_dir(state: State<'_, AppState>) -> Result<SettingsResponse, CommandError> {
    let (store, paths) = (state.settings.clone(), state.paths.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let settings = store.lock().map_err(CommandError::internal)?.set_export_dir(None)?;
        Ok(settings_response(settings, &paths))
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn set_folder_name(naming: FolderName, state: State<'_, AppState>) -> Result<SettingsResponse, CommandError> {
    let (store, paths) = (state.settings.clone(), state.paths.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let settings = store.lock().map_err(CommandError::internal)?.set_folder_name(naming)?;
        Ok(settings_response(settings, &paths))
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn get_cache_summary(state: State<'_, AppState>) -> Result<CacheSummary, CommandError> {
    let paths = state.paths.clone();
    tauri::async_runtime::spawn_blocking(move || paths.measure_cache())
        .await
        .map_err(CommandError::internal)
}

/// Deletes temporary files, except an iPhone video that is open in the Studio.
#[tauri::command]
pub async fn clear_cache(state: State<'_, AppState>) -> Result<CacheSummary, CommandError> {
    let (paths, cache_use, open_video) =
        (state.paths.clone(), state.cache_use.clone(), state.open_video.clone());
    let upload = state.upload.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _clearing = cache_use
            .try_write()
            .map_err(|_| CommandError::new("cache_busy", "A conversion or import is running"))?;
        // Files from a phone arrive in the cache folder.
        if upload.lock().map_err(CommandError::internal)?.as_ref().is_some_and(transfer::UploadSession::is_busy) {
            return Err(CommandError::new("cache_busy", "A phone is sending files"));
        }
        let open_video = open_video.lock().map_err(CommandError::internal)?.clone();
        Ok(paths.clear_cache(open_video.as_deref())?)
    })
    .await
    .map_err(CommandError::internal)?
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
