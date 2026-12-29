use std::fs;
use std::path::{Path, PathBuf};

use livephoto_core::{
    evaluate_wallpaper_readiness, extract_android_motion_photo, received_clip, ClipEdit,
    ConversionRequest, HistoryRecord, ImportOutcome, SMOOTH_STRENGTH,
};
use tauri::State;
use uuid::Uuid;

use super::{convert_into_staging, judge_motion, move_staged_artifact, ConvertResponse};
use crate::error::CommandError;
use crate::platform;
use crate::state::AppState;
use crate::transfer::{
    self, AndroidMotionExport, AndroidPushResult, IcloudCopyResult, PhoneTransferInfo,
    PhoneTransferStatus, PhoneUploadInfo, PhoneUploadStatus, PlatformInfo,
};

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
