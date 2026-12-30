//! What can be done with a finished Live Photo: take it apart, or give it another cover. The original is only read.

use std::fs;
use std::path::{Path, PathBuf};

use livephoto_core::live_audit::inspect_mov_file;
use livephoto_core::{AppPaths, FolderName, HistoryRecord};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

use crate::error::CommandError;
use crate::platform;
use crate::state::AppState;
use crate::transfer::resolve_live_photo_pair;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LivePhotoExport {
    /// The photo and the video as two ordinary files.
    Files,
    Gif,
    /// Every frame as a picture.
    Frames,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportedFiles {
    pub folder: String,
    pub count: u32,
}

/// Where exports go, as chosen in Settings.
#[derive(Clone)]
pub(crate) struct Destination {
    paths: AppPaths,
    chosen: Option<String>,
    naming: FolderName,
}

impl Destination {
    pub(crate) fn of(state: &State<'_, AppState>) -> Result<Self, CommandError> {
        let settings = state.settings.lock().map_err(CommandError::internal)?.load()?;
        if let Some(dir) = settings.export_dir.as_deref().filter(|dir| !Path::new(dir).is_dir()) {
            return Err(CommandError::new("export_dir_missing", dir));
        }
        Ok(Self { paths: state.paths.clone(), chosen: settings.export_dir, naming: settings.folder_name })
    }

    /// Lets `write` fill a new folder. A failure leaves nothing behind.
    fn fill<T>(&self, stem: &str, write: impl FnOnce(&Path) -> Result<T, CommandError>) -> Result<(PathBuf, T), CommandError> {
        let staging = self.paths.create_staging_dir()?;
        let result = write(&staging).and_then(|value| {
            let folder = self.paths.next_export_folder(self.chosen.as_deref().map(Path::new), stem, self.naming)?;
            let moved = fs::read_dir(&staging).map_err(CommandError::storage).and_then(|entries| {
                entries.flatten().try_for_each(|entry| {
                    crate::commands::move_entry_atomic(&entry.path(), &folder.join(entry.file_name()))
                })
            });
            if let Err(err) = moved {
                let _ = fs::remove_dir_all(&folder);
                return Err(err);
            }
            Ok((folder, value))
        });
        let _ = fs::remove_dir_all(&staging);
        result
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn stem_of(path: &Path) -> String {
    path.file_stem().map_or_else(|| "LivePhoto".into(), |stem| stem.to_string_lossy().into_owned())
}

/// Saves the parts of a Live Photo, a GIF of it, or all its frames in a new folder.
#[tauri::command]
pub async fn export_from_live_photo(
    input_path: String,
    kind: LivePhotoExport,
    state: State<'_, AppState>,
) -> Result<ExportedFiles, CommandError> {
    let to = Destination::of(&state)?;
    let cache_use = state.cache_use.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        take_apart(Path::new(&input_path), kind, &to)
    })
    .await
    .map_err(CommandError::internal)?
}

fn take_apart(input: &Path, kind: LivePhotoExport, to: &Destination) -> Result<ExportedFiles, CommandError> {
    let is_movie = |path: &Path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mov"));
    let (still, movie) = match resolve_live_photo_pair(input) {
        Ok((still, movie)) => (Some(still), movie),
        // A GIF and frames need only the movie.
        Err(_) if kind != LivePhotoExport::Files && input.is_file() && is_movie(input) => (None, input.to_path_buf()),
        Err(err) => return Err(err),
    };
    let stem = stem_of(&movie);
    let (folder, count) = to.fill(&stem, |dir| match kind {
        LivePhotoExport::Files => {
            for file in still.iter().chain([&movie]) {
                fs::copy(file, dir.join(file.file_name().unwrap_or_default())).map_err(CommandError::storage)?;
            }
            Ok(2)
        }
        LivePhotoExport::Gif => Ok(platform::export_gif(&text(&movie), &text(&dir.join(format!("{stem}.gif"))))?),
        LivePhotoExport::Frames => Ok(platform::export_frames(&text(&movie), &text(dir))?),
    })?;
    Ok(ExportedFiles { folder: text(&folder), count })
}

/// Asks for a picture that this computer can turn into a cover.
#[tauri::command]
pub async fn pick_cover_picture(title: String, filter_name: String) -> Result<Option<String>, CommandError> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(filter_name, platform::PICTURE_TYPES)
        .pick_file()
        .await;
    Ok(picked.map(|file| text(file.path())))
}

