use std::fs;
use std::path::{Path, PathBuf};

use livephoto_core::{
    best_moment, enlarged_size, evaluate_edited_readiness, evaluate_official_live_audit, evaluate_unedited_readiness,
    evaluate_wallpaper_readiness, extract_android_motion_photo, inspect_mov_atoms,
    inspect_still_asset_id, lock_screen_fps, lock_screen_size, motion_size, received_clip, AppPaths, AppSettings,
    BestMoment, CacheSummary, Playback, ConnectedDevice, ClipEdit, ConversionRequest, ConversionResult, DeviceVideoItem, FolderName,
    HistoryRecord, ImportOutcome, LiveAuditInput, LivePhotoAuditReport, MotionAnalysis,
    CheckStatus, PermissionStatus, PulledVideo, SourceInfo, VideoMetadata, WallpaperReadiness, WriteOptions,
    SMOOTH_STRENGTH,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use crate::error::CommandError;
use crate::platform;
use crate::state::AppState;
use crate::transfer::{
    self, AndroidMotionExport, AndroidPushResult, IcloudCopyResult, PhoneTransferInfo,
    PhoneTransferStatus, PhoneUploadInfo, PhoneUploadStatus, PlatformInfo,
};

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

#[derive(Debug, Serialize)]
pub struct ConvertResponse {
    pub result: ConversionResult,
    pub history_record: HistoryRecord,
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

fn find_videos(paths: &[String]) -> Result<FoundVideos, CommandError> {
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
pub fn evaluate_wallpaper(
    metadata: VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    edited: bool,
    framed: bool,
    keep_original: bool,
) -> WallpaperReadiness {
    if edited {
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

/// Packages an Android Motion Photo (`MVIMG_*.jpg`) and opens native Windows Bluetooth File
/// Transfer (`fsquirt.exe -send`). Note: Apple iOS/iPadOS blocks Bluetooth OBEX file transfer,
/// so Bluetooth send targets Android devices (iPhone/iPad uses Wi-Fi QR or AirDrop).
#[tauri::command]
pub async fn send_via_bluetooth(
    image_path: String,
    video_path: String,
    keyframe_offset_sec: Option<f64>,
    state: State<'_, AppState>,
) -> Result<ImportOutcome, CommandError> {
    let paths = state.paths.clone();
    let settings = state.settings.clone();
    let cache_use = state.cache_use.clone();
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (image_path, video_path, keyframe_offset_sec, paths, settings, cache_use);
            Err(CommandError::new(
                "bluetooth_unsupported",
                "Bluetooth OBEX file transfer is Windows-to-Android only; use AirDrop or Wi-Fi QR on macOS",
            ))
        }

        #[cfg(target_os = "windows")]
        {
            let _using_cache = cache_use.read().map_err(CommandError::internal)?;
            let export_dir = match settings.lock().map_err(CommandError::internal)?.load()?.export_dir {
                Some(dir) => {
                    let p = PathBuf::from(&dir);
                    if !p.is_dir() {
                        return Err(CommandError::new("export_dir_missing", dir));
                    }
                    p
                }
                None => paths.default_export_dir.clone(),
            };
            let staging = paths.create_staging_dir().map_err(CommandError::from)?;
            let exported = transfer::export_android_motion_photo(
                Path::new(&image_path),
                Path::new(&video_path),
                keyframe_offset_sec.unwrap_or(-1.0),
                &export_dir,
                &staging,
            );
            let _ = fs::remove_dir_all(&staging);
            let exported = exported?;

            std::process::Command::new("fsquirt.exe")
                .args(["-send", &exported.output_path])
                .spawn()
                .map_err(|e| CommandError::new("bluetooth_failed", e.to_string()))?;

            Ok(ImportOutcome {
                success: true,
                channel: "bluetooth_android".into(),
            })
        }
    })
    .await
    .map_err(CommandError::internal)?
}

/// The change to make, the size of the finished picture, and repeated frames to leave out.
type Render = (ClipEdit, (u32, u32), Vec<Vec<f64>>);

/// What must be rendered before the conversion, and at which size: the user's framing and settling,
/// a smaller picture, a Lock-Screen-safe frame rate, or smoother motion. `None` leaves the video as it is.
fn needed_render(request: &ConversionRequest) -> Result<Option<Render>, CommandError> {
    // A clip that cannot be measured is converted as it is; the page says that it was not measured.
    let repeated = || {
        platform::find_repeated_frames(&request.video_path, request.start_sec, request.duration_sec).unwrap_or_default()
    };
    // The other videos of a collage play from their beginning.
    let repeated_in = |video: &String| platform::find_repeated_frames(video, 0.0, request.duration_sec).unwrap_or_default();
    if let Some(edit) = request.edit.as_ref().filter(|edit| edit.is_edited()) {
        let left_out = std::iter::once(repeated()).chain(edit.collage_videos.iter().map(repeated_in)).collect();
        let size = if edit.is_framed() {
            ClipEdit::CANVAS
        } else {
            let source = platform::probe_video(&request.video_path)?;
            let (width, height) = edit.turned_size(source.width, source.height);
            motion_size(width, height)
        };
        return Ok(Some((edit.clone(), size, left_out)));
    }
    if request.lossless_passthrough {
        return Ok(None);
    }
    let source = platform::probe_video(&request.video_path)?;
    let resized = lock_screen_size(source.width, source.height);
    let left_out = repeated();
    if resized.is_some() || lock_screen_fps(source.fps).is_some() || !left_out.is_empty() {
        let size = resized.unwrap_or((source.width, source.height));
        return Ok(Some((ClipEdit::UNCHANGED, size, vec![left_out])));
    }
    Ok(None)
}

/// Whether the clip moves evenly enough, and what uneven motion takes off its score, as the page showed it.
/// A clip that cannot be measured is not blamed for it.
fn judge_motion(request: &ConversionRequest, mode: &str) -> (bool, u8) {
    let Ok(motion) = platform::analyze_clip_motion(&request.video_path, request.start_sec, request.duration_sec) else {
        return (true, 0);
    };
    match motion.smoothed.filter(|_| mode != "passthrough") {
        Some(repaired) => (repaired.status != CheckStatus::Fail, repaired.penalty),
        None => (motion.status != CheckStatus::Fail, motion.penalty),
    }
}

/// Runs the Live Photo conversion, first rendering a changed or smaller movie if one is needed.
fn convert_into_staging(
    request: &ConversionRequest,
    staging_dir: &Path,
) -> Result<ConversionResult, CommandError> {
    let staging = staging_dir.to_string_lossy();
    // Nice to have: a video that cannot be asked gets today's date, like one that says nothing.
    let info = if request.keep_info {
        platform::read_source_info(&request.video_path).unwrap_or_default()
    } else {
        SourceInfo::default()
    };
    let Some((edit, size, repeated)) = needed_render(request)? else {
        let options =
            WriteOptions { passthrough: request.lossless_passthrough, mute: request.mute, info };
        let mut result = platform::convert_video_to_live_photo(
            &request.video_path,
            &staging,
            request.start_sec,
            request.duration_sec,
            request.keyframe_sec,
            options,
        )?;
        if result.mode == "passthrough" {
            result.copied_exactly = platform::copied_exactly(
                &request.video_path,
                &result.video_path,
                request.start_sec,
                request.duration_sec,
            )
            .ok();
        }
        return Ok(result);
    };

    // Same file name as the source, because the exported files are named after their input.
    let stem = Path::new(&request.video_path).file_stem().unwrap_or("LivePhoto".as_ref());
    let edit_dir = staging_dir.join("edit");
    fs::create_dir_all(&edit_dir).map_err(CommandError::internal)?;
    let mut file_name = stem.to_os_string();
    file_name.push(".mov");
    let edited = platform::render_wallpaper_edit(
        &request.video_path,
        &edit_dir.join(file_name).to_string_lossy(),
        request.start_sec,
        request.duration_sec,
        request.keyframe_sec,
        &edit,
        size,
        &repeated,
    )?;
    let mut result = platform::convert_video_to_live_photo(
        &edited.video_path,
        &staging,
        0.0,
        edited.duration_sec,
        edited.keyframe_sec,
        WriteOptions { passthrough: true, mute: request.mute, info: info.clone() },
    )?;
    // Upgrade the still cover to full source resolution (e.g. native 4K) while keeping the
    // Lock-Screen-safe video resolution, matching how iPhone's own Camera pairs high-res stills
    // with 1440x1920 videos. Skip for multi-video collages so the stacked triptych cover stays intact.
    let is_collage = !edit.collage_videos.is_empty();
    let source = platform::probe_video(&request.video_path)?;
    if !is_collage && source.width.max(source.height) > size.0.max(size.1) {
        // A clip that does not play forward shows another moment there.
        let shown = if edit.sanitized().playback == Playback::Forward { result.keyframe_offset_sec } else { edited.source_keyframe_sec };
        let cover_time = request.start_sec.max(0.0) + shown;
        platform::write_high_res_cover(
            &request.video_path,
            cover_time,
            &result.asset_id,
            request.edit.as_ref().filter(|edit| edit.is_framed() || edit.is_turned()),
            &result.image_path,
            &result.pvt_path,
            &info,
        )?;
    }
    // The second step copied the frames, but they are not the original ones any more.
    result.mode = "hevc".into();
    Ok(result)
}

/// A small movie of a clip that was turned, or that does not play forward, for the preview: a page plays a file as it is.
/// It starts at 0 and replaces the one before it.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn preview_playback(
    path: String,
    start_sec: f64,
    duration_sec: f64,
    playback: Playback,
    quarter_turns: u8,
    mirrored: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, CommandError> {
    let paths = state.paths.clone();
    let cache_use = state.cache_use.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let edit = ClipEdit { playback, quarter_turns, mirrored, ..ClipEdit::UNCHANGED };
        let movie = render_playback_preview(&paths.preview_dir()?, &path, start_sec, duration_sec, &edit)?;
        app.asset_protocol_scope().allow_file(&movie).map_err(CommandError::internal)?;
        Ok(movie)
    })
    .await
    .map_err(CommandError::internal)?
}

