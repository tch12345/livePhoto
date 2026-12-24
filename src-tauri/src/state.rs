use std::sync::{Arc, Mutex};

use livephoto_core::{AppPaths, HistoryStore};

/// Shared application state managed by Tauri.
///
/// Follows the macOS data-management rules:
/// - Resolves standard macOS Application Support, Caches, and Pictures paths
/// - Cleans up stale staging directories on startup
/// - Wraps atomic `HistoryStore` behind an `Arc<Mutex<_>>` for safe concurrent access
pub struct AppState {
    pub paths: AppPaths,
    pub history: Arc<Mutex<HistoryStore>>,
}

impl AppState {
    pub fn init() -> Result<Self, String> {
        let paths = AppPaths::resolve().map_err(|e| format!("could not prepare the app folders: {e}"))?;
        paths.cleanup_stale_staging();
        let history = Arc::new(Mutex::new(HistoryStore::new(paths.history_file.clone())));
        Ok(Self { paths, history })
    }
}
