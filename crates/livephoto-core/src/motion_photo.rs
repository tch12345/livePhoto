//! Pure-Rust Android Motion Photo (XMP v2 + legacy MicroVideo v1) assembler and verifier.
//!
//! An Android Motion Photo is a single JPEG file with an MP4 video appended directly after
//! the JPEG EOI (`FF D9`) marker, described by an XMP `APP1` segment (`Container:Directory`
//! for Android 11+ / Google Photos / Samsung / Xiaomi / OPPO / vivo, plus `GCamera:MicroVideo`
//! fields for older Android gallery apps).

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MotionPhotoInfo {
    pub jpeg_size: usize,
    pub video_size: usize,
    pub presentation_timestamp_us: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedMotionPhoto {
    pub jpeg_bytes: Vec<u8>,
    pub video_bytes: Vec<u8>,
    pub presentation_timestamp_us: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MotionPhotoError {
    NotAJpeg,
    EmptyVideo,
    MissingXmp,
    InvalidOffsets,
    InvalidVideoPayload,
}

impl fmt::Display for MotionPhotoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAJpeg => write!(f, "cover image is not a valid JPEG"),
            Self::EmptyVideo => write!(f, "paired video payload is empty"),
            Self::MissingXmp => write!(f, "motion photo XMP metadata is missing"),
            Self::InvalidOffsets => write!(f, "motion photo XMP video length does not match file"),
            Self::InvalidVideoPayload => write!(f, "appended video does not start with an ISO ftyp box"),
        }
    }
}

impl std::error::Error for MotionPhotoError {}

