use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::wallpaper::lock_screen_size;
use crate::models::{AppSettings, CacheSummary, FolderName, HistoryRecord};

const HISTORY_SCHEMA_VERSION: u32 = 1;
#[cfg(not(target_os = "windows"))]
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
    #[error("settings were damaged; the old file was kept at {}", backup.display())]
    SettingsDamaged { backup: PathBuf },
}

/// Moves an unreadable JSON file out of the way so a later save cannot destroy it.
fn set_damaged_file_aside(path: &Path) -> Result<PathBuf, StorageError> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let backup = path.with_file_name(format!("{stem}.damaged-{stamp}-{}.json", Uuid::new_v4().simple()));
    fs::rename(path, &backup)?;
    Ok(backup)
}

/// Writes a temporary file, syncs it, then renames it, so a crash never leaves half a file.
fn write_json_atomic(path: &Path, value: &impl Serialize) -> Result<(), StorageError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(value)?;
    let tmp_path = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Adds up the files below `dir`. Links are not followed.
fn measure_dir(dir: &Path) -> (u64, u64) {
    let Ok(entries) = fs::read_dir(dir) else { return (0, 0) };
    entries.flatten().fold((0, 0), |(bytes, files), entry| {
        let (more_bytes, more_files) = match entry.metadata() {
            Ok(meta) if meta.is_dir() => measure_dir(&entry.path()),
            Ok(meta) => (meta.len(), 1),
            Err(_) => (0, 0),
        };
        (bytes + more_bytes, files + more_files)
    })
}

/// Deletes what is inside `dir`, except the entry that holds `keep`. Links are removed, not followed.
fn empty_dir(dir: &Path, keep: Option<&Path>) -> Result<(), StorageError> {
    let entries = match fs::read_dir(dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let mut first_error = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if keep.is_some_and(|keep| keep.starts_with(&path)) {
            continue;
        }
        let removed = match entry.file_type() {
            Ok(kind) if kind.is_dir() => fs::remove_dir_all(&path),
            _ => fs::remove_file(&path),
        };
        if let Err(error) = removed {
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), |error| Err(error.into()))
}

/// Standard macOS app directories following Apple File System Programming Guide.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub app_support_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub staging_root: PathBuf,
    pub default_export_dir: PathBuf,
    pub history_file: PathBuf,
    pub settings_file: PathBuf,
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
        let settings_file = app_support_dir.join("settings.json");

        for dir in [&app_support_dir, &cache_dir, &staging_root, &default_export_dir] {
            fs::create_dir_all(dir)?;
        }

        Ok(Self {
            app_support_dir,
            cache_dir,
            staging_root,
            default_export_dir,
            history_file,
            settings_file,
        })
    }

    /// Videos copied from an iPhone.
    pub fn imports_dir(&self) -> PathBuf {
        self.cache_dir.join("imports")
    }

    pub fn measure_cache(&self) -> CacheSummary {
        let (imports_bytes, imports) = measure_dir(&self.imports_dir());
        let (staging_bytes, staging) = measure_dir(&self.staging_root);
        CacheSummary {
            total_bytes: imports_bytes + staging_bytes,
            imports_bytes,
            staging_bytes,
            file_count: imports + staging,
        }
    }

    /// Deletes temporary files only. `open_video` is kept, because the user may be editing an iPhone copy.
    /// Nothing may be converting or importing while this runs.
    pub fn clear_cache(&self, open_video: Option<&Path>) -> Result<CacheSummary, StorageError> {
        let imports = empty_dir(&self.imports_dir(), open_video);
        empty_dir(&self.staging_root, None)?;
        imports?;
        Ok(self.measure_cache())
    }

    /// Creates an isolated staging directory for atomic Live Photo generation.
    pub fn create_staging_dir(&self) -> Result<PathBuf, StorageError> {
        let dir = self.staging_root.join(Uuid::new_v4().to_string());
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// An empty folder for the preview movie. Emptied each time, so only the newest one is kept.
    pub fn preview_dir(&self) -> Result<PathBuf, StorageError> {
        let dir = self.staging_root.join("preview");
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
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
    pub fn next_export_folder(
        &self,
        base_dir: Option<&Path>,
        stem: &str,
        naming: FolderName,
    ) -> Result<PathBuf, StorageError> {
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
        // Two exports can start in the same second. `create_dir` never takes a folder that already exists.
        let name = match naming {
            FolderName::NameFirst => format!("{clean_stem}_{timestamp}"),
            FolderName::DateFirst => format!("{timestamp}_{clean_stem}"),
            FolderName::NameOnly => clean_stem,
        };
        let mut folder = root.join(&name);
        for number in 2.. {
            match fs::create_dir(&folder) {
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    folder = root.join(format!("{name}_{number}"));
                }
                created => return created.map(|()| folder).map_err(Into::into),
            }
        }
        unreachable!("the loop only ends with a folder or an error")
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
            return Err(StorageError::HistoryDamaged { backup: set_damaged_file_aside(&self.path)? });
        };
        for rec in &mut parsed.records {
            rec.files_missing = !Path::new(&rec.image_path).exists() || !Path::new(&rec.video_path).exists();
            rec.source_missing = !Path::new(&rec.source_path).is_file();
            // Older versions called large videos ready, but the iPhone refuses them.
            if lock_screen_size(rec.width, rec.height).is_some() {
                rec.wallpaper_ready = false;
                if let Some(score) = rec.wallpaper_score {
                    rec.wallpaper_score = Some(score.min(49));
                }
            }
        }
        Ok(parsed.records)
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
        let payload = HistoryFile {
            schema_version: HISTORY_SCHEMA_VERSION,
            records: records.to_vec(),
        };
        write_json_atomic(&self.path, &payload)
    }
}

