use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use uuid::Uuid;

use super::pages::render_upload_page;
use super::server::{lan_host, write_response, Server, MAX_HEADER_BYTES, SESSION_TTL_SECS};
use super::{PhoneUploadInfo, PhoneUploadStatus, UploadedFileItem};
use crate::error::CommandError;

const MAX_UPLOAD_BODY_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB
pub(super) const UPLOAD_CHUNK_BYTES: usize = 64 * 1024;

struct SharedUpload {
    token: String,
    dest_dir: PathBuf,
    files: Arc<Mutex<Vec<UploadedFileItem>>>,
    done: Arc<AtomicBool>,
}

/// Active local-network HTTP server receiving videos or Live Photo halves from a phone.
pub struct UploadSession {
    server: Server,
    files: Arc<Mutex<Vec<UploadedFileItem>>>,
    done: Arc<AtomicBool>,
    url: String,
}

impl UploadSession {
    pub fn stop(&self) {
        self.server.stop();
    }

    /// Files may still arrive, so the folder they go to must stay.
    pub fn is_busy(&self) -> bool {
        self.server.is_busy()
    }

    pub fn status(&self) -> PhoneUploadStatus {
        PhoneUploadStatus {
            active: self.server.is_active(),
            url: self.url.clone(),
            done: self.done.load(Ordering::Relaxed),
            files: self.files.lock().map(|guard| guard.clone()).unwrap_or_default(),
        }
    }
}

/// Starts a temporary LAN HTTP server on a random port accepting uploads from phones on the same Wi-Fi.
pub fn start_upload(dest_dir: PathBuf) -> Result<(UploadSession, PhoneUploadInfo), CommandError> {
    start_upload_on_host(&lan_host()?, dest_dir)
}

pub(super) fn start_upload_on_host(
    host: &str,
    dest_dir: PathBuf,
) -> Result<(UploadSession, PhoneUploadInfo), CommandError> {
    fs::create_dir_all(&dest_dir).map_err(CommandError::storage)?;
    let token = Uuid::new_v4().simple().to_string();
    let files = Arc::new(Mutex::new(Vec::new()));
    let done = Arc::new(AtomicBool::new(false));
    let payload = SharedUpload {
        token: token.clone(),
        dest_dir: dest_dir.clone(),
        files: Arc::clone(&files),
        done: Arc::clone(&done),
    };
    let server = Server::start(host, move |stream| handle_upload_connection(stream, &payload))?;
    let url = format!("http://{host}:{}/{token}/", server.port);
    let info = PhoneUploadInfo {
        url: url.clone(),
        host: host.to_string(),
        port: server.port,
        expires_in_sec: SESSION_TTL_SECS,
        dest_dir: dest_dir.to_string_lossy().into_owned(),
    };
    Ok((UploadSession { server, files, done, url }, info))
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
        if header_buf.len() >= MAX_HEADER_BYTES {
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
                    // Tell the phone, instead of closing the connection without a word.
                    let _ = write_response(
                        &mut stream,
                        "500 Internal Server Error",
                        "application/json; charset=utf-8",
                        None,
                        br#"{"error":"storage_failed"}"#,
                        false,
                    );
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
