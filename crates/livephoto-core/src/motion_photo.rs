//! Android Motion Photos: one JPEG with an MP4 behind it. Every app writes and reads them with this file.
//!
//! Google describes the video in an XMP segment (`Container:Directory`, and `MicroVideo` for older galleries), Samsung in
//! a trailer at the end of the file. A photo or video is never held in memory: only the head of the JPEG is, and the rest
//! passes through in pieces of 64 KiB.

use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Sizes in bytes, and the moment of the main frame in microseconds: -1 when the photo does not say it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionPhotoInfo {
    pub jpeg_size: u64,
    pub video_size: u64,
    pub presentation_timestamp_us: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum MotionPhotoError {
    #[error("the cover is not a JPEG")]
    NotAJpeg,
    #[error("the paired video is not an MP4")]
    NotAnMp4,
    #[error("the video is too large for a moving photo")]
    VideoTooLarge,
    #[error("the photo holds no video")]
    NotAMotionPhoto,
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// `date` is `yyyy:MM:dd HH:mm:ss` and `offset` is `+08:00`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoDates {
    pub date: String,
    pub offset: String,
}

impl PhotoDates {
    pub fn now() -> Self {
        let now = chrono::Local::now();
        Self { date: now.format("%Y:%m:%d %H:%M:%S").to_string(), offset: now.format("%:z").to_string() }
    }
}

const PIECE: usize = 64 * 1024;
const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const MOTION_DATA_TAG: [u8; 4] = [0, 0, 0x30, 0x0A];
const MOTION_VERSION_TAG: [u8; 4] = [0, 0, 0x31, 0x0A];
const MOTION_DATA_NAME: &[u8] = b"MotionPhoto_Data";
const MOTION_VERSION_NAME: &[u8] = b"MotionPhoto_Version";
const MOTION_VERSION: &[u8] = b"mpv3";

/// Writes a Motion Photo to `output` and reads it back. On an error nothing is left there. `dates` are set in the new
/// photo only, because galleries sort by them.
pub fn write_motion_photo_file(
    photo: &Path,
    video: &Path,
    keyframe_offset_sec: f64,
    dates: Option<&PhotoDates>,
    output: &Path,
) -> Result<MotionPhotoInfo, MotionPhotoError> {
    let (photo, video) = (File::open(photo)?, File::open(video)?);
    let made = File::create(output)?;
    let write = || {
        let expected = video.metadata()?.len();
        let mut out = BufWriter::with_capacity(PIECE, made);
        write_motion_photo(photo, video, keyframe_offset_sec, dates, &mut out)?;
        out.flush()?;
        drop(out);
        let info = inspect_motion_photo_file(output)?;
        if info.video_size == expected { Ok(info) } else { Err(MotionPhotoError::NotAMotionPhoto) }
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(output);
    })
}

pub fn inspect_motion_photo_file(photo: &Path) -> Result<MotionPhotoInfo, MotionPhotoError> {
    inspect_motion_photo(&mut File::open(photo)?)
}

/// Takes a Motion Photo apart into new files. The photo becomes an ordinary one: its marks of a moving one are switched
/// off. On an error neither file is left.
pub fn split_motion_photo_file(
    motion_photo: &Path,
    photo_out: Option<&Path>,
    video_out: Option<&Path>,
) -> Result<MotionPhotoInfo, MotionPhotoError> {
    let mut file = File::open(motion_photo)?;
    let found = locate(&mut file)?;
    let mut write = || {
        if let Some(path) = photo_out {
            let mut out = File::create(path)?;
            let (mut head, rest) = read_head(&mut file, found.jpeg_end)?;
            switch_marks_off(&mut head);
            out.write_all(&head)?;
            copy_range(&mut file, rest, found.jpeg_end, &mut out)?;
        }
        if let Some(path) = video_out {
            copy_range(&mut file, found.video_start, found.video_end, &mut File::create(path)?)?;
        }
        Ok(found.info())
    };
    write().inspect_err(|_| {
        for path in [photo_out, video_out].into_iter().flatten() {
            let _ = fs::remove_file(path);
        }
    })
}

/// Sets the dates inside a JPEG file. Nothing moves and only its head is written, so the photo stays complete.
pub fn set_photo_file_dates(photo: &Path, dates: &PhotoDates) -> Result<(), MotionPhotoError> {
    let mut file = fs::OpenOptions::new().read(true).write(true).open(photo)?;
    let length = file.metadata()?.len();
    let (mut head, _) = read_head(&mut file, length)?;
    let before = head.clone();
    set_jpeg_dates(&mut head, dates);
    if head != before {
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&head)?;
    }
    Ok(())
}

