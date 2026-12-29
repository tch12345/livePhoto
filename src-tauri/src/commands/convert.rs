use std::fs;
use std::path::{Path, PathBuf};

use livephoto_core::{
    evaluate_wallpaper_readiness, is_too_heavy, lock_screen_fps, lock_screen_size, motion_size, AppPaths,
    CheckStatus, ClipEdit, ConversionRequest, ConversionResult, FolderName, HistoryRecord,
    Playback, SourceInfo, WriteOptions,
};
use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::error::CommandError;
use crate::platform;
use crate::state::AppState;

#[derive(Debug, Serialize)]
pub struct ConvertResponse {
    pub result: ConversionResult,
    pub history_record: HistoryRecord,
}


/// The change to make, the size of the finished picture, and repeated frames to leave out.
type Render = (ClipEdit, (u32, u32), Vec<Vec<f64>>);

/// What must be rendered before the conversion, and at which size: the user's framing and settling,
/// a smaller picture or data rate, a Lock-Screen-safe frame rate, or smoother motion. `None` leaves the video as it is.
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
    if resized.is_some() || lock_screen_fps(source.fps).is_some() || is_too_heavy(&source) || !left_out.is_empty() {
        let size = resized.unwrap_or((source.width, source.height));
        return Ok(Some((ClipEdit::UNCHANGED, size, vec![left_out])));
    }
    Ok(None)
}

/// Whether the clip moves evenly enough, and what uneven motion takes off its score, as the page showed it.
/// A clip that cannot be measured is not blamed for it.
pub(super) fn judge_motion(request: &ConversionRequest, mode: &str) -> (bool, u8) {
    let Ok(motion) = platform::analyze_clip_motion(&request.video_path, request.start_sec, request.duration_sec) else {
        return (true, 0);
    };
    match motion.smoothed.filter(|_| mode != "passthrough") {
        Some(repaired) => (repaired.status != CheckStatus::Fail, repaired.penalty),
        None => (motion.status != CheckStatus::Fail, motion.penalty),
    }
}

/// Runs the Live Photo conversion, first rendering a changed or smaller movie if one is needed.
pub(super) fn convert_into_staging(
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
        // A clip that does not play forward or is condensed shows another source moment there.
        let shown = if edit.sanitized().playback == Playback::Forward && !edit.wake_fit.is_active() {
            result.keyframe_offset_sec
        } else {
            edited.source_keyframe_sec
        };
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

pub(super) fn move_staged_artifact(staged_path: &str, export_dir: &Path) -> Result<String, CommandError> {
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