/// Makes a copy of a Live Photo with another cover. The movie is copied unchanged.
#[tauri::command]
pub async fn replace_live_photo_cover(
    input_path: String,
    picture_path: String,
    state: State<'_, AppState>,
) -> Result<HistoryRecord, CommandError> {
    let to = Destination::of(&state)?;
    let cache_use = state.cache_use.clone();
    let history = state.history.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let record = with_new_cover(Path::new(&input_path), &picture_path, &to)?;
        history.lock().map_err(CommandError::internal)?.append(record.clone())?;
        Ok(record)
    })
    .await
    .map_err(CommandError::internal)?
}

fn with_new_cover(input: &Path, picture: &str, to: &Destination) -> Result<HistoryRecord, CommandError> {
    let (_, movie) = resolve_live_photo_pair(input)?;
    let info = platform::read_source_info(&text(&movie)).unwrap_or_default();
    let mut record = save_pair(&movie, platform::COVER_TYPE, &stem_of(&movie), to, |record, cover| {
        let size = (record.width, record.height);
        Ok(platform::write_cover_from_picture(picture, size, &record.asset_id, &info, &text(cover))?)
    })?;
    record.source_name = movie.file_name().unwrap_or_default().to_string_lossy().into_owned();
    record.source_path = text(&movie);
    // iOS compares the cover with the movie, which nothing here can judge.
    record.new_cover = true;
    Ok(record)
}

/// Saves a Live Photo that another device sent, unchanged.
pub(crate) fn save_received_pair(photo: &Path, movie: &Path, name: &str, to: &Destination) -> Result<HistoryRecord, CommandError> {
    let cover_type = photo.extension().unwrap_or_default().to_string_lossy().into_owned();
    let mut record = save_pair(movie, &cover_type, name, to, |_, cover| {
        fs::copy(photo, cover).map(|_| ()).map_err(CommandError::storage)
    })?;
    record.source_name = name.into();
    record.source_path = record.video_path.clone();
    // A photo from a camera need not be a wallpaper. Without a report it counts as none.
    if let Ok(report) = crate::commands::audit(&record.pvt_path) {
        record.wallpaper_ready = report.can_enable_settling;
        record.wallpaper_score = Some(report.score);
    }
    Ok(record)
}

/// Copies a movie and puts a cover beside it, both alone and in one package.
fn save_pair(
    movie: &Path,
    cover_type: &str,
    stem: &str,
    to: &Destination,
    write_cover: impl FnOnce(&HistoryRecord, &Path) -> Result<(), CommandError>,
) -> Result<HistoryRecord, CommandError> {
    let atoms = inspect_mov_file(movie).map_err(CommandError::storage)?;
    let metadata = platform::probe_video(&text(movie))?;
    let mut record = HistoryRecord {
        id: Uuid::new_v4().to_string(),
        asset_id: atoms
            .content_identifier
            .ok_or_else(|| CommandError::new("live_photo_pair_missing", format!("No asset ID in {}", movie.display())))?,
        created_at: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        source_name: String::new(),
        source_path: String::new(),
        image_path: String::new(),
        video_path: String::new(),
        pvt_path: String::new(),
        mode: "passthrough".into(),
        duration_sec: metadata.duration_sec,
        width: metadata.width,
        height: metadata.height,
        fps: metadata.fps,
        wallpaper_ready: false,
        wallpaper_score: None,
        new_cover: false,
        imported_to_photos: false,
        copied_exactly: None,
        files_missing: false,
        source_missing: false,
    };
    let names = (format!("{stem}.{cover_type}"), format!("{stem}.mov"), format!("{stem}.pvt"));
    let (folder, ()) = to.fill(stem, |dir| {
        let cover = dir.join(&names.0);
        write_cover(&record, &cover)?;
        fs::copy(movie, dir.join(&names.1)).map_err(CommandError::storage)?;
        let package = dir.join(&names.2);
        fs::create_dir(&package).map_err(CommandError::storage)?;
        fs::copy(&cover, package.join(&names.0)).map_err(CommandError::storage)?;
        fs::copy(movie, package.join(&names.1)).map_err(CommandError::storage)?;
        Ok(())
    })?;
    record.image_path = text(&folder.join(&names.0));
    record.video_path = text(&folder.join(&names.1));
    record.pvt_path = text(&folder.join(&names.2));
    Ok(record)
}

#[cfg(test)]
mod tests {
    use livephoto_core::live_audit::inspect_still_asset_id;

    use super::*;