/// Builds an Android Motion Photo `.jpg` compatible with BOTH Samsung Gallery (One UI SEFT
/// trailer: `MotionPhoto_Data` + `MotionPhoto_Version="mpv3"` + `SEFH`/`SEFT`) AND Google Photos /
/// Pixel / Xiaomi / OPPO / vivo (Google XMP v2 `Container:Directory` + legacy `GCamera:MicroVideo`).
pub fn build_android_motion_photo(
    jpeg_bytes: &[u8],
    mp4_bytes: &[u8],
    keyframe_offset_sec: f64,
) -> Result<Vec<u8>, MotionPhotoError> {
    if jpeg_bytes.len() < 4 || jpeg_bytes[0] != 0xFF || jpeg_bytes[1] != 0xD8 {
        return Err(MotionPhotoError::NotAJpeg);
    }
    if mp4_bytes.len() < 8 {
        return Err(MotionPhotoError::EmptyVideo);
    }

    let pts_us = if keyframe_offset_sec.is_finite() && keyframe_offset_sec >= 0.0 {
        (keyframe_offset_sec * 1_000_000.0).round() as i64
    } else {
        -1
    };

    // Samsung SEFT footer layout (verified against Samsung Gallery & Google Motion Photo 1.0):
    //   [JPEG ... FF D9]
    //   [Tag 1: 00 00 30 0A | len=16 | "MotionPhoto_Data" | mp4_bytes]   (24 + V bytes)
    //   [Tag 2: 00 00 31 0A | len=19 | "MotionPhoto_Version" | "mpv3"]   (31 bytes)
    //   ["SEFH" | ver=107 | count=2 | entry1(12) | entry2(12) | sefh_len=36 | "SEFT"] (44 bytes)
    // Primary Item:Padding = 24 (header before mp4_bytes[0])
    // MotionPhoto Item:Length = V + 31 + 44 = V + 75 (distance from mp4_bytes[0] to EOF)
    const MOTION_DATA_TAG_ID: [u8; 4] = [0x00, 0x00, 0x30, 0x0A];
    const MOTION_VER_TAG_ID: [u8; 4] = [0x00, 0x00, 0x31, 0x0A];
    const MOTION_DATA_NAME: &[u8] = b"MotionPhoto_Data";
    const MOTION_VER_NAME: &[u8] = b"MotionPhoto_Version";
    const MOTION_VER_VALUE: &[u8] = b"mpv3";
    const SAMSUNG_SEFH_VERSION: u32 = 107;

    let image_padding: usize = 4 + 4 + MOTION_DATA_NAME.len(); // 24
    let tag1_len: usize = image_padding + mp4_bytes.len();
    let tag2_len: usize = 4 + 4 + MOTION_VER_NAME.len() + MOTION_VER_VALUE.len(); // 31
    let sefh_body_len: usize = 4 + 4 + 4 + 12 + 12; // 36
    let sefh_total_len: usize = sefh_body_len + 4 + 4; // 44
    let xmp_video_len: usize = mp4_bytes.len() + tag2_len + sefh_total_len; // V + 75

    let xmp_xml = format!(
        concat!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"LivePhoto Studio\">",
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
            "<rdf:Description rdf:about=\"\" ",
            "xmlns:GCamera=\"http://ns.google.com/photos/1.0/camera/\" ",
            "xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" ",
            "xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" ",
            "{brands}",
            "GCamera:MotionPhoto=\"1\" ",
            "GCamera:MotionPhotoVersion=\"1\" ",
            "GCamera:MotionPhotoPresentationTimestampUs=\"{pts_us}\" ",
            "GCamera:MicroVideo=\"1\" ",
            "GCamera:MicroVideoVersion=\"1\" ",
            "GCamera:MicroVideoOffset=\"{xmp_video_len}\" ",
            "GCamera:MicroVideoPresentationTimestampUs=\"{pts_us}\">",
            "<Container:Directory>",
            "<rdf:Seq>",
            "<rdf:li rdf:parseType=\"Resource\">",
            "<Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\" Item:Length=\"0\" Item:Padding=\"{image_padding}\"/>",
            "</rdf:li>",
            "<rdf:li rdf:parseType=\"Resource\">",
            "<Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"{xmp_video_len}\" Item:Padding=\"0\"/>",
            "</rdf:li>",
            "</rdf:Seq>",
            "</Container:Directory>",
            "</rdf:Description>",
            "</rdf:RDF>",
            "</x:xmpmeta>"
        ),
        brands = brand_xmp(pts_us, xmp_video_len),
        pts_us = pts_us,
        image_padding = image_padding,
        xmp_video_len = xmp_video_len,
    );

    const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    let payload_len = XMP_HEADER.len() + xmp_xml.len();
    let segment_len = (payload_len + 2) as u16;

    // Strip any pre-existing XMP APP1 segment (e.g. carried over from HEIC by ImageIO/sips)
    // so our Motion Photo XMP is always the first and only XMP APP1 segment, while keeping EXIF.
    let marked = add_brand_exif(jpeg_bytes);
    let (cleaned_jpeg, insert_pos) = strip_existing_xmp_and_find_insert(&marked, XMP_HEADER);
    let mut out =
        Vec::with_capacity(cleaned_jpeg.len() + 4 + payload_len + tag1_len + tag2_len + sefh_total_len);
    out.extend_from_slice(&cleaned_jpeg[..insert_pos]);
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&segment_len.to_be_bytes());
    out.extend_from_slice(XMP_HEADER);
    out.extend_from_slice(xmp_xml.as_bytes());
    out.extend_from_slice(&cleaned_jpeg[insert_pos..]);

    // Tag 1: MotionPhoto_Data
    out.extend_from_slice(&MOTION_DATA_TAG_ID);
    out.extend_from_slice(&(MOTION_DATA_NAME.len() as u32).to_le_bytes());
    out.extend_from_slice(MOTION_DATA_NAME);
    out.extend_from_slice(mp4_bytes);

    // Tag 2: MotionPhoto_Version = "mpv3"
    out.extend_from_slice(&MOTION_VER_TAG_ID);
    out.extend_from_slice(&(MOTION_VER_NAME.len() as u32).to_le_bytes());
    out.extend_from_slice(MOTION_VER_NAME);
    out.extend_from_slice(MOTION_VER_VALUE);

    // SEFH directory + SEFT footer
    out.extend_from_slice(b"SEFH");
    out.extend_from_slice(&SAMSUNG_SEFH_VERSION.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    // Entry 1: MotionPhoto_Data
    out.extend_from_slice(&MOTION_DATA_TAG_ID);
    out.extend_from_slice(&((tag1_len + tag2_len) as u32).to_le_bytes());
    out.extend_from_slice(&(tag1_len as u32).to_le_bytes());
    // Entry 2: MotionPhoto_Version
    out.extend_from_slice(&MOTION_VER_TAG_ID);
    out.extend_from_slice(&(tag2_len as u32).to_le_bytes());
    out.extend_from_slice(&(tag2_len as u32).to_le_bytes());
    // SEFH length + SEFT magic
    out.extend_from_slice(&(sefh_body_len as u32).to_le_bytes());
    out.extend_from_slice(b"SEFT");

    Ok(out)
}

/// What the galleries of OPPO (`OpCamera`) and vivo (`VCamera`) look for besides Google's fields. Tested against
/// `spec/android-brands.json`, which says where the names come from. No such phone has confirmed them yet.
fn brand_xmp(pts_us: i64, video_len: usize) -> String {
    format!(
        concat!(
            "xmlns:OpCamera=\"http://ns.oplus.com/photos/1.0/camera/\" ",
            "xmlns:VCamera=\"http://ns.vivo.com/photos/1.0/camera/\" ",
            "OpCamera:MotionPhotoPrimaryPresentationTimestampUs=\"{pts_us}\" ",
            "OpCamera:MotionPhotoOwner=\"oplus\" ",
            "OpCamera:OLivePhotoVersion=\"2\" ",
            "OpCamera:VideoLength=\"{video_len}\" ",
            "VCamera:VMotionPhotoVersion=\"1\" ",
            "VCamera:VMotionPhotoSource=\"1\" ",
            "VCamera:VMediaKitVersion=\"1\" ",
        ),
        pts_us = pts_us,
        video_len = video_len,
    )
}

