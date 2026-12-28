//! Everything that moves a Live Photo between this computer and a phone.
//!
//! - `server`: what the two Wi-Fi servers share
//! - `send`: lets a phone download one export
//! - `receive`: lets a phone upload videos and photos
//! - `pages`: the web pages the phone sees
//! - `android`: Motion Photo export, USB push and the iCloud folder

use std::path::Path;

use serde::Serialize;

mod android;
mod pages;
mod receive;
mod send;
mod server;
#[cfg(test)]
mod tests;

pub use android::*;
pub use receive::{start_upload, UploadSession};
pub use send::{start_android_file_transfer, start_transfer, TransferSession};

#[derive(Debug, Clone, Serialize)]
pub struct PhoneTransferInfo {
    pub url: String,
    pub manifest_url: String,
    pub host: String,
    pub port: u16,
    pub expires_in_sec: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PhoneTransferStatus {
    pub active: bool,
    pub url: String,
    pub downloads: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AndroidPushResult {
    pub device_path: String,
    pub file_size_bytes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AndroidMotionExport {
    pub output_path: String,
    pub file_size_bytes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PhoneUploadInfo {
    pub url: String,
    pub host: String,
    pub port: u16,
    pub expires_in_sec: u64,
    pub dest_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UploadedFileItem {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub kind: String,
    pub is_android_motion_photo: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PhoneUploadStatus {
    pub active: bool,
    pub url: String,
    pub done: bool,
    pub files: Vec<UploadedFileItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlatformInfo {
    pub os: String,
    pub has_adb: bool,
    pub icloud_photos_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IcloudCopyResult {
    pub dest_dir: String,
}

fn file_name_or(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or(fallback)
        .to_string()
}
