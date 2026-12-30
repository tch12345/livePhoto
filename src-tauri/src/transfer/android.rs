use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use livephoto_core::{is_plain_mp4, write_motion_photo_file, PhotoDates};
use uuid::Uuid;

use super::{file_name_or, AndroidMotionExport, AndroidPushResult, IcloudCopyResult, PlatformInfo};
use crate::error::CommandError;

fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = Command::new(program);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new(program)
    }
}

fn find_adb() -> PathBuf {
    if cfg!(target_os = "windows") {
        let common = PathBuf::from(r"C:\adb\adb.exe");
        if common.is_file() {
            return common;
        }
    }
    PathBuf::from(if cfg!(target_os = "windows") { "adb.exe" } else { "adb" })
}

fn has_adb() -> bool {
    let adb = find_adb();
    if adb.is_file() {
        return true;
    }
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| dir.join(&adb).is_file())
    })
}

fn detect_icloud_photos_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let profile = std::env::var_os("USERPROFILE")?;
        let base = PathBuf::from(profile).join("Pictures").join("iCloud Photos");
        for sub in ["Photos", "Uploads"] {
            let candidate = base.join(sub);
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Returns host platform capabilities (OS name, ADB availability, and iCloud Photos folder on Windows).
pub fn get_platform_info() -> PlatformInfo {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        std::env::consts::OS
    }
    .to_string();

    PlatformInfo {
        os,
        has_adb: has_adb(),
        icloud_photos_dir: detect_icloud_photos_dir().map(|p| p.to_string_lossy().into_owned()),
    }
}

/// Copies both halves of an exported Live Photo into the Windows iCloud Photos folder without
/// overwriting existing files.
pub fn copy_to_icloud_photos(
    image_path: &str,
    video_path: &str,
) -> Result<IcloudCopyResult, CommandError> {
    let dest_dir = detect_icloud_photos_dir()
        .ok_or_else(|| CommandError::new("icloud_dir_missing", "iCloud Photos folder not found"))?;
    copy_pair_collision_safe(Path::new(image_path), Path::new(video_path), &dest_dir)
}

pub(super) fn copy_pair_collision_safe(
    image_path: &Path,
    video_path: &Path,
    dest_dir: &Path,
) -> Result<IcloudCopyResult, CommandError> {
    if !image_path.is_file() || !video_path.is_file() {
        return Err(CommandError::new("file_missing", "Exported Live Photo files are missing"));
    }
    if !dest_dir.is_dir() {
        return Err(CommandError::new("icloud_dir_missing", dest_dir.display().to_string()));
    }

    let stem = image_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("LivePhoto");
    let img_ext = image_path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty())
        .unwrap_or("heic");
    let vid_ext = video_path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty())
        .unwrap_or("mov");

    let mut suffix = 1u32;
    let (img_dst, vid_dst) = loop {
        let candidate_stem = if suffix == 1 {
            stem.to_string()
        } else {
            format!("{stem}_{suffix}")
        };
        let img_candidate = dest_dir.join(format!("{candidate_stem}.{img_ext}"));
        let vid_candidate = dest_dir.join(format!("{candidate_stem}.{vid_ext}"));
        if !img_candidate.exists() && !vid_candidate.exists() {
            break (img_candidate, vid_candidate);
        }
        suffix += 1;
    };

    fs::copy(image_path, &img_dst).map_err(CommandError::storage)?;
    if let Err(err) = fs::copy(video_path, &vid_dst) {
        let _ = fs::remove_file(&img_dst);
        return Err(CommandError::storage(err));
    }

    Ok(IcloudCopyResult {
        dest_dir: dest_dir.to_string_lossy().into_owned(),
    })
}

fn find_ffmpeg() -> PathBuf {
    let exe_name = if cfg!(target_os = "windows") { "ffmpeg.exe" } else { "ffmpeg" };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let direct = dir.join(exe_name);
            if direct.is_file() {
                return direct;
            }
            let sidecar = dir.join("binaries").join(exe_name);
            if sidecar.is_file() {
                return sidecar;
            }
        }
    }
    PathBuf::from(exe_name)
}