fn render_playback_preview(
    dir: &Path,
    path: &str,
    start_sec: f64,
    duration_sec: f64,
    edit: &ClipEdit,
) -> Result<String, CommandError> {
    let source = platform::probe_video(path)?;
    let scale = (960.0 / f64::from(source.width.max(source.height).max(1))).min(1.0);
    let even = |side: u32| ((f64::from(side) * scale / 2.0).round() as u32 * 2).max(2);
    // A new name each time, or the page would show the movie it already knows.
    let movie = dir.join(format!("{}.mov", Uuid::new_v4())).to_string_lossy().into_owned();
    let size = edit.turned_size(even(source.width), even(source.height));
    Ok(platform::render_wallpaper_edit(path, &movie, start_sec, duration_sec, start_sec, edit, size, &[])?.video_path)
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

/// Moves a file or directory (such as a `.pvt` bundle) from staging to final export directory.
/// Uses atomic `fs::rename` first, falling back to recursive copy + remove on cross-device moves.
pub(crate) fn move_entry_atomic(src: &Path, dst: &Path) -> Result<(), CommandError> {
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

/// Converts a video clip into an Apple Live Photo (`.heic` + `.mov` + `.pvt`) and adds it to the history.
#[tauri::command]
pub async fn convert_video(
    request: ConversionRequest,
    state: State<'_, AppState>,
) -> Result<ConvertResponse, CommandError> {
    let paths = state.paths.clone();
    let history = state.history.clone();
    let settings = state.settings.clone();
    let cache_use = state.cache_use.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let settings = settings.lock().map_err(CommandError::internal)?.load()?;
        let output_dir = request.output_dir.clone().or(settings.export_dir);
        let made = export_clip(request, output_dir, settings.folder_name, &paths)?;
        history.lock().map_err(CommandError::internal)?.append(made.history_record.clone())?;
        Ok(made)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Works in a staging folder, checks everything there, then moves it into a new folder in `output_dir`.
pub(crate) fn export_clip(
    request: ConversionRequest,
    output_dir: Option<String>,
    naming: FolderName,
    paths: &AppPaths,
) -> Result<ConvertResponse, CommandError> {
    // Checked first: a drive may be unplugged, and the export must not land somewhere unexpected.
    if let Some(dir) = output_dir.as_deref().filter(|dir| !Path::new(dir).is_dir()) {
        return Err(CommandError::new("export_dir_missing", dir));
    }

    let staging_dir = paths
        .create_staging_dir()
        .map_err(CommandError::from)?;

    let mut result = match convert_into_staging(&request, &staging_dir) {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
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

    let base_export_dir = output_dir.as_deref().map(Path::new);
    let export_dir = match paths.next_export_folder(base_export_dir, stem, naming) {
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

    let output_meta = platform::probe_video(&result.video_path).ok();
    let output_readiness = output_meta.as_ref().map(|meta| {
        evaluate_wallpaper_readiness(meta, 0.0, result.duration_sec, result.keyframe_offset_sec)
    });
    let (motion_works, penalty) = judge_motion(&request, &result.mode);
    let wallpaper_ready = motion_works && output_readiness.as_ref().map(|r| r.ready).unwrap_or(false);
    let wallpaper_score = output_readiness.as_ref().map(|r| r.score.saturating_sub(penalty));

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
        wallpaper_score,
        imported_to_photos: false,
        copied_exactly: result.copied_exactly,
        new_cover: false,
        files_missing: false,
        source_missing: false,
    };

    Ok(ConvertResponse { result, history_record })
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

/// Starts a temporary LAN HTTP server so a phone on the same Wi-Fi can scan a QR code and download
/// the exported Live Photo (works on both Windows and macOS).
#[tauri::command]
pub async fn start_phone_transfer(
    image_path: String,
    video_path: String,
    pvt_path: String,
    title: Option<String>,
    keyframe_offset_sec: Option<f64>,
    state: State<'_, AppState>,
) -> Result<PhoneTransferInfo, CommandError> {
    let transfer_slot = state.transfer.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (session, info) = transfer::start_transfer(
            &image_path,
            &video_path,
            &pvt_path,
            title,
            keyframe_offset_sec.unwrap_or(-1.0),
        )?;
        let mut guard = transfer_slot.lock().map_err(CommandError::internal)?;
        if let Some(prev) = guard.take() {
            prev.stop();
        }
        *guard = Some(session);
        Ok(info)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Pushes an Android Motion Photo (`MVIMG_*.jpg`) directly to a USB-connected Android device via adb.
#[tauri::command]
pub async fn push_to_android(
    image_path: String,
    video_path: String,
    keyframe_offset_sec: Option<f64>,
) -> Result<AndroidPushResult, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        transfer::push_to_android_adb(&image_path, &video_path, keyframe_offset_sec.unwrap_or(-1.0))
    })
    .await
    .map_err(CommandError::internal)?
}

/// Starts a temporary LAN HTTP server serving a single already-built Android Motion Photo (.jpg).
#[tauri::command]
pub async fn start_android_file_transfer(
    motion_jpg_path: String,
    title: Option<String>,
    state: State<'_, AppState>,
) -> Result<PhoneTransferInfo, CommandError> {
    let transfer_slot = state.transfer.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (session, info) = transfer::start_android_file_transfer(&motion_jpg_path, title)?;
        let mut guard = transfer_slot.lock().map_err(CommandError::internal)?;
        if let Some(prev) = guard.take() {
            prev.stop();
        }
        *guard = Some(session);
        Ok(info)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Pushes an already-built Android Motion Photo (.jpg) directly to a USB-connected Android device via adb.
#[tauri::command]
pub async fn push_android_file(motion_jpg_path: String) -> Result<AndroidPushResult, CommandError> {
    tauri::async_runtime::spawn_blocking(move || transfer::push_android_file_adb(&motion_jpg_path))
        .await
        .map_err(CommandError::internal)?
}

/// Exports an Android Motion Photo (`MVIMG_*.jpg`) atomically into the user's export folder.
#[tauri::command]
pub async fn export_android_motion_photo(
    image_path: String,
    video_path: String,
    keyframe_offset_sec: Option<f64>,
    state: State<'_, AppState>,
) -> Result<AndroidMotionExport, CommandError> {
    let paths = state.paths.clone();
    let settings = state.settings.clone();
    let cache_use = state.cache_use.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let export_dir = match settings.lock().map_err(CommandError::internal)?.load()?.export_dir {
            Some(dir) => {
                let p = PathBuf::from(&dir);
                if !p.is_dir() {
                    return Err(CommandError::new("export_dir_missing", dir));
                }
                p
            }
            None => paths.default_export_dir.clone(),
        };
        let staging = paths.create_staging_dir().map_err(CommandError::from)?;
        let res = transfer::export_android_motion_photo(
            Path::new(&image_path),
            Path::new(&video_path),
            keyframe_offset_sec.unwrap_or(-1.0),
            &export_dir,
            &staging,
        );
        let _ = fs::remove_dir_all(&staging);
        res
    })
    .await
    .map_err(CommandError::internal)?
}

/// Converts an existing iOS Live Photo (`.pvt` or paired `.heic`/`.jpg` + `.mov`) to an Android Motion Photo.
#[tauri::command]
pub async fn convert_live_photo_to_android(
    input_path: String,
    state: State<'_, AppState>,
) -> Result<AndroidMotionExport, CommandError> {
    let paths = state.paths.clone();
    let settings = state.settings.clone();
    let cache_use = state.cache_use.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let (image_path, video_path) = transfer::resolve_live_photo_pair(Path::new(&input_path))?;
        let export_dir = match settings.lock().map_err(CommandError::internal)?.load()?.export_dir {
            Some(dir) => {
                let p = PathBuf::from(&dir);
                if !p.is_dir() {
                    return Err(CommandError::new("export_dir_missing", dir));
                }
                p
            }
            None => paths.default_export_dir.clone(),
        };
        let staging = paths.create_staging_dir().map_err(CommandError::from)?;
        let res = transfer::export_android_motion_photo(&image_path, &video_path, -1.0, &export_dir, &staging);
        let _ = fs::remove_dir_all(&staging);
        res
    })
    .await
    .map_err(CommandError::internal)?
}

