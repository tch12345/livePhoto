use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use livephoto_core::{build_android_motion_photo, verify_android_motion_photo};
use serde::Serialize;
use uuid::Uuid;

use crate::error::CommandError;

const SESSION_TTL_SECS: u64 = 600;
const MAX_CONCURRENT_REQUESTS: usize = 16;
const MAX_UPLOAD_HEADER_BYTES: usize = 16 * 1024;
const MAX_UPLOAD_BODY_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB
const UPLOAD_CHUNK_BYTES: usize = 64 * 1024;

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
    /// When set, serves this pre-built Android Motion Photo directly at `/android.jpg`.
    android_only_path: Option<PathBuf>,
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

/// Starts a temporary LAN HTTP server serving a pre-built Android Motion Photo (`MVIMG_*.jpg`).
pub fn start_android_file_transfer(
    motion_jpg_path: &str,
    title: Option<String>,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    let host = detect_lan_ipv4()
        .ok_or_else(|| CommandError::new("transfer_no_network", "No local Wi-Fi/LAN IPv4 address"))?;
    start_android_file_transfer_on_host(&host, motion_jpg_path, title)
}

fn start_android_file_transfer_on_host(
    host: &str,
    motion_jpg_path: &str,
    title: Option<String>,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    let file_path = PathBuf::from(motion_jpg_path);
    if !file_path.is_file() {
        return Err(CommandError::new("file_missing", motion_jpg_path));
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
    let filename = file_name_or(&file_path, "MVIMG_LivePhoto.jpg");
    let stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("LivePhoto")
        .to_string();
    let display_title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| stem.clone());

    let base_url = format!("http://{host}:{port}/{token}");
    let url = format!("{base_url}/");
    let manifest_url = format!("{base_url}/manifest.json");

    let payload = Arc::new(SharedPayload {
        token,
        title: display_title,
        stem,
        photo_filename: filename.clone(),
        video_filename: String::new(),
        photo_mime: "image/jpeg",
        photo_path: file_path.clone(),
        video_path: PathBuf::new(),
        pvt_path: PathBuf::new(),
        keyframe_offset_sec: -1.0,
        base_url,
        android_only_path: Some(file_path),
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
        android_only_path: None,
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
                if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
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
    // On Windows (Winsock2) and BSD/macOS, accepted sockets inherit nonblocking mode from the
    // nonblocking TcpListener. Switch explicitly to blocking mode so Wi-Fi reads/writes honor timeouts
    // instead of failing immediately with WSAEWOULDBLOCK.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(Duration::from_secs(120)))?;

    let mut header_buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    while !header_buf.windows(4).any(|w| w == b"\r\n\r\n") && header_buf.len() < MAX_UPLOAD_HEADER_BYTES {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => header_buf.extend_from_slice(&tmp[..n]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    if header_buf.is_empty() {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&header_buf);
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
            let html = if payload.android_only_path.is_some() {
                render_android_mobile_page(payload)
            } else {
                render_mobile_page(payload)
            };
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
            if let Some(ref prebuilt) = payload.android_only_path {
                let bytes = fs::read(prebuilt)?;
                let name = if payload.photo_filename.starts_with("MVIMG_") {
                    payload.photo_filename.clone()
                } else {
                    format!("MVIMG_{}.jpg", payload.stem)
                };
                let disposition = attachment_header(&name);
                return write_response(&mut stream, "200 OK", "image/jpeg", Some(&disposition), &bytes, head_only);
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
  :root {{
    color-scheme: light dark;
    --bg: #f3f5f9;
    --card: #ffffff;
    --border: rgba(15, 23, 42, 0.08);
    --text: #0f172a;
    --muted: #526071;
    --preview-bg: #e7ecf3;
    --sec-bg: #eef2f7;
    --sec-text: #0f172a;
    --tip-bg: #f6f8fb;
    --blue: #007aff;
    --green: #28b446;
    --green-text: #ffffff;
    --shadow: 0 12px 32px rgba(15, 23, 42, 0.08);
  }}
  @media (prefers-color-scheme: dark) {{
    :root {{
      --bg: #0c0e12;
      --card: #171b22;
      --border: rgba(255, 255, 255, 0.08);
      --text: #f5f7fa;
      --muted: #98a2b3;
      --preview-bg: #090b0f;
      --sec-bg: #242a35;
      --sec-text: #f5f7fa;
      --tip-bg: #1e232d;
      --blue: #0a84ff;
      --green: #30d158;
      --green-text: #06170b;
      --shadow: 0 16px 38px rgba(0, 0, 0, 0.45);
    }}
  }}
  * {{ box-sizing: border-box; }}
  body {{
    margin: 0;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", sans-serif;
    background: var(--bg);
    color: var(--text);
    padding: 20px 16px 40px;
    -webkit-font-smoothing: antialiased;
  }}
  .card {{
    max-width: 460px;
    margin: 0 auto;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 22px;
    padding: 20px;
    box-shadow: var(--shadow);
  }}
  h1 {{ font-size: 19px; line-height: 1.3; margin: 0 0 4px; word-break: break-word; }}
  .sub {{ font-size: 13px; color: var(--muted); margin: 0 0 16px; }}
  .preview {{
    width: 100%;
    max-height: 360px;
    object-fit: contain;
    border-radius: 14px;
    background: var(--preview-bg);
    display: block;
    margin-bottom: 16px;
  }}
  .actions {{ display: flex; flex-direction: column; gap: 10px; }}
  .section {{ display: flex; flex-direction: column; gap: 10px; }}
  .btn {{
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    min-height: 48px;
    text-align: center;
    text-decoration: none;
    padding: 12px 16px;
    border-radius: 13px;
    font-weight: 600;
    font-size: 15px;
    line-height: 1.3;
    transition: opacity 0.15s ease, transform 0.12s ease;
  }}
  .btn:active {{ transform: scale(0.985); opacity: 0.9; }}
  .btn-ios {{ background: var(--blue); color: #ffffff; }}
  .btn-android {{ background: var(--green); color: var(--green-text); }}
  .btn-sec {{ background: var(--sec-bg); color: var(--sec-text); font-size: 14px; }}
  .row {{ display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }}
  .tip {{
    background: var(--tip-bg);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 12px 14px;
    font-size: 13px;
    line-height: 1.55;
    color: var(--muted);
  }}
  .tip b {{ color: var(--text); }}
  .tip ol {{ margin: 6px 0 0; padding-left: 18px; }}
  .tip li {{ margin-bottom: 4px; }}
  .platform-ios .section-ios {{ order: 1; }}
  .platform-ios .tip-ios {{ order: 2; }}
  .platform-ios .section-android {{ order: 3; }}
  .platform-ios .tip-android {{ display: none; }}
  .platform-ios .btn-android {{ background: var(--sec-bg); color: var(--sec-text); font-weight: 500; }}
  .platform-android .section-android {{ order: 1; }}
  .platform-android .tip-android {{ order: 2; }}
  .platform-android .section-ios {{ order: 3; }}
  .platform-android .tip-ios {{ display: none; }}
  .platform-android .btn-ios {{ background: var(--sec-bg); color: var(--sec-text); font-weight: 500; }}
  details.advanced {{
    margin-top: 14px;
    border-top: 1px solid var(--border);
    padding-top: 12px;
  }}
  details.advanced summary {{
    cursor: pointer;
    font-size: 13px;
    font-weight: 600;
    color: var(--muted);
    list-style: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }}
  details.advanced summary::-webkit-details-marker {{ display: none; }}
  details.advanced summary::after {{ content: "+"; font-size: 16px; }}
  details.advanced[open] summary::after {{ content: "−"; }}
  .adv-body {{ margin-top: 10px; display: flex; flex-direction: column; gap: 10px; }}
  .adv-note {{ font-size: 12px; line-height: 1.5; color: var(--muted); margin: 0; }}
</style>
</head>
<body>
  <main class="card">
    <h1>{title}</h1>
    <p class="sub">LivePhoto Studio · Wi-Fi Direct Transfer / 局域网无损直传</p>
    <img class="preview" src="photo?preview=1" alt="{title}">

    <div class="actions">
      <div class="section section-ios">
        <a class="btn btn-ios" href="video">Save Live Video (.mov) / 保存高清实况视频</a>
        <div class="row">
          <a class="btn btn-sec" href="photo">Save Cover Photo / 保存封面图</a>
          <a class="btn btn-sec" href="livephoto.zip">Download .pvt.zip / 下载实况包</a>
        </div>
      </div>

      <div class="section section-android">
        <a class="btn btn-android" href="android.jpg">Save Motion Photo (.jpg) to Gallery / 安卓直接保存动态照片</a>
      </div>

      <div class="tip tip-ios">
        <b>iPhone / iPad Quick Steps · iPhone 保存步骤</b>
        <ol>
          <li>Tap <b>Save Live Video (.mov)</b> above → tap <b>Download</b>, then open Downloads in Safari and choose <b>Save Video</b> (or download <b>.pvt.zip</b> to keep the full bundle in Files).<br>
          点击上方 <b>保存高清实况视频</b> → 选择「下载」，在 Safari 下载列表中点分享并「存储视频」（或下载 <b>.pvt.zip</b> 实况包保存到「文件」）。</li>
          <li>For 1-click native Live Photo import without a Mac, see the optional companion app under <b>Advanced</b> below.<br>
          如需无 Mac 一键原生写入相册实况，请展开下方「高级选项」中的可选接收端 App。</li>
        </ol>
      </div>

      <div class="tip tip-android">
        <b>Android · 安卓保存说明</b><br>
        Tap the green button to save a standard XMP Motion Photo directly to your gallery (no app required).<br>
        点击绿色按钮即可直接下载标准动态照片（无需装 App，相册直接播放）。
      </div>
    </div>

    <details class="advanced">
      <summary>Optional: Open in LivePhoto Receiver Companion App (requires Xcode install) / 可选：接收端 App（需 Xcode 安装）</summary>
      <div class="adv-body">
        <p class="adv-note">
          Only use this if you have compiled and installed the optional LivePhoto Receiver iOS companion app via Xcode. Without it installed, Safari will report an invalid address.<br>
          仅在您已通过 Xcode 安装可选的 LivePhoto Receiver 接收端 App 时点击；未安装时 Safari 会提示地址无效。
        </p>
        <a class="btn btn-sec" href="{app_link}">Open in LivePhoto Receiver / 用接收端 App 打开</a>
      </div>
    </details>
  </main>
  <script>
    (function () {{
      const isIOS = /iPhone|iPad|iPod/i.test(navigator.userAgent);
      const isAndroid = /Android/i.test(navigator.userAgent);
      if (isIOS) {{
        document.body.classList.add('platform-ios');
      }} else if (isAndroid) {{
        document.body.classList.add('platform-android');
      }}
    }})();
  </script>
</body>
</html>"#
    )
}

fn render_android_mobile_page(payload: &SharedPayload) -> String {
    let title = escape_html(&payload.title);
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>{title} — Android Motion Photo</title>
<style>
  :root {{ color-scheme: light dark; --bg:#f3f5f9; --card:#fff; --text:#0f172a; --muted:#526071; --border:rgba(15,23,42,.08); --green:#28b446; }}
  @media (prefers-color-scheme: dark) {{
    :root {{ --bg:#0c0e12; --card:#171b22; --text:#f5f7fa; --muted:#98a2b3; --border:rgba(255,255,255,.08); --green:#30d158; }}
  }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif; background:var(--bg); color:var(--text); padding:20px 16px 36px; }}
  .card {{ max-width:440px; margin:0 auto; background:var(--card); border:1px solid var(--border); border-radius:22px; padding:22px 20px; }}
  h1 {{ margin:0 0 4px; font-size:18px; word-break:break-word; }}
  .sub {{ margin:0 0 16px; font-size:13px; color:var(--muted); }}
  .preview {{ width:100%; max-height:360px; object-fit:contain; border-radius:14px; background:#090b0f; display:block; margin-bottom:16px; }}
  .btn {{ display:block; width:100%; text-align:center; text-decoration:none; padding:14px 16px; border-radius:14px; font-weight:600; font-size:15px; background:var(--green); color:#05210c; }}
  .note {{ margin:14px 0 0; font-size:12.5px; line-height:1.55; color:var(--muted); }}
</style>
</head>
<body>
  <main class="card">
    <h1>{title}</h1>
    <p class="sub">Android Motion Photo (GCamera XMP + MP4) · 安卓动态照片</p>
    <img class="preview" src="photo?preview=1" alt="{title}">
    <a class="btn" href="android.jpg">Save Android Motion Photo (.jpg) / 保存安卓动态照片</a>
    <p class="note">
      Tap the green button to save the Motion Photo directly to your Android phone. Open it in Gallery or Google Photos to play the motion.<br><br>
      点上方绿色按钮直接保存至安卓手机，在系统相册或 Google Photos 中打开即可播放动态效果（无需安装任何 App）。
    </p>
  </main>
</body>
</html>"#
    )
}

struct SharedUpload {
    token: String,
    dest_dir: PathBuf,
    files: Arc<Mutex<Vec<UploadedFileItem>>>,
    done: Arc<AtomicBool>,
}

/// Active local-network HTTP server receiving videos or Live Photo halves from a phone.
pub struct UploadSession {
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    files: Arc<Mutex<Vec<UploadedFileItem>>>,
    done: Arc<AtomicBool>,
    url: String,
}

impl UploadSession {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn status(&self) -> PhoneUploadStatus {
        let files = self
            .files
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        PhoneUploadStatus {
            active: self.active.load(Ordering::Relaxed),
            url: self.url.clone(),
            done: self.done.load(Ordering::Relaxed),
            files,
        }
    }
}

impl Drop for UploadSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts a temporary LAN HTTP server on a random port accepting uploads from phones on the same Wi-Fi.
pub fn start_upload(dest_dir: PathBuf) -> Result<(UploadSession, PhoneUploadInfo), CommandError> {
    let host = detect_lan_ipv4()
        .ok_or_else(|| CommandError::new("transfer_no_network", "No local Wi-Fi/LAN IPv4 address"))?;
    start_upload_on_host(&host, dest_dir)
}

fn start_upload_on_host(
    host: &str,
    dest_dir: PathBuf,
) -> Result<(UploadSession, PhoneUploadInfo), CommandError> {
    fs::create_dir_all(&dest_dir).map_err(CommandError::storage)?;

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
    let url = format!("http://{host}:{port}/{token}/");
    let files = Arc::new(Mutex::new(Vec::new()));
    let done = Arc::new(AtomicBool::new(false));
    let payload = Arc::new(SharedUpload {
        token,
        dest_dir: dest_dir.clone(),
        files: Arc::clone(&files),
        done: Arc::clone(&done),
    });

    let stop = Arc::new(AtomicBool::new(false));
    let active = Arc::new(AtomicBool::new(true));
    let in_flight = Arc::new(AtomicUsize::new(0));

    let stop_bg = Arc::clone(&stop);
    let active_bg = Arc::clone(&active);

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
                    let in_flight = Arc::clone(&in_flight);
                    in_flight.fetch_add(1, Ordering::Relaxed);
                    thread::spawn(move || {
                        let _ = handle_upload_connection(stream, &payload);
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

    let info = PhoneUploadInfo {
        url: url.clone(),
        host: host.to_string(),
        port,
        expires_in_sec: SESSION_TTL_SECS,
        dest_dir: dest_dir.to_string_lossy().into_owned(),
    };
    let session = UploadSession {
        stop,
        active,
        files,
        done,
        url,
    };
    Ok((session, info))
}

fn handle_upload_connection(
    mut stream: TcpStream,
    payload: &SharedUpload,
) -> std::io::Result<()> {
    // Accepted sockets inherit nonblocking mode from the nonblocking TcpListener on Windows/BSD.
    // Always restore blocking mode before reading Wi-Fi upload headers/body!
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(120)))?;
    stream.set_write_timeout(Some(Duration::from_secs(60)))?;

    let mut header_buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = header_buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if header_buf.len() >= MAX_UPLOAD_HEADER_BYTES {
            return write_response(
                &mut stream,
                "431 Request Header Fields Too Large",
                "text/plain",
                None,
                b"Headers Too Large",
                false,
            );
        }
        match stream.read(&mut tmp) {
            Ok(0) => return Ok(()),
            Ok(n) => header_buf.extend_from_slice(&tmp[..n]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    };

    let header_text = String::from_utf8_lossy(&header_buf[..header_end]);
    let mut lines = header_text.split("\r\n");
    let req_line = lines.next().unwrap_or_default();
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("");
    let (path, _) = raw_target.split_once('?').unwrap_or((raw_target, ""));

    let prefix = format!("/{}", payload.token);
    let Some(rest) = path.strip_prefix(&prefix) else {
        return write_response(
            &mut stream,
            "404 Not Found",
            "text/plain",
            None,
            b"Not Found",
            method == "HEAD",
        );
    };

    match (rest, method) {
        ("", "GET" | "HEAD") => {
            let loc = format!("/{}/", payload.token);
            let header = format!(
                "HTTP/1.1 302 Found\r\nLocation: {loc}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(header.as_bytes())?;
            stream.flush()
        }
        ("/", "GET" | "HEAD") => {
            let html = render_upload_page();
            write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                None,
                html.as_bytes(),
                method == "HEAD",
            )
        }
        ("/upload", "POST") => {
            let mut content_length: Option<u64> = None;
            let mut is_chunked = false;
            let mut raw_filename: Option<String> = None;
            let mut expect_continue = false;
            for line in lines {
                let Some((k, v)) = line.split_once(':') else { continue };
                let key = k.trim();
                let val = v.trim();
                if key.eq_ignore_ascii_case("content-length") {
                    content_length = val.parse::<u64>().ok();
                } else if key.eq_ignore_ascii_case("transfer-encoding")
                    && val.to_ascii_lowercase().contains("chunked")
                {
                    is_chunked = true;
                } else if key.eq_ignore_ascii_case("x-filename") {
                    raw_filename = Some(val.to_string());
                } else if key.eq_ignore_ascii_case("expect")
                    && val.eq_ignore_ascii_case("100-continue")
                {
                    expect_continue = true;
                }
            }

            if !is_chunked {
                let Some(total_len) = content_length else {
                    return write_response(
                        &mut stream,
                        "411 Length Required",
                        "application/json; charset=utf-8",
                        None,
                        br#"{"error":"content_length_required"}"#,
                        false,
                    );
                };
                if total_len == 0 {
                    return write_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json; charset=utf-8",
                        None,
                        br#"{"error":"empty_upload"}"#,
                        false,
                    );
                }
                if total_len > MAX_UPLOAD_BODY_BYTES {
                    return write_response(
                        &mut stream,
                        "413 Payload Too Large",
                        "application/json; charset=utf-8",
                        None,
                        br#"{"error":"file_too_large"}"#,
                        false,
                    );
                }
            }

            if expect_continue {
                stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
                stream.flush()?;
            }

            let safe_name = sanitize_upload_filename(raw_filename.as_deref().unwrap_or("upload.bin"));
            let initial_body = &header_buf[header_end + 4..];
            let part_path = payload
                .dest_dir
                .join(format!(".uploading-{}.part", Uuid::new_v4()));

            let written_bytes = if is_chunked {
                stream_chunked_upload_to_file(&mut stream, initial_body, &part_path)
            } else {
                let total_len = content_length.unwrap_or(0);
                stream_upload_to_file(&mut stream, initial_body, total_len, &part_path)
                    .map(|()| total_len)
            };

            let total_len = match written_bytes {
                Ok(n) if n > 0 => n,
                Ok(_) => {
                    let _ = fs::remove_file(&part_path);
                    return write_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json; charset=utf-8",
                        None,
                        br#"{"error":"empty_upload"}"#,
                        false,
                    );
                }
                Err(err) => {
                    let _ = fs::remove_file(&part_path);
                    if err.kind() == std::io::ErrorKind::InvalidData {
                        return write_response(
                            &mut stream,
                            "413 Payload Too Large",
                            "application/json; charset=utf-8",
                            None,
                            br#"{"error":"file_too_large"}"#,
                            false,
                        );
                    }
                    if err.kind() == std::io::ErrorKind::UnexpectedEof {
                        return write_response(
                            &mut stream,
                            "400 Bad Request",
                            "application/json; charset=utf-8",
                            None,
                            br#"{"error":"incomplete_upload"}"#,
                            false,
                        );
                    }
                    return Err(err);
                }
            };

            let item = {
                let mut guard = payload
                    .files
                    .lock()
                    .map_err(|_| std::io::Error::other("upload state lock poisoned"))?;
                let (final_name, final_path) = next_collision_safe_path(&payload.dest_dir, &safe_name);
                if let Err(err) = fs::rename(&part_path, &final_path) {
                    let _ = fs::remove_file(&part_path);
                    return Err(err);
                }
                let kind = classify_upload_kind(&final_name).to_string();
                let is_android_motion_photo = if kind == "image" && total_len <= 128 * 1024 * 1024 {
                    fs::read(&final_path)
                        .ok()
                        .is_some_and(|bytes| livephoto_core::extract_android_motion_photo(&bytes).is_ok())
                } else {
                    false
                };
                let item = UploadedFileItem {
                    name: final_name,
                    path: final_path.to_string_lossy().into_owned(),
                    size_bytes: total_len,
                    kind,
                    is_android_motion_photo,
                };
                guard.push(item.clone());
                item
            };

            let body = serde_json::to_vec(&item).unwrap_or_default();
            write_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                None,
                &body,
                false,
            )
        }
        ("/done", "POST") => {
            payload.done.store(true, Ordering::Relaxed);
            write_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                None,
                br#"{"ok":true}"#,
                false,
            )
        }
        ("" | "/" | "/upload" | "/done", _) => write_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            None,
            b"Method Not Allowed",
            method == "HEAD",
        ),
        _ => write_response(
            &mut stream,
            "404 Not Found",
            "text/plain",
            None,
            b"Not Found",
            method == "HEAD",
        ),
    }
}

fn stream_upload_to_file(
    stream: &mut TcpStream,
    initial_body: &[u8],
    total_len: u64,
    part_path: &Path,
) -> std::io::Result<()> {
    let mut file = File::create(part_path)?;
    let mut remaining = total_len;

    if !initial_body.is_empty() && remaining > 0 {
        let take = remaining.min(initial_body.len() as u64) as usize;
        file.write_all(&initial_body[..take])?;
        remaining -= take as u64;
    }

    let mut chunk = vec![0u8; UPLOAD_CHUNK_BYTES];
    while remaining > 0 {
        let to_read = remaining.min(chunk.len() as u64) as usize;
        let n = match stream.read(&mut chunk[..to_read]) {
            Ok(n) => n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "client closed connection before upload completed",
            ));
        }
        file.write_all(&chunk[..n])?;
        remaining -= n as u64;
    }

    file.flush()
}

fn stream_chunked_upload_to_file(
    stream: &mut TcpStream,
    initial_body: &[u8],
    part_path: &Path,
) -> std::io::Result<u64> {
    let mut file = File::create(part_path)?;
    let mut buf = initial_body.to_vec();
    let mut tmp = vec![0u8; UPLOAD_CHUNK_BYTES];
    let mut total_written: u64 = 0;

    loop {
        let line_end = loop {
            if let Some(pos) = buf.windows(2).position(|w| w == b"\r\n") {
                break pos;
            }
            if buf.len() > 4096 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "malformed chunk size header",
                ));
            }
            let n = match stream.read(&mut tmp) {
                Ok(n) => n,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            };
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "client closed connection mid-chunk header",
                ));
            }
            buf.extend_from_slice(&tmp[..n]);
        };

        let size_line = String::from_utf8_lossy(&buf[..line_end]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(size_hex, 16).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "invalid chunk length")
        })?;
        buf.drain(..line_end + 2);

        if chunk_len == 0 {
            break;
        }
        if total_written.saturating_add(chunk_len as u64) > MAX_UPLOAD_BODY_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "chunked upload exceeds size limit",
            ));
        }

        let mut remaining = chunk_len;
        if !buf.is_empty() {
            let take = remaining.min(buf.len());
            file.write_all(&buf[..take])?;
            buf.drain(..take);
            remaining -= take;
            total_written += take as u64;
        }
        while remaining > 0 {
            let to_read = remaining.min(tmp.len());
            let n = match stream.read(&mut tmp[..to_read]) {
                Ok(n) => n,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            };
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "client closed connection mid-chunk data",
                ));
            }
            file.write_all(&tmp[..n])?;
            remaining -= n;
            total_written += n as u64;
        }

        // Consume trailing CRLF after chunk payload
        while buf.len() < 2 {
            let n = match stream.read(&mut tmp) {
                Ok(n) => n,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            };
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "client closed connection before chunk terminator",
                ));
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        buf.drain(..2);
    }

    file.flush()?;
    Ok(total_written)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn url_decode_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn sanitize_upload_filename(raw: &str) -> String {
    let decoded = url_decode_component(raw);
    let basename = decoded.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = basename
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        return "upload.bin".to_string();
    }
    if trimmed.chars().count() <= 120 {
        return trimmed.to_string();
    }
    let path = Path::new(trimmed);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(trimmed);
    if !ext.is_empty() && ext.chars().count() <= 16 {
        let keep = 120usize.saturating_sub(ext.chars().count() + 1).max(1);
        let short_stem: String = stem.chars().take(keep).collect();
        format!("{short_stem}.{ext}")
    } else {
        trimmed.chars().take(120).collect()
    }
}

