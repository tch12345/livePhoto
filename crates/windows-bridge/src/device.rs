use std::process::Command;

use livephoto_core::{DeviceVideoItem, ImportOutcome, PermissionStatus, PulledVideo};

use crate::{hidden_command, BridgeError};

pub fn import_to_macos_photos(_image_path: &str, _video_path: &str) -> Result<ImportOutcome, BridgeError> {
    Err(BridgeError::native(
        "windows_photos_unsupported",
        "Apple Photos PhotoKit is only available on macOS",
    ))
}

pub fn airdrop_live_photo(
    _image_path: &str,
    _video_path: &str,
    _pvt_path: &str,
) -> Result<ImportOutcome, BridgeError> {
    Err(BridgeError::native(
        "windows_airdrop_unsupported",
        "AirDrop is only available on macOS",
    ))
}

pub fn reveal_in_finder(path: &str) -> Result<ImportOutcome, BridgeError> {
    Command::new("explorer.exe")
        .arg(format!("/select,{path}"))
        .spawn()
        .map_err(|e| BridgeError::native("storage_failed", e))?;
    Ok(ImportOutcome {
        success: true,
        channel: "finder".to_string(),
    })
}

pub fn list_iphone_videos() -> Result<Vec<DeviceVideoItem>, BridgeError> {
    Err(BridgeError::native(
        "windows_mtp_hint",
        "Open This PC > Apple iPhone > Internal Storage > DCIM in Explorer to pick videos",
    ))
}

pub fn pull_iphone_video(_item_name: &str, _dest_dir: &str) -> Result<PulledVideo, BridgeError> {
    Err(BridgeError::native(
        "windows_mtp_hint",
        "Copy the video from Apple iPhone in Windows Explorer and drop it into Studio",
    ))
}

pub fn check_permissions() -> Result<PermissionStatus, BridgeError> {
    Ok(PermissionStatus {
        photos: "not_applicable".to_string(),
        photos_ready: true,
        requires_gate: false,
    })
}

pub fn request_photos_permission() -> Result<PermissionStatus, BridgeError> {
    check_permissions()
}

pub fn open_privacy_settings() -> Result<ImportOutcome, BridgeError> {
    hidden_command("cmd")
        .args(["/C", "start", "", "ms-settings:privacy"])
        .spawn()
        .map_err(|e| BridgeError::native("internal", e))?;
    Ok(ImportOutcome {
        success: true,
        channel: "settings".to_string(),
    })
}