/// Whether a file begins like an MP4. A QuickTime file, whose brand is `qt  `, is shown as a still by Android galleries.
pub fn is_plain_mp4(video: &Path) -> bool {
    let mut start = [0; 16];
    File::open(video).and_then(|mut file| {
        let length = file.metadata()?.len();
        file.read_exact(&mut start).map(|()| is_video_start(&start, length) && &start[8..12] != b"qt  ")
    }).unwrap_or(false)
}

/// Writes the photo, its marks, the video and Samsung's trailer:
///
/// ```text
/// [JPEG … FF D9]
/// [00 00 30 0A | 16 | "MotionPhoto_Data" | video]        24 + V bytes
/// [00 00 31 0A | 19 | "MotionPhoto_Version" | "mpv3"]    31 bytes
/// ["SEFH" | 107 | 2 | entry | entry | 36 | "SEFT"]       44 bytes
/// ```
///
/// For Google the padding behind the photo is 24, and the video reaches to the end of the file: V + 75.
pub fn write_motion_photo(
    mut photo: impl Read + Seek,
    mut video: impl Read + Seek,
    keyframe_offset_sec: f64,
    dates: Option<&PhotoDates>,
    out: &mut impl Write,
) -> Result<(), MotionPhotoError> {
    const PADDING: u64 = 8 + MOTION_DATA_NAME.len() as u64;
    const VERSION_LENGTH: u32 = 8 + (MOTION_VERSION_NAME.len() + MOTION_VERSION.len()) as u32;
    const DIRECTORY_LENGTH: u32 = 36;

    let photo_length = photo.seek(SeekFrom::End(0))?;
    let (mut head, rest) = read_head(&mut photo, photo_length)?;
    let video_length = video.seek(SeekFrom::End(0))?;
    let mut start = Vec::new();
    video.seek(SeekFrom::Start(0))?;
    video.by_ref().take(16).read_to_end(&mut start)?;
    if !is_video_start(&start, video_length) || &start[8..12] == b"qt  " {
        return Err(MotionPhotoError::NotAnMp4);
    }
    // The trailer counts with 32 bits, and Android apps with signed ones.
    let data_length = u32::try_from(video_length + PADDING)
        .ok()
        .filter(|length| *length < i32::MAX as u32 - 1024)
        .ok_or(MotionPhotoError::VideoTooLarge)?;

    if let Some(dates) = dates {
        set_jpeg_dates(&mut head, dates);
    }
    let time = if keyframe_offset_sec.is_finite() && keyframe_offset_sec >= 0.0 {
        (keyframe_offset_sec * 1_000_000.0).round() as i64
    } else {
        -1
    };
    let xmp = motion_xmp(time, video_length + u64::from(VERSION_LENGTH + DIRECTORY_LENGTH + 8), PADDING);
    // An XMP segment that is there already, as from ImageIO, would hide ours. EXIF is kept.
    let (head, place) = without_xmp(&add_brand_exif(&head));
    out.write_all(&head[..place])?;
    out.write_all(&[0xFF, 0xE1])?;
    out.write_all(&((XMP_HEADER.len() + xmp.len() + 2) as u16).to_be_bytes())?;
    out.write_all(XMP_HEADER)?;
    out.write_all(xmp.as_bytes())?;
    out.write_all(&head[place..])?;
    copy_range(&mut photo, rest, photo_length, out)?;

    out.write_all(&MOTION_DATA_TAG)?;
    out.write_all(&(MOTION_DATA_NAME.len() as u32).to_le_bytes())?;
    out.write_all(MOTION_DATA_NAME)?;
    copy_range(&mut video, 0, video_length, out)?;
    out.write_all(&MOTION_VERSION_TAG)?;
    out.write_all(&(MOTION_VERSION_NAME.len() as u32).to_le_bytes())?;
    out.write_all(MOTION_VERSION_NAME)?;
    out.write_all(MOTION_VERSION)?;

    out.write_all(b"SEFH")?;
    for number in [107u32, 2] {
        out.write_all(&number.to_le_bytes())?;
    }
    // Each entry says how far before the directory its data begins, and how long it is.
    for (tag, back, length) in [
        (MOTION_DATA_TAG, data_length + VERSION_LENGTH, data_length),
        (MOTION_VERSION_TAG, VERSION_LENGTH, VERSION_LENGTH),
    ] {
        out.write_all(&tag)?;
        out.write_all(&back.to_le_bytes())?;
        out.write_all(&length.to_le_bytes())?;
    }
    out.write_all(&DIRECTORY_LENGTH.to_le_bytes())?;
    out.write_all(b"SEFT")?;
    Ok(())
}

