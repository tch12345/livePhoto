use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use livephoto_core::{AppPaths, HistoryStore, SettingsStore};
use livephoto_p2p::Inbox;

use crate::p2p::{Arrivals, P2pTransfer};
use crate::transfer::{TransferSession, UploadSession};

/// Shared application state managed by Tauri.
///
/// Follows the macOS data-management rules:
/// - Resolves standard macOS Application Support, Caches, and Pictures paths
/// - Cleans up stale staging directories on startup
/// - Wraps the atomic stores behind an `Arc<Mutex<_>>` for safe concurrent access
pub struct AppState {
    pub paths: AppPaths,
    pub history: Arc<Mutex<HistoryStore>>,
    pub settings: Arc<Mutex<SettingsStore>>,
    /// Held for reading by work that uses the cache, and for writing while it is cleared.
    pub cache_use: Arc<RwLock<()>>,
    /// The video in the Studio. Clearing the cache must not delete it.
    pub open_video: Arc<Mutex<Option<PathBuf>>>,
    /// Active LAN HTTP server for sending a Live Photo to a phone over Wi-Fi.
    pub transfer: Arc<Mutex<Option<TransferSession>>>,
    /// Active LAN HTTP server for receiving videos/photos from a phone over Wi-Fi.
    pub upload: Arc<Mutex<Option<UploadSession>>>,
    /// Sending to or receiving from a device on any network.
    pub p2p: Arc<Mutex<Option<P2pTransfer>>>,
    /// Listens for the remembered devices while the app is open.
    pub p2p_inbox: Mutex<Option<Inbox>>,
    /// What has arrived and is not saved yet.
    pub p2p_arrivals: Arrivals,
    /// Files opened from Finder or Explorer that the page has not asked for yet.
    pub opened: Arc<Mutex<Vec<String>>>,
}

impl AppState {
    pub fn init() -> Result<Self, String> {
        let paths = AppPaths::resolve().map_err(|e| format!("could not prepare the app folders: {e}"))?;
        paths.cleanup_stale_staging();
        let history = Arc::new(Mutex::new(HistoryStore::new(paths.history_file.clone())));
        let settings = Arc::new(Mutex::new(SettingsStore::new(paths.settings_file.clone())));
        Ok(Self {
            paths,
            history,
            settings,
            cache_use: Arc::default(),
            open_video: Arc::default(),
            transfer: Arc::default(),
            upload: Arc::default(),
            p2p: Arc::default(),
            p2p_inbox: Mutex::default(),
            p2p_arrivals: Arc::default(),
            opened: Arc::default(),
        })
    }
}