/// Adds the EXIF marks of Xiaomi (tag 0x8897) and OPPO (a comment) to a JPEG. A comment that is there stays.
/// A photo whose EXIF cannot be read or would become too long is returned as it was.
fn add_brand_exif(jpeg: &[u8]) -> Vec<u8> {
    let found = exif_start(jpeg);
    let (from, to, tiff) = match found {
        // From the marker to the end of the segment
        Some(start) => {
            let end = start - 8 + usize::from(u16::from_be_bytes([jpeg[start - 8], jpeg[start - 7]]));
            match jpeg.get(start..end) {
                Some(tiff) => (start - 10, end, tiff.to_vec()),
                None => return jpeg.to_vec(),
            }
        }
        None => (2, 2, b"MM\0\x2A\0\0\0\x08\0\0\0\0\0\0".to_vec()),
    };
    let Some(tiff) = with_brand_tags(tiff).filter(|tiff| tiff.len() + 8 <= usize::from(u16::MAX)) else {
        return jpeg.to_vec();
    };
    let length = (tiff.len() + 8) as u16;
    [&jpeg[..from], &[0xFF, 0xE1], &length.to_be_bytes(), b"Exif\0\0", &tiff, &jpeg[to..]].concat()
}

/// Everything that is there keeps its place. Changed directories are written again at the end.
fn with_brand_tags(mut tiff: Vec<u8>) -> Option<Vec<u8>> {
    const EXIF: u16 = 0x8769;
    const XIAOMI: u16 = 0x8897;
    const COMMENT: u16 = 0x9286;
    const OPPO: &[u8] = b"ASCII\0\0\0oplus_8388608";
    let little = tiff.starts_with(b"II");
    let u16_of = |bytes: &[u8]| -> u16 {
        let pair = [bytes[0], bytes[1]];
        if little { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) }
    };
    let u32_of = |bytes: &[u8]| -> usize {
        let four = [bytes[0], bytes[1], bytes[2], bytes[3]];
        (if little { u32::from_le_bytes(four) } else { u32::from_be_bytes(four) }) as usize
    };
    let short = |value: u16| if little { value.to_le_bytes() } else { value.to_be_bytes() };
    let long = |value: usize| if little { (value as u32).to_le_bytes() } else { (value as u32).to_be_bytes() };
    // The entries of a directory, 12 bytes each, and the place of the next directory.
    let directory = |tiff: &[u8], at: usize| -> Option<(Vec<Vec<u8>>, Vec<u8>)> {
        let count = usize::from(u16_of(tiff.get(at..at + 2)?));
        let entries = tiff.get(at + 2..at + 2 + count * 12)?.chunks(12).map(<[u8]>::to_vec).collect();
        Some((entries, tiff.get(at + 2 + count * 12..at + 6 + count * 12)?.to_vec()))
    };
    let entry = |tag: u16, kind: u16, count: usize, value: [u8; 4]| {
        [&short(tag)[..], &short(kind), &long(count), &value].concat()
    };
    let written = |mut entries: Vec<Vec<u8>>, next: &[u8]| {
        entries.sort_by_key(|entry| u16_of(entry));
        [&short(entries.len() as u16)[..], &entries.concat(), next].concat()
    };

    let first = u32_of(tiff.get(4..8)?);
    let (mut main, main_next) = directory(&tiff, first)?;
    let pointer = main.iter().position(|entry| u16_of(entry) == EXIF);
    let (mut exif, exif_next) = match pointer {
        Some(index) => directory(&tiff, u32_of(&main[index][8..]))?,
        None => (Vec::new(), vec![0; 4]),
    };
    let has = |entries: &[Vec<u8>], tag: u16| entries.iter().any(|entry| u16_of(entry) == tag);
    if tiff.len() % 2 == 1 {
        tiff.push(0);
    }
    if !has(&exif, XIAOMI) {
        exif.push(entry(XIAOMI, 1, 1, [1, 0, 0, 0]));
    }
    if !has(&exif, COMMENT) {
        exif.push(entry(COMMENT, 7, OPPO.len(), long(tiff.len())));
        tiff.extend_from_slice(OPPO);
        if OPPO.len() % 2 == 1 {
            tiff.push(0);
        }
    }
    let exif_at = long(tiff.len());
    tiff.extend(written(exif, &exif_next));
    if let Some(index) = pointer {
        let value = first + 2 + index * 12 + 8;
        tiff[value..value + 4].copy_from_slice(&exif_at);
    } else {
        main.push(entry(EXIF, 4, 1, exif_at));
        let main_at = long(tiff.len());
        tiff[4..8].copy_from_slice(&main_at);
        tiff.extend(written(main, &main_next));
    }
    Some(tiff)
}

