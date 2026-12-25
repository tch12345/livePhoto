use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use livephoto_core::{build_android_motion_photo, verify_android_motion_photo};
use serde::Serialize;
use uuid::Uuid;

use crate::error::CommandError;

const SESSION_TTL_SECS: u64 = 600;
const MAX_CONCURRENT_REQUESTS: usize = 16;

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

struct SharedPayload {
    token: String,
    title: String,
    stem: String,
    photo_filename: String,
    video_filename: String,
    photo_mime: &'static str,
    photo_path: PathBuf,
    video_path: PathBuf,
    pvt_path: PathBuf,
    keyframe_offset_sec: f64,
    base_url: String,
}

/// Active local-network HTTP server serving a single exported Live Photo to a phone.
pub struct TransferSession {
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    downloads: Arc<AtomicUsize>,
    url: String,
}

impl TransferSession {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn status(&self) -> PhoneTransferStatus {
        PhoneTransferStatus {
            active: self.active.load(Ordering::Relaxed),
            url: self.url.clone(),
            downloads: self.downloads.load(Ordering::Relaxed),
        }
    }
}

impl Drop for TransferSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts a temporary LAN HTTP server on a random port serving only the given Live Photo files.
pub fn start_transfer(
    image_path: &str,
    video_path: &str,
    pvt_path: &str,
    title: Option<String>,
    keyframe_offset_sec: f64,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    let host = detect_lan_ipv4()
        .ok_or_else(|| CommandError::new("transfer_no_network", "No local Wi-Fi/LAN IPv4 address"))?;
    start_transfer_on_host(&host, image_path, video_path, pvt_path, title, keyframe_offset_sec)
}

fn start_transfer_on_host(
    host: &str,
    image_path: &str,
    video_path: &str,
    pvt_path: &str,
    title: Option<String>,
    keyframe_offset_sec: f64,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    let photo_path = PathBuf::from(image_path);
    let movie_path = PathBuf::from(video_path);
    let bundle_path = PathBuf::from(pvt_path);
    if !photo_path.is_file() || !movie_path.is_file() {
        return Err(CommandError::new("file_missing", "Exported Live Photo files are missing"));
    }

    let bind_addr = if host == "127.0.0.1" { "127.0.0.1:0" } else { "0.0.0.0:0" };
    let listener = TcpListener::bind(bind_addr)
        .map_err(|e| CommandError::new("transfer_failed", e.to_string()))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| CommandError::new("transfer_failed", e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| CommandError::new("transfer_failed", e.to_string()))?
        .port();

    let token = Uuid::new_v4().simple().to_string();
    let photo_filename = file_name_or(&photo_path, "LivePhoto.jpg");
    let video_filename = file_name_or(&movie_path, "LivePhoto.mov");
    let stem = photo_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("LivePhoto")
        .to_string();
    let display_title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| stem.clone());
    let photo_mime = match photo_path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("heic") | Some("heif") => "image/heic",
        _ => "image/jpeg",
    };

    let base_url = format!("http://{host}:{port}/{token}");
    let url = format!("{base_url}/");
    let manifest_url = format!("{base_url}/manifest.json");

    let payload = Arc::new(SharedPayload {
        token,
        title: display_title,
        stem,
        photo_filename,
        video_filename,
        photo_mime,
        photo_path,
        video_path: movie_path,
        pvt_path: bundle_path,
        keyframe_offset_sec,
        base_url,
    });

    let stop = Arc::new(AtomicBool::new(false));
    let active = Arc::new(AtomicBool::new(true));
    let downloads = Arc::new(AtomicUsize::new(0));
    let in_flight = Arc::new(AtomicUsize::new(0));

    let stop_bg = Arc::clone(&stop);
    let active_bg = Arc::clone(&active);
    let downloads_bg = Arc::clone(&downloads);

    thread::spawn(move || {
        let started = Instant::now();
        while !stop_bg.load(Ordering::Relaxed)
            && started.elapsed() < Duration::from_secs(SESSION_TTL_SECS)
        {
            match listener.accept() {
                Ok((stream, _)) => {
                    if in_flight.load(Ordering::Relaxed) >= MAX_CONCURRENT_REQUESTS {
                        drop(stream);
                        continue;
                    }
                    let payload = Arc::clone(&payload);
                    let downloads = Arc::clone(&downloads_bg);
                    let in_flight = Arc::clone(&in_flight);
                    in_flight.fetch_add(1, Ordering::Relaxed);
                    thread::spawn(move || {
                        let _ = handle_connection(stream, &payload, &downloads);
                        in_flight.fetch_sub(1, Ordering::Relaxed);
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(80));
                }
                Err(_) => break,
            }
        }
        active_bg.store(false, Ordering::Relaxed);
    });

    let info = PhoneTransferInfo {
        url: url.clone(),
        manifest_url,
        host: host.to_string(),
        port,
        expires_in_sec: SESSION_TTL_SECS,
    };
    let session = TransferSession {
        stop,
        active,
        downloads,
        url,
    };
    Ok((session, info))
}

