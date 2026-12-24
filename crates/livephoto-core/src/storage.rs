use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::models::HistoryRecord;

const HISTORY_SCHEMA_VERSION: u32 = 1;
const BUNDLE_ID: &str = "com.livephotostudio.app";

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("unable to resolve home directory")]
    NoHomeDir,
    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("history was damaged; the old file was kept at {}", backup.display())]
    HistoryDamaged { backup: PathBuf },
}

/// Standard macOS app directories following Apple File System Programming Guide.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub app_support_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub staging_root: PathBuf,
    pub default_export_dir: PathBuf,
    pub history_file: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self, StorageError> {
        #[cfg(target_os = "windows")]
        let (app_support_dir, cache_dir, default_export_dir) = {
            let user_profile = std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .ok_or(StorageError::NoHomeDir)?;
            let roaming = std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| user_profile.join("AppData\\Roaming"));
            let local = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| user_profile.join("AppData\\Local"));
            (
                roaming.join("LivePhoto Studio"),
                local.join("LivePhoto Studio").join("Cache"),
                user_profile.join("Pictures").join("LivePhoto Studio"),
            )
        };

        #[cfg(not(target_os = "windows"))]
        let (app_support_dir, cache_dir, default_export_dir) = {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or(StorageError::NoHomeDir)?;
            (
                home.join("Library/Application Support").join(BUNDLE_ID),
                home.join("Library/Caches").join(BUNDLE_ID),
                home.join("Pictures/LivePhoto Studio"),
            )
        };

        let staging_root = cache_dir.join("staging");
        let history_file = app_support_dir.join("history.json");

        for dir in [&app_support_dir, &cache_dir, &staging_root, &default_export_dir] {
            fs::create_dir_all(dir)?;
        }

        Ok(Self {
            app_support_dir,
            cache_dir,
            staging_root,
            default_export_dir,
            history_file,
        })
    }

    /// Creates an isolated staging directory for atomic Live Photo generation.
    pub fn create_staging_dir(&self) -> Result<PathBuf, StorageError> {
        let dir = self.staging_root.join(Uuid::new_v4().to_string());
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Purges leftover staging directories on startup to prevent cache bloat.
    pub fn cleanup_stale_staging(&self) {
        if let Ok(entries) = fs::read_dir(&self.staging_root) {
            for entry in entries.flatten() {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    /// Produces a collision-safe export subdirectory for a given video stem.
    pub fn next_export_folder(&self, base_dir: Option<&Path>, stem: &str) -> Result<PathBuf, StorageError> {
        let root = base_dir.unwrap_or(&self.default_export_dir);
        fs::create_dir_all(root)?;

        let clean_stem: String = stem
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .take(48)
            .collect();
        let clean_stem = if clean_stem.is_empty() {
            "LivePhoto".to_string()
        } else {
            clean_stem
        };

        let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let folder = root.join(format!("{}_{}", clean_stem, timestamp));
        fs::create_dir_all(&folder)?;
        Ok(folder)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct HistoryFile {
    schema_version: u32,
    records: Vec<HistoryRecord>,
}

/// Atomic JSON history store (write-temp + sync + rename).
#[derive(Debug, Clone)]
pub struct HistoryStore {
    path: PathBuf,
}

impl HistoryStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Result<Vec<HistoryRecord>, StorageError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&self.path)?;
        let Ok(mut parsed) = serde_json::from_str::<HistoryFile>(&raw) else {
            return Err(self.set_damaged_file_aside()?);
        };
        for rec in &mut parsed.records {
            rec.files_missing = !Path::new(&rec.image_path).exists() || !Path::new(&rec.video_path).exists();
        }
        Ok(parsed.records)
    }

    /// Moves an unreadable history file out of the way so a later save cannot destroy it.
    fn set_damaged_file_aside(&self) -> Result<StorageError, StorageError> {
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let backup = self
            .path
            .with_file_name(format!("history.damaged-{stamp}-{}.json", Uuid::new_v4().simple()));
        fs::rename(&self.path, &backup)?;
        Ok(StorageError::HistoryDamaged { backup })
    }

    /// Like `load`, but starts a new list once a damaged file is safely set aside.
    /// Other errors, such as missing permission, still stop the update.
    fn load_for_update(&self) -> Result<Vec<HistoryRecord>, StorageError> {
        match self.load() {
            Err(StorageError::HistoryDamaged { .. }) => Ok(Vec::new()),
            other => other,
        }
    }

    pub fn append(&self, record: HistoryRecord) -> Result<Vec<HistoryRecord>, StorageError> {
        let mut records = self.load_for_update()?;
        records.insert(0, record);
        records.truncate(100);
        self.save_atomic(&records)?;
        Ok(records)
    }

    pub fn mark_imported_to_photos(&self, asset_id: &str) -> Result<Vec<HistoryRecord>, StorageError> {
        let mut records = self.load_for_update()?;
        for rec in &mut records {
            if rec.asset_id == asset_id {
                rec.imported_to_photos = true;
            }
        }
        self.save_atomic(&records)?;
        Ok(records)
    }

    pub fn remove(&self, id: &str) -> Result<Vec<HistoryRecord>, StorageError> {
        let mut records = self.load_for_update()?;
        records.retain(|r| r.id != id);
        self.save_atomic(&records)?;
        Ok(records)
    }

    fn save_atomic(&self, records: &[HistoryRecord]) -> Result<(), StorageError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = HistoryFile {
            schema_version: HISTORY_SCHEMA_VERSION,
            records: records.to_vec(),
        };
        let bytes = serde_json::to_vec_pretty(&payload)?;
        let tmp_path = self.path.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        fs::rename(&tmp_path, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (PathBuf, HistoryStore) {
        let dir = std::env::temp_dir().join(format!("lp-history-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let store = HistoryStore::new(dir.join("history.json"));
        (dir, store)
    }

    fn record(id: &str) -> HistoryRecord {
        serde_json::from_value(serde_json::json!({
            "id": id, "asset_id": id, "created_at": "", "source_name": "", "source_path": "",
            "image_path": "", "video_path": "", "pvt_path": "", "mode": "passthrough",
            "duration_sec": 2.5, "width": 1080, "height": 1920, "fps": 30.0,
            "wallpaper_ready": true, "imported_to_photos": false,
        }))
        .unwrap()
    }

    fn damaged_copies(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("history.damaged-"))
            .map(|e| fs::read_to_string(e.path()).unwrap())
            .collect()
    }

    #[test]
    fn saves_marks_and_removes_records() {
        let (dir, store) = store();
        store.append(record("a")).unwrap();
        store.append(record("b")).unwrap();
        assert!(store.mark_imported_to_photos("a").unwrap()[1].imported_to_photos);
        store.remove("b").unwrap();
        let left = store.load().unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "a");
    }

    #[test]
    fn saving_over_a_damaged_history_keeps_the_old_file() {
        let (dir, store) = store();
        fs::write(dir.join("history.json"), "{ damaged").unwrap();
        let records = store.append(record("new")).unwrap();
        let kept = damaged_copies(&dir);
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(kept, ["{ damaged"]);
    }

    #[test]
    fn loading_a_damaged_history_reports_it_once() {
        let (dir, store) = store();
        fs::write(dir.join("history.json"), "{ damaged").unwrap();
        let first = store.load();
        let second = store.load();
        fs::remove_dir_all(dir).unwrap();
        assert!(matches!(first, Err(StorageError::HistoryDamaged { .. })));
        assert!(second.unwrap().is_empty());
    }
}