/// Sets the dates inside a JPEG to `date` (`yyyy:MM:dd HH:mm:ss`) and `offset` (`+08:00`). Galleries sort by them, so a
/// photo that was just sent would otherwise be hidden between old ones. Without such dates a gallery uses the time of
/// the file, which is right already. Every value keeps its length, so nothing moves inside the file.
pub fn set_jpeg_dates(jpeg: &mut [u8], date: &str, offset: &str) {
    let Some(tiff) = exif_start(jpeg) else { return };
    let little = jpeg.get(tiff..tiff + 2) == Some(b"II");
    let read = |jpeg: &[u8], at: usize, size: usize| -> Option<usize> {
        let bytes = jpeg.get(at..at.checked_add(size)?)?;
        let add = |sum: usize, byte: &u8| sum << 8 | usize::from(*byte);
        Some(if little { bytes.iter().rev().fold(0, add) } else { bytes.iter().fold(0, add) })
    };
    let mut directories: Vec<usize> = read(jpeg, tiff + 4, 4).into_iter().collect();
    let mut visited = 0;
    while visited < directories.len() && visited < 4 {
        let start = tiff + directories[visited];
        visited += 1;
        for entry in 0..read(jpeg, start, 2).unwrap_or(0) {
            let at = start + 2 + entry * 12;
            let (Some(tag), Some(count), Some(value)) = (read(jpeg, at, 2), read(jpeg, at + 4, 4), read(jpeg, at + 8, 4)) else { break };
            let text = match tag {
                0x8769 => {
                    directories.push(value);
                    continue;
                }
                0x0132 | 0x9003 | 0x9004 => date,
                0x9010..=0x9012 => offset,
                _ => continue,
            };
            if count == text.len() + 1 {
                if let Some(place) = jpeg.get_mut(tiff + value..tiff + value + text.len()) {
                    place.copy_from_slice(text.as_bytes());
                }
            }
        }
    }
}

/// [`set_jpeg_dates`] with the time it is now.
pub fn set_jpeg_dates_to_now(jpeg: &mut [u8]) {
    let now = chrono::Local::now();
    set_jpeg_dates(jpeg, &now.format("%Y:%m:%d %H:%M:%S").to_string(), &now.format("%:z").to_string());
}

/// Where the TIFF data of the EXIF segment begins.
fn exif_start(jpeg: &[u8]) -> Option<usize> {
    let mut at = 2;
    while jpeg.get(at) == Some(&0xFF) {
        let (marker, high, low) = (*jpeg.get(at + 1)?, *jpeg.get(at + 2)?, *jpeg.get(at + 3)?);
        if marker == 0xDA {
            return None;
        }
        if marker == 0xE1 && jpeg.get(at + 4..at + 10) == Some(b"Exif\0\0") {
            return Some(at + 10);
        }
        at += 2 + usize::from(u16::from_be_bytes([high, low]));
    }
    None
}

fn strip_existing_xmp_and_find_insert(jpeg: &[u8], xmp_header: &[u8]) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity(jpeg.len());
    out.extend_from_slice(&jpeg[..2]); // SOI (FF D8)
    let mut pos = 2;
    let mut insert_pos: Option<usize> = None;

    while pos + 4 <= jpeg.len() && jpeg[pos] == 0xFF {
        let marker = jpeg[pos + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let seg_len = u16::from_be_bytes([jpeg[pos + 2], jpeg[pos + 3]]) as usize;
        let seg_end = pos + 2 + seg_len;
        if seg_len < 2 || seg_end > jpeg.len() {
            break;
        }
        let body = &jpeg[pos + 4..seg_end];
        if marker == 0xE1 && body.starts_with(xmp_header) {
            if insert_pos.is_none() {
                insert_pos = Some(out.len());
            }
            pos = seg_end;
            continue;
        }
        if marker != 0xE0 && marker != 0xE1 && insert_pos.is_none() {
            insert_pos = Some(out.len());
        }
        out.extend_from_slice(&jpeg[pos..seg_end]);
        pos = seg_end;
    }
    let final_insert = insert_pos.unwrap_or(out.len());
    out.extend_from_slice(&jpeg[pos..]);
    (out, final_insert)
}

