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
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or(StorageError::NoHomeDir)?;

        let app_support_dir = home.join("Library/Application Support").join(BUNDLE_ID);
        let cache_dir = home.join("Library/Caches").join(BUNDLE_ID);
        let staging_root = cache_dir.join("staging");
        let default_export_dir = home.join("Pictures/LivePhoto Studio");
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
        let mut parsed: HistoryFile = serde_json::from_str(&raw)?;
        for rec in &mut parsed.records {
            rec.files_missing = !Path::new(&rec.image_path).exists() || !Path::new(&rec.video_path).exists();
        }
        Ok(parsed.records)
    }

    pub fn append(&self, record: HistoryRecord) -> Result<Vec<HistoryRecord>, StorageError> {
        let mut records = self.load().unwrap_or_default();
        records.insert(0, record);
        records.truncate(100);
        self.save_atomic(&records)?;
        Ok(records)
    }

    pub fn mark_imported_to_photos(&self, asset_id: &str) -> Result<Vec<HistoryRecord>, StorageError> {
        let mut records = self.load().unwrap_or_default();
        for rec in &mut records {
            if rec.asset_id == asset_id {
                rec.imported_to_photos = true;
            }
        }
        self.save_atomic(&records)?;
        Ok(records)
    }

    pub fn remove(&self, id: &str) -> Result<Vec<HistoryRecord>, StorageError> {
        let mut records = self.load().unwrap_or_default();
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