fn next_collision_safe_path(dir: &Path, filename: &str) -> (String, PathBuf) {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return (filename.to_string(), candidate);
    }
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(filename);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty());

    let mut suffix = 2u32;
    loop {
        let name = match ext {
            Some(e) => format!("{stem}_{suffix}.{e}"),
            None => format!("{stem}_{suffix}"),
        };
        let candidate = dir.join(&name);
        if !candidate.exists() {
            return (name, candidate);
        }
        suffix += 1;
    }
}

fn classify_upload_kind(filename: &str) -> &'static str {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("mov" | "mp4" | "m4v") => "video",
        Some("heic" | "heif" | "jpg" | "jpeg") => "image",
        _ => "other",
    }
}

fn render_upload_page() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>Send to Computer — LivePhoto Studio</title>
<style>
  :root {
    color-scheme: light dark;
    --bg: #f3f5f9;
    --card: #ffffff;
    --border: rgba(15, 23, 42, 0.08);
    --text: #0f172a;
    --muted: #526071;
    --panel: #f6f8fb;
    --blue: #007aff;
    --green: #28b446;
    --red: #d93025;
    --shadow: 0 12px 32px rgba(15, 23, 42, 0.08);
  }
  @media (prefers-color-scheme: dark) {
    :root {
      --bg: #0c0e12;
      --card: #171b22;
      --border: rgba(255, 255, 255, 0.08);
      --text: #f5f7fa;
      --muted: #98a2b3;
      --panel: #1f242e;
      --blue: #0a84ff;
      --green: #30d158;
      --red: #ff453a;
      --shadow: 0 16px 38px rgba(0, 0, 0, 0.45);
    }
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", sans-serif;
    background: var(--bg);
    color: var(--text);
    padding: 20px 16px 40px;
    -webkit-font-smoothing: antialiased;
  }
  .card {
    max-width: 460px;
    margin: 0 auto;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 22px;
    padding: 22px 20px;
    box-shadow: var(--shadow);
  }
  h1 { font-size: 20px; margin: 0 0 6px; }
  .sub { font-size: 13px; color: var(--muted); margin: 0 0 18px; line-height: 1.5; }
  .picker {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    width: 100%;
    min-height: 112px;
    padding: 18px;
    border-radius: 16px;
    background: var(--blue);
    color: #ffffff;
    font-weight: 600;
    font-size: 16px;
    text-align: center;
    cursor: pointer;
    user-select: none;
  }
  .picker small { font-weight: 400; font-size: 12px; opacity: 0.9; }
  .picker input { display: none; }
  .progress-wrap {
    display: none;
    margin-top: 16px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 12px 14px;
  }
  .progress-wrap.visible { display: block; }
  .status-text { font-size: 13px; font-weight: 600; margin-bottom: 8px; }
  .bar-track {
    width: 100%;
    height: 8px;
    border-radius: 999px;
    background: var(--border);
    overflow: hidden;
  }
  .bar-fill {
    height: 100%;
    width: 0%;
    background: var(--blue);
    border-radius: 999px;
    transition: width 0.25s ease;
  }
  .list { list-style: none; padding: 0; margin: 14px 0 0; display: flex; flex-direction: column; gap: 8px; }
  .item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 10px 12px;
    font-size: 13px;
  }
  .item-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .item-state { flex-shrink: 0; font-size: 12px; font-weight: 600; color: var(--muted); }
  .item-state.ok { color: var(--green); }
  .item-state.err { color: var(--red); }