fn motion_xmp(time: i64, video_length: u64, padding: u64) -> String {
    let brands = brand_xmp(time, video_length);
    format!(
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
            "GCamera:MotionPhotoPresentationTimestampUs=\"{time}\" ",
            "GCamera:MicroVideo=\"1\" ",
            "GCamera:MicroVideoVersion=\"1\" ",
            "GCamera:MicroVideoOffset=\"{video_length}\" ",
            "GCamera:MicroVideoPresentationTimestampUs=\"{time}\">",
            "<Container:Directory>",
            "<rdf:Seq>",
            "<rdf:li rdf:parseType=\"Resource\">",
            "<Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\" Item:Length=\"0\" Item:Padding=\"{padding}\"/>",
            "</rdf:li>",
            "<rdf:li rdf:parseType=\"Resource\">",
            "<Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"{video_length}\" Item:Padding=\"0\"/>",
            "</rdf:li>",
            "</rdf:Seq>",
            "</Container:Directory>",
            "</rdf:Description>",
            "</rdf:RDF>",
            "</x:xmpmeta>"
        ),
        brands = brands,
        time = time,
        padding = padding,
        video_length = video_length,
    )
}

/// Xiaomi's EXIF mark of a moving photo.
const XIAOMI: usize = 0x8897;

/// What the galleries of OPPO (`OpCamera`) and vivo (`VCamera`) look for besides Google's fields. Tested against
/// `spec/android-brands.json`, which says where the names come from. No such phone has confirmed them yet.
fn brand_xmp(pts_us: i64, video_length: u64) -> String {
    format!(
        concat!(
            "xmlns:OpCamera=\"http://ns.oplus.com/photos/1.0/camera/\" ",
            "xmlns:VCamera=\"http://ns.vivo.com/photos/1.0/camera/\" ",
            "OpCamera:MotionPhotoPrimaryPresentationTimestampUs=\"{pts_us}\" ",
            "OpCamera:MotionPhotoOwner=\"oplus\" ",
            "OpCamera:OLivePhotoVersion=\"2\" ",
            "OpCamera:VideoLength=\"{video_length}\" ",
            "VCamera:VMotionPhotoVersion=\"1\" ",
            "VCamera:VMotionPhotoSource=\"1\" ",
            "VCamera:VMediaKitVersion=\"1\" ",
        ),
        pts_us = pts_us,
        video_length = video_length,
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
    const XIAOMI: u16 = self::XIAOMI as u16;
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

/// Sets the dates inside a JPEG. Galleries sort by them, so a photo that was just sent would otherwise be hidden between
/// old ones. Without such dates a gallery uses the time of the file, which is right already. Every value keeps its length,
/// so nothing moves inside the file.
fn set_jpeg_dates(jpeg: &mut [u8], PhotoDates { date, offset }: &PhotoDates) {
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

/// Where the parts of a Motion Photo lie in its file.
struct Parts {
    jpeg_end: u64,
    video_start: u64,
    video_end: u64,
    time: i64,
}

impl Parts {
    fn info(&self) -> MotionPhotoInfo {
        MotionPhotoInfo {
            jpeg_size: self.jpeg_end,
            video_size: self.video_end - self.video_start,
            presentation_timestamp_us: self.time,
        }
    }
}

pub fn inspect_motion_photo(photo: &mut (impl Read + Seek)) -> Result<MotionPhotoInfo, MotionPhotoError> {
    locate(photo).map(|parts| parts.info())
}

/// Finds the video of any brand: by the length in the XMP, or else as the first MP4 behind the end of a picture.
fn locate(file: &mut (impl Read + Seek)) -> Result<Parts, MotionPhotoError> {
    let length = file.seek(SeekFrom::End(0))?;
    let (head, _) = read_head(file, length)?;
    let xmp = xmp_segment(&head);
    let time = xmp.as_deref().and_then(presentation_time).unwrap_or(-1);
    let mut video_start = None;
    let ends: Vec<u64> = xmp.as_deref().map(video_lengths).unwrap_or_default();
    let starts = || ends.iter().filter_map(|from_end| length.checked_sub(*from_end)).filter(|start| *start >= 4);
    for start in starts() {
        video_start = video_start.or(first_video(file, start, start, length)?);
    }
    // Some phones put a few bytes between the photo and the video without saying so.
    for start in starts() {
        video_start = video_start.or(first_video(file, start.saturating_sub(64).max(4), start + 64, length)?);
    }
    let video_start = match video_start {
        Some(start) => start,
        None => video_behind_photo(file, length)?.ok_or(MotionPhotoError::NotAMotionPhoto)?,
    };
    Ok(Parts {
        jpeg_end: picture_end(file, video_start)?,
        video_start,
        video_end: end_before_trailer(file, video_start, length)?,
        time,
    })
}

/// The JPEG up to its picture data, and where the rest of the file begins.
fn read_head(photo: &mut (impl Read + Seek), length: u64) -> Result<(Vec<u8>, u64), MotionPhotoError> {
    let mut head = vec![0; 2];
    photo.seek(SeekFrom::Start(0))?;
    if length < 4 || photo.read_exact(&mut head).is_err() || head != [0xFF, 0xD8] {
        return Err(MotionPhotoError::NotAJpeg);
    }
    loop {
        let at = head.len() as u64;
        let mut start = [0; 4];
        if at + 4 > length {
            break;
        }
        photo.read_exact(&mut start)?;
        let size = u64::from(u16::from_be_bytes([start[2], start[3]]));
        if start[0] != 0xFF || matches!(start[1], 0xDA | 0xD9) || size < 2 || at + 2 + size > length {
            break;
        }
        head.extend_from_slice(&start);
        photo.by_ref().take(size - 2).read_to_end(&mut head)?;
    }
    let rest = head.len() as u64;
    Ok((head, rest))
}

/// Copies a part of a file. A file that ends too early is an error.
fn copy_range(from: &mut (impl Read + Seek), start: u64, end: u64, to: &mut impl Write) -> io::Result<()> {
    from.seek(SeekFrom::Start(start))?;
    let mut piece = [0; PIECE];
    let mut left = end.saturating_sub(start);
    while left > 0 {
        let size = left.min(PIECE as u64) as usize;
        from.read_exact(&mut piece[..size])?;
        to.write_all(&piece[..size])?;
        left -= size as u64;
    }
    Ok(())
}

/// The segments of a head from [`read_head`]: marker, body, and the whole segment.
fn segments(head: &[u8]) -> impl Iterator<Item = (u8, &[u8], &[u8])> {
    let mut at = 2;
    std::iter::from_fn(move || {
        let size = usize::from(u16::from_be_bytes([*head.get(at + 2)?, *head.get(at + 3)?]));
        let whole = head.get(at..at + 2 + size)?;
        at += whole.len();
        Some((whole[1], whole.get(4..)?, whole))
    })
}

fn xmp_segment(head: &[u8]) -> Option<String> {
    segments(head)
        .find(|(marker, body, _)| *marker == 0xE1 && body.starts_with(XMP_HEADER))
        .map(|(_, body, _)| String::from_utf8_lossy(&body[XMP_HEADER.len()..]).into_owned())
}

/// The head without its XMP segments, and where a new one belongs.
fn without_xmp(head: &[u8]) -> (Vec<u8>, usize) {
    let mut out = head[..2].to_vec();
    let mut place = None;
    for (marker, body, whole) in segments(head) {
        let is_xmp = marker == 0xE1 && body.starts_with(XMP_HEADER);
        if is_xmp || !matches!(marker, 0xE0 | 0xE1) {
            place = place.or(Some(out.len()));
        }
        if !is_xmp {
            out.extend_from_slice(whole);
        }
    }
    let place = place.unwrap_or(out.len());
    (out, place)
}

fn presentation_time(xmp: &str) -> Option<i64> {
    ["GCamera:MotionPhoto", "Camera:MotionPhoto", "GCamera:MicroVideo", "Camera:MicroVideo"]
        .iter()
        .find_map(|name| xmp_value(xmp, &format!("{name}PresentationTimestampUs"))?.parse().ok())
}

/// How far before the end of the file the video begins, by every field that says it.
fn video_lengths(xmp: &str) -> Vec<u64> {
    let mut found = Vec::new();
    let mut rest = xmp;
    // An item is one tag with attributes, or a tag around other tags.
    while let Some(start) = rest.find("<Container:Item") {
        let item = &rest[start..];
        let next = item[1..].find("<Container:Item").map_or(item.len(), |at| at + 1);
        let item = &item[..next];
        rest = &rest[start + next..];
        let is = |name: &str, wanted: &str| xmp_value(item, name).is_some_and(|value| value.eq_ignore_ascii_case(wanted));
        if is("Item:Semantic", "MotionPhoto") || is("Item:Mime", "video/mp4") || is("Item:Mime", "video/quicktime") {
            let number = |name: &str| xmp_value(item, name).and_then(|value| value.parse::<u64>().ok()).unwrap_or(0);
            let length = number("Item:Length");
            found.extend([length.saturating_add(number("Item:Padding")), length]);
        }
    }
    found.extend(
        ["GCamera:MicroVideoOffset", "Camera:MicroVideoOffset"].iter().filter_map(|name| xmp_value(xmp, name)?.parse::<u64>().ok()),
    );
    found.retain(|length| *length >= 16);
    found.dedup();
    found
}

/// A value written as `name="value"`, `name='value'` or `<name>value</name>`.
fn xmp_value<'a>(xmp: &'a str, name: &str) -> Option<&'a str> {
    let between = |open: String, close: &str| {
        let start = xmp.find(&open)? + open.len();
        Some(xmp[start..start + xmp[start..].find(close)?].trim())
    };
    between(format!("{name}=\""), "\"")
        .or_else(|| between(format!("{name}='"), "'"))
        .or_else(|| between(format!("<{name}>"), "<"))
}

/// Whether the 16 bytes `start` begin an MP4 or QuickTime file of which `length` bytes are left.
fn is_video_start(start: &[u8], length: u64) -> bool {
    let Some(start) = start.first_chunk::<16>() else { return false };
    let size = u64::from(u32::from_be_bytes([start[0], start[1], start[2], start[3]]));
    &start[4..8] == b"ftyp" && (16..=length).contains(&size) && start[8..12].iter().all(|byte| (b' '..=b'~').contains(byte))
}

/// The first place from `low` to `high` where a video begins.
fn first_video(file: &mut (impl Read + Seek), low: u64, high: u64, length: u64) -> io::Result<Option<u64>> {
    let mut near = Vec::new();
    file.seek(SeekFrom::Start(low))?;
    file.by_ref().take(high - low + 16).read_to_end(&mut near)?;
    Ok(near.windows(16).zip(low..=high).find(|(start, at)| is_video_start(start, length - at)).map(|(_, at)| at))
}

/// The first video behind the end of a picture or behind Samsung's name for it.
fn video_behind_photo(file: &mut (impl Read + Seek), length: u64) -> io::Result<Option<u64>> {
    let (mut at, mut piece, mut is_behind) = (2, Vec::new(), false);
    file.seek(SeekFrom::Start(at))?;
    while file.by_ref().take(PIECE as u64).read_to_end(&mut piece)? > 0 {
        for (place, start) in piece.windows(16).enumerate() {
            is_behind = is_behind || start.starts_with(&[0xFF, 0xD9]) || start == MOTION_DATA_NAME;
            if is_behind && is_video_start(start, length - at - place as u64) {
                return Ok(Some(at + place as u64));
            }
        }
        // A video may begin in this piece and end in the next one.
        let done = piece.len().saturating_sub(15);
        piece.drain(..done);
        at += done as u64;
    }
    Ok(None)
}

/// Behind the last end mark (`FF D9`) before the video. What lies between belongs to a trailer.
fn picture_end(file: &mut (impl Read + Seek), video_start: u64) -> io::Result<u64> {
    let mut end = video_start;
    while end >= 2 {
        let start = end.saturating_sub(PIECE as u64);
        let mut piece = vec![0; (end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut piece)?;
        if let Some(found) = piece.windows(2).rposition(|pair| pair == [0xFF, 0xD9]) {
            return Ok(start + found as u64 + 2);
        }
        if start == 0 {
            break;
        }
        end = start + 1;
    }
    Ok(video_start)
}

/// Where the video ends: before Samsung's trailer when there is one that names it, otherwise with the file.
fn end_before_trailer(file: &mut (impl Read + Seek), video_start: u64, length: u64) -> io::Result<u64> {
    const LARGEST_DIRECTORY: u64 = 64 * 1024;
    let mut foot = [0; 8];
    file.seek(SeekFrom::Start(length.saturating_sub(8)))?;
    file.read_exact(&mut foot)?;
    let size = u64::from(u32::from_le_bytes([foot[0], foot[1], foot[2], foot[3]]));
    let Some(start) = length.checked_sub(8 + size) else { return Ok(length) };
    if &foot[4..] != b"SEFT" || !(12..=LARGEST_DIRECTORY).contains(&size) {
        return Ok(length);
    }
    let mut directory = vec![0; size as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut directory)?;
    if !directory.starts_with(b"SEFH") {
        return Ok(length);
    }
    let number = |entry: &[u8], at: usize| u64::from(u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]));
    let named = directory[12..].as_chunks::<12>().0.iter().filter(|entry| entry.starts_with(&MOTION_DATA_TAG)).find_map(|entry| {
        let from = start.checked_sub(number(entry, 4))?;
        let end = from + number(entry, 8);
        (from <= video_start && video_start < end && end <= start).then_some(end)
    });
    Ok(named.unwrap_or(length))
}