/// Re-parses a Motion Photo file to confirm its XMP offsets point cleanly to an embedded MP4 box.
pub fn verify_android_motion_photo(bytes: &[u8]) -> Result<MotionPhotoInfo, MotionPhotoError> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(MotionPhotoError::NotAJpeg);
    }
    const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    let mut pos = 2;
    let mut xmp_text: Option<String> = None;

    while pos + 4 <= bytes.len() && bytes[pos] == 0xFF {
        let marker = bytes[pos + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]) as usize;
        if seg_len < 2 || pos + 2 + seg_len > bytes.len() {
            break;
        }
        let body = &bytes[pos + 4..pos + 2 + seg_len];
        if marker == 0xE1 && body.starts_with(XMP_HEADER) {
            xmp_text = Some(String::from_utf8_lossy(&body[XMP_HEADER.len()..]).into_owned());
            break;
        }
        pos += 2 + seg_len;
    }

    let xmp = xmp_text.ok_or(MotionPhotoError::MissingXmp)?;
    let video_size = extract_xml_attr(&xmp, "GCamera:MicroVideoOffset")
        .and_then(|v| v.parse::<usize>().ok())
        .ok_or(MotionPhotoError::InvalidOffsets)?;
    let presentation_timestamp_us = extract_xml_attr(&xmp, "GCamera:MotionPhotoPresentationTimestampUs")
        .or_else(|| extract_xml_attr(&xmp, "Camera:MotionPhotoPresentationTimestampUs"))
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(-1);

    if video_size < 8 || video_size >= bytes.len() {
        return Err(MotionPhotoError::InvalidOffsets);
    }
    let video_start = bytes.len() - video_size;
    let video_slice = &bytes[video_start..];
    if &video_slice[4..8] != b"ftyp" {
        return Err(MotionPhotoError::InvalidVideoPayload);
    }
    let jpeg_size = trim_jpeg_end(&bytes[..video_start]);
    let video_end = trim_samsung_sef_tail(bytes, video_start);

    Ok(MotionPhotoInfo {
        jpeg_size,
        video_size: video_end - video_start,
        presentation_timestamp_us,
    })
}

/// Extracts the still JPEG and embedded MP4 payload from an Android Motion Photo `.jpg`.
///
/// Supports Google Motion Photo v2 (`Container:Directory` `Item:Length`), legacy MicroVideo v1
/// (`GCamera:MicroVideoOffset` / `Camera:MicroVideoOffset`), Samsung's `MotionPhoto_Data` + `SEFT`
/// trailer, and generic JPEG-EOI + ISO BMFF `ftyp` concatenation.
pub fn extract_android_motion_photo(
    bytes: &[u8],
) -> Result<ExtractedMotionPhoto, MotionPhotoError> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(MotionPhotoError::NotAJpeg);
    }

    let xmp = read_xmp_segment(bytes);
    let presentation_timestamp_us = xmp
        .as_deref()
        .and_then(|xml| {
            extract_xml_attr(xml, "GCamera:MotionPhotoPresentationTimestampUs")
                .or_else(|| extract_xml_attr(xml, "Camera:MotionPhotoPresentationTimestampUs"))
                .or_else(|| extract_xml_attr(xml, "GCamera:MicroVideoPresentationTimestampUs"))
                .or_else(|| extract_xml_attr(xml, "Camera:MicroVideoPresentationTimestampUs"))
                .and_then(|v| v.parse::<i64>().ok())
        })
        .unwrap_or(-1);

    // 1. Try explicit XMP offset (v2 Container:Item video/mp4 length, or v1 MicroVideoOffset).
    let xmp_video_len = xmp.as_deref().and_then(|xml| {
        extract_xmp_v2_video_length(xml)
            .or_else(|| {
                extract_xml_attr(xml, "GCamera:MicroVideoOffset")
                    .or_else(|| extract_xml_attr(xml, "Camera:MicroVideoOffset"))
                    .and_then(|v| v.parse::<usize>().ok())
            })
    });

    if let Some(video_len) = xmp_video_len {
        if video_len >= 16 && video_len < bytes.len() {
            let video_start = bytes.len() - video_len;
            if is_valid_ftyp_box(&bytes[video_start..]) {
                let jpeg_end = trim_jpeg_end(&bytes[..video_start]);
                let video_end = trim_samsung_sef_tail(bytes, video_start);
                return Ok(ExtractedMotionPhoto {
                    jpeg_bytes: bytes[..jpeg_end].to_vec(),
                    video_bytes: bytes[video_start..video_end].to_vec(),
                    presentation_timestamp_us,
                });
            }
        }
    }

    // 2. Try Samsung's `MotionPhoto_Data` marker immediately preceding the MP4 stream.
    const SAMSUNG_MARKER: &[u8] = b"MotionPhoto_Data";
    if let Some(marker_pos) = bytes
        .windows(SAMSUNG_MARKER.len())
        .rposition(|w| w == SAMSUNG_MARKER)
    {
        let video_start = marker_pos + SAMSUNG_MARKER.len();
        if video_start + 16 <= bytes.len() && is_valid_ftyp_box(&bytes[video_start..]) {
            let jpeg_end = trim_jpeg_end(&bytes[..marker_pos]);
            let video_end = trim_samsung_sef_tail(bytes, video_start);
            return Ok(ExtractedMotionPhoto {
                jpeg_bytes: bytes[..jpeg_end].to_vec(),
                video_bytes: bytes[video_start..video_end].to_vec(),
                presentation_timestamp_us,
            });
        }
    }

    // 3. Fallback: find an ISO BMFF `ftyp` box appended after a JPEG EOI (`FF D9`).
    if let Some(video_start) = find_appended_mp4_after_eoi(bytes) {
        let jpeg_end = trim_jpeg_end(&bytes[..video_start]);
        let video_end = trim_samsung_sef_tail(bytes, video_start);
        return Ok(ExtractedMotionPhoto {
            jpeg_bytes: bytes[..jpeg_end].to_vec(),
            video_bytes: bytes[video_start..video_end].to_vec(),
            presentation_timestamp_us,
        });
    }

    if xmp.is_none() {
        Err(MotionPhotoError::MissingXmp)
    } else {
        Err(MotionPhotoError::InvalidVideoPayload)
    }
}