</style>
</head>
<body>
  <main class="card">
    <h1>Send to Computer / 发送到电脑</h1>
    <p class="sub">
      Select one or more videos or Live Photo files (.mov, .mp4, .heic, .jpg) to upload directly over local Wi-Fi at original quality.<br>
      从相册选择一个或多个视频或实况照片文件，局域网原画质直传至电脑。
    </p>
    <label class="picker">
      <span>Choose Videos or Photos / 选择视频或照片</span>
      <small>Supports 4K MOV / MP4 / Android Motion Photo (.jpg)</small>
      <input id="picker" type="file" accept="video/*,image/*,.mov,.mp4,.heic,.jpg" multiple>
    </label>
    <div style="margin-top:12px;padding:12px 14px;border-radius:14px;background:var(--panel);border:1px solid var(--border);font-size:12.5px;line-height:1.5;color:var(--muted);">
      <strong style="color:var(--text);">iPhone / iPad Tip · 苹果设备提示：</strong><br>
      Safari 会剥离实况照片里的视频，在网页里请直接选 <b>视频（MOV / MP4）</b>。<br>
      如需发送完整 <b>实况照片（.HEIC + .MOV）</b> 到电脑，请点下方按钮用本机 App 发送：<br>
      <a id="appUploadLink" href="" style="display:block;margin-top:10px;padding:10px 12px;border-radius:10px;background:var(--blue);color:#fff;text-decoration:none;text-align:center;font-weight:600;">在 LivePhoto Studio iOS/iPadOS App 中打开上传 / Open in App</a>
    </div>
    <div id="progressWrap" class="progress-wrap">
      <div id="statusText" class="status-text">Ready / 就绪</div>
      <div class="bar-track"><div id="barFill" class="bar-fill"></div></div>
    </div>
    <ul id="fileList" class="list"></ul>
  </main>
  <script>
    const picker = document.getElementById('picker');
    const progressWrap = document.getElementById('progressWrap');
    const statusText = document.getElementById('statusText');
    const barFill = document.getElementById('barFill');
    const fileList = document.getElementById('fileList');
    const appUploadLink = document.getElementById('appUploadLink');
    if (appUploadLink) {
      appUploadLink.href = 'livephotostudio://upload?url=' + encodeURIComponent(window.location.href);
    }

    function fmtBytes(n) {
      if (n < 1024) return n + ' B';
      if (n < 1024 * 1024) return (n / 1024).toFixed(1) + ' KB';
      if (n < 1024 * 1024 * 1024) return (n / (1024 * 1024)).toFixed(1) + ' MB';
      return (n / (1024 * 1024 * 1024)).toFixed(2) + ' GB';
    }

    picker.addEventListener('change', async () => {
      const files = Array.from(picker.files || []);
      if (!files.length) return;
      progressWrap.classList.add('visible');
      let done = 0;
      let failed = 0;

      for (let i = 0; i < files.length; i++) {
        const file = files[i];
        const li = document.createElement('li');
        li.className = 'item';
        const nameEl = document.createElement('span');
        nameEl.className = 'item-name';
        nameEl.textContent = file.name + ' (' + fmtBytes(file.size) + ')';
        const stateEl = document.createElement('span');
        stateEl.className = 'item-state';
        stateEl.textContent = 'Uploading… / 上传中…';
        li.appendChild(nameEl);
        li.appendChild(stateEl);
        fileList.prepend(li);

        statusText.textContent = `Uploading ${i + 1}/${files.length}: ${file.name}…`;
        barFill.style.width = Math.max(8, Math.round((i / files.length) * 100)) + '%';

        try {
          const res = await fetch('upload', {
            method: 'POST',
            headers: { 'X-Filename': encodeURIComponent(file.name) },
            body: file
          });
          if (!res.ok) throw new Error('HTTP ' + res.status);
          done++;
          stateEl.textContent = 'Sent ✓ / 已发送';
          stateEl.className = 'item-state ok';
        } catch (err) {
          failed++;
          stateEl.textContent = 'Failed / 失败';
          stateEl.className = 'item-state err';
        }
        barFill.style.width = Math.round(((i + 1) / files.length) * 100) + '%';
      }

      if (done > 0) {
        try { await fetch('done', { method: 'POST' }); } catch (_) {}
      }
      statusText.textContent = failed === 0
        ? `Uploaded ${done} file(s) ✓ / 已成功上传 ${done} 个文件`
        : `Uploaded ${done}, failed ${failed} / 成功 ${done}，失败 ${failed}`;
      picker.value = '';
    });
  </script>
