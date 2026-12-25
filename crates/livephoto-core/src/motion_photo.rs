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

/// Builds an Android Motion Photo `.jpg` by injecting XMP v2 + v1 metadata into `jpeg_bytes`
/// and appending `mp4_bytes` immediately after the JPEG EOI.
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
    let video_len = mp4_bytes.len();

    let xmp_xml = format!(
        concat!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"LivePhoto Studio\">",
            "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
            "<rdf:Description rdf:about=\"\" ",
            "xmlns:GCamera=\"http://ns.google.com/photos/1.0/camera/\" ",
            "xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" ",
            "xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" ",
            "GCamera:MotionPhoto=\"1\" ",
            "GCamera:MotionPhotoVersion=\"1\" ",
            "GCamera:MotionPhotoPresentationTimestampUs=\"{pts_us}\" ",
            "GCamera:MicroVideo=\"1\" ",
            "GCamera:MicroVideoVersion=\"1\" ",
            "GCamera:MicroVideoOffset=\"{video_len}\" ",
            "GCamera:MicroVideoPresentationTimestampUs=\"{pts_us}\">",
            "<Container:Directory>",
            "<rdf:Seq>",
            "<rdf:li rdf:parseType=\"Resource\">",
            "<Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\" Item:Length=\"0\" Item:Padding=\"0\"/>",
            "</rdf:li>",
            "<rdf:li rdf:parseType=\"Resource\">",
            "<Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"{video_len}\" Item:Padding=\"0\"/>",
            "</rdf:li>",
            "</rdf:Seq>",
            "</Container:Directory>",
            "</rdf:Description>",
            "</rdf:RDF>",
            "</x:xmpmeta>"
        ),
        pts_us = pts_us,
        video_len = video_len,
    );

    const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    let payload_len = XMP_HEADER.len() + xmp_xml.len();
    let segment_len = (payload_len + 2) as u16;

    // Strip any pre-existing XMP APP1 segment (e.g. carried over from HEIC by ImageIO/sips)
    // so our Motion Photo XMP is always the first and only XMP APP1 segment, while keeping EXIF.
    let (cleaned_jpeg, insert_pos) = strip_existing_xmp_and_find_insert(jpeg_bytes, XMP_HEADER);
    let mut out = Vec::with_capacity(cleaned_jpeg.len() + 4 + payload_len + mp4_bytes.len());
    out.extend_from_slice(&cleaned_jpeg[..insert_pos]);
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&segment_len.to_be_bytes());
    out.extend_from_slice(XMP_HEADER);
    out.extend_from_slice(xmp_xml.as_bytes());
    out.extend_from_slice(&cleaned_jpeg[insert_pos..]);
    out.extend_from_slice(mp4_bytes);
    Ok(out)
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
    let jpeg_size = bytes.len() - video_size;
    let video_slice = &bytes[jpeg_size..];
    if &video_slice[4..8] != b"ftyp" {
        return Err(MotionPhotoError::InvalidVideoPayload);
    }

    Ok(MotionPhotoInfo {
        jpeg_size,
        video_size,
        presentation_timestamp_us,
    })
}

/// Extracts the still JPEG and embedded MP4 payload from an Android Motion Photo `.jpg`.
///
/// Supports Google Motion Photo v2 (`Container:Directory` `Item:Length`), legacy MicroVideo v1
/// (`GCamera:MicroVideoOffset` / `Camera:MicroVideoOffset`), Samsung's `MotionPhoto_Data` trailer,
/// and generic JPEG-EOI + ISO BMFF `ftyp` concatenation.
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
                return Ok(ExtractedMotionPhoto {
                    jpeg_bytes: bytes[..jpeg_end].to_vec(),
                    video_bytes: bytes[video_start..].to_vec(),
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
            return Ok(ExtractedMotionPhoto {
                jpeg_bytes: bytes[..jpeg_end].to_vec(),
                video_bytes: bytes[video_start..].to_vec(),
                presentation_timestamp_us,
            });
        }
    }

    // 3. Fallback: find an ISO BMFF `ftyp` box appended after a JPEG EOI (`FF D9`).
    if let Some(video_start) = find_appended_mp4_after_eoi(bytes) {
        let jpeg_end = trim_jpeg_end(&bytes[..video_start]);
        return Ok(ExtractedMotionPhoto {
            jpeg_bytes: bytes[..jpeg_end].to_vec(),
            video_bytes: bytes[video_start..].to_vec(),
            presentation_timestamp_us,
        });
    }

    if xmp.is_none() {
        Err(MotionPhotoError::MissingXmp)
    } else {
        Err(MotionPhotoError::InvalidVideoPayload)
    }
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
        assert_eq!(&motion[info.jpeg_size..], mp4.as_slice());
        // Check JPEG EOI immediately precedes the appended MP4
        assert_eq!(&motion[info.jpeg_size - 2..info.jpeg_size], &[0xFF, 0xD9]);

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