    #[test]
    fn blackbox_a_live_photo_can_be_taken_apart_and_get_another_cover() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_live_tools (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let root = std::env::temp_dir().join(format!("lp-tools-{}", Uuid::new_v4()));
        let file = |name: &str| root.join(name);
        let to = Destination {
            paths: AppPaths {
                app_support_dir: root.clone(),
                cache_dir: root.clone(),
                staging_root: file("staging"),
                default_export_dir: file("exports"),
                history_file: file("history.json"),
                settings_file: file("settings.json"),
            },
            chosen: None,
            naming: FolderName::NameFirst,
        };
        let made = platform::convert_video_to_live_photo(&clip, &text(&file("made")), 0.0, 2.5, 1.9, true).unwrap();
        let input = Path::new(&made.pvt_path);
        let before = fs::read(&made.video_path).unwrap();
        let names = |folder: &str| {
            let mut names: Vec<String> =
                fs::read_dir(folder).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        };

        let files = take_apart(input, LivePhotoExport::Files, &to).unwrap();
        assert_eq!(names(&files.folder).len(), 2);

        let gif = take_apart(input, LivePhotoExport::Gif, &to).unwrap();
        // 15 pictures a second. FFmpeg copies a few frames more than were asked for, so the movie itself is measured.
        assert!((f64::from(gif.count) - made.duration_sec * 15.0).abs() <= 2.0, "{gif:?} for {} s", made.duration_sec);
        let bytes = fs::read(Path::new(&gif.folder).join(&names(&gif.folder)[0])).unwrap();
        assert!(bytes.starts_with(b"GIF89a") && bytes.windows(11).any(|part| part == b"NETSCAPE2.0"));
        assert_eq!((bytes[6..10].to_vec(), names(&gif.folder).len()), ([360u16.to_le_bytes(), 640u16.to_le_bytes()].concat(), 1));
        // The pauses between the pictures add up to the length of the movie.
        let pauses: u32 = bytes
            .windows(8)
            .filter(|part| part[..3] == [0x21, 0xF9, 0x04] && part[7] == 0)
            .map(|part| u32::from(u16::from_le_bytes([part[4], part[5]])))
            .sum();
        let shown = f64::from(pauses) / 100.0;
        assert!((shown - f64::from(gif.count) / 15.0).abs() < 0.08, "{shown} s for {gif:?}");
        assert!((shown - made.duration_sec).abs() < 0.14, "{shown} s for a movie of {} s", made.duration_sec);

        let frames = take_apart(input, LivePhotoExport::Frames, &to).unwrap();
        assert!(frames.count.abs_diff(made.frame_count) <= 2 && names(&frames.folder).len() as u32 == frames.count, "{frames:?}");

        // Another cover: a picture of another shape, cut to the shape of the movie.
        let picture = Path::new(&frames.folder).join("frame_005.jpg");
        let record = with_new_cover(input, &text(&picture), &to).unwrap();
        assert_eq!(fs::read(&record.video_path).unwrap(), before, "the movie must not change");
        assert_eq!(record.asset_id, made.asset_id);
        assert_eq!(inspect_still_asset_id(&fs::read(&record.image_path).unwrap()).asset_id, Some(made.asset_id.clone()));
        assert_eq!(names(&record.pvt_path).len(), 2);
        assert_ne!(fs::read(&record.image_path).unwrap(), fs::read(&made.image_path).unwrap());
        assert!(record.new_cover && !record.wallpaper_ready, "{record:?}");

        // A Live Photo from another device is kept as it is.
        let (photo, movie) = (Path::new(&made.image_path), Path::new(&made.video_path));
        let kept = save_received_pair(photo, movie, "Sunset", &to).unwrap();
        assert_eq!(fs::read(&kept.image_path).unwrap(), fs::read(photo).unwrap());
        assert_eq!(fs::read(&kept.video_path).unwrap(), before);
        assert_eq!((kept.asset_id.as_str(), names(&kept.pvt_path).len()), (made.asset_id.as_str(), 2));
        assert!(kept.pvt_path.ends_with("Sunset.pvt") && kept.wallpaper_score.is_some() && !kept.new_cover, "{kept:?}");

        // A file that is no picture leaves nothing behind.
        let exports = names(&text(&file("exports"))).len();
        fs::write(file("no.jpg"), "text").unwrap();
        let error = with_new_cover(input, &text(&file("no.jpg")), &to).unwrap_err();
        assert!(format!("{error:?}").contains("picture_unreadable"), "{error:?}");
        assert_eq!(names(&text(&file("exports"))).len(), exports);
        assert!(names(&text(&file("staging"))).is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