/// Makes the head of a Motion Photo that of an ordinary photo. Every byte keeps its place, so a brightness map behind the
/// picture still fits.
fn switch_marks_off(head: &mut [u8]) {
    const SWITCHES: [&str; 5] = [
        "Camera:MotionPhoto", "Camera:MicroVideo", "OpCamera:OLivePhotoVersion", "VCamera:VMotionPhotoVersion",
        "VCamera:VMotionPhotoSource",
    ];
    const OPPO: &[u8] = b"ASCII\0\0\0oplus_";
    let mut places = Vec::new();
    let mut at = 2;
    for (marker, body, whole) in segments(head) {
        let start = at + 4;
        at += whole.len();
        if marker != 0xE1 {
            continue;
        }
        if body.starts_with(XMP_HEADER) {
            for name in SWITCHES {
                for quote in *b"\"'" {
                    let wanted = [name.as_bytes(), &[b'=', quote]].concat();
                    places.extend(
                        body.windows(wanted.len() + 2)
                            .enumerate()
                            .filter(|(_, text)| text.starts_with(&wanted) && text[wanted.len()].is_ascii_digit() && text.ends_with(&[quote]))
                            .map(|(found, _)| (start + found + wanted.len(), b'0')),
                    );
                }
            }
        } else if body.starts_with(b"Exif\0\0") {
            if let Some(found) = body.windows(OPPO.len()).position(|text| text == OPPO) {
                let digits = body[found + OPPO.len()..].iter().take_while(|byte| byte.is_ascii_digit()).count();
                places.extend((found + 8..found + OPPO.len() + digits).map(|place| (start + place, 0)));
            }
            places.extend(xiaomi_value(&body[6..]).map(|place| (start + 6 + place, 0)));
        }
    }
    for (place, value) in places {
        head[place] = value;
    }
}