fn file_name_or(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// Asks the OS routing table which local IPv4 interface reaches the network (no packet is sent).
fn detect_lan_ipv4() -> Option<String> {
    for target in ["1.1.1.1:80", "192.168.1.1:80", "10.0.0.1:80"] {
        let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else { continue };
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(addr) = socket.local_addr() {
            if let IpAddr::V4(ip) = addr.ip() {
                if !ip.is_loopback() && !ip.is_unspecified() {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

fn handle_connection(
    mut stream: TcpStream,
    payload: &SharedPayload,
    downloads: &AtomicUsize,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;

    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf)?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let mut parts = req.lines().next().unwrap_or_default().split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("");
    if method != "GET" && method != "HEAD" {
        return write_response(&mut stream, "405 Method Not Allowed", "text/plain", None, b"Method Not Allowed", method == "HEAD");
    }

    let (path, query) = raw_target.split_once('?').unwrap_or((raw_target, ""));
    let prefix = format!("/{}", payload.token);
    let Some(rest) = path.strip_prefix(&prefix) else {
        return write_response(&mut stream, "404 Not Found", "text/plain", None, b"Not Found", method == "HEAD");
    };

    let head_only = method == "HEAD";
    match rest {
        "" => {
            let loc = format!("/{}/", payload.token);
            let header = format!(
                "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(header.as_bytes())?;
            stream.flush()
        }
        "/" => {
            let html = render_mobile_page(payload);
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", None, html.as_bytes(), head_only)
        }
        "/manifest.json" => {
            let manifest = serde_json::json!({
                "version": 1,
                "title": payload.title,
                "photo_filename": payload.photo_filename,
                "video_filename": payload.video_filename,
                "photo_url": format!("{}/photo", payload.base_url),
                "video_url": format!("{}/video", payload.base_url),
            });
            let body = serde_json::to_vec(&manifest).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", None, &body, head_only)
        }
        "/photo" => {
            let is_preview = query.split('&').any(|p| p == "preview=1");
            if !head_only && !is_preview {
                downloads.fetch_add(1, Ordering::Relaxed);
            }
            let bytes = fs::read(&payload.photo_path)?;
            let disposition = (!is_preview).then(|| attachment_header(&payload.photo_filename));
            write_response(&mut stream, "200 OK", payload.photo_mime, disposition.as_deref(), &bytes, head_only)
        }
        "/video" => {
            if !head_only {
                downloads.fetch_add(1, Ordering::Relaxed);
            }
            let bytes = fs::read(&payload.video_path)?;
            let disposition = attachment_header(&payload.video_filename);
            write_response(&mut stream, "200 OK", "video/quicktime", Some(&disposition), &bytes, head_only)
        }
        "/livephoto.zip" => {
            if !head_only {
                downloads.fetch_add(1, Ordering::Relaxed);
            }
            let zip = build_pvt_zip(payload)?;
            let zip_name = format!("{}.pvt.zip", payload.stem);
            let disposition = attachment_header(&zip_name);
            write_response(&mut stream, "200 OK", "application/zip", Some(&disposition), &zip, head_only)
        }
        "/android.jpg" => {
            if !head_only {
                downloads.fetch_add(1, Ordering::Relaxed);
            }
            match build_android_motion_photo_bytes(
                &payload.photo_path,
                &payload.video_path,
                payload.keyframe_offset_sec,
            ) {
                Ok(bytes) => {
                    let name = format!("MVIMG_{}.jpg", payload.stem);
                    let disposition = attachment_header(&name);
                    write_response(&mut stream, "200 OK", "image/jpeg", Some(&disposition), &bytes, head_only)
                }
                Err(_) => write_response(&mut stream, "500 Internal Server Error", "text/plain", None, b"Could not build Android Motion Photo", head_only),
            }
        }
        _ => write_response(&mut stream, "404 Not Found", "text/plain", None, b"Not Found", head_only),
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    disposition: Option<&str>,
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let mut header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n",
        body.len()
    );
    if let Some(disp) = disposition {
        header.push_str(&format!("Content-Disposition: {disp}\r\n"));
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes())?;
    if !head_only {
        stream.write_all(body)?;
    }
    stream.flush()
}

fn attachment_header(filename: &str) -> String {
    let safe: String = filename
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    format!("attachment; filename=\"{safe}\"")
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn render_mobile_page(payload: &SharedPayload) -> String {
    let title = escape_html(&payload.title);
    let manifest_param = url_encode_component(&format!("{}/manifest.json", payload.base_url));
    let app_link = format!("livephotostudio://import?manifest={manifest_param}");
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>{title} — LivePhoto Studio</title>
<style>
  :root {{ color-scheme: light dark; }}
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
         background: #0f1115; color: #f5f7fa; padding: 20px 16px 36px; }}
  .card {{ max-width: 440px; margin: 0 auto; background: #191d24; border-radius: 20px;
           padding: 20px; box-shadow: 0 12px 32px rgba(0,0,0,0.35); }}
  h1 {{ font-size: 18px; margin: 0 0 4px; word-break: break-word; }}
  .sub {{ font-size: 13px; color: #9aa4b2; margin: 0 0 16px; }}
  .preview {{ width: 100%; max-height: 360px; object-fit: contain; border-radius: 14px;
              background: #0a0c10; display: block; margin-bottom: 16px; }}
  .btn {{ display: block; width: 100%; text-align: center; text-decoration: none;
          padding: 13px 16px; border-radius: 12px; font-weight: 600; font-size: 15px;
          margin-bottom: 10px; }}
  .primary {{ background: #0a84ff; color: #fff; }}
  .secondary {{ background: #262c36; color: #f5f7fa; }}
  .row {{ display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }}
  .note {{ font-size: 12px; line-height: 1.5; color: #9aa4b2; margin-top: 12px; }}
</style>
</head>
<body>
  <main class="card">
    <h1>{title}</h1>
    <p class="sub">LivePhoto Studio · Wi-Fi Direct Transfer / 局域网无损直传</p>
    <img class="preview" src="photo?preview=1" alt="{title}">
    <a class="btn primary" href="{app_link}">iPhone: Open in LivePhoto Receiver / iPhone 接收端存入相册</a>
    <a class="btn primary" style="background:#30d158;color:#08160c" href="android.jpg">Android: Save Motion Photo (.jpg) / 安卓直接保存动态照片</a>
    <div class="row">
      <a class="btn secondary" href="photo">Cover Photo / 封面图</a>
      <a class="btn secondary" href="video">Video (.mov) / 视频</a>
    </div>
    <a class="btn secondary" href="livephoto.zip">Live Photo Bundle (.pvt.zip) / 实况包</a>
    <p class="note">
      <b>Android:</b> Tap the green button to save a standard XMP Motion Photo directly to your gallery (no app required).<br>
      <b>iPhone:</b> Use the LivePhoto Receiver companion app (PhotoKit) to save losslessly with full Lock Screen metadata.<br><br>
      <b>安卓：</b>点绿色按钮即可直接下载标准动态照片（无需装 App，相册直接播放）。<br>
      <b>iPhone：</b>点蓝色按钮用接收端 App 原样写入相册以保留锁屏动态元数据。
    </p>
  </main>
</body>
</html>"#
    )
}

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

fn prepare_jpeg_bytes(image_path: &Path) -> Result<Vec<u8>, CommandError> {
    let raw = fs::read(image_path).map_err(CommandError::storage)?;
    if raw.len() >= 2 && raw[0] == 0xFF && raw[1] == 0xD8 {
        return Ok(raw);
    }
    // Convert HEIC/other cover image to JPEG cleanly via sips (macOS) or ffmpeg (Windows).
    let tmp = std::env::temp_dir().join(format!("lp-cover-{}.jpg", Uuid::new_v4()));
    let ok = if cfg!(target_os = "macos") {
        hidden_command("/usr/bin/sips")
            .args(["-s", "format", "jpeg", "-s", "formatOptions", "95"])
            .arg(image_path)
            .arg("--out")
            .arg(&tmp)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    } else {
        hidden_command(find_ffmpeg())
            .args(["-y", "-v", "error", "-i"])
            .arg(image_path)
            .args(["-frames:v", "1", "-q:v", "2"])
            .arg(&tmp)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    if ok && tmp.is_file() {
        let converted = fs::read(&tmp).map_err(CommandError::storage);
        let _ = fs::remove_file(&tmp);
        return converted;
    }
    let _ = fs::remove_file(&tmp);
    Err(CommandError::new("transfer_failed", "Could not convert cover image to JPEG for Android"))
}

fn prepare_mp4_bytes(video_path: &Path) -> Result<Vec<u8>, CommandError> {
    // Remux .mov -> pure ISO .mp4 (stripping Apple-only mdta tracks) when ffmpeg is available.
    let tmp = std::env::temp_dir().join(format!("lp-android-{}.mp4", Uuid::new_v4()));
    let ok = hidden_command(find_ffmpeg())
        .args(["-y", "-v", "error", "-i"])
        .arg(video_path)
        .args(["-map", "0:v:0", "-map", "0:a?", "-c", "copy", "-movflags", "+faststart"])
        .arg(&tmp)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if ok && tmp.is_file() {
        let bytes = fs::read(&tmp).map_err(CommandError::storage);
        let _ = fs::remove_file(&tmp);
        return bytes;
    }
    let _ = fs::remove_file(&tmp);
    fs::read(video_path).map_err(CommandError::storage)
}

/// Builds a standard Android Motion Photo (.jpg) from an exported Live Photo pair.
pub fn build_android_motion_photo_bytes(
    image_path: &Path,
    video_path: &Path,
    keyframe_offset_sec: f64,
) -> Result<Vec<u8>, CommandError> {
    let jpeg = prepare_jpeg_bytes(image_path)?;
    let mp4 = prepare_mp4_bytes(video_path)?;
    build_android_motion_photo(&jpeg, &mp4, keyframe_offset_sec)
        .map_err(|e| CommandError::new("transfer_failed", e.to_string()))
}

/// Pushes an Android Motion Photo (`MVIMG_<stem>.jpg`) directly to a USB-connected Android device
/// via `adb push` into `/sdcard/DCIM/Camera/` and triggers Android's MediaStore scanner.
pub fn push_to_android_adb(
    image_path: &str,
    video_path: &str,
    keyframe_offset_sec: f64,
) -> Result<AndroidPushResult, CommandError> {
    let img = Path::new(image_path);
    let mov = Path::new(video_path);
    if !img.is_file() || !mov.is_file() {
        return Err(CommandError::new("file_missing", "Exported Live Photo files are missing"));
    }

    let adb = find_adb();
    let devices_out = hidden_command(&adb)
        .arg("devices")
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                CommandError::new("adb_missing", "adb not found on PATH or C:\\adb\\adb.exe")
            } else {
                CommandError::new("transfer_failed", e.to_string())
            }
        })?;
    if !devices_out.status.success() {
        return Err(CommandError::new(
            "transfer_failed",
            String::from_utf8_lossy(&devices_out.stderr).trim(),
        ));
    }
    let listing = String::from_utf8_lossy(&devices_out.stdout);
    let has_device = listing
        .lines()
        .skip(1)
        .any(|line| line.split_whitespace().nth(1) == Some("device"));
    if !has_device {
        return Err(CommandError::new(
            "android_not_connected",
            "No authorized Android device detected by adb",
        ));
    }

    let motion_bytes = build_android_motion_photo_bytes(img, mov, keyframe_offset_sec)?;
    let stem = img
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("LivePhoto");
    let safe_stem: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' })
        .collect();
    let filename = format!("MVIMG_{safe_stem}.jpg");
    let local_tmp = std::env::temp_dir().join(format!("lp-push-{}-{filename}", Uuid::new_v4()));
    fs::write(&local_tmp, &motion_bytes).map_err(CommandError::storage)?;

    let remote_path = format!("/sdcard/DCIM/Camera/{filename}");
    let push_out = hidden_command(&adb)
        .arg("push")
        .arg(&local_tmp)
        .arg(&remote_path)
        .output();
    let _ = fs::remove_file(&local_tmp);

    let push_out = push_out.map_err(|e| CommandError::new("transfer_failed", e.to_string()))?;
    if !push_out.status.success() {
        return Err(CommandError::new(
            "transfer_failed",
            String::from_utf8_lossy(&push_out.stderr).trim(),
        ));
    }

    // Trigger Android MediaStore refresh so the Motion Photo shows up in Gallery immediately.
    let _ = hidden_command(&adb)
        .args([
            "shell",
            "am",
            "broadcast",
            "-a",
            "android.intent.action.MEDIA_SCANNER_SCAN_FILE",
            "-d",
            &format!("file://{remote_path}"),
        ])
        .output();

    Ok(AndroidPushResult {
        device_path: remote_path,
        file_size_bytes: motion_bytes.len(),
    })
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
    let motion_bytes = build_android_motion_photo_bytes(image_path, video_path, keyframe_offset_sec)?;
    verify_android_motion_photo(&motion_bytes)
        .map_err(|e| CommandError::new("transfer_failed", e.to_string()))?;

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
    fs::write(&staged, &motion_bytes).map_err(CommandError::storage)?;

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
        file_size_bytes: motion_bytes.len(),
    })
}

fn build_pvt_zip(payload: &SharedPayload) -> std::io::Result<Vec<u8>> {
    let photo_bytes = fs::read(&payload.photo_path)?;
    let video_bytes = fs::read(&payload.video_path)?;
    let plist_path = payload.pvt_path.join("metadata.plist");
    let plist_bytes = if plist_path.is_file() {
        fs::read(&plist_path)?
    } else {
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict/></plist>\n".to_vec()
    };

    let prefix = format!("{}.pvt", payload.stem);
    let photo_entry = format!("{prefix}/{}", payload.photo_filename);
    let video_entry = format!("{prefix}/{}", payload.video_filename);
    let plist_entry = format!("{prefix}/metadata.plist");

    Ok(build_store_zip(&[
        (&photo_entry, &photo_bytes),
        (&video_entry, &video_bytes),
        (&plist_entry, &plist_bytes),
    ]))
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Minimal Store-method (uncompressed) ZIP archive builder with standard CRC-32.
fn build_store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let checksum = crc32(data);
        let size = data.len() as u32;
        let offset = out.len() as u32;

        // Local file header
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&0u16.to_le_bytes()); // store
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        central.extend_from_slice(&0u16.to_le_bytes()); // store
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&checksum.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    // End of central directory
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http_get(port: u16, path: &str) -> (String, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP header separator");
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let body = raw[split + 4..].to_vec();
        (head, body)
    }

    #[test]
    fn crc32_matches_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn store_zip_has_valid_headers_and_eocd() {
        let zip = build_store_zip(&[("demo.pvt/demo.jpg", b"JPEG"), ("demo.pvt/demo.mov", b"MOVDATA")]);
        assert!(zip.starts_with(b"PK\x03\x04"));
        assert!(zip.windows(4).any(|w| w == b"PK\x01\x02"));
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"));
    }

    #[test]
    fn lan_server_serves_manifest_files_and_rejects_wrong_token() {
        let dir = std::env::temp_dir().join(format!("lp-transfer-{}", Uuid::new_v4()));
        let pvt = dir.join("clip.pvt");
        fs::create_dir_all(&pvt).unwrap();
        let img = dir.join("clip.jpg");
        let mov = dir.join("clip.mov");
        fs::write(&img, b"\xFF\xD8\xFF\xE0\x00\x06JFIF\xFF\xD9").unwrap();
        fs::write(&mov, b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom").unwrap();
        fs::write(pvt.join("metadata.plist"), b"<plist/>").unwrap();

        let (session, info) = start_transfer_on_host(
            "127.0.0.1",
            img.to_str().unwrap(),
            mov.to_str().unwrap(),
            pvt.to_str().unwrap(),
            Some("My Clip".into()),
            1.5,
        )
        .unwrap();

        let token = info.url.trim_end_matches('/').rsplit('/').next().unwrap();

        let (head, body) = http_get(info.port, &format!("/{token}/manifest.json"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["title"], "My Clip");
        assert_eq!(json["photo_filename"], "clip.jpg");

        let (head, body) = http_get(info.port, &format!("/{token}/video"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        assert_eq!(body, b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom");
        assert_eq!(session.status().downloads, 1);

        let (head, body) = http_get(info.port, &format!("/{token}/livephoto.zip"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        assert!(body.starts_with(b"PK\x03\x04"));
        assert_eq!(session.status().downloads, 2);

        let (head, body) = http_get(info.port, &format!("/{token}/android.jpg"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        let verified = livephoto_core::verify_android_motion_photo(&body).unwrap();
        assert_eq!(verified.presentation_timestamp_us, 1_500_000);
        assert_eq!(session.status().downloads, 3);

        let (head, _) = http_get(info.port, "/wrongtoken/manifest.json");
        assert!(head.starts_with("HTTP/1.1 404 Not Found"), "{head}");

        session.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_and_exports_ios_live_photo_pair_to_android_motion_photo() {
        let dir = std::env::temp_dir().join(format!("lp-ios2and-{}", Uuid::new_v4()));
        let pvt = dir.join("IMG_0001.pvt");
        let export_dir = dir.join("exports");
        let staging = dir.join("staging");
        fs::create_dir_all(&pvt).unwrap();
        fs::create_dir_all(&staging).unwrap();

        let jpg_bytes = b"\xFF\xD8\xFF\xE0\x00\x06JFIF\xFF\xD9";
        let mov_bytes = b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom";
        let img = pvt.join("IMG_0001.jpg");
        let mov = pvt.join("IMG_0001.mov");
        fs::write(&img, jpg_bytes).unwrap();
        fs::write(&mov, mov_bytes).unwrap();

        // Works from the .pvt directory, from the image half, or from the .mov half.
        assert_eq!(resolve_live_photo_pair(&pvt).unwrap(), (img.clone(), mov.clone()));
        assert_eq!(resolve_live_photo_pair(&img).unwrap(), (img.clone(), mov.clone()));
        assert_eq!(resolve_live_photo_pair(&mov).unwrap(), (img.clone(), mov.clone()));

        let first = export_android_motion_photo(&img, &mov, 1.2, &export_dir, &staging).unwrap();
        let second = export_android_motion_photo(&img, &mov, 1.2, &export_dir, &staging).unwrap();
        assert_ne!(first.output_path, second.output_path, "must never overwrite earlier export");
        let saved = fs::read(&first.output_path).unwrap();
        assert_eq!(verify_android_motion_photo(&saved).unwrap().presentation_timestamp_us, 1_200_000);

        let _ = fs::remove_dir_all(&dir);
    }
}