/// Atomic JSON store for `AppSettings`.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// A damaged file is set aside and reported once; after that the standard settings apply.
    pub fn load(&self) -> Result<AppSettings, StorageError> {
        let raw = match fs::read(&self.path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(AppSettings::default()),
            other => other?,
        };
        match serde_json::from_slice(&raw) {
            Ok(settings) => Ok(settings),
            Err(_) => Err(StorageError::SettingsDamaged { backup: set_damaged_file_aside(&self.path)? }),
        }
    }

    pub fn set_export_dir(&self, export_dir: Option<String>) -> Result<AppSettings, StorageError> {
        self.change(|settings| settings.export_dir = export_dir)
    }

    pub fn set_folder_name(&self, naming: FolderName) -> Result<AppSettings, StorageError> {
        self.change(|settings| settings.folder_name = naming)
    }

    pub fn set_check_updates(&self, enabled: bool) -> Result<AppSettings, StorageError> {
        self.change(|settings| settings.check_updates = enabled)
    }

    fn change(&self, apply: impl FnOnce(&mut AppSettings)) -> Result<AppSettings, StorageError> {
        let mut settings = match self.load() {
            Err(StorageError::SettingsDamaged { .. }) => AppSettings::default(),
            other => other?,
        };
        apply(&mut settings);
        write_json_atomic(&self.path, &settings)?;
        Ok(settings)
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
    fn exports_made_in_the_same_second_get_their_own_folders() {
        let (dir, _) = store();
        let paths = AppPaths {
            app_support_dir: dir.clone(),
            cache_dir: dir.clone(),
            staging_root: dir.clone(),
            default_export_dir: dir.clone(),
            history_file: dir.join("history.json"),
            settings_file: dir.join("settings.json"),
        };
        let folders: std::collections::HashSet<_> =
            (0..5).map(|_| paths.next_export_folder(Some(&dir), "clip", FolderName::NameFirst).unwrap()).collect();
        assert_eq!(folders.len(), 5);
        let named = |naming| {
            let folder = paths.next_export_folder(Some(&dir), "clip", naming).unwrap();
            folder.file_name().unwrap().to_string_lossy().into_owned()
        };
        assert_eq!([named(FolderName::NameOnly), named(FolderName::NameOnly)], ["clip", "clip_2"]);
        assert!(named(FolderName::DateFirst).ends_with("_clip"));
        fs::remove_dir_all(dir).unwrap();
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

    #[test]
    fn large_videos_are_no_longer_called_wallpaper_ready() {
        let (dir, store) = store();
        store.append(record("fits")).unwrap();
        store.append(HistoryRecord { width: 1440, height: 2560, ..record("large") }).unwrap();
        let records = store.load().unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert!(!records[0].wallpaper_ready && records[1].wallpaper_ready);
    }

    #[test]
    fn records_whose_source_video_is_gone_are_marked() {
        let (dir, store) = store();
        let video = dir.join("source.mov");
        fs::write(&video, "video").unwrap();
        let mut kept = record("kept");
        kept.source_path = video.to_string_lossy().into_owned();
        store.append(kept).unwrap();
        let before = store.load().unwrap()[0].source_missing;
        fs::remove_file(&video).unwrap();
        let after = store.load().unwrap()[0].source_missing;
        fs::remove_dir_all(dir).unwrap();
        assert!(!before && after);
    }

    #[test]
    fn settings_survive_a_restart_and_can_be_reset() {
        let dir = std::env::temp_dir().join(format!("lp-settings-{}", Uuid::new_v4()));
        let store = SettingsStore::new(dir.join("settings.json"));
        assert_eq!(store.load().unwrap(), AppSettings::default());
        store.set_export_dir(Some("/Volumes/照片".into())).unwrap();
        let reopened = SettingsStore::new(dir.join("settings.json")).load().unwrap();
        let reset = store.set_export_dir(None).unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(reopened.export_dir.as_deref(), Some("/Volumes/照片"));
        assert_eq!(reset, AppSettings::default());
    }

    #[test]
    fn damaged_settings_are_kept_and_reported_once() {
        let dir = std::env::temp_dir().join(format!("lp-settings-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), "{ damaged").unwrap();
        let store = SettingsStore::new(dir.join("settings.json"));
        let first = store.load();
        let second = store.load();
        let Err(StorageError::SettingsDamaged { backup }) = first else { panic!("not reported: {first:?}") };
        let kept = fs::read_to_string(&backup).unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert!(backup.file_name().unwrap().to_string_lossy().starts_with("settings.damaged-"));
        assert_eq!(kept, "{ damaged");
        assert_eq!(second.unwrap(), AppSettings::default());
    }

    #[test]
    fn clearing_the_cache_leaves_exports_and_the_open_video_alone() {
        let dir = std::env::temp_dir().join(format!("lp-cache-{}", Uuid::new_v4()));
        let paths = AppPaths {
            app_support_dir: dir.join("support"),
            cache_dir: dir.join("cache"),
            staging_root: dir.join("cache/staging"),
            default_export_dir: dir.join("exports"),
            history_file: dir.join("support/history.json"),
            settings_file: dir.join("support/settings.json"),
        };
        assert_eq!(paths.measure_cache(), CacheSummary::default());
        let write = |path: &str, size: usize| {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, vec![0u8; size]).unwrap();
            path
        };
        let open = write("cache/imports/a/open.mov", 100);
        let closed = write("cache/imports/b/closed.mov", 20);
        let staged = write("cache/staging/c/half.mov", 3);
        let untouched = [write("exports/x/x.heic", 7), write("support/history.json", 7), write("cache/other", 7)];
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("exports"), dir.join("cache/imports/link")).unwrap();

        let before = paths.measure_cache();
        let after = paths.clear_cache(Some(&open)).unwrap();
        let left = (open.exists(), closed.exists(), staged.exists());
        let safe = untouched.iter().all(|path| path.exists());
        let empty = paths.clear_cache(None).unwrap();
        fs::remove_dir_all(&dir).unwrap();

        assert_eq!((before.staging_bytes, after.imports_bytes, after.file_count), (3, 100, 1));
        assert!(before.total_bytes >= 123);
        assert_eq!(left, (true, false, false));
        assert!(safe, "exports and the app's own files must stay");
        assert_eq!(empty, CacheSummary::default());
    }
}