/// A file for one step, deleted when it is no longer used.
pub(super) struct TempFile(PathBuf);

impl TempFile {
    pub(super) fn new(extension: &str) -> Self {
        Self(std::env::temp_dir().join(format!("lp-android-{}.{extension}", Uuid::new_v4())))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A JPEG of the cover, or nothing when it is one already.
fn jpeg_copy(image_path: &Path) -> Result<Option<TempFile>, CommandError> {
    let mut start = [0; 2];
    fs::File::open(image_path).and_then(|mut file| file.read_exact(&mut start)).map_err(CommandError::storage)?;
    if start == [0xFF, 0xD8] {
        return Ok(None);
    }
    // Convert HEIC/other cover image to JPEG cleanly via sips (macOS) or ffmpeg (Windows).
    let copy = TempFile::new("jpg");
    let ok = if cfg!(target_os = "macos") {
        hidden_command("/usr/bin/sips")
            .args(["-s", "format", "jpeg", "-s", "formatOptions", "95"])
            .arg(image_path)
            .arg("--out")
            .arg(copy.path())
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    } else {
        hidden_command(find_ffmpeg())
            .args(["-y", "-v", "error", "-i"])
            .arg(image_path)
            .args(["-frames:v", "1", "-q:v", "2"])
            .arg(copy.path())
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    if ok && copy.path().is_file() {
        return Ok(Some(copy));
    }
    Err(CommandError::new("transfer_failed", "Could not convert cover image to JPEG for Android"))
}

/// Picture and sound copied into a plain MP4, or nothing when it is one already. Android galleries show a Motion Photo
/// with a QuickTime file inside as a still, so there is no fallback to the .mov.
fn mp4_copy(video_path: &Path) -> Result<Option<TempFile>, CommandError> {
    if is_plain_mp4(video_path) {
        return Ok(None);
    }
    let copy = TempFile::new("mp4");
    write_mp4(video_path, copy.path())?;
    if !is_plain_mp4(copy.path()) {
        return Err(CommandError::new("transfer_failed", "The video for Android is not an MP4"));
    }
    Ok(Some(copy))
}

#[cfg(target_os = "macos")]
fn write_mp4(video_path: &Path, output: &Path) -> Result<(), CommandError> {
    crate::platform::write_mp4(&video_path.to_string_lossy(), &output.to_string_lossy())
        .map_err(CommandError::from)
}

#[cfg(not(target_os = "macos"))]
fn write_mp4(video_path: &Path, output: &Path) -> Result<(), CommandError> {
    let result = hidden_command(find_ffmpeg())
        .args(["-y", "-v", "error", "-i"])
        .arg(video_path)
        .args(["-map", "0:v:0", "-map", "0:a?", "-c", "copy", "-movflags", "+faststart"])
        .arg(output)
        .output()
        .map_err(|e| CommandError::new("transfer_failed", e))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(CommandError::new("transfer_failed", String::from_utf8_lossy(&result.stderr).trim()))
    }
}

/// Writes a Motion Photo from an exported Live Photo, dated now, and reads it back.
pub fn write_android_motion_photo(
    image_path: &Path,
    video_path: &Path,
    keyframe_offset_sec: f64,
    output: &Path,
) -> Result<(), CommandError> {
    let (jpeg, mp4) = (jpeg_copy(image_path)?, mp4_copy(video_path)?);
    write_motion_photo_file(
        jpeg.as_ref().map_or(image_path, TempFile::path),
        mp4.as_ref().map_or(video_path, TempFile::path),
        keyframe_offset_sec,
        Some(&PhotoDates::now()),
        output,
    )
    .map(|_| ())
    .map_err(|e| CommandError::new("transfer_failed", e.to_string()))
}

const PHONE_CAMERA_DIR: &str = "/sdcard/DCIM/Camera";

/// Runs adb and returns what it printed.
fn run_adb(adb: &Path, args: &[&str]) -> Result<String, CommandError> {
    let output = hidden_command(adb).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            CommandError::new("adb_missing", "adb not found on PATH or C:\\adb\\adb.exe")
        } else {
            CommandError::new("transfer_failed", e)
        }
    })?;
    if !output.status.success() {
        return Err(CommandError::new("transfer_failed", String::from_utf8_lossy(&output.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `name`, or `name_2`, `name_3`... when the phone already has a photo called that.
fn first_free_name(
    name: &str,
    mut is_taken: impl FnMut(&str) -> Result<bool, CommandError>,
) -> Result<String, CommandError> {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, "jpg"));
    for number in 1..=999 {
        let candidate = if number == 1 { name.to_string() } else { format!("{stem}_{number}.{extension}") };
        if !is_taken(&candidate)? {
            return Ok(candidate);
        }
    }
    Err(CommandError::new("transfer_failed", format!("No free name for {name} on the phone")))
}

/// Copies a Motion Photo to the camera folder of the phone on the cable, never over another photo, and
/// asks Android to show it in the gallery.
fn push_file(local: &Path, name: &str) -> Result<AndroidPushResult, CommandError> {
    let adb = find_adb();
    let has_device = run_adb(&adb, &["devices"])?
        .lines()
        .skip(1)
        .any(|line| line.split_whitespace().nth(1) == Some("device"));
    if !has_device {
        return Err(CommandError::new("android_not_connected", "No authorized Android device detected by adb"));
    }
    // Only characters that a shell passes on unchanged.
    let safe_name: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let free_name = first_free_name(&safe_name, |candidate| {
        let question = format!("if [ -e {PHONE_CAMERA_DIR}/{candidate} ]; then echo taken; else echo free; fi");
        match run_adb(&adb, &["shell", &question])?.trim() {
            "taken" => Ok(true),
            "free" => Ok(false),
            other => Err(CommandError::new("transfer_failed", format!("Unexpected answer from the phone: {other}"))),
        }
    })?;
    let device_path = format!("{PHONE_CAMERA_DIR}/{free_name}");
    let file_size_bytes = fs::metadata(local).map_err(CommandError::storage)?.len() as usize;
    run_adb(&adb, &["push", &local.to_string_lossy(), &device_path])?;
    let _ = run_adb(&adb, &[
        "shell", "am", "broadcast",
        "-a", "android.intent.action.MEDIA_SCANNER_SCAN_FILE",
        "-d", &format!("file://{device_path}"),
    ]);
    Ok(AndroidPushResult { device_path, file_size_bytes })
}

/// Builds an Android Motion Photo from an exported Live Photo and sends it over the USB cable.
pub fn push_to_android_adb(
    image_path: &str,
    video_path: &str,
    keyframe_offset_sec: f64,
) -> Result<AndroidPushResult, CommandError> {
    let (image, video) = (Path::new(image_path), Path::new(video_path));
    if !image.is_file() || !video.is_file() {
        return Err(CommandError::new("file_missing", "Exported Live Photo files are missing"));
    }
    let stem = image.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("LivePhoto");
    let local = TempFile::new("jpg");
    write_android_motion_photo(image, video, keyframe_offset_sec, local.path())?;
    push_file(local.path(), &format!("MVIMG_{stem}.jpg"))
}

/// Sends an already-built Android Motion Photo (`MVIMG_*.jpg`) over the USB cable.
pub fn push_android_file_adb(motion_jpg_path: &str) -> Result<AndroidPushResult, CommandError> {
    let local = Path::new(motion_jpg_path);
    if !local.is_file() {
        return Err(CommandError::new("file_missing", motion_jpg_path));
    }
    push_file(local, &file_name_or(local, "MVIMG_LivePhoto.jpg"))
}

fn is_still_ext(ext: &str) -> bool {
    matches!(ext, "heic" | "heif" | "jpg" | "jpeg")
}

/// Resolves an iOS Live Photo input (`.pvt` directory, or either half of a paired still + `.mov`
/// with the same stem in the same folder) into `(image_path, video_path)`.
pub fn resolve_live_photo_pair(input: &Path) -> Result<(PathBuf, PathBuf), CommandError> {
    if input.is_dir() {
        let mut image: Option<PathBuf> = None;
        let mut video: Option<PathBuf> = None;
        let entries = fs::read_dir(input).map_err(CommandError::storage)?;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if image.is_none() && is_still_ext(&ext) {
                image = Some(path);
            } else if video.is_none() && ext == "mov" {
                video = Some(path);
            }
        }
        return match (image, video) {
            (Some(img), Some(vid)) => Ok((img, vid)),
            _ => Err(CommandError::new(
                "live_photo_pair_missing",
                format!("No paired image and .mov inside {}", input.display()),
            )),
        };
    }

    if !input.is_file() {
        return Err(CommandError::new("file_missing", input.display().to_string()));
    }
    let dir = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| CommandError::new("file_missing", input.display().to_string()))?;
    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    let entries = fs::read_dir(dir).map_err(CommandError::storage)?;
    if is_still_ext(&ext) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let same_stem = p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case(stem));
            let is_mov = p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("mov"));
            if same_stem && is_mov {
                return Ok((input.to_path_buf(), p));
            }
        }
    } else if ext == "mov" {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let same_stem = p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case(stem));
            let p_ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
            if same_stem && is_still_ext(&p_ext) {
                return Ok((p, input.to_path_buf()));
            }
        }
    }

    Err(CommandError::new(
        "live_photo_pair_missing",
        format!("Could not find the matching Live Photo partner for {}", input.display()),
    ))
}