</body>
</html>"#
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

fn copy_pair_collision_safe(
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

/// Pushes an already-built Android Motion Photo (`MVIMG_*.jpg`) directly to a USB-connected
/// Android device via `adb push` into `/sdcard/DCIM/Camera/` and refreshes MediaStore.
pub fn push_android_file_adb(motion_jpg_path: &str) -> Result<AndroidPushResult, CommandError> {
    let local = Path::new(motion_jpg_path);
    if !local.is_file() {
        return Err(CommandError::new("file_missing", motion_jpg_path));
    }
    let file_size_bytes = fs::metadata(local).map(|m| m.len() as usize).unwrap_or(0);
    let adb = find_adb();
    let devices_out = hidden_command(&adb).arg("devices").output().map_err(|e| {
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

    let raw_name = file_name_or(local, "MVIMG_LivePhoto.jpg");
    let safe_name: String = raw_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let remote_path = format!("/sdcard/DCIM/Camera/{safe_name}");
    let push_out = hidden_command(&adb)
        .arg("push")
        .arg(local)
        .arg(&remote_path)
        .output()
        .map_err(|e| CommandError::new("transfer_failed", e.to_string()))?;
    if !push_out.status.success() {
        return Err(CommandError::new(
            "transfer_failed",
            String::from_utf8_lossy(&push_out.stderr).trim(),
        ));
    }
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
        file_size_bytes,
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

    fn http_post(port: u16, path: &str, filename: &str, body: &[u8]) -> (String, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let header = format!(
            "POST {path} HTTP/1.1\r\n\
             Host: 127.0.0.1\r\n\
             X-Filename: {filename}\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n",
            body.len()
        );
        if body.len() <= 1024 {
            let mut combined = Vec::with_capacity(header.len() + body.len());
            combined.extend_from_slice(header.as_bytes());
            combined.extend_from_slice(body);
            stream.write_all(&combined).unwrap();
        } else {
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        }
        stream.flush().unwrap();
        let mut raw = Vec::new();
        if let Err(err) = stream.read_to_end(&mut raw) {
            // Windows Winsock may send RST if the server closes after an early 404 before reading body.
            assert!(
                err.kind() == std::io::ErrorKind::ConnectionReset && !raw.is_empty(),
                "unexpected read error: {err}"
            );
        }
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP header separator");
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let resp_body = raw[split + 4..].to_vec();
        (head, resp_body)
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

    #[test]
    fn mobile_download_page_keeps_custom_scheme_inside_details_only() {
        let dir = std::env::temp_dir().join(format!("lp-mobile-page-{}", Uuid::new_v4()));
        let pvt = dir.join("clip.pvt");
        fs::create_dir_all(&pvt).unwrap();
        let img = dir.join("clip.jpg");
        let mov = dir.join("clip.mov");
        fs::write(&img, b"\xFF\xD8\xFF\xD9").unwrap();
        fs::write(&mov, b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom").unwrap();

        let (session, info) = start_transfer_on_host(
            "127.0.0.1",
            img.to_str().unwrap(),
            mov.to_str().unwrap(),
            pvt.to_str().unwrap(),
            Some("Sunset Clip".into()),
            1.0,
        )
        .unwrap();

        let token = info.url.trim_end_matches('/').rsplit('/').next().unwrap();
        let (head, body) = http_get(info.port, &format!("/{token}/"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");

        let html = String::from_utf8(body).unwrap();
        let details_start = html.find("<details").expect("<details> section present");
        let details_end = html[details_start..]
            .find("</details>")
            .map(|off| details_start + off + "</details>".len())
            .expect("</details> closing tag present");

        let before_details = &html[..details_start];
        let inside_details = &html[details_start..details_end];
        let after_details = &html[details_end..];

        assert!(
            !before_details.contains("livephotostudio://"),
            "custom scheme must never appear before <details>"
        );
        assert!(
            !after_details.contains("livephotostudio://"),
            "custom scheme must never appear after </details>"
        );
        assert!(
            inside_details.contains("livephotostudio://import?manifest="),
            "optional companion link should live inside <details>"
        );
        assert!(html.contains(r#"href="video""#));
        assert!(html.contains(r#"href="photo""#));
        assert!(html.contains(r#"href="livephoto.zip""#));
        assert!(html.contains(r#"href="android.jpg""#));
        assert!(html.contains("isIOS") && html.contains("isAndroid"));

        session.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn phone_upload_server_streams_files_classifies_avoids_collisions_and_rejects_bad_token() {
        let dest = std::env::temp_dir().join(format!("lp-upload-{}", Uuid::new_v4()));
        let (session, info) = start_upload_on_host("127.0.0.1", dest.clone()).unwrap();
        let token = info.url.trim_end_matches('/').rsplit('/').next().unwrap();

        // GET /{token} redirects to /{token}/
        let (head, _) = http_get(info.port, &format!("/{token}"));
        assert!(head.starts_with("HTTP/1.1 302 Found"), "{head}");
        assert!(head.contains(&format!("Location: /{token}/")), "{head}");

        // GET /{token}/ serves upload HTML page
        let (head, body) = http_get(info.port, &format!("/{token}/"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        let html = String::from_utf8(body).unwrap();
        assert!(html.contains("type=\"file\""));
        assert!(html.contains("fetch('upload'"));

        // Wrong token gets 404 on both GET and POST
        let (head, _) = http_get(info.port, "/badtoken/");
        assert!(head.starts_with("HTTP/1.1 404 Not Found"), "{head}");
        let (head, _) = http_post(info.port, "/badtoken/upload", "clip.mov", b"DATA");
        assert!(head.starts_with("HTTP/1.1 404 Not Found"), "{head}");

        // Upload multi-chunk video (> 64 KB) to exercise streaming loop
        let video_bytes: Vec<u8> = (0..(UPLOAD_CHUNK_BYTES * 2 + 1234))
            .map(|i| (i % 251) as u8)
            .collect();
        let (head, resp) = http_post(info.port, &format!("/{token}/upload"), "IMG_0001.MOV", &video_bytes);
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
        assert_eq!(json["name"], "IMG_0001.MOV");
        assert_eq!(json["kind"], "video");
        assert_eq!(json["size_bytes"], video_bytes.len() as u64);

        // Upload cover image (.heic)
        let image_bytes = b"FAKE-HEIC-HEADER-BYTES-1234567890".to_vec();
        let (head, resp) = http_post(info.port, &format!("/{token}/upload"), "IMG_0001.HEIC", &image_bytes);
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
        assert_eq!(json["name"], "IMG_0001.HEIC");
        assert_eq!(json["kind"], "image");

        // Collision-safe upload with duplicate name + path traversal attempt
        let video_bytes_2 = b"SECOND-CLIP-DATA".to_vec();
        let (head, resp) = http_post(
            info.port,
            &format!("/{token}/upload"),
            "..%2F..%2FIMG_0001.MOV",
            &video_bytes_2,
        );
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
        assert_eq!(json["name"], "IMG_0001_2.MOV");
        assert_eq!(json["kind"], "video");

        // Verify exact bytes on disk and status list
        let status = session.status();
        assert!(status.active);
        assert!(!status.done);
        assert_eq!(status.files.len(), 3);
        assert_eq!(status.files[0].name, "IMG_0001.MOV");
        assert_eq!(status.files[0].kind, "video");
        assert_eq!(status.files[0].size_bytes, video_bytes.len() as u64);
        assert_eq!(fs::read(&status.files[0].path).unwrap(), video_bytes);

        assert_eq!(status.files[1].name, "IMG_0001.HEIC");
        assert_eq!(status.files[1].kind, "image");
        assert_eq!(fs::read(&status.files[1].path).unwrap(), image_bytes);

        assert_eq!(status.files[2].name, "IMG_0001_2.MOV");
        assert_eq!(status.files[2].kind, "video");
        assert_eq!(fs::read(&status.files[2].path).unwrap(), video_bytes_2);
        assert!(Path::new(&status.files[2].path).starts_with(&dest));

        // POST /{token}/done marks the upload batch as finished
        let (head, _) = http_post(info.port, &format!("/{token}/done"), "", b"");
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        assert!(session.status().done);

        session.stop();
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn android_file_transfer_serves_prebuilt_motion_photo() {
        let dir = std::env::temp_dir().join(format!("lp-and-file-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let jpg_bytes = b"\xFF\xD8\xFF\xE0\x00\x06JFIF\xFF\xD9";
        let mp4_bytes = b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom";
        let motion = build_android_motion_photo(jpg_bytes, mp4_bytes, 1.25).unwrap();
        let motion_path = dir.join("MVIMG_test.jpg");
        fs::write(&motion_path, &motion).unwrap();

        let (session, info) = start_android_file_transfer_on_host(
            "127.0.0.1",
            motion_path.to_str().unwrap(),
            Some("My Live Photo".into()),
        )
        .unwrap();
        let token = info.url.trim_end_matches('/').rsplit('/').next().unwrap();

        let (head, body) = http_get(info.port, &format!("/{token}/"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        let html = String::from_utf8(body).unwrap();
        assert!(html.contains("href=\"android.jpg\""));
        assert!(html.contains("My Live Photo"));

        let (head, body) = http_get(info.port, &format!("/{token}/android.jpg"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        assert_eq!(body, motion);
        assert_eq!(session.status().downloads, 1);

        session.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_pair_collision_safe_preserves_matching_stems_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("lp-icloud-{}", Uuid::new_v4()));
        let src = dir.join("src");
        let dst = dir.join("icloud");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let img = src.join("clip.heic");
        let mov = src.join("clip.mov");
        fs::write(&img, b"IMG-V1").unwrap();
        fs::write(&mov, b"MOV-V1").unwrap();

        let res1 = copy_pair_collision_safe(&img, &mov, &dst).unwrap();
        assert_eq!(res1.dest_dir, dst.to_string_lossy());
        assert_eq!(fs::read(dst.join("clip.heic")).unwrap(), b"IMG-V1");
        assert_eq!(fs::read(dst.join("clip.mov")).unwrap(), b"MOV-V1");

        // Update source and copy again: must not overwrite clip.heic / clip.mov
        fs::write(&img, b"IMG-V2").unwrap();
        fs::write(&mov, b"MOV-V2").unwrap();
        copy_pair_collision_safe(&img, &mov, &dst).unwrap();
        assert_eq!(fs::read(dst.join("clip.heic")).unwrap(), b"IMG-V1");
        assert_eq!(fs::read(dst.join("clip.mov")).unwrap(), b"MOV-V1");
        assert_eq!(fs::read(dst.join("clip_2.heic")).unwrap(), b"IMG-V2");
        assert_eq!(fs::read(dst.join("clip_2.mov")).unwrap(), b"MOV-V2");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn slow_wifi_upload_and_chunked_upload_succeed_on_blocking_accepted_socket() {
        let dest = std::env::temp_dir().join(format!("lp-slow-upload-{}", Uuid::new_v4()));
        let (session, info) = start_upload_on_host("127.0.0.1", dest.clone()).unwrap();
        let token = info.url.trim_end_matches('/').rsplit('/').next().unwrap();

        // 1. Simulate real Wi-Fi latency: connect, pause before sending headers, pause between body chunks.
        let mut s = TcpStream::connect(("127.0.0.1", info.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        thread::sleep(Duration::from_millis(60));
        let part1 = b"HELLO-SLOW-";
        let part2 = b"WIFI-UPLOAD-DATA";
        let total = part1.len() + part2.len();
        let req = format!(
            "POST /{token}/upload HTTP/1.1\r\nHost: localhost\r\nX-Filename: slow_clip.mov\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
        );
        s.write_all(req.as_bytes()).unwrap();
        s.flush().unwrap();
        thread::sleep(Duration::from_millis(40));
        s.write_all(part1).unwrap();
        s.flush().unwrap();
        thread::sleep(Duration::from_millis(40));
        s.write_all(part2).unwrap();
        s.flush().unwrap();

        let mut resp = Vec::new();
        s.read_to_end(&mut resp).unwrap();
        let resp_str = String::from_utf8_lossy(&resp);
        assert!(resp_str.starts_with("HTTP/1.1 200 OK"), "slow upload failed: {resp_str:?}");

        // 2. Simulate Transfer-Encoding: chunked upload (sent by some mobile browsers / URLSession).
        let mut s2 = TcpStream::connect(("127.0.0.1", info.port)).unwrap();
        s2.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let chunked_req = format!(
            "POST /{token}/upload HTTP/1.1\r\nHost: localhost\r\nX-Filename: chunked.jpg\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nHELLO\r\n6\r\n_WORLD\r\n0\r\n\r\n"
        );
        s2.write_all(chunked_req.as_bytes()).unwrap();
        s2.flush().unwrap();
        let mut resp2 = Vec::new();
        s2.read_to_end(&mut resp2).unwrap();
        let resp2_str = String::from_utf8_lossy(&resp2);
        assert!(resp2_str.starts_with("HTTP/1.1 200 OK"), "chunked upload failed: {resp2_str:?}");

        let status = session.status();
        assert_eq!(status.files.len(), 2);
        assert_eq!(fs::read(&status.files[0].path).unwrap(), b"HELLO-SLOW-WIFI-UPLOAD-DATA");
        assert_eq!(fs::read(&status.files[1].path).unwrap(), b"HELLO_WORLD");

        session.stop();
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn upload_distinguishes_plain_ipad_jpeg_from_android_motion_photo() {
        let dest = std::env::temp_dir().join(format!("lp-ipad-jpg-{}", Uuid::new_v4()));
        let (session, info) = start_upload_on_host("127.0.0.1", dest.clone()).unwrap();
        let token = info.url.trim_end_matches('/').rsplit('/').next().unwrap();

        let plain_jpg = b"\xFF\xD8\xFF\xE0\x00\x06JFIF\xFF\xD9";
        let mp4_bytes = b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom";
        let android_motion = build_android_motion_photo(plain_jpg, mp4_bytes, 1.0).unwrap();

        let (h1, _) = http_post(info.port, &format!("/{token}/upload"), "IMG_IPAD.JPG", plain_jpg);
        assert!(h1.starts_with("HTTP/1.1 200 OK"), "{h1}");
        let (h2, _) = http_post(info.port, &format!("/{token}/upload"), "MVIMG_ANDROID.jpg", &android_motion);
        assert!(h2.starts_with("HTTP/1.1 200 OK"), "{h2}");

        let status = session.status();
        assert_eq!(status.files.len(), 2);
        assert!(!status.files[0].is_android_motion_photo, "plain iPad JPEG must not be flagged as Android Motion Photo");
        assert!(status.files[1].is_android_motion_photo, "real Android Motion Photo must be detected");

        session.stop();
        let _ = fs::remove_dir_all(&dest);
    }
}
