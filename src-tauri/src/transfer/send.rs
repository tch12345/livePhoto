use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use super::pages::{render_android_mobile_page, render_mobile_page};
use super::server::{attachment_header, lan_host, write_response, Server, MAX_HEADER_BYTES, SESSION_TTL_SECS};
use super::{build_android_motion_photo_bytes, file_name_or, PhoneTransferInfo, PhoneTransferStatus};
use crate::error::CommandError;

/// One export and how the phone sees it.
#[derive(Default)]
pub(super) struct SharedPayload {
    pub(super) token: String,
    pub(super) title: String,
    pub(super) stem: String,
    pub(super) photo_filename: String,
    pub(super) video_filename: String,
    pub(super) photo_mime: &'static str,
    pub(super) photo_path: PathBuf,
    pub(super) video_path: PathBuf,
    pub(super) pvt_path: PathBuf,
    pub(super) keyframe_offset_sec: f64,
    /// When set, serves this pre-built Android Motion Photo directly at `/android.jpg`.
    pub(super) android_only_path: Option<PathBuf>,
}

/// Active local-network HTTP server serving a single exported Live Photo to a phone.
pub struct TransferSession {
    server: Server,
    downloads: Arc<AtomicUsize>,
    url: String,
}

impl TransferSession {
    pub fn stop(&self) {
        self.server.stop();
    }

    pub fn status(&self) -> PhoneTransferStatus {
        PhoneTransferStatus {
            active: self.server.is_active(),
            url: self.url.clone(),
            downloads: self.downloads.load(Ordering::Relaxed),
        }
    }
}

/// Starts a temporary LAN HTTP server for a ready-made Android Motion Photo.
pub fn start_android_file_transfer(
    motion_jpg_path: &str,
    title: Option<String>,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    start_android_file_transfer_on_host(&lan_host()?, motion_jpg_path, title)
}

pub(super) fn start_android_file_transfer_on_host(
    host: &str,
    motion_jpg_path: &str,
    title: Option<String>,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    let file_path = PathBuf::from(motion_jpg_path);
    if !file_path.is_file() {
        return Err(CommandError::new("file_missing", motion_jpg_path));
    }
    serve(host, title, SharedPayload {
        photo_filename: file_name_or(&file_path, "MVIMG_LivePhoto.jpg"),
        photo_mime: "image/jpeg",
        photo_path: file_path.clone(),
        keyframe_offset_sec: -1.0,
        android_only_path: Some(file_path),
        ..SharedPayload::default()
    })
}

/// Starts a temporary LAN HTTP server on a random port serving only the given Live Photo files.
pub fn start_transfer(
    image_path: &str,
    video_path: &str,
    pvt_path: &str,
    title: Option<String>,
    keyframe_offset_sec: f64,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    start_transfer_on_host(&lan_host()?, image_path, video_path, pvt_path, title, keyframe_offset_sec)
}

pub(super) fn start_transfer_on_host(
    host: &str,
    image_path: &str,
    video_path: &str,
    pvt_path: &str,
    title: Option<String>,
    keyframe_offset_sec: f64,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    let (photo_path, video_path) = (PathBuf::from(image_path), PathBuf::from(video_path));
    if !photo_path.is_file() || !video_path.is_file() {
        return Err(CommandError::new("file_missing", "Exported Live Photo files are missing"));
    }
    let extension = photo_path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    serve(host, title, SharedPayload {
        photo_filename: file_name_or(&photo_path, "LivePhoto.jpg"),
        video_filename: file_name_or(&video_path, "LivePhoto.mov"),
        photo_mime: match extension.as_deref() {
            Some("heic" | "heif") => "image/heic",
            _ => "image/jpeg",
        },
        photo_path,
        video_path,
        pvt_path: PathBuf::from(pvt_path),
        keyframe_offset_sec,
        ..SharedPayload::default()
    })
}

/// Fills in the names and the secret address, then starts the server.
fn serve(
    host: &str,
    title: Option<String>,
    mut payload: SharedPayload,
) -> Result<(TransferSession, PhoneTransferInfo), CommandError> {
    payload.token = Uuid::new_v4().simple().to_string();
    payload.stem = payload
        .photo_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("LivePhoto")
        .to_string();
    payload.title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| payload.stem.clone());

    // The page needs the port, which is known only once the server listens.
    let token = payload.token.clone();
    let downloads = Arc::new(AtomicUsize::new(0));
    let (payload, counter) = (Arc::new(payload), Arc::clone(&downloads));
    let host_name = host.to_string();
    let server = Server::start(host, move |stream| {
        let port = stream.local_addr()?.port();
        let base_url = format!("http://{host_name}:{port}/{}", payload.token);
        handle_connection(stream, &payload, &base_url, &counter)
    })?;

    let base_url = format!("http://{host}:{}/{token}", server.port);
    let url = format!("{base_url}/");
    let info = PhoneTransferInfo {
        url: url.clone(),
        manifest_url: format!("{base_url}/manifest.json"),
        host: host.to_string(),
        port: server.port,
        expires_in_sec: SESSION_TTL_SECS,
    };
    Ok((TransferSession { server, downloads, url }, info))
}

fn handle_connection(
    mut stream: TcpStream,
    payload: &SharedPayload,
    base_url: &str,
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
    while !header_buf.windows(4).any(|w| w == b"\r\n\r\n") && header_buf.len() < MAX_HEADER_BYTES {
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
                render_mobile_page(payload, base_url)
            };
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", None, html.as_bytes(), head_only)
        }
        "/manifest.json" => {
            let manifest = serde_json::json!({
                "version": 1,
                "title": payload.title,
                "photo_filename": payload.photo_filename,
                "video_filename": payload.video_filename,
                "photo_url": format!("{}/photo", base_url),
                "video_url": format!("{}/video", base_url),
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

pub(super) fn build_pvt_zip(payload: &SharedPayload) -> std::io::Result<Vec<u8>> {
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

pub(super) fn crc32(data: &[u8]) -> u32 {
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
pub(super) fn build_store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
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