/// If the file ends with Samsung's `SEFH`...`SEFT` directory trailer, returns the exact byte end
/// of the `MotionPhoto_Data` MP4 payload (stripping trailing SEF tags); otherwise `bytes.len()`.
fn trim_samsung_sef_tail(bytes: &[u8], video_start: usize) -> usize {
    if bytes.len() < 16 || &bytes[bytes.len() - 4..] != b"SEFT" {
        return bytes.len();
    }
    let sefh_len = u32::from_le_bytes([
        bytes[bytes.len() - 8],
        bytes[bytes.len() - 7],
        bytes[bytes.len() - 6],
        bytes[bytes.len() - 5],
    ]) as usize;
    let Some(sefh_start) = bytes.len().checked_sub(8 + sefh_len) else {
        return bytes.len();
    };
    if sefh_start + 12 > bytes.len() - 8 || &bytes[sefh_start..sefh_start + 4] != b"SEFH" {
        return bytes.len();
    }
    let count = u32::from_le_bytes([
        bytes[sefh_start + 8],
        bytes[sefh_start + 9],
        bytes[sefh_start + 10],
        bytes[sefh_start + 11],
    ]) as usize;
    const MOTION_DATA_TAG_ID: [u8; 4] = [0x00, 0x00, 0x30, 0x0A];
    for i in 0..count {
        let entry = sefh_start + 12 + i * 12;
        if entry + 12 > bytes.len() - 8 {
            break;
        }
        if bytes[entry..entry + 4] == MOTION_DATA_TAG_ID {
            let back_offset = u32::from_le_bytes([
                bytes[entry + 4],
                bytes[entry + 5],
                bytes[entry + 6],
                bytes[entry + 7],
            ]) as usize;
            let tag_len = u32::from_le_bytes([
                bytes[entry + 8],
                bytes[entry + 9],
                bytes[entry + 10],
                bytes[entry + 11],
            ]) as usize;
            if let Some(tag_start) = sefh_start.checked_sub(back_offset) {
                let tag_end = tag_start.saturating_add(tag_len);
                if video_start >= tag_start && tag_end > video_start && tag_end <= sefh_start {
                    return tag_end;
                }
            }
        }
    }
    bytes.len()
}

fn read_xmp_segment(bytes: &[u8]) -> Option<String> {
    const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    let mut pos = 2;
    while pos + 4 <= bytes.len() && bytes[pos] == 0xFF {
        let marker = bytes[pos + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]) as usize;
        if seg_len < 2 || pos + 2 + seg_len > bytes.len() {
            break;
        }
        let body = &bytes[pos + 4..pos + 2 + seg_len];
        if marker == 0xE1 && body.starts_with(XMP_HEADER) {
            return Some(String::from_utf8_lossy(&body[XMP_HEADER.len()..]).into_owned());
        }
        pos += 2 + seg_len;
    }
    None
}

fn extract_xmp_v2_video_length(xml: &str) -> Option<usize> {
    let mut rest = xml;
    while let Some(item_start) = rest.find("<Container:Item") {
        let tail = &rest[item_start..];
        let end = tail.find('>')?;
        let tag = &tail[..=end];
        let is_video = extract_xml_attr(tag, "Item:Mime")
            .map(|m| m.eq_ignore_ascii_case("video/mp4") || m.eq_ignore_ascii_case("video/quicktime"))
            .unwrap_or(false)
            || extract_xml_attr(tag, "Item:Semantic")
                .map(|s| s.eq_ignore_ascii_case("MotionPhoto"))
                .unwrap_or(false);
        if is_video {
            if let Some(len) = extract_xml_attr(tag, "Item:Length").and_then(|v| v.parse::<usize>().ok()) {
                let padding = extract_xml_attr(tag, "Item:Padding")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                if len > 0 {
                    return Some(len.saturating_add(padding));
                }
            }
        }
        rest = &tail[end + 1..];
    }
    None
}

fn is_valid_ftyp_box(slice: &[u8]) -> bool {
    if slice.len() < 16 || &slice[4..8] != b"ftyp" {
        return false;
    }
    let box_size = u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize;
    if box_size < 16 || box_size > slice.len() {
        return false;
    }
    slice[8..12].iter().all(|b| b.is_ascii_graphic() || *b == b' ')
}

