mod convert;
mod device;
mod edit;
mod exif_apple;
mod probe;
mod quicktime_meta;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;
use thiserror::Error;

pub use convert::convert_video_to_live_photo;
pub use device::{
    airdrop_live_photo, check_permissions, import_to_macos_photos, list_iphone_videos,
    open_privacy_settings, pull_iphone_video, request_photos_permission, reveal_in_finder,
};
pub use edit::{
    export_frames, export_gif, render_wallpaper_edit, write_cover_from_picture, write_high_res_cover,
};
pub use probe::{
    analyze_clip_motion, audio_waveform, copied_exactly, extract_frame_preview,
    find_repeated_frames, image_thumbnail, probe_frame_times, probe_video, read_source_info,
    scan_frames,
};

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("{code}: {detail}")]
    Native { code: String, detail: String },
}

impl BridgeError {
    pub fn native(code: &str, detail: impl ToString) -> Self {
        Self::Native {
            code: code.to_string(),
            detail: detail.to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct FramePreview {
    pub data_url: String,
    pub actual_time_sec: f64,
}

pub(crate) fn find_tool(name: &str) -> PathBuf {
    let exe_name = if cfg!(target_os = "windows") && !name.ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    // 1. Check alongside current executable (bundled Tauri sidecar / portable dir)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(&exe_name);
            if candidate.exists() {
                return candidate;
            }
            let sidecar = dir.join("binaries").join(&exe_name);
            if sidecar.exists() {
                return sidecar;
            }
        }
    }

    // 2. Fall back to system PATH
    PathBuf::from(exe_name)
}

#[cfg(target_os = "windows")]
pub(crate) fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    Command::new(program)
}

pub(crate) fn run_command_checked(tool: &str, args: &[&str], err_code: &str) -> Result<Vec<u8>, BridgeError> {
    let bin = find_tool(tool);
    let output = hidden_command(&bin).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            BridgeError::native("ffmpeg_missing", format!("{tool} not found on PATH"))
        } else {
            BridgeError::native(err_code, e)
        }
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(BridgeError::native(err_code, stderr));
    }
    Ok(output.stdout)
}

/// Picture formats that can become a cover, and the format a cover is written in.
pub const PICTURE_TYPES: &[&str] = &["jpg", "jpeg", "png"];
pub const COVER_TYPE: &str = "jpg";

/// Only Finder has this. Explorer opens a video through "Open with".
pub fn offer_finder_service() {}


pub(crate) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((triple >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(triple & 0x3F) as usize] as char } else { '=' });
    }
    out
}