/// Converts an Android Motion Photo (`.jpg` with embedded MP4) into a complete Apple Live Photo
/// (`.heic`/`.jpg` + `.mov` + `.pvt` with full iOS Lock Screen metadata).
#[tauri::command]
pub async fn convert_android_motion_photo_to_ios(
    input_path: String,
    state: State<'_, AppState>,
) -> Result<ConvertResponse, CommandError> {
    let paths = state.paths.clone();
    let history = state.history.clone();
    let settings = state.settings.clone();
    let cache_use = state.cache_use.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let settings = settings.lock().map_err(CommandError::internal)?.load()?;
        let output_dir = settings.export_dir;
        if let Some(dir) = output_dir.as_deref().filter(|dir| !Path::new(dir).is_dir()) {
            return Err(CommandError::new("export_dir_missing", dir));
        }

        let src_path = Path::new(&input_path);
        let raw_bytes = fs::read(src_path).map_err(|err| {
            CommandError::new("android_motion_photo_invalid", format!("read failed: {err}"))
        })?;
        let extracted = extract_android_motion_photo(&raw_bytes)
            .map_err(|err| CommandError::new("android_motion_photo_invalid", err.to_string()))?;

        let source_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("MotionPhoto.jpg")
            .to_string();
        let stem = src_path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("MotionPhoto");

        let staging_dir = paths.create_staging_dir().map_err(CommandError::from)?;
        let extracted_dir = staging_dir.join("extracted");
        if let Err(err) = fs::create_dir_all(&extracted_dir) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(CommandError::internal(err));
        }

        let extracted_mp4 = extracted_dir.join(format!("{stem}.mp4"));
        if let Err(err) = fs::write(&extracted_mp4, &extracted.video_bytes) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(CommandError::internal(err));
        }

        let mp4_str = extracted_mp4.to_string_lossy().into_owned();
        let meta = match platform::probe_video(&mp4_str) {
            Ok(meta) => meta,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(CommandError::from(err));
            }
        };

        let sent_cover = if extracted.presentation_timestamp_us >= 0 {
            extracted.presentation_timestamp_us as f64 / 1_000_000.0
        } else {
            meta.duration_sec * 0.5
        };
        let clip = received_clip(meta.duration_sec, sent_cover.min((meta.duration_sec - 0.05).max(0.0)), meta.fps);

        let request = ConversionRequest {
            video_path: mp4_str,
            start_sec: clip.start,
            duration_sec: clip.length,
            keyframe_sec: clip.cover,
            lossless_passthrough: false,
            output_dir: output_dir.clone(),
            // Hand-held phone videos are refused without it.
            edit: Some(ClipEdit { settle: SMOOTH_STRENGTH, ..ClipEdit::UNCHANGED }),
            ..Default::default()
        };

        let mut result = match convert_into_staging(&request, &staging_dir) {
            Ok(res) => res,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(err);
            }
        };

        let base_export_dir = output_dir.as_deref().map(Path::new);
        let export_dir = match paths.next_export_folder(base_export_dir, stem, settings.folder_name) {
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

        let output_meta = platform::probe_video(&result.video_path).ok();
        let output_readiness = output_meta.as_ref().map(|m| {
            evaluate_wallpaper_readiness(m, 0.0, result.duration_sec, result.keyframe_offset_sec)
        });
        let (motion_works, penalty) = judge_motion(&request, &result.mode);
        let wallpaper_ready = motion_works && output_readiness.as_ref().map(|r| r.ready).unwrap_or(false);
        let wallpaper_score = output_readiness.as_ref().map(|r| r.score.saturating_sub(penalty));

        let history_record = HistoryRecord {
            id: Uuid::new_v4().to_string(),
            asset_id: result.asset_id.clone(),
            created_at: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
            source_name,
            source_path: result.video_path.clone(),
            image_path: result.image_path.clone(),
            video_path: result.video_path.clone(),
            pvt_path: result.pvt_path.clone(),
            mode: result.mode.clone(),
            duration_sec: result.duration_sec,
            width: result.width,
            height: result.height,
            fps: result.fps,
            wallpaper_ready,
            wallpaper_score,
            imported_to_photos: false,
            copied_exactly: result.copied_exactly,
            new_cover: false,
            files_missing: false,
            source_missing: false,
        };

        {
            let store = history.lock().map_err(CommandError::internal)?;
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

/// Stops the active LAN phone transfer server, if any.
#[tauri::command]
pub fn stop_phone_transfer(state: State<'_, AppState>) -> Result<(), CommandError> {
    let mut guard = state.transfer.lock().map_err(CommandError::internal)?;
    if let Some(prev) = guard.take() {
        prev.stop();
    }
    Ok(())
}

/// Returns whether the LAN phone transfer server is active and how many files have been downloaded.
#[tauri::command]
pub fn get_phone_transfer_status(
    state: State<'_, AppState>,
) -> Result<Option<PhoneTransferStatus>, CommandError> {
    let guard = state.transfer.lock().map_err(CommandError::internal)?;
    Ok(guard.as_ref().map(transfer::TransferSession::status))
}

/// Returns basic host platform capabilities (OS, ADB availability, iCloud Photos folder on Windows).
#[tauri::command]
pub fn get_platform_info() -> PlatformInfo {
    transfer::get_platform_info()
}

/// Starts a temporary LAN HTTP server so a phone on the same Wi-Fi can upload videos or Live Photo
/// halves directly into the local imports directory.
#[tauri::command]
pub async fn start_phone_upload(
    state: State<'_, AppState>,
) -> Result<PhoneUploadInfo, CommandError> {
    let dest_dir = state.paths.imports_dir().join(Uuid::new_v4().to_string());
    let upload_slot = state.upload.clone();
    let cache_use = state.cache_use.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let (session, info) = transfer::start_upload(dest_dir)?;
        let mut guard = upload_slot.lock().map_err(CommandError::internal)?;
        if let Some(prev) = guard.take() {
            prev.stop();
        }
        *guard = Some(session);
        Ok(info)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Stops the active LAN phone upload server, if any.
#[tauri::command]
pub fn stop_phone_upload(state: State<'_, AppState>) -> Result<(), CommandError> {
    let mut guard = state.upload.lock().map_err(CommandError::internal)?;
    if let Some(prev) = guard.take() {
        prev.stop();
    }
    Ok(())
}

/// Returns whether the LAN phone upload server is active and the list of uploaded files.
#[tauri::command]
pub fn get_phone_upload_status(
    state: State<'_, AppState>,
) -> Result<Option<PhoneUploadStatus>, CommandError> {
    let guard = state.upload.lock().map_err(CommandError::internal)?;
    Ok(guard.as_ref().map(transfer::UploadSession::status))
}

/// Copies an exported Live Photo pair (still + .mov) into the Windows iCloud Photos folder without
/// overwriting existing files.
#[tauri::command]
pub async fn copy_to_icloud_photos(
    image_path: String,
    video_path: String,
) -> Result<IcloudCopyResult, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        transfer::copy_to_icloud_photos(&image_path, &video_path)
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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use livephoto_core::{CollageLayout, PanelFraming};

    /// Marks a movie as recorded sideways, the way iPhones store vertical videos.
    fn mark_as_rotated(movie: &str, width: u32, height: u32) {
        let mut bytes = fs::read(movie).unwrap();
        let shown_size = [(width << 16).to_be_bytes(), (height << 16).to_be_bytes()].concat();
        let header = (0..bytes.len() - 88)
            .find(|&at| &bytes[at..at + 4] == b"tkhd" && bytes[at + 80..at + 88] == shown_size[..])
            .expect("the video track header");
        let quarter_turn = [0, 1 << 16, 0, -(1 << 16), 0, 0, (height << 16) as i32, 0, 1 << 30];
        let matrix: Vec<u8> = quarter_turn.iter().flat_map(|v: &i32| v.to_be_bytes()).collect();
        bytes[header + 44..header + 80].copy_from_slice(&matrix);
        fs::write(movie, bytes).unwrap();
    }

    /// Whatever size the user opens, clicking Create must give a size the Lock Screen can move.
    #[test]
    fn blackbox_every_video_size_is_exported_at_a_lock_screen_size() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_every_video_size (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lp-sizes-{}", std::process::id()));
        // Stored size, recorded sideways, exported size
        for ((width, height), rotated, expected) in [
            ((720, 1280), false, (720, 1280)),
            ((1080, 1920), false, (1080, 1920)),
            ((1920, 1080), true, (1080, 1920)),
            ((1206, 2622), false, (884, 1920)),
            ((1440, 2560), false, (1080, 1920)),
            ((2160, 3840), false, (1080, 1920)),
            ((3840, 2160), true, (1080, 1920)),
            ((3840, 2160), false, (2208, 1242)),
            ((1440, 1440), false, (1440, 1440)),
            ((2880, 2160), false, (2208, 1656)),
            // The shape of iPhone and iPad photos, and iPad screens
            ((3024, 4032), false, (1656, 2208)),
            ((4032, 3024), true, (1656, 2208)),
            ((1440, 1920), false, (1440, 1920)),
            ((1668, 2388), false, (1342, 1920)),
            ((2064, 2752), false, (1656, 2208)),
            // The largest size that is copied, not made smaller
            ((2208, 2208), false, (2208, 2208)),
        ] {
            let name = format!("{width}x{height}{}", if rotated { " rotated" } else { "" });
            let folder = dir.join(&name);
            fs::create_dir_all(&folder).unwrap();
            let source = folder.join("source.mov").to_string_lossy().into_owned();
            platform::render_wallpaper_edit(&clip, &source, 0.0, 2.0, 1.0, &ClipEdit::UNCHANGED, (width, height), &[])
                .expect(&name);
            if rotated {
                mark_as_rotated(&source, width, height);
            }
            let request = ConversionRequest {
                video_path: source,
                start_sec: 0.0,
                duration_sec: 1.5,
                keyframe_sec: 1.0,
                // What the app sends when the user changes nothing
                lossless_passthrough: lock_screen_size(width, height).is_none(),
                output_dir: None,
                edit: None,
                ..Default::default()
            };
            let result = convert_into_staging(&request, &folder).expect(&name);
            let movie = platform::probe_video(&result.video_path).expect(&name);
            assert_eq!((result.width, result.height), expected, "{name}");
            assert_eq!((movie.width, movie.height), expected, "{name}: reopened movie");
            assert!((45..=48).contains(&result.frame_count), "{name}: {} frames", result.frame_count);
            assert!((movie.duration_sec - 1.5).abs() < 0.04, "{name}: {}s", movie.duration_sec);
            assert!(evaluate_wallpaper_readiness(&movie, 0.0, movie.duration_sec, 1.0).ready, "{name}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_gives_its_videos_without_finished_live_photos() {
        let dir = std::env::temp_dir().join(format!("lp-folder-{}", Uuid::new_v4()));
        fs::create_dir_all(dir.join("deeper")).unwrap();
        for name in ["b.MP4", "a.mov", "IMG_1.HEIC", "IMG_1.mov", ".hidden.mov", "notes.txt", "deeper/c.mov"] {
            fs::write(dir.join(name), "").unwrap();
        }
        let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let found = find_videos(&[dir.to_string_lossy().into_owned(), path("IMG_1.mov"), path("notes.txt")]).unwrap();
        // A movie that was chosen by itself is wanted, even when it belongs to a Live Photo.
        assert_eq!(found, FoundVideos { videos: vec![path("a.mov"), path("b.MP4"), path("IMG_1.mov")], live_photos: 1 });
        fs::remove_dir_all(dir).unwrap();
    }

    fn audit(path: &str) -> LivePhotoAuditReport {
        super::audit(path).unwrap()
    }

    /// Whatever moment is chosen as the cover, the finished file must mark a real frame, carry a date and
    /// become a real MP4 for Android.
    #[test]
    fn blackbox_exports_pass_the_audit_and_become_android_photos() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_exports (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lp-audit-{}", std::process::id()));
        // The last two covers lie between two frames of the 30 fps clip.
        for (index, (start, cover, passthrough)) in
            [(0.0, 1.8, true), (0.75, 2.55, true), (0.4, 2.013, false)].into_iter().enumerate()
        {
            let out = dir.join(index.to_string()).to_string_lossy().into_owned();
            let made = platform::convert_video_to_live_photo(&clip, &out, start, 2.5, cover, passthrough).unwrap();
            let report = audit(&made.pvt_path);
            assert!(report.can_enable_settling, "{}", report.apple_status_dump);
            assert!((-1_700_000..=0).contains(&report.timing_delta_ns.unwrap()), "{:?}", report.timing_delta_ns);
            let status = |id: &str| report.flags.iter().find(|f| f.id == id).unwrap().status;
            assert_eq!(status("timestamp_integrity"), livephoto_core::CheckStatus::Pass);
            assert_eq!(status("video_quality_gating"), livephoto_core::CheckStatus::Pass);

            let photo = transfer::build_android_motion_photo_bytes(
                Path::new(&made.image_path), Path::new(&made.video_path), made.keyframe_offset_sec).unwrap();
            let video = extract_android_motion_photo(&photo).unwrap().video_bytes;
            assert_ne!(&video[8..12], b"qt  ", "Android shows a QuickTime file as a still");
            let mp4 = dir.join(format!("{index}.mp4"));
            fs::write(&mp4, &video).unwrap();
            let copy = platform::probe_video(&mp4.to_string_lossy()).unwrap();
            assert_eq!((copy.width, copy.height, copy.has_audio), (made.width, made.height, true));
            assert!((copy.duration_sec - made.duration_sec).abs() < 0.1, "{} s", copy.duration_sec);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A video whose every fifth or second picture is a repeat must come out moving evenly, with the cover, the
    /// length and the sound unchanged. `keep original` still copies it as it is.
    #[test]
    #[cfg(target_os = "macos")]
    fn blackbox_repeated_frames_are_left_out() {
        if std::env::var("LP_BLACKBOX_VIDEO").is_err() {
            eprintln!("Skipping blackbox_repeated_frames (LP_BLACKBOX_VIDEO not set)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("lp-smooth-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../.github/scripts/make-test-clip.swift");
        let clip_path = |every: &str| dir.join(format!("every-{every}.mov")).to_string_lossy().into_owned();
        let making: Vec<_> = ["5", "2"]
            .map(|every| std::process::Command::new("swift").args([script, &clip_path(every), every]).spawn().unwrap())
            .into();
        for mut process in making {
            assert!(process.wait().unwrap().success());
        }
        // 30 fps with 1 repeat in 5 holds 24 pictures a second; with 1 in 2 only 15, which are filled up to 30.
        for (every, fps, frames, settle) in [("5", 24.0, 60, 0.0), ("2", 30.0, 75, 0.0), ("5", 60.0, 150, 0.5)] {
            let folder = dir.join(format!("{every}-{settle}"));
            fs::create_dir_all(&folder).unwrap();
            let clip = clip_path(every);
            let request = |keep: bool| ConversionRequest {
                video_path: clip.clone(),
                start_sec: 0.5,
                duration_sec: 2.5,
                keyframe_sec: 2.4,
                lossless_passthrough: keep,
                output_dir: None,
                edit: (settle > 0.0).then_some(ClipEdit { settle, ..ClipEdit::UNCHANGED }),
                ..Default::default()
            };
            let motion = |made: &ConversionResult| {
                let report = audit(&made.pvt_path);
                assert!(report.timing_delta_ns.unwrap() <= 0, "{}", report.apple_status_dump);
                report.flags.iter().find(|f| f.id == "video_quality_gating").unwrap().status
            };
            if settle == 0.0 {
                let copied = convert_into_staging(&request(true), &folder.join("copied")).unwrap();
                assert_ne!(motion(&copied), livephoto_core::CheckStatus::Pass, "{every}: the test clip must stutter");
            }
            let made = convert_into_staging(&request(false), &folder.join("smooth")).unwrap();
            assert_eq!(motion(&made), livephoto_core::CheckStatus::Pass, "{every}/{settle}");
            assert!((made.fps - fps).abs() < 1.0, "{every}/{settle}: {} fps", made.fps);
            assert!((frames - 2..=frames + 2).contains(&made.frame_count), "{every}/{settle}: {}", made.frame_count);
            assert!((made.duration_sec - 2.5).abs() < 0.05, "{every}/{settle}: {} s", made.duration_sec);
            assert!((made.keyframe_offset_sec - 1.9).abs() < 0.07, "{every}/{settle}: {}", made.keyframe_offset_sec);
            assert!(platform::probe_video(&made.video_path).unwrap().has_audio);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// Only the picture's framing makes a clip phone-shaped. A motion curve keeps the shape and enlarges small videos.
    #[test]
    fn blackbox_a_motion_curve_keeps_the_shape_of_the_video() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_motion_shape (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lp-shape-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for ((width, height), zoom, expected) in [
            ((360, 480), 1.0, (720, 960)),
            ((1920, 1080), 1.0, (1920, 1080)),
            ((3840, 2160), 1.0, (2208, 1242)),
            ((1920, 1080), 1.5, ClipEdit::CANVAS),
        ] {
            let name = format!("{width}x{height} {zoom}");
            let source = dir.join(format!("{name}.mov")).to_string_lossy().into_owned();
            platform::render_wallpaper_edit(&clip, &source, 0.0, 2.0, 1.0, &ClipEdit::UNCHANGED, (width, height), &[]).unwrap();
            let request = ConversionRequest {
                video_path: source,
                start_sec: 0.0,
                duration_sec: 2.0,
                keyframe_sec: 1.5,
                lossless_passthrough: false,
                output_dir: None,
                edit: Some(ClipEdit { settle: SMOOTH_STRENGTH, zoom, ..ClipEdit::UNCHANGED }),
                ..Default::default()
            };
            let made = convert_into_staging(&request, &dir.join(&name)).unwrap();
            assert_eq!((made.width, made.height), expected, "{name}");
            assert!((made.fps - 60.0).abs() < 1.0, "{name}: {} fps", made.fps);
            let report = audit(&made.pvt_path);
            assert!(report.can_enable_settling, "{name}: {}", report.apple_status_dump);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// HDR is written as an ordinary video. The movie and the cover must show the same colours, or iOS refuses the pair.
    // The clip is made with Swift. windows-bridge has the same test with FFmpeg.
    #[cfg(target_os = "macos")]
    #[test]
    fn blackbox_hdr_keeps_its_brightness() {
        if std::env::var("LP_BLACKBOX_VIDEO").is_err() {
            eprintln!("Skipping blackbox_hdr (LP_BLACKBOX_VIDEO not set)");
            return;
        }
        let dir = std::env::temp_dir().join(format!("lp-hdr-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("hdr.mov").to_string_lossy().into_owned();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../.github/scripts/make-hdr-clip.swift");
        assert!(std::process::Command::new("swift").args([script, &source]).status().unwrap().success());
        assert!(platform::probe_video(&source).unwrap().is_hdr);
        for (name, zoom) in [("motion", 1.0), ("framed", 1.2)] {
            let request = ConversionRequest {
                video_path: source.clone(),
                start_sec: 0.0,
                duration_sec: 2.5,
                keyframe_sec: 1.5,
                lossless_passthrough: false,
                output_dir: None,
                edit: Some(ClipEdit { settle: SMOOTH_STRENGTH, zoom, ..ClipEdit::UNCHANGED }),
                ..Default::default()
            };
            let made = convert_into_staging(&request, &dir.join(name)).unwrap();
            assert!(!platform::probe_video(&made.video_path).unwrap().is_hdr, "{name}");
            if let Ok(out) = std::env::var("LP_HDR_OUT") {
                fs::copy(&made.video_path, format!("{out}/{name}.mov")).unwrap();
                fs::copy(&made.image_path, format!("{out}/{name}.heic")).unwrap();
                println!("{name} main frame {}", made.keyframe_offset_sec);
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// A stuttering video must not stutter inside a collage either, and the smooth one beside it stays smooth.
    // The clip is made with Swift. windows-bridge has the same test with FFmpeg.
    #[cfg(target_os = "macos")]
    #[test]
    fn blackbox_a_collage_leaves_out_repeated_frames() {
        let Ok(smooth) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_collage_repair (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lp-collage-repair-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let uneven = dir.join("uneven.mov").to_string_lossy().into_owned();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../.github/scripts/make-test-clip.swift");
        assert!(std::process::Command::new("swift").args([script, &uneven, "5"]).status().unwrap().success());
        for (name, main, other) in [("both", &uneven, &uneven), ("added", &smooth, &uneven)] {
            let request = ConversionRequest {
                video_path: main.clone(),
                start_sec: 0.0,
                duration_sec: 2.5,
                keyframe_sec: 1.88,
                lossless_passthrough: false,
                output_dir: None,
                edit: Some(ClipEdit { collage_videos: vec![other.clone()], ..ClipEdit::UNCHANGED }),
                ..Default::default()
            };
            let made = convert_into_staging(&request, &dir.join(name)).unwrap();
            assert!((made.fps - 60.0).abs() < 1.0 && (made.duration_sec - 2.5).abs() < 0.05, "{name}: {made:?}");
            let after = platform::analyze_clip_motion(&made.video_path, 0.0, 2.5).unwrap();
            assert!(after.frozen_frames <= 2 && after.status == CheckStatus::Pass, "{name}: {after:?}");
            assert!(audit(&made.pvt_path).can_enable_settling, "{name}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// The Live Photo carries what the video says about itself and nothing else, and can be silent.
    #[test]
    fn blackbox_keeps_date_place_and_camera_and_can_be_silent() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_keeps_date (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lp-info-{}", std::process::id()));
        let info = SourceInfo {
            created: Some("2024-05-01T18:30:00+0800".into()),
            location: Some("-33.8568+151.2153+004.500/".into()),
            make: Some("Google".into()),
            model: Some("Pixel 9".into()),
        };
        let options = WriteOptions { passthrough: true, mute: false, info: info.clone() };
        let source = platform::convert_video_to_live_photo(
            &clip, &dir.join("source").to_string_lossy(), 0.0, 3.0, 1.5, options).unwrap().video_path;
        assert_eq!(platform::read_source_info(&source).unwrap().stored(), info.stored());

        let year = chrono::Local::now().format("%Y:").to_string();
        for (name, keep_info, mute, edit) in [
            ("copied", true, false, None),
            ("silent", true, true, None),
            ("framed", true, true, Some(ClipEdit { zoom: 1.4, ..ClipEdit::UNCHANGED })),
            ("today", false, false, None),
        ] {
            let request = ConversionRequest {
                video_path: source.clone(),
                duration_sec: 2.5,
                keyframe_sec: 1.8,
                lossless_passthrough: true,
                edit: edit.clone(),
                mute,
                keep_info,
                ..Default::default()
            };
            let made = convert_into_staging(&request, &dir.join(name)).unwrap();
            assert_eq!(made.copied_exactly, edit.is_none().then_some(true), "{name}");
            assert_eq!(platform::probe_video(&made.video_path).unwrap().has_audio, !mute, "{name}");
            let written = platform::read_source_info(&made.video_path).unwrap();
            let photo = inspect_still_asset_id(&fs::read(&made.image_path).unwrap());
            assert_eq!(photo.asset_id.as_deref(), Some(made.asset_id.as_str()), "{name}");
            let taken = photo.exif_date.unwrap();
            if keep_info {
                assert_eq!(written.stored(), info.stored(), "{name}");
                assert_eq!(taken, "2024:05:01 18:30:00", "{name}");
            } else {
                assert!(written.location.is_none() && written.make.is_none(), "{name}: {written:?}");
                assert!(taken.starts_with(&year), "{name}: {taken}");
            }
            assert!(audit(&made.pvt_path).can_enable_settling, "{name}");
        }
        // An encoded movie is not a copy, and the check must notice.
        let encoded = platform::convert_video_to_live_photo(
            &source, &dir.join("encoded").to_string_lossy(), 0.0, 2.5, 1.8, false).unwrap();
        assert!(!platform::copied_exactly(&source, &encoded.video_path, 0.0, 2.5).unwrap());
        if std::env::var_os("LP_KEEP_INFO").is_none() {
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// The suggestion lies inside the video and leaves enough frames before the cover.
    #[test]
    fn blackbox_best_moment_fits_the_video() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_best_moment (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let found = tauri::async_runtime::block_on(find_best_moment(clip.clone())).unwrap().unwrap();
        let length = platform::probe_video(&clip).unwrap().duration_sec;
        assert!(found.start_sec >= 0.0 && found.start_sec + found.duration_sec <= length + 0.01, "{found:?}");
        let lead = found.keyframe_sec - found.start_sec;
        assert!((1.4..=2.2).contains(&lead), "{found:?}");
        let frames = platform::scan_frames(&clip).unwrap();
        assert!((frames.len() as f64 / length - 30.0).abs() < 1.0, "{} frames in {length} s", frames.len());
        assert!(frames.iter().skip(1).any(|frame| frame.mean > 0.05) && frames.iter().all(|frame| frame.sharp > 0.0));
    }

    /// Length, main frame and frame count stay as chosen, and there is no sound. The macos-bridge tests check the order.
    #[test]
    fn blackbox_a_turned_video_has_its_corners_in_the_right_place() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_turned (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lp-turned-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let render = |from: &str, to: &str, edit: &ClipEdit, size| {
            platform::render_wallpaper_edit(from, to, 0.0, 0.5, 0.25, edit, size, &[]).unwrap();
        };
        // Black movies with a bright picture in one corner only.
        for (name, x) in [("top_left", -0.25), ("top_right", 0.25)] {
            let corner = ClipEdit { zoom: 0.5, offset_x: x, offset_y: -0.25, ..ClipEdit::UNCHANGED };
            render(&clip, &file(&format!("{name}.mov")), &corner, (360, 640));
        }
        let spec: serde_json::Value = serde_json::from_str(include_str!("../../spec/adjustments.json")).unwrap();
        for case in spec["turn"].as_array().unwrap() {
            for name in ["top_left", "top_right"] {
                let edit = ClipEdit {
                    // Twice the size shows a quarter of the picture: the one where the corner must be now.
                    zoom: 2.0,
                    offset_x: 1.0 - 2.0 * case[name][0].as_f64().unwrap(),
                    offset_y: 1.0 - 2.0 * case[name][1].as_f64().unwrap(),
                    quarter_turns: case["quarter_turns"].as_u64().unwrap() as u8,
                    mirrored: case["mirrored"] == true,
                    ..ClipEdit::UNCHANGED
                };
                let movie = file("turned.mov");
                let _ = fs::remove_file(&movie);
                render(&file(&format!("{name}.mov")), &movie, &edit, edit.turned_size(360, 640));
                let seen = platform::scan_frames(&movie).unwrap();
                let light = seen.iter().map(|frame| frame.mean).sum::<f64>() / seen.len() as f64;
                let whole = platform::scan_frames(&clip).unwrap()[0].mean;
                assert!(light > whole * 0.8, "{name} {case}: {light} of {whole}");
            }
        }

        // The whole conversion: another shape, encoded once, with sound, and a cover of the same shape.
        let request = ConversionRequest {
            video_path: clip.clone(),
            start_sec: 0.0,
            duration_sec: 2.0,
            keyframe_sec: 1.5,
            lossless_passthrough: true,
            output_dir: None,
            edit: Some(ClipEdit { quarter_turns: 1, ..ClipEdit::UNCHANGED }),
            mute: false,
            keep_info: false,
        };
        let source = platform::probe_video(&clip).unwrap();
        let made = convert_into_staging(&request, &dir.join("out")).unwrap();
        assert_eq!((made.width, made.height), (source.height, source.width));
        assert_eq!((made.mode.as_str(), made.frame_count), ("hevc", 60));
        assert_eq!(platform::probe_video(&made.video_path).unwrap().has_audio, source.has_audio);
        let report = super::audit(&made.pvt_path).unwrap();
        assert!(report.can_enable_settling, "{:?}", report.flags);

        // A cover larger than the movie takes another way.
        platform::write_high_res_cover(&clip, 1.5, &made.asset_id, request.edit.as_ref(), &made.image_path, &made.pvt_path, &SourceInfo::default())
            .unwrap();
        let report = super::audit(&made.pvt_path).unwrap();
        assert!(report.can_enable_settling, "{:?}", report.flags);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn blackbox_a_clip_can_play_backwards_and_there_and_back() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_playback (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lp-playback-{}", Uuid::new_v4()));
        for (playback, settle) in [(Playback::Reverse, 0.0), (Playback::Boomerang, 0.0), (Playback::Reverse, 0.5)] {
            let out = dir.join(format!("{playback:?}{settle}"));
            fs::create_dir_all(&out).unwrap();
            let request = ConversionRequest {
                video_path: clip.clone(),
                start_sec: 0.5,
                duration_sec: 2.0,
                keyframe_sec: 2.0,
                edit: Some(ClipEdit { playback, settle, ..ClipEdit::UNCHANGED }),
                ..Default::default()
            };
            let made = convert_into_staging(&request, &out).unwrap();
            let movie = platform::probe_video(&made.video_path).unwrap();
            assert!((movie.duration_sec - 2.0).abs() < 0.04, "{playback:?}: {} s", movie.duration_sec);
            assert!((made.keyframe_offset_sec - 1.5).abs() < 0.04, "{playback:?}: {}", made.keyframe_offset_sec);
            assert_eq!(made.frame_count, if settle > 0.0 { 120 } else { 60 }, "{playback:?}");
            assert!(!movie.has_audio, "{playback:?}");
            assert!(audit(&made.pvt_path).timing_delta_ns.unwrap() <= 0);
        }
        let small = render_playback_preview(&dir, &clip, 0.5, 2.0, &ClipEdit { playback: Playback::Reverse, ..ClipEdit::UNCHANGED }).unwrap();
        let small = platform::probe_video(&small).unwrap();
        assert!(small.width.max(small.height) <= 960 && (small.duration_sec - 2.0).abs() < 0.04);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn blackbox_collage_stacks_and_repeats_videos() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_collage (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let dir = std::env::temp_dir().join(format!("lp-collage-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // Shorter than the clip, so it has to start again once. That jump is only a warning.
        let short = platform::convert_video_to_live_photo(
            &clip, &dir.join("short").to_string_lossy(), 1.0, 1.5, 1.8, false).unwrap().video_path;
        let framed = PanelFraming { zoom: 1.6, offset_x: 0.2, offset_y: -0.1 };
        for (name, settle, extras, collage_layout, collage_panels) in [
            ("two", 0.0, vec![short.clone()], CollageLayout::Rows, vec![]),
            ("three", 0.5, vec![short.clone(), clip.clone()], CollageLayout::Rows, vec![framed]),
            ("columns", 0.5, vec![short, clip.clone()], CollageLayout::Columns, vec![PanelFraming::default(), framed]),
        ] {
            let request = ConversionRequest {
                video_path: clip.clone(),
                start_sec: 0.5,
                duration_sec: 2.5,
                keyframe_sec: 2.4,
                lossless_passthrough: true,
                output_dir: None,
                edit: Some(ClipEdit { settle, collage_videos: extras, collage_layout, collage_panels, ..ClipEdit::UNCHANGED }),
                ..Default::default()
            };
            let staging = dir.join(name);
            let made = convert_into_staging(&request, &staging).unwrap();
            assert_eq!((made.width, made.height), ClipEdit::CANVAS);
            assert!((made.duration_sec - 2.5).abs() < 0.05, "{name}: {} s", made.duration_sec);
            let report = audit(&made.pvt_path);
            assert!(report.can_enable_settling, "{name}: {}", report.apple_status_dump);
        }
        let missing = ClipEdit { collage_videos: vec!["/nowhere/gone.mov".into()], ..ClipEdit::UNCHANGED };
        let error = platform::render_wallpaper_edit(
            &clip, &dir.join("x.mov").to_string_lossy(), 0.0, 2.0, 1.0, &missing, ClipEdit::CANVAS, &[]).unwrap_err();
        assert!(error.to_string().starts_with("file_missing"), "{error}");
        if std::env::var_os("LP_KEEP_COLLAGE").is_none() {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}