fn find_appended_mp4_after_eoi(bytes: &[u8]) -> Option<usize> {
    let mut idx = 4;
    while idx + 12 <= bytes.len() {
        if &bytes[idx..idx + 4] == b"ftyp" {
            let box_start = idx - 4;
            if is_valid_ftyp_box(&bytes[box_start..])
                && bytes[..box_start].windows(2).any(|w| w == [0xFF, 0xD9])
            {
                return Some(box_start);
            }
        }
        idx += 1;
    }
    None
}

fn trim_jpeg_end(prefix: &[u8]) -> usize {
    if let Some(eoi) = prefix.windows(2).rposition(|w| w == [0xFF, 0xD9]) {
        eoi + 2
    } else {
        prefix.len()
    }
}

fn extract_xml_attr<'a>(xml: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let start = xml.find(&needle)? + needle.len();
    let end = xml[start..].find('"')?;
    Some(&xml[start..start + end])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG whose EXIF holds a date, an original date and its time zone.
    fn dated_jpeg(little: bool) -> Vec<u8> {
        let short = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let long = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut tiff: Vec<u8> = if little { b"II".to_vec() } else { b"MM".to_vec() };
        tiff.extend(short(42));
        tiff.extend(long(8));
        let entry = |tag: u16, kind: u16, count: u32, value: u32| [&short(tag)[..], &short(kind), &long(count), &long(value)].concat();
        tiff.extend(short(2));
        tiff.extend(entry(0x0132, 2, 20, 68));
        tiff.extend(entry(0x8769, 4, 1, 38));
        tiff.extend(long(0));
        tiff.extend(short(2));
        tiff.extend(entry(0x9003, 2, 20, 88));
        tiff.extend(entry(0x9011, 2, 7, 108));
        tiff.extend(long(0));
        tiff.extend(b"2019:05:04 03:02:01\x002019:05:04 03:02:01\0+01:00\0");
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend((tiff.len() as u16 + 8).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(tiff);
        jpeg.extend([0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn marks_for_other_brands_are_the_bytes_shared_by_all_apps() {
        let spec: serde_json::Value = serde_json::from_str(include_str!("../../../spec/android-brands.json")).unwrap();
        let bytes = |text: &serde_json::Value| -> Vec<u8> {
            let text = text.as_str().unwrap();
            (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
        };
        let segment = |tiff: &[u8]| {
            if tiff.is_empty() {
                return Vec::new();
            }
            [&[0xFF, 0xE1][..], &(tiff.len() as u16 + 8).to_be_bytes(), b"Exif\0\0", tiff].concat()
        };
        let rest = [0xFF, 0xDA, 0, 2, 1, 2, 3, 0xFF, 0xD9];
        for case in spec["exif"].as_array().unwrap() {
            let photo = |tiff: Vec<u8>| [&[0xFF, 0xD8][..], &segment(&tiff), &rest].concat();
            assert_eq!(add_brand_exif(&photo(bytes(&case["before"]))), photo(bytes(&case["after"])), "{}", case["name"]);
        }
        let xmp = spec["xmp"].as_str().unwrap().replace("{pts}", "1900000").replace("{length}", "1234");
        assert_eq!(brand_xmp(1_900_000, 1234), xmp);
        // A damaged photo is left alone.
        let broken = [&[0xFF, 0xD8, 0xFF, 0xE1, 0, 16][..], b"Exif\0\0II*\0\xFF\xFF\0\0", &rest].concat();
        assert_eq!(add_brand_exif(&broken), broken);
    }

    #[test]
    fn a_sent_photo_gets_the_date_it_was_sent() {
        for little in [true, false] {
            let mut jpeg = dated_jpeg(little);
            let length = jpeg.len();
            set_jpeg_dates(&mut jpeg, "2026:12:28 17:00:00", "+08:00");
            let text = String::from_utf8_lossy(&jpeg);
            assert_eq!(text.matches("2026:12:28 17:00:00").count(), 2, "{text}");
            assert!(text.contains("+08:00") && !text.contains("2019") && !text.contains("+01:00"), "{text}");
            assert_eq!(jpeg.len(), length);
        }
        // Damaged or missing EXIF changes nothing.
        let whole = dated_jpeg(true);
        for length in 0..whole.len() {
            set_jpeg_dates(&mut whole[..length].to_vec(), "2026:12:28 17:00:00", "+08:00");
        }
    }

    #[test]
    fn builds_and_verifies_android_motion_photo_xmp_v2_and_v1() {
        // Minimal valid JPEG with APP0 + EOI
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x06, b'J', b'F', b'I', b'F', 0xFF, 0xDA, 0x00, 0x02,
            0xFF, 0xD9,
        ];
        // Minimal ISO BMFF ftyp header
        let mp4 = b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom";

        let motion = build_android_motion_photo(&jpeg, mp4, 1.875).unwrap();
        let info = verify_android_motion_photo(&motion).unwrap();
        assert_eq!(info.video_size, mp4.len());
        assert_eq!(info.presentation_timestamp_us, 1_875_000);
        // Check JPEG EOI immediately precedes Samsung MotionPhoto_Data tag header (24 bytes)
        assert_eq!(&motion[info.jpeg_size - 2..info.jpeg_size], &[0xFF, 0xD9]);
        assert_eq!(&motion[info.jpeg_size..info.jpeg_size + 4], &[0x00, 0x00, 0x30, 0x0A]);
        assert_eq!(&motion[info.jpeg_size + 8..info.jpeg_size + 24], b"MotionPhoto_Data");
        assert_eq!(&motion[info.jpeg_size + 24..info.jpeg_size + 24 + mp4.len()], mp4.as_slice());
        // Check Samsung SEFT footer at EOF
        assert_eq!(&motion[motion.len() - 4..], b"SEFT");

        let extracted = extract_android_motion_photo(&motion).unwrap();
        assert_eq!(extracted.video_bytes, mp4.as_slice());
        assert_eq!(extracted.presentation_timestamp_us, 1_875_000);
        assert!(extracted.jpeg_bytes.starts_with(&[0xFF, 0xD8]));
        assert!(extracted.jpeg_bytes.ends_with(&[0xFF, 0xD9]));
    }

    #[test]
    fn extracts_pixel_xmp_v2_without_legacy_microvideo_offset() {
        let mp4 = b"\x00\x00\x00\x14ftypmp42\x00\x00\x00\x00mp42";
        let xmp_xml = format!(
            "<x:xmpmeta><rdf:RDF><rdf:Description Camera:MotionPhoto=\"1\" Camera:MotionPhotoPresentationTimestampUs=\"920000\">\
             <Container:Directory><rdf:Seq>\
             <rdf:li><Container:Item Item:Semantic=\"Primary\" Item:Mime=\"image/jpeg\"/></rdf:li>\
             <rdf:li><Container:Item Item:Length=\"{}\" Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\"/></rdf:li>\
             </rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>",
            mp4.len()
        );
        const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
        let seg_len = (XMP_HEADER.len() + xmp_xml.len() + 2) as u16;
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1];
        bytes.extend_from_slice(&seg_len.to_be_bytes());
        bytes.extend_from_slice(XMP_HEADER);
        bytes.extend_from_slice(xmp_xml.as_bytes());
        bytes.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]);
        bytes.extend_from_slice(mp4);

        let extracted = extract_android_motion_photo(&bytes).unwrap();
        assert_eq!(extracted.video_bytes, mp4.as_slice());
        assert_eq!(extracted.presentation_timestamp_us, 920_000);
        assert!(extracted.jpeg_bytes.ends_with(&[0xFF, 0xD9]));
    }

    #[test]
    fn extracts_samsung_motionphoto_data_trailer() {
        let mp4 = b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom";
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9];
        bytes.extend_from_slice(b"MotionPhoto_Data");
        bytes.extend_from_slice(mp4);

        let extracted = extract_android_motion_photo(&bytes).unwrap();
        assert_eq!(extracted.video_bytes, mp4.as_slice());
        assert_eq!(extracted.jpeg_bytes, vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]);
    }

    #[test]
    fn rejects_plain_jpeg_without_motion_video() {
        let plain = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x06, b'J', b'F', b'I', b'F', 0xFF, 0xD9];
        assert_eq!(
            extract_android_motion_photo(&plain),
            Err(MotionPhotoError::MissingXmp)
        );
    }

    #[test]
    fn replaces_preexisting_xmp_segment_while_keeping_exif() {
        let old_xmp = b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>old</x:xmpmeta>";
        let old_len = (old_xmp.len() + 2) as u16;
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x06, b'E', b'x', b'i', b'f'];
        jpeg.extend_from_slice(&[0xFF, 0xE1]);
        jpeg.extend_from_slice(&old_len.to_be_bytes());
        jpeg.extend_from_slice(old_xmp);
        jpeg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]);

        let mp4 = b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom";
        let motion = build_android_motion_photo(&jpeg, mp4, 1.25).unwrap();
        let info = verify_android_motion_photo(&motion).unwrap();
        assert_eq!(info.presentation_timestamp_us, 1_250_000);
        assert!(motion.windows(4).any(|w| w == b"Exif"));
    }

    #[test]
    fn rejects_non_jpeg_and_corrupted_video_payload() {
        assert_eq!(
            build_android_motion_photo(b"PNG", b"\x00\x00\x00\x08ftyp", 1.0),
            Err(MotionPhotoError::NotAJpeg)
        );
        let jpeg = [0xFF, 0xD8, 0xFF, 0xD9];
        let bad_mp4 = b"NOT_AN_MP4_BOX";
        let built = build_android_motion_photo(&jpeg, bad_mp4, 0.5).unwrap();
        assert_eq!(
            verify_android_motion_photo(&built),
            Err(MotionPhotoError::InvalidVideoPayload)
        );
    }
}