/// Where the value of Xiaomi's mark lies in the TIFF data of an EXIF segment.
fn xiaomi_value(tiff: &[u8]) -> Option<usize> {
    let little = tiff.starts_with(b"II");
    let number = |at: usize, size: usize| -> Option<usize> {
        let bytes = tiff.get(at..at.checked_add(size)?)?;
        let add = |sum: usize, byte: &u8| sum << 8 | usize::from(*byte);
        Some(if little { bytes.iter().rev().fold(0, add) } else { bytes.iter().fold(0, add) })
    };
    let find = |directory: usize, tag: usize| {
        (0..number(directory, 2)?).map(|entry| directory + 2 + entry * 12).find(|at| number(*at, 2) == Some(tag))
    };
    let exif = number(find(number(4, 4)?, 0x8769)? + 8, 4)?;
    Some(find(exif, XIAOMI)? + 8).filter(|place| *place < tiff.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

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

    const MP4: &[u8] = b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom";
    const JPEG: &[u8] = &[
        0xFF, 0xD8, 0xFF, 0xE0, 0, 6, b'J', b'F', b'I', b'F', 0xFF, 0xDA, 0, 2, 0xFF, 0xD9,
    ];

    fn built(jpeg: &[u8], video: &[u8], keyframe: f64) -> Result<Vec<u8>, MotionPhotoError> {
        let mut out = Vec::new();
        write_motion_photo(Cursor::new(jpeg), Cursor::new(video), keyframe, None, &mut out)?;
        Ok(out)
    }

    /// The photo, the video and the time in a Motion Photo.
    fn split(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>, i64), MotionPhotoError> {
        let parts = locate(&mut Cursor::new(bytes))?;
        let video = bytes[parts.video_start as usize..parts.video_end as usize].to_vec();
        Ok((bytes[..parts.jpeg_end as usize].to_vec(), video, parts.time))
    }

    /// A photo of another app: its XMP, some padding, the video and a trailer.
    fn foreign(xmp: &str, padding: &[u8], trailer: &[u8]) -> Vec<u8> {
        let size = (XMP_HEADER.len() + xmp.len() + 2) as u16;
        [&[0xFF, 0xD8, 0xFF, 0xE1][..], &size.to_be_bytes(), XMP_HEADER, xmp.as_bytes(), &JPEG[10..], padding, MP4, trailer].concat()
    }

    fn folder() -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("lp-motion-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn dates() -> PhotoDates {
        PhotoDates { date: "2026:12:28 17:00:00".into(), offset: "+08:00".into() }
    }

    #[test]
    fn a_sent_photo_gets_the_date_it_was_sent() {
        for little in [true, false] {
            let mut jpeg = dated_jpeg(little);
            let length = jpeg.len();
            set_jpeg_dates(&mut jpeg, &dates());
            let text = String::from_utf8_lossy(&jpeg);
            assert_eq!(text.matches("2026:12:28 17:00:00").count(), 2, "{text}");
            assert!(text.contains("+08:00") && !text.contains("2019") && !text.contains("+01:00"), "{text}");
            assert_eq!(jpeg.len(), length);
        }
        // Damaged or missing EXIF changes nothing.
        let whole = dated_jpeg(true);
        for length in 0..whole.len() {
            set_jpeg_dates(&mut whole[..length].to_vec(), &dates());
        }
    }

    #[test]
    fn google_and_samsung_find_the_same_video() {
        let motion = built(JPEG, MP4, 1.875).unwrap();
        let info = inspect_motion_photo(&mut Cursor::new(&motion)).unwrap();
        assert_eq!((info.video_size, info.presentation_timestamp_us), (MP4.len() as u64, 1_875_000));
        let end = info.jpeg_size as usize;
        assert_eq!(&motion[end - 2..end], &[0xFF, 0xD9]);
        assert_eq!(&motion[end..end + 4], &MOTION_DATA_TAG);
        assert_eq!(&motion[end + 8..end + 24], MOTION_DATA_NAME);
        assert_eq!(&motion[end + 24..end + 24 + MP4.len()], MP4);
        let text = String::from_utf8_lossy(&motion);
        assert!(text.contains(&format!("Item:Length=\"{}\"", MP4.len() + 75)) && text.contains("Item:Padding=\"24\""));
        // Samsung's directory: each entry says how far before it its data begins.
        let directory = motion.len() - 44;
        let number = |at: usize| u32::from_le_bytes(motion[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&motion[directory..directory + 4], number(directory + 4), number(directory + 8)), (&b"SEFH"[..], 107, 2));
        assert_eq!(directory - number(directory + 16), end);
        assert_eq!(number(directory + 20), 24 + MP4.len());
        assert_eq!(&motion[directory - number(directory + 28)..][..4], &MOTION_VERSION_TAG);
        assert_eq!((number(motion.len() - 8), &motion[motion.len() - 4..]), (36, &b"SEFT"[..]));

        let (jpeg, video, time) = split(&motion).unwrap();
        assert_eq!((video.as_slice(), time), (MP4, 1_875_000));
        assert!(jpeg.starts_with(&[0xFF, 0xD8]) && jpeg.ends_with(&[0xFF, 0xD9]));
        assert_eq!(split(&built(JPEG, MP4, f64::NAN).unwrap()).unwrap().2, -1, "no main frame");
    }

    #[test]
    fn photos_of_other_apps_are_read() {
        let item = |rest: &str| format!("<Container:Directory><Container:Item Item:Semantic=\"Primary\" Item:Mime=\"image/jpeg\"/>{rest}</Container:Directory>");
        let length = MP4.len();
        let cases = [
            ("Pixel, without the old field", item(&format!("<Container:Item Item:Length=\"{length}\" Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\"/>")), 0),
            ("padding that counts", item(&format!("<Container:Item Item:Length=\"{}\" Item:Padding=\"8\" Item:Semantic=\"MotionPhoto\"/>", length - 8)), 0),
            ("padding that does not count", item(&format!("<Container:Item Item:Length=\"{length}\" Item:Padding=\"8\" Item:Semantic=\"MotionPhoto\"/>")), 0),
            ("single quotes", item(&format!("<Container:Item Item:Length='{length}' Item:Semantic='MotionPhoto'/>")), 0),
            ("elements", item(&format!("<Container:Item><Item:Semantic>MotionPhoto</Item:Semantic><Item:Length>{length}</Item:Length></Container:Item>")), 0),
            ("the old field only", format!("<rdf:Description Camera:MicroVideoOffset=\"{length}\">"), 0),
            ("a wrong length", format!("<rdf:Description GCamera:MicroVideoOffset=\"{}\">", length + 30), 0),
            ("a gap nobody mentions", "<rdf:Description/>".to_string(), 40),
        ];
        for (name, xmp, gap) in cases {
            let photo = foreign(&format!("{xmp}<x Camera:MotionPhotoPresentationTimestampUs=\"920000\"/>"), &vec![0; gap], b"");
            let (jpeg, video, time) = split(&photo).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!((video.as_slice(), time), (MP4, 920_000), "{name}");
            assert!(jpeg.ends_with(&[0xFF, 0xD9]), "{name}");
        }
        // Samsung without any XMP. The padding behind the name differs.
        for padding in [0, 9] {
            let photo = [&JPEG[..2], &JPEG[10..], MOTION_DATA_NAME, &vec![0; padding], MP4].concat();
            assert_eq!(split(&photo).unwrap(), ([&JPEG[..2], &JPEG[10..]].concat(), MP4.to_vec(), -1));
        }
    }

    #[test]
    fn a_video_is_found_wherever_the_pieces_meet() {
        let picture = |size: usize| [&JPEG[..14], &vec![7; size], &[0xFF, 0xD9]].concat();
        for shift in 0..40 {
            let photo = [picture(PIECE - 30 + shift), MP4.to_vec()].concat();
            let (jpeg, video, _) = split(&photo).unwrap();
            assert_eq!((jpeg.len(), video.as_slice()), (photo.len() - MP4.len(), MP4), "{shift}");
        }
    }

    #[test]
    fn a_photo_without_a_video_is_not_a_motion_photo() {
        assert!(matches!(split(JPEG), Err(MotionPhotoError::NotAMotionPhoto)));
        assert!(matches!(split(b"PNG and more"), Err(MotionPhotoError::NotAJpeg)));
        assert!(matches!(built(b"PNG", MP4, 1.0), Err(MotionPhotoError::NotAJpeg)));
        for video in [&b"NOT_AN_MP4_BOX__"[..], b"short", b"\x00\x00\x00\x14ftypqt  \x00\x00\x02\x00qt  "] {
            assert!(matches!(built(JPEG, video, 0.5), Err(MotionPhotoError::NotAnMp4)));
        }
        // No cut of a good photo may crash the reader.
        let motion = built(&dated_jpeg(true), MP4, 1.0).unwrap();
        for length in 0..motion.len() {
            let _ = split(&motion[..length]);
        }
    }

    #[test]
    fn an_old_xmp_segment_is_replaced_and_exif_is_kept() {
        let old = [XMP_HEADER, b"<x:xmpmeta>old</x:xmpmeta>"].concat();
        let dated = dated_jpeg(false);
        let jpeg = [&dated[..dated.len() - 2], &[0xFF, 0xE1], &(old.len() as u16 + 2).to_be_bytes(), &old, &JPEG[10..]].concat();
        let motion = built(&jpeg, MP4, 1.25).unwrap();
        let text = String::from_utf8_lossy(&motion);
        assert!(!text.contains("old</x") && text.contains("2019:05:04") && text.matches("<x:xmpmeta").count() == 1);
        assert_eq!(split(&motion).unwrap().2, 1_250_000);
    }

    #[test]
    fn a_split_photo_no_longer_says_that_it_moves() {
        let folder = folder();
        let (photo, video, moving) = (folder.join("a.jpg"), folder.join("a.mp4"), folder.join("moving.jpg"));
        fs::write(&photo, dated_jpeg(true)).unwrap();
        fs::write(&video, MP4).unwrap();
        let info = write_motion_photo_file(&photo, &video, 1.5, Some(&dates()), &moving).unwrap();
        assert_eq!(info, inspect_motion_photo_file(&moving).unwrap());
        assert!(String::from_utf8_lossy(&fs::read(&photo).unwrap()).contains("2019"), "the photo it was made from keeps its date");
        assert!(!String::from_utf8_lossy(&fs::read(&moving).unwrap()).contains("2019"));

        let (still, movie) = (folder.join("still.jpg"), folder.join("movie.mp4"));
        assert_eq!(split_motion_photo_file(&moving, Some(&still), Some(&movie)).unwrap(), info);
        assert_eq!(fs::read(&movie).unwrap(), MP4);
        let (still, moving_bytes) = (fs::read(&still).unwrap(), fs::read(&moving).unwrap());
        assert_eq!(still.len() as u64, info.jpeg_size);
        let text = String::from_utf8_lossy(&still);
        for mark in ["GCamera:MotionPhoto=\"0\"", "GCamera:MicroVideo=\"0\"", "OLivePhotoVersion=\"0\"", "VMotionPhotoVersion=\"0\"", "VMotionPhotoSource=\"0\""] {
            assert!(text.contains(mark), "{mark}");
        }
        assert!(!text.contains("oplus_"));
        let changed = still.iter().zip(&moving_bytes).filter(|(after, before)| after != before).count();
        assert_eq!(changed, 5 + "oplus_8388608".len() + 1, "only the marks change");

        // A failure leaves no file behind, and a photo that is no moving one is not written.
        let nothing = folder.join("nothing.jpg");
        assert!(write_motion_photo_file(&photo, &photo, 1.0, None, &nothing).is_err());
        assert!(split_motion_photo_file(&photo, Some(&nothing), None).is_err());
        assert!(!nothing.exists());
        set_photo_file_dates(&photo, &dates()).unwrap();
        assert!(String::from_utf8_lossy(&fs::read(&photo).unwrap()).contains("+08:00"));
        assert!(is_plain_mp4(&video) && !is_plain_mp4(&photo) && !is_plain_mp4(&nothing));
        fs::remove_dir_all(&folder).unwrap();
    }

    /// Reads and writes like a file, and remembers the largest piece it was asked for.
    struct Large<'a> {
        length: u64,
        at: u64,
        largest: &'a std::cell::Cell<usize>,
    }

    impl Read for Large<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let size = buffer.len().min((self.length - self.at) as usize);
            for (place, byte) in buffer[..size].iter_mut().enumerate() {
                *byte = MP4.get(self.at as usize + place).copied().unwrap_or(0);
            }
            self.at += size as u64;
            self.largest.set(self.largest.get().max(size));
            Ok(size)
        }
    }

    impl Seek for Large<'_> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.at = match to {
                SeekFrom::Start(at) => at,
                SeekFrom::End(back) => self.length.saturating_add_signed(back),
                SeekFrom::Current(on) => self.at.saturating_add_signed(on),
            };
            Ok(self.at)
        }
    }

    #[test]
    fn a_long_video_passes_through_in_small_pieces() {
        struct Counted(u64, usize);
        impl Write for Counted {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0 += bytes.len() as u64;
                self.1 = self.1.max(bytes.len());
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let largest = std::cell::Cell::new(0);
        let video = |length| Large { length, at: 0, largest: &largest };
        let mut out = Counted(0, 0);
        write_motion_photo(Cursor::new(JPEG), video(40 << 20), 1.0, None, &mut out).unwrap();
        assert!(out.0 > 40 << 20 && out.1 <= PIECE && largest.get() <= PIECE);
        let too_large = write_motion_photo(Cursor::new(JPEG), video(3 << 30), 1.0, None, &mut out);
        assert!(matches!(too_large, Err(MotionPhotoError::VideoTooLarge)));
    }
}
