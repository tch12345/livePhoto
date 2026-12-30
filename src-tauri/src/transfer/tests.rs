use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::thread;
use std::time::Duration;

use livephoto_core::{inspect_motion_photo, inspect_motion_photo_file, write_motion_photo};
use uuid::Uuid;

use super::receive::{start_upload_on_host, UPLOAD_CHUNK_BYTES};
use super::send::{build_store_zip, crc32, start_android_file_transfer_on_host, start_transfer_on_host};
use super::*;

fn motion_photo(jpeg: &[u8], mp4: &[u8], keyframe_sec: f64) -> Vec<u8> {
    let mut made = Vec::new();
    write_motion_photo(std::io::Cursor::new(jpeg), std::io::Cursor::new(mp4), keyframe_sec, None, &mut made).unwrap();
    made
}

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
    let verified = inspect_motion_photo(&mut std::io::Cursor::new(&body)).unwrap();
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
    let saved = inspect_motion_photo_file(Path::new(&first.output_path)).unwrap();
    assert_eq!(saved.presentation_timestamp_us, 1_200_000);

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
    let motion = motion_photo(jpg_bytes, mp4_bytes, 1.25);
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
    let android_motion = motion_photo(plain_jpg, mp4_bytes, 1.0);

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

#[test]
fn an_upload_keeps_its_folder_in_use_until_the_last_file_is_in() {
    let dest = std::env::temp_dir().join(format!("lp-upload-busy-{}", Uuid::new_v4()));
    let (session, info) = start_upload_on_host("127.0.0.1", dest.clone()).unwrap();
    assert!(session.is_busy(), "a phone can still connect");

    let path = info.url.splitn(4, '/').nth(3).unwrap().to_string();
    let mut phone = TcpStream::connect(("127.0.0.1", info.port)).unwrap();
    phone.write_all(format!("POST /{path}upload HTTP/1.1\r\nX-Filename: a.mov\r\nContent-Length: 4\r\n\r\nAB").as_bytes()).unwrap();
    thread::sleep(Duration::from_millis(300));
    session.stop();
    thread::sleep(Duration::from_millis(200));
    assert!(session.is_busy(), "the file is still arriving");

    phone.write_all(b"CD").unwrap();
    let mut answer = String::new();
    phone.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
    thread::sleep(Duration::from_millis(200));
    assert!(!session.is_busy());
    let _ = fs::remove_dir_all(&dest);
}

#[test]
fn a_failed_upload_is_reported_to_the_phone() {
    let dest = std::env::temp_dir().join(format!("lp-upload-gone-{}", Uuid::new_v4()));
    let (session, info) = start_upload_on_host("127.0.0.1", dest.clone()).unwrap();
    fs::remove_dir_all(&dest).unwrap();
    let path = info.url.splitn(4, '/').nth(3).unwrap().to_string();
    let (head, body) = http_post(info.port, &format!("/{path}upload"), "a.mov", b"DATA");
    assert!(head.starts_with("HTTP/1.1 500"), "{head}");
    assert!(String::from_utf8_lossy(&body).contains("storage_failed"));
    session.stop();
}