/// Builds, verifies, and atomically writes an Android Motion Photo (`MVIMG_<stem>.jpg`) into
/// `export_dir` via `staging_dir` without ever overwriting an earlier export or source file.
pub fn export_android_motion_photo(
    image_path: &Path,
    video_path: &Path,
    keyframe_offset_sec: f64,
    export_dir: &Path,
    staging_dir: &Path,
) -> Result<AndroidMotionExport, CommandError> {
    if !image_path.is_file() || !video_path.is_file() {
        return Err(CommandError::new("file_missing", "Live Photo files are missing"));
    }
    let stem = image_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("LivePhoto");
    let safe_stem: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' })
        .collect();

    fs::create_dir_all(export_dir).map_err(CommandError::storage)?;
    let staged = staging_dir.join(format!("MVIMG_{safe_stem}.jpg"));
    write_android_motion_photo(image_path, video_path, keyframe_offset_sec, &staged)?;
    let file_size_bytes = fs::metadata(&staged).map_err(CommandError::storage)?.len() as usize;

    let mut target = export_dir.join(format!("MVIMG_{safe_stem}.jpg"));
    let mut suffix = 2u32;
    while target.exists() {
        target = export_dir.join(format!("MVIMG_{safe_stem}_{suffix}.jpg"));
        suffix += 1;
    }

    if fs::rename(&staged, &target).is_err() {
        fs::copy(&staged, &target).map_err(CommandError::storage)?;
        let _ = fs::remove_file(&staged);
    }

    Ok(AndroidMotionExport {
        output_path: target.to_string_lossy().into_owned(),
        file_size_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_on_the_phone_is_never_replaced() {
        let on_phone = ["MVIMG_clip.jpg", "MVIMG_clip_2.jpg"];
        let name = first_free_name("MVIMG_clip.jpg", |name| Ok(on_phone.contains(&name))).unwrap();
        assert_eq!(name, "MVIMG_clip_3.jpg");
        assert_eq!(first_free_name("new.jpg", |_| Ok(false)).unwrap(), "new.jpg");
        assert!(first_free_name("x.jpg", |_| Err(CommandError::new("transfer_failed", ""))).is_err());
    }
}
