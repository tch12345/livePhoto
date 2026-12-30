use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::models::{CheckStatus, MotionAnalysis, VideoMetadata};
use crate::wallpaper::{
    finished_fps_status, is_too_heavy, lock_screen_max_side, lock_screen_size, Verdict, LOCK_SCREEN_MAX_BIT_RATE,
};

/// Parsed QuickTime / ISO BMFF atoms extracted directly from a `.mov` file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MovAtomInspection {
    pub mvhd_timescale: u32,
    pub mvhd_creation_time: u64,
    pub mvhd_duration_ticks: u64,
    pub content_identifier: Option<String>,
    pub creation_date: Option<String>,
    pub has_still_image_time: bool,
    pub has_still_image_transform: bool,
    pub has_live_photo_info: bool,
    pub still_elst_start_ticks: Option<u64>,
    pub still_elst_duration_ticks: Option<u64>,
}

/// Parsed Apple EXIF / MakerNote metadata extracted directly from a `.jpg` or `.heic` still cover.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StillInspection {
    pub asset_id: Option<String>,
    pub has_exif_date: bool,
    pub exif_date: Option<String>,
}

/// Single official Apple `VCPSettlingEffectAnalyzer` / `Neutrino` / `FRC` telemetry flag.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppleAuditFlag {
    pub id: String,
    pub flag_name: String,
    /// The name comes from Apple's own analyzer (read from macOS 27.3). The others are this app's checks.
    pub is_apple: bool,
    /// `1` when Apple's settling analyzer would reject/flag this condition; `0` otherwise.
    pub value: u8,
    pub status: CheckStatus,
    pub measured: String,
    pub expected: String,
}

/// Complete official Apple Live Photo Lock Screen Settling Effect audit report measured from real files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LivePhotoAuditReport {
    pub can_enable_settling: bool,
    pub score: u8,
    pub mov_path: String,
    pub still_path: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_sec: f64,
    pub mvhd_timescale: u32,
    pub mov_asset_id: Option<String>,
    pub still_asset_id: Option<String>,
    pub still_time_sec: Option<f64>,
    pub timing_delta_ns: Option<i64>,
    pub pre_cover_frames: Option<u32>,
    pub total_frames: u32,
    pub hidden_preroll_frames: u32,
    /// Whether the movie holds everything the Lock Screen looks for.
    pub has_lock_screen_data: bool,
    pub flags: Vec<AppleAuditFlag>,
    pub apple_status_dump: String,
}

impl MovAtomInspection {
    /// Everything the Lock Screen looks for in the movie. Whether its ID is that of the photo is another question.
    pub fn has_lock_screen_data(&self) -> bool {
        self.content_identifier.is_some() && self.has_still_image_time && self.has_still_image_transform && self.has_live_photo_info
    }
}

impl LivePhotoAuditReport {
    pub fn verdict(&self) -> Verdict {
        match (self.can_enable_settling, self.score) {
            (false, _) => Verdict::Fail,
            // Every warning takes something off. Motion that could not be measured does not.
            (true, 100) => Verdict::Pass,
            (true, _) => Verdict::Risk,
        }
    }
}

/// Inputs gathered from reopening the real `.mov` and paired still file.
pub struct LiveAuditInput {
    pub mov_path: String,
    pub still_path: Option<String>,
    pub metadata: VideoMetadata,
    pub mov_atoms: MovAtomInspection,
    pub still_info: Option<StillInspection>,
    /// Exact displayed video frame presentation timestamps in seconds (`pts * time_base`).
    pub shown_frame_times: Vec<f64>,
    /// Total video packets including hidden negative-PTS pre-roll packets.
    pub all_packet_count: u32,
    /// Measured motion, when the scan worked.
    pub motion: Option<MotionAnalysis>,
}

// ---------------------------------------------------------------------------
// QuickTime / ISO BMFF Binary Box Parser
// ---------------------------------------------------------------------------

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    let slice = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64_be(data: &[u8], off: usize) -> Option<u64> {
    let slice = data.get(off..off + 8)?;
    Some(u64::from_be_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let slice = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

/// Iterates direct child ISO BMFF / QuickTime boxes inside `slice`, returning `(fourcc, payload_slice)`.
fn iter_boxes(slice: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= slice.len() {
        let Some(size32) = read_u32_be(slice, pos) else { break };
        let fourcc = [slice[pos + 4], slice[pos + 5], slice[pos + 6], slice[pos + 7]];
        let (box_size, header_len) = if size32 == 1 {
            let Some(size64) = read_u64_be(slice, pos + 8) else { break };
            (size64 as usize, 16usize)
        } else if size32 == 0 {
            (slice.len() - pos, 8usize)
        } else {
            (size32 as usize, 8usize)
        };
        if box_size < header_len || pos.saturating_add(box_size) > slice.len() {
            break;
        }
        out.push((fourcc, &slice[pos + header_len..pos + box_size]));
        pos += box_size;
    }
    out
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn parse_mvhd(payload: &[u8], out: &mut MovAtomInspection) {
    let Some(&version) = payload.first() else { return };
    if version == 0 {
        // version(1)+flags(3)+creation(4)+mod(4)+timescale(4)+duration(4)
        out.mvhd_creation_time = read_u32_be(payload, 4).unwrap_or(0) as u64;
        out.mvhd_timescale = read_u32_be(payload, 12).unwrap_or(0);
        out.mvhd_duration_ticks = read_u32_be(payload, 16).unwrap_or(0) as u64;
    } else if version == 1 {
        // version(1)+flags(3)+creation(8)+mod(8)+timescale(4)+duration(8)
        out.mvhd_creation_time = read_u64_be(payload, 4).unwrap_or(0);
        out.mvhd_timescale = read_u32_be(payload, 20).unwrap_or(0);
        out.mvhd_duration_ticks = read_u64_be(payload, 24).unwrap_or(0);
    }
}

fn parse_meta_keys_and_ilst(meta_payload: &[u8], out: &mut MovAtomInspection) {
    // QuickTime `meta` can be a FullBox (4-byte version/flags before children) or raw container.
    let children = {
        let direct = iter_boxes(meta_payload);
        if direct.iter().any(|(c, _)| c == b"keys" || c == b"ilst" || c == b"hdlr") {
            direct
        } else if meta_payload.len() > 4 {
            iter_boxes(&meta_payload[4..])
        } else {
            Vec::new()
        }
    };

    let mut keys: Vec<String> = Vec::new();
    for (fourcc, payload) in &children {
        if fourcc == b"keys" && payload.len() >= 8 {
            let entry_count = read_u32_be(payload, 4).unwrap_or(0) as usize;
            let mut pos = 8usize;
            for _ in 0..entry_count {
                let Some(key_size) = read_u32_be(payload, pos) else { break };
                let ks = key_size as usize;
                if ks < 8 || pos + ks > payload.len() {
                    break;
                }
                let key_name = String::from_utf8_lossy(&payload[pos + 8..pos + ks]).into_owned();
                keys.push(key_name);
                pos += ks;
            }
        }
    }

    for (fourcc, payload) in &children {
        if fourcc == b"ilst" {
            for (item_id_bytes, item_payload) in iter_boxes(payload) {
                let idx = u32::from_be_bytes(item_id_bytes) as usize;
                if idx == 0 || idx > keys.len() {
                    continue;
                }
                let key = &keys[idx - 1];
                for (sub_cc, data_payload) in iter_boxes(item_payload) {
                    if sub_cc == *b"data" && data_payload.len() > 8 {
                        let value = String::from_utf8_lossy(&data_payload[8..])
                            .trim_matches('\0')
                            .trim()
                            .to_string();
                        if key == "com.apple.quicktime.content.identifier" && !value.is_empty() {
                            out.content_identifier = Some(value);
                        } else if key == "com.apple.quicktime.creationdate" && !value.is_empty() {
                            out.creation_date = Some(value);
                        }
                    }
                }
            }
        }
    }
}

/// Parses an `elst` box on the `still-image-time` metadata track.
/// Returns `(empty_lead_in_ticks, active_sample_duration_ticks)`.
fn parse_elst(payload: &[u8]) -> Option<(u64, u64)> {
    let version = *payload.first()?;
    let entry_count = read_u32_be(payload, 4)? as usize;
    let mut pos = 8usize;
    let mut lead_in: u64 = 0;
    let mut active_dur: Option<u64> = None;

    for _ in 0..entry_count {
        let (seg_dur, media_time): (u64, i64) = if version == 0 {
            let d = read_u32_be(payload, pos)? as u64;
            let mt = read_u32_be(payload, pos + 4)? as i32 as i64;
            pos += 12;
            (d, mt)
        } else {
            let d = read_u64_be(payload, pos)?;
            let mt = read_u64_be(payload, pos + 8)? as i64;
            pos += 20;
            (d, mt)
        };
        if media_time < 0 && active_dur.is_none() {
            lead_in = lead_in.saturating_add(seg_dur);
        } else if active_dur.is_none() {
            active_dur = Some(seg_dur);
        }
    }
    Some((lead_in, active_dur.unwrap_or(1)))
}

fn inspect_trak(trak_payload: &[u8], out: &mut MovAtomInspection) {
    let has_still = contains_subslice(trak_payload, b"com.apple.quicktime.still-image-time");
    let has_transform =
        contains_subslice(trak_payload, b"com.apple.quicktime.live-photo-still-image-transform");
    let has_info = contains_subslice(trak_payload, b"com.apple.quicktime.live-photo-info");

    if has_still {
        out.has_still_image_time = true;
    }
    if has_transform {
        out.has_still_image_transform = true;
    }
    if has_info {
        out.has_live_photo_info = true;
    }

    if has_still {
        for (cc, child) in iter_boxes(trak_payload) {
            if cc == *b"edts" {
                for (sub_cc, elst_payload) in iter_boxes(child) {
                    if sub_cc == *b"elst" {
                        if let Some((start_ticks, dur_ticks)) = parse_elst(elst_payload) {
                            out.still_elst_start_ticks = Some(start_ticks);
                            out.still_elst_duration_ticks = Some(dur_ticks);
                        }
                    }
                }
            }
        }
    }
}

/// Inspects a QuickTime `.mov` byte slice directly for `mvhd`, `meta/keys/ilst`, and Lock Screen tracks.
pub fn inspect_mov_atoms(bytes: &[u8]) -> MovAtomInspection {
    let mut out = MovAtomInspection::default();
    for (fourcc, payload) in iter_boxes(bytes) {
        if fourcc == *b"moov" {
            for (child_cc, child_payload) in iter_boxes(payload) {
                match &child_cc {
                    b"mvhd" => parse_mvhd(child_payload, &mut out),
                    b"meta" => parse_meta_keys_and_ilst(child_payload, &mut out),
                    b"udta" => {
                        for (u_cc, u_payload) in iter_boxes(child_payload) {
                            if u_cc == *b"meta" {
                                parse_meta_keys_and_ilst(u_payload, &mut out);
                            }
                        }
                    }
                    b"trak" => inspect_trak(child_payload, &mut out),
                    _ => {}
                }
            }
        }
    }
    out
}

/// [`inspect_mov_atoms`] for a file. Only its `moov` box is read, never the pictures and the sound.
pub fn inspect_mov_file(path: &Path) -> io::Result<MovAtomInspection> {
    /// Tables of a short clip. A larger box is not a Live Photo.
    const LARGEST: u64 = 64 << 20;
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut at = 0;
    while at + 8 <= length {
        let mut head = [0; 16];
        let size = (length - at).min(16) as usize;
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head[..size])?;
        let box_size = match read_u32_be(&head, 0) {
            Some(0) => length - at,
            Some(1) => read_u64_be(&head, 8).unwrap_or(0),
            size => u64::from(size.unwrap_or(0)),
        };
        if box_size < 8 || box_size > length - at {
            break;
        }
        if &head[4..8] == b"moov" && box_size <= LARGEST {
            let mut moov = vec![0; box_size as usize];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut moov)?;
            return Ok(inspect_mov_atoms(&moov));
        }
        at += box_size;
    }
    Ok(MovAtomInspection::default())
}

/// Reads both files of a finished Live Photo and judges them. The platform measures what needs a decoder: the clip, the
/// times of its frames and its motion. A photo that cannot be read counts as one without an ID.
pub fn audit_live_photo_files(
    movie: &Path,
    still: Option<&Path>,
    metadata: VideoMetadata,
    shown_frame_times: Vec<f64>,
    all_packet_count: u32,
    motion: Option<MotionAnalysis>,
) -> io::Result<LivePhotoAuditReport> {
    Ok(evaluate_official_live_audit(LiveAuditInput {
        mov_path: movie.to_string_lossy().into_owned(),
        still_path: still.map(|path| path.to_string_lossy().into_owned()),
        metadata,
        mov_atoms: inspect_mov_file(movie)?,
        still_info: still.and_then(|path| std::fs::read(path).ok()).map(|bytes| inspect_still_asset_id(&bytes)),
        shown_frame_times,
        all_packet_count,
        motion,
    }))
}

// ---------------------------------------------------------------------------
// Still Image EXIF / Apple MakerNote Tag 17 Inspector
// ---------------------------------------------------------------------------

fn read_u16_endian(data: &[u8], off: usize, big_endian: bool) -> Option<u16> {
    let s = data.get(off..off + 2)?;
    Some(if big_endian {
        u16::from_be_bytes([s[0], s[1]])
    } else {
        u16::from_le_bytes([s[0], s[1]])
    })
}

fn read_u32_endian(data: &[u8], off: usize, big_endian: bool) -> Option<u32> {
    let s = data.get(off..off + 4)?;
    Some(if big_endian {
        u32::from_be_bytes([s[0], s[1], s[2], s[3]])
    } else {
        u32::from_le_bytes([s[0], s[1], s[2], s[3]])
    })
}

/// Reads an ASCII TIFF tag value from an IFD entry at `entry_off` relative to `tiff_base`.
fn read_tiff_ascii(tiff: &[u8], entry_off: usize, big_endian: bool) -> Option<String> {
    let count = read_u32_endian(tiff, entry_off + 4, big_endian)? as usize;
    if count == 0 || count > 256 {
        return None;
    }
    let slice = if count <= 4 {
        tiff.get(entry_off + 8..entry_off + 8 + count)?
    } else {
        let val_off = read_u32_endian(tiff, entry_off + 8, big_endian)? as usize;
        tiff.get(val_off..val_off + count)?
    };
    let s = String::from_utf8_lossy(slice)
        .trim_matches('\0')
        .trim()
        .to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn parse_apple_maker_note_tag17(maker: &[u8]) -> Option<String> {
    // Apple MakerNote header: "Apple iOS\0" (10 bytes) + version(2) + "MM"(2) + count(2)
    let hdr_pos = maker.windows(10).position(|w| w == b"Apple iOS\0")?;
    let base = &maker[hdr_pos..];
    if base.len() < 16 {
        return None;
    }
    let big_endian = match &base[12..14] {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let count = read_u16_endian(base, 14, big_endian)? as usize;
    for i in 0..count {
        let off = 16 + i * 12;
        if off + 12 > base.len() {
            break;
        }
        let tag = read_u16_endian(base, off, big_endian)?;
        if tag == 17 {
            return read_tiff_ascii(base, off, big_endian);
        }
    }
    None
}

fn inspect_tiff_exif(tiff: &[u8], out: &mut StillInspection) {
    if tiff.len() < 8 {
        return;
    }
    let big_endian = match &tiff[0..2] {
        b"MM" => true,
        b"II" => false,
        _ => return,
    };
    let Some(ifd0_off) = read_u32_endian(tiff, 4, big_endian).map(|v| v as usize) else {
        return;
    };
    let Some(ifd0_count) = read_u16_endian(tiff, ifd0_off, big_endian).map(|v| v as usize) else {
        return;
    };

    let mut exif_ifd_off: Option<usize> = None;
    for i in 0..ifd0_count {
        let off = ifd0_off + 2 + i * 12;
        if off + 12 > tiff.len() {
            break;
        }
        let Some(tag) = read_u16_endian(tiff, off, big_endian) else { continue };
        if tag == 0x8769 {
            exif_ifd_off = read_u32_endian(tiff, off + 8, big_endian).map(|v| v as usize);
        } else if tag == 0x0132 && out.exif_date.is_none() {
            if let Some(dt) = read_tiff_ascii(tiff, off, big_endian) {
                out.has_exif_date = !dt.starts_with("1979") && !dt.starts_with("1904");
                out.exif_date = Some(dt);
            }
        }
    }

    if let Some(e_off) = exif_ifd_off {
        if let Some(e_count) = read_u16_endian(tiff, e_off, big_endian).map(|v| v as usize) {
            for i in 0..e_count {
                let off = e_off + 2 + i * 12;
                if off + 12 > tiff.len() {
                    break;
                }
                let Some(tag) = read_u16_endian(tiff, off, big_endian) else { continue };
                if tag == 0x9003 {
                    if let Some(dt) = read_tiff_ascii(tiff, off, big_endian) {
                        out.has_exif_date = !dt.starts_with("1979") && !dt.starts_with("1904");
                        out.exif_date = Some(dt);
                    }
                } else if tag == 0x927C {
                    let count = read_u32_endian(tiff, off + 4, big_endian).unwrap_or(0) as usize;
                    let val_off = read_u32_endian(tiff, off + 8, big_endian).unwrap_or(0) as usize;
                    if let Some(maker) = tiff.get(val_off..val_off.saturating_add(count)) {
                        if let Some(id) = parse_apple_maker_note_tag17(maker) {
                            out.asset_id = Some(id);
                        }
                    }
                }
            }
        }
    }
}

/// Extracts Apple `MakerNote` tag 17 (`asset_id`) and EXIF `DateTimeOriginal` from JPEG or HEIC bytes.
pub fn inspect_still_asset_id(bytes: &[u8]) -> StillInspection {
    let mut out = StillInspection::default();
    if bytes.starts_with(&[0xFF, 0xD8]) {
        // Scan JPEG APP1 Exif segment
        let mut pos = 2usize;
        while pos + 4 <= bytes.len() {
            if bytes[pos] != 0xFF {
                break;
            }
            let marker = bytes[pos + 1];
            if marker == 0xDA || marker == 0xD9 {
                break;
            }
            let Some(seg_len) = read_u16_be(bytes, pos + 2).map(|v| v as usize) else { break };
            if seg_len < 2 || pos + 2 + seg_len > bytes.len() {
                break;
            }
            let seg_data = &bytes[pos + 4..pos + 2 + seg_len];
            if marker == 0xE1 && seg_data.starts_with(b"Exif\0\0") {
                inspect_tiff_exif(&seg_data[6..], &mut out);
                if out.asset_id.is_some() {
                    return out;
                }
            }
            pos += 2 + seg_len;
        }
    } else {
        // A HEIC names its items first, so "Exif\0\0" can also match the item list. Only the real block
        // is followed by a TIFF header.
        for (start, _) in bytes.windows(6).enumerate().filter(|(_, w)| w == b"Exif\0\0") {
            inspect_tiff_exif(&bytes[start + 6..], &mut out);
            if out.asset_id.is_some() || out.exif_date.is_some() {
                break;
            }
        }
    }

    // Fallback: locate Apple iOS MakerNote directly in case HEIC/EXIF wrapper differs
    if out.asset_id.is_none() {
        if let Some(id) = parse_apple_maker_note_tag17(bytes) {
            out.asset_id = Some(id);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Official Apple Settling Effect Audit Evaluator
// ---------------------------------------------------------------------------

pub fn evaluate_official_live_audit(input: LiveAuditInput) -> LivePhotoAuditReport {
    let atoms = &input.mov_atoms;
    let meta = &input.metadata;
    let ts = atoms.mvhd_timescale;

    let still_time_sec = match (atoms.still_elst_start_ticks, ts) {
        (Some(ticks), t) if t > 0 => Some(ticks as f64 / f64::from(t)),
        _ => None,
    };
    let still_end_sec = match (atoms.still_elst_start_ticks, atoms.still_elst_duration_ticks, ts) {
        (Some(start), Some(dur), t) if t > 0 => Some((start + dur.max(1)) as f64 / f64::from(t)),
        _ => None,
    };

    let mut flags = Vec::with_capacity(10);
    let mut score: u8 = 100;

    // 1. settlingEffectInvalidTimeRange (exact elst containment vs exact rational frame PTS)
    let mut timing_delta_ns: Option<i64> = None;
    let mut matched_frame_idx: Option<usize> = None;
    let mut cover_between_frames = false;
    let invalid_time_range = if let (Some(st), Some(end)) = (still_time_sec, still_end_sec) {
        if !input.shown_frame_times.is_empty() {
            // Find the frame closest to `st` and check if `st <= frame_pts < end` (with 1ns float eps)
            let (best_i, best_pts) = input
                .shown_frame_times
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    ((**a) - st)
                        .abs()
                        .total_cmp(&((**b) - st).abs())
                })
                .map(|(i, &p)| (i, p))
                .unwrap();
            matched_frame_idx = Some(best_i);
            let delta = ((st - best_pts) * 1_000_000_000.0).round() as i64;
            timing_delta_ns = Some(delta);
            // Apple fails if `elst` starts AFTER the frame's exact PTS (the +354ns bug!)
            // or if the frame lies outside `[st, end)`.
            let missed = !(best_pts >= st - 1e-9 && best_pts < end + 1e-9);
            // The iPhone camera takes its still between two video frames (36.7 ms off on an iPhone 17 Pro
            // Max), so a cover that belongs to no frame is not the rounding bug and only warns.
            cover_between_frames = missed && (st - best_pts).abs() > 0.001;
            missed && !cover_between_frames
        } else {
            !(st >= 0.0 && end > st && st < meta.duration_sec)
        }
    } else {
        true
    };
    if invalid_time_range {
        score = score.saturating_sub(35);
    } else if cover_between_frames {
        score = score.saturating_sub(5);
    }
    flags.push(AppleAuditFlag {
        id: "invalid_time_range".into(),
        flag_name: "settlingEffectInvalidTimeRange".into(),
        is_apple: true,
        value: u8::from(invalid_time_range),
        status: if invalid_time_range {
            CheckStatus::Fail
        } else if cover_between_frames {
            CheckStatus::Warn
        } else {
            CheckStatus::Pass
        },
        measured: match (still_time_sec, timing_delta_ns) {
            (Some(st), Some(dns)) => format!("still={st:.6}s, delta={dns:+} ns, ts={ts}"),
            (Some(st), None) => format!("still={st:.6}s, ts={ts}"),
            _ => "missing still-image-time elst".into(),
        },
        expected: "elst_start <= exact_frame_pts < elst_end (delta <= 0 ns)".into(),
    });

    // 2. settlingEffectLivePhotoKeyFrameTimeOutOfBoundFailure
    let keyframe_oob = match still_time_sec {
        Some(st) => st < 0.0 || st >= meta.duration_sec + 0.001,
        None => true,
    };
    if keyframe_oob {
        score = score.saturating_sub(25);
    }
    flags.push(AppleAuditFlag {
        id: "keyframe_oob".into(),
        flag_name: "settlingEffectLivePhotoKeyFrameTimeOutOfBoundFailure".into(),
        is_apple: true,
        value: u8::from(keyframe_oob),
        status: if keyframe_oob { CheckStatus::Fail } else { CheckStatus::Pass },
        measured: still_time_sec
            .map(|st| format!("{st:.3}s / {:.3}s", meta.duration_sec))
            .unwrap_or_else(|| "missing".into()),
        expected: format!("0.000s <= still < {:.3}s", meta.duration_sec),
    });

    // 3. settlingEffectFRCGatingFailure (>= 14 source frames before cover for 13 FRC pairs)
    let pre_cover_frames: Option<u32> = if let Some(idx) = matched_frame_idx {
        Some(idx as u32)
    } else {
        still_time_sec.map(|st| (st * meta.fps.max(1.0)).round() as u32)
    };
    let (leadin_flag, leadin_status) = match pre_cover_frames {
        Some(n) if n >= 14 => (0u8, CheckStatus::Pass),
        Some(n) if n >= 8 => {
            score = score.saturating_sub(15);
            (0u8, CheckStatus::Warn)
        }
        _ => {
            score = score.saturating_sub(30);
            (1u8, CheckStatus::Fail)
        }
    };
    flags.push(AppleAuditFlag {
        id: "frc_leadin".into(),
        flag_name: "settlingEffectFRCGatingFailure".into(),
        is_apple: true,
        value: leadin_flag,
        status: leadin_status,
        measured: pre_cover_frames
            .map(|n| format!("{n} frames"))
            .unwrap_or_else(|| "0 frames".into()),
        expected: ">= 14 frames before cover (13 FRC pairs)".into(),
    });

    // 4. settlingEffectMetadataIntegrityFailure (all 3 MOV atoms + matching still MakerApple tag 17)
    let mov_id = atoms.content_identifier.as_deref();
    let still_id = input.still_info.as_ref().and_then(|s| s.asset_id.as_deref());
    let ids_match = match (mov_id, still_id) {
        (Some(m), Some(s)) => m.eq_ignore_ascii_case(s),
        (Some(_), None) if input.still_path.is_none() => true,
        _ => false,
    };
    let meta_fail = !(atoms.has_lock_screen_data() && ids_match);
    if meta_fail {
        score = score.saturating_sub(35);
    }
    flags.push(AppleAuditFlag {
        id: "metadata_integrity".into(),
        flag_name: "settlingEffectMetadataIntegrityFailure".into(),
        is_apple: true,
        value: u8::from(meta_fail),
        status: if meta_fail { CheckStatus::Fail } else { CheckStatus::Pass },
        measured: format!(
            "id={}, stillTime={}, transform={}, info={}, pairMatch={}",
            u8::from(atoms.content_identifier.is_some()),
            u8::from(atoms.has_still_image_time),
            u8::from(atoms.has_still_image_transform),
            u8::from(atoms.has_live_photo_info),
            u8::from(ids_match),
        ),
        expected: "all 3 Lock Screen atoms present + HEIC/JPG MakerApple[17] == MOV UUID".into(),
    });

    // 5. appResolutionLimit (see `lock_screen_max_side`)
    let res_fail = lock_screen_size(meta.width, meta.height).is_some();
    if res_fail {
        score = score.saturating_sub(40);
    }
    flags.push(AppleAuditFlag {
        id: "resolution_gating".into(),
        flag_name: "appResolutionLimit".into(),
        is_apple: false,
        value: u8::from(res_fail),
        status: if res_fail { CheckStatus::Fail } else { CheckStatus::Pass },
        measured: format!("{}x{}", meta.width, meta.height),
        expected: format!("longest side <= {} for this shape", lock_screen_max_side(meta.width, meta.height)),
    });

    // 5b. appDataRateLimit (see `LOCK_SCREEN_MAX_BIT_RATE`)
    let too_heavy = is_too_heavy(meta);
    if too_heavy {
        score = score.saturating_sub(40);
    }
    flags.push(AppleAuditFlag {
        id: "bitrate_gating".into(),
        flag_name: "appDataRateLimit".into(),
        is_apple: false,
        value: u8::from(too_heavy),
        status: if too_heavy { CheckStatus::Fail } else { CheckStatus::Pass },
        measured: format!("{:.1} Mbit/s", meta.file_size_bytes as f64 * 8e-6 / meta.duration_sec.max(0.001)),
        expected: format!("<= {:.0} Mbit/s", LOCK_SCREEN_MAX_BIT_RATE / 1e6),
    });

    // 6. appDurationRange (1.5s - 3.0s)
    let (dur_flag, dur_status) = if (1.5..=3.0).contains(&meta.duration_sec) {
        (0u8, CheckStatus::Pass)
    } else if (1.0..=3.5).contains(&meta.duration_sec) {
        score = score.saturating_sub(10);
        (0u8, CheckStatus::Warn)
    } else {
        score = score.saturating_sub(30);
        (1u8, CheckStatus::Fail)
    };
    flags.push(AppleAuditFlag {
        id: "duration_gating".into(),
        flag_name: "appDurationRange".into(),
        is_apple: false,
        value: dur_flag,
        status: dur_status,
        measured: format!("{:.2}s", meta.duration_sec),
        expected: "1.50s - 3.00s".into(),
    });

    // 7. appFrameRateRange (24-60.5 fps + clean GOP without excessive hidden pre-roll)
    let hidden_preroll = input
        .all_packet_count
        .saturating_sub(input.shown_frame_times.len() as u32);
    let preroll_bad = !input.shown_frame_times.is_empty() && hidden_preroll > 4;
    // Not proven on an iPhone to be refused, so hidden frames only warn.
    let fps_status = match finished_fps_status(meta.fps) {
        CheckStatus::Pass if preroll_bad => CheckStatus::Warn,
        status => status,
    };
    score = score.saturating_sub(match fps_status {
        CheckStatus::Pass => 0,
        CheckStatus::Warn => 5,
        CheckStatus::Fail => 20,
    });
    flags.push(AppleAuditFlag {
        id: "fps_gating".into(),
        flag_name: "appFrameRateRange".into(),
        is_apple: false,
        value: u8::from(fps_status == CheckStatus::Fail),
        status: fps_status,
        measured: format!("{:.1} fps, hiddenPreRoll={hidden_preroll}", meta.fps),
        expected: "24.0 - 60.0 fps, hiddenPreRoll <= 4".into(),
    });

    // 8. settlingEffectVideoQualityGatingFailure (frozen frames & hard scene-cut jump spikes)
    let (motion_flag, motion_status, motion_measured) = match &input.motion {
        Some(m) if m.total_frames > 0 => {
            let fl = u8::from(m.status == CheckStatus::Fail);
            if m.status == CheckStatus::Fail {
                score = score.saturating_sub(30);
            } else if m.status == CheckStatus::Warn {
                score = score.saturating_sub(10);
            }
            (
                fl,
                m.status,
                format!(
                    "{} frames, frozen={}, cuts={}",
                    m.total_frames, m.frozen_frames, m.jump_spikes
                ),
            )
        }
        _ => (0u8, CheckStatus::Warn, "not measured".into()),
    };
    flags.push(AppleAuditFlag {
        id: "video_quality_gating".into(),
        flag_name: "settlingEffectVideoQualityGatingFailure".into(),
        is_apple: true,
        value: motion_flag,
        status: motion_status,
        measured: motion_measured,
        expected: "smooth motion (low frozen ratio, 0-1 scene cuts)".into(),
    });

    // 9. appCreationDate (valid non-1979 mvhd creation_time & EXIF date)
    let mvhd_date_ok = atoms.mvhd_creation_time > 0;
    let exif_date_ok = input
        .still_info
        .as_ref()
        .map(|s| s.has_exif_date)
        .unwrap_or(true);
    // A photo without a date still moves, so that alone only warns.
    let date_status = match (mvhd_date_ok, exif_date_ok) {
        (true, true) => CheckStatus::Pass,
        (true, false) => CheckStatus::Warn,
        (false, _) => CheckStatus::Fail,
    };
    score = score.saturating_sub(match date_status {
        CheckStatus::Pass => 0,
        CheckStatus::Warn => 5,
        CheckStatus::Fail => 10,
    });
    flags.push(AppleAuditFlag {
        id: "timestamp_integrity".into(),
        flag_name: "appCreationDate".into(),
        is_apple: false,
        value: u8::from(date_status == CheckStatus::Fail),
        status: date_status,
        measured: format!(
            "mvhdTime={}, exifDate={}",
            atoms.mvhd_creation_time,
            input
                .still_info
                .as_ref()
                .and_then(|s| s.exif_date.as_deref())
                .unwrap_or("none")
        ),
        expected: "non-zero Mac epoch mvhd + valid EXIF DateTimeOriginal".into(),
    });

    let can_enable_settling = flags.iter().all(|f| f.value == 0);
    let mut dump_lines = Vec::with_capacity(flags.len() + 6);
    dump_lines.push("attributes = {".to_string());
    dump_lines.push("    settlingEffectStatus = {".to_string());
    dump_lines.extend(flags.iter().filter(|f| f.is_apple).map(|f| format!("        {} = {};", f.flag_name, f.value)));
    dump_lines.push("    };".to_string());
    dump_lines.push("    appChecks = {".to_string());
    dump_lines.extend(flags.iter().filter(|f| !f.is_apple).map(|f| format!("        {} = {};", f.flag_name, f.value)));
    dump_lines.push("    };".to_string());
    dump_lines.push(format!(
        "    canEnableSettlingEffect = {};",
        if can_enable_settling { "YES" } else { "NO" }
    ));
    dump_lines.push("};".to_string());

    LivePhotoAuditReport {
        can_enable_settling,
        score,
        mov_path: input.mov_path,
        still_path: input.still_path,
        width: meta.width,
        height: meta.height,
        fps: meta.fps,
        duration_sec: meta.duration_sec,
        mvhd_timescale: ts,
        mov_asset_id: atoms.content_identifier.clone(),
        still_asset_id: input.still_info.and_then(|s| s.asset_id),
        still_time_sec,
        timing_delta_ns,
        pre_cover_frames,
        total_frames: if !input.shown_frame_times.is_empty() {
            input.shown_frame_times.len() as u32
        } else {
            (meta.duration_sec * meta.fps).round() as u32
        },
        hidden_preroll_frames: hidden_preroll,
        has_lock_screen_data: atoms.has_lock_screen_data(),
        flags,
        apple_status_dump: dump_lines.join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo_meta() -> VideoMetadata {
        VideoMetadata {
            path: "/tmp/demo.mov".into(),
            file_name: "demo.mov".into(),
            file_size_bytes: 5_000_000,
            duration_sec: 2.5,
            width: 1080,
            height: 1920,
            fps: 30.0,
            codec: "hevc".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: false,
        }
    }

    fn ideal_atoms() -> MovAtomInspection {
        // 30 fps frame #56 = 56/30 = 1.8666666666666667s; on 11,289,600 Hz clock = 21,073,920 ticks
        MovAtomInspection {
            mvhd_timescale: 11_289_600,
            mvhd_creation_time: 3_880_000_000,
            mvhd_duration_ticks: 28_224_000,
            content_identifier: Some("11111111-2222-3333-4444-555555555555".into()),
            creation_date: Some("2026-12-26T00:00:00+0000".into()),
            has_still_image_time: true,
            has_still_image_transform: true,
            has_live_photo_info: true,
            still_elst_start_ticks: Some(21_073_920),
            still_elst_duration_ticks: Some(376_320),
        }
    }

    #[test]
    fn ideal_live_photo_passes_all_nine_official_apple_flags() {
        let frames: Vec<f64> = (0..75).map(|i| f64::from(i) / 30.0).collect();
        let report = evaluate_official_live_audit(LiveAuditInput {
            mov_path: "out.mov".into(),
            still_path: Some("out.jpg".into()),
            metadata: demo_meta(),
            mov_atoms: ideal_atoms(),
            still_info: Some(StillInspection {
                asset_id: Some("11111111-2222-3333-4444-555555555555".into()),
                has_exif_date: true,
                exif_date: Some("2026:12:26 12:00:00".into()),
            }),
            shown_frame_times: frames,
            all_packet_count: 75,
            motion: Some(MotionAnalysis {
                status: CheckStatus::Pass,
                total_frames: 75,
                frozen_frames: 0,
                jump_spikes: 0,
                smoothed: None,
                penalty: 0,
            }),
        });
        assert!(report.can_enable_settling, "{}", report.apple_status_dump);
        assert_eq!((report.score, report.verdict()), (100, Verdict::Pass));
        assert_eq!(report.timing_delta_ns, Some(0));
        assert_eq!(report.pre_cover_frames, Some(56));
        assert!(report.flags.iter().all(|f| f.value == 0));
    }

    #[test]
    fn catches_354ns_late_elst_as_settling_effect_invalid_time_range() {
        let frames: Vec<f64> = (0..75).map(|i| f64::from(i) / 30.0).collect();
        let mut atoms = ideal_atoms();
        // Exact +4 ticks (+354 ns) late on 11,289,600 Hz mvhd clock (the real iPadOS 27 bug!)
        atoms.still_elst_start_ticks = Some(21_073_924);
        let report = evaluate_official_live_audit(LiveAuditInput {
            mov_path: "bug.mov".into(),
            still_path: Some("bug.jpg".into()),
            metadata: demo_meta(),
            mov_atoms: atoms,
            still_info: Some(StillInspection {
                asset_id: Some("11111111-2222-3333-4444-555555555555".into()),
                has_exif_date: true,
                exif_date: Some("2026:12:26 12:00:00".into()),
            }),
            shown_frame_times: frames,
            all_packet_count: 75,
            motion: None,
        });
        assert!(!report.can_enable_settling);
        let flag = report
            .flags
            .iter()
            .find(|f| f.flag_name == "settlingEffectInvalidTimeRange")
            .unwrap();
        assert_eq!(flag.value, 1);
        assert!(report.timing_delta_ns.unwrap() > 300);
        assert!(report.apple_status_dump.contains("settlingEffectInvalidTimeRange = 1;"));
    }

    #[test]
    fn catches_missing_metadata_early_leadin_and_1979_timestamp() {
        let frames: Vec<f64> = (0..75).map(|i| f64::from(i) / 30.0).collect();
        let mut atoms = ideal_atoms();
        atoms.mvhd_creation_time = 0; // 1979/1904 bug
        atoms.has_live_photo_info = false;
        atoms.still_elst_start_ticks = Some(1_128_960); // 0.1s = only 3 frames before cover
        let report = evaluate_official_live_audit(LiveAuditInput {
            mov_path: "bad.mov".into(),
            still_path: Some("bad.jpg".into()),
            metadata: demo_meta(),
            mov_atoms: atoms,
            still_info: Some(StillInspection {
                asset_id: Some("DIFFERENT-UUID".into()),
                has_exif_date: false,
                exif_date: None,
            }),
            shown_frame_times: frames,
            all_packet_count: 75,
            motion: None,
        });
        assert!(!report.can_enable_settling);
        let flag_val = |name: &str| report.flags.iter().find(|f| f.flag_name == name).unwrap().value;
        assert_eq!(flag_val("settlingEffectFRCGatingFailure"), 1);
        assert_eq!(flag_val("settlingEffectMetadataIntegrityFailure"), 1);
        assert_eq!(flag_val("appCreationDate"), 1);
    }

    fn audit(fps: f64, still: StillInspection) -> LivePhotoAuditReport {
        let frames: Vec<f64> = (0..75).map(|i| f64::from(i) / 30.0).collect();
        evaluate_official_live_audit(LiveAuditInput {
            mov_path: "out.mov".into(),
            still_path: Some("out.heic".into()),
            metadata: VideoMetadata { fps, ..demo_meta() },
            mov_atoms: ideal_atoms(),
            still_info: Some(still),
            shown_frame_times: frames,
            all_packet_count: 75,
            motion: None,
        })
    }

    #[test]
    fn an_iphones_own_low_frame_rate_and_a_missing_date_are_not_refusals() {
        let id = Some("11111111-2222-3333-4444-555555555555".to_string());
        let report = audit(22.6, StillInspection { asset_id: id, has_exif_date: false, exif_date: None });
        assert!(report.can_enable_settling, "{}", report.apple_status_dump);
        assert_eq!(report.verdict(), Verdict::Risk);
        for name in ["fps_gating", "timestamp_integrity"] {
            let flag = report.flags.iter().find(|f| f.id == name).unwrap();
            assert_eq!((flag.value, flag.status), (0, CheckStatus::Warn), "{name}");
        }
    }

    #[test]
    fn finds_the_date_in_a_heic_that_names_its_exif_item_first() {
        let mut tiff = b"MM\0\x2A\0\0\0\x08\0\x01".to_vec();
        tiff.extend([0x01, 0x32, 0, 2, 0, 0, 0, 20, 0, 0, 0, 26, 0, 0, 0, 0]);
        tiff.extend(b"2026:12:23 13:52:27\0");
        // The item list ends its "Exif" entry with an empty name, which looks like the marker.
        let mut heic = b"\0\0\0\x15infe\x02\0\0\0\0\x31\0\0Exif\0\0\0\0\x15infe\x02".to_vec();
        heic.extend(b"Exif\0\0");
        heic.extend(tiff);
        let found = inspect_still_asset_id(&heic);
        assert_eq!(found.exif_date.as_deref(), Some("2026:12:23 13:52:27"));
        assert!(found.has_exif_date);
    }

    #[test]
    fn a_cover_between_two_frames_as_the_iphone_camera_takes_it_only_warns() {
        let mut atoms = ideal_atoms();
        atoms.still_elst_start_ticks = atoms.still_elst_start_ticks.map(|t| t + 11_289_600 / 60);
        let report = evaluate_official_live_audit(LiveAuditInput {
            mov_path: "out.mov".into(),
            still_path: None,
            metadata: demo_meta(),
            mov_atoms: atoms,
            still_info: None,
            shown_frame_times: (0..75).map(|i| f64::from(i) / 30.0).collect(),
            all_packet_count: 75,
            motion: None,
        });
        assert_eq!((report.flags[0].value, report.flags[0].status), (0, CheckStatus::Warn));
        assert!(report.can_enable_settling, "{}", report.apple_status_dump);
    }
    #[test]
    fn only_the_tables_of_a_movie_are_read() {
        let boxed = |name: &[u8], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes(), name, body].concat();
        let mut header = vec![0; 100];
        header[4..8].copy_from_slice(&7u32.to_be_bytes());
        header[12..16].copy_from_slice(&600u32.to_be_bytes());
        let moov = boxed(b"moov", &boxed(b"mvhd", &header));
        // Sound and picture with a 64-bit size, in front of the tables.
        let pictures = [&1u32.to_be_bytes()[..], b"mdat", &1016u64.to_be_bytes(), &[9; 1000]].concat();
        let path = std::env::temp_dir().join(format!("lp-audit-{}.mov", uuid::Uuid::new_v4()));
        for movie in [[boxed(b"ftyp", b"qt  "), pictures.clone(), moov.clone()].concat(), [moov.clone(), pictures.clone()].concat()] {
            std::fs::write(&path, &movie).unwrap();
            let found = inspect_mov_file(&path).unwrap();
            assert_eq!((found.mvhd_timescale, found.mvhd_creation_time), (600, 7));
            // A cut-off or damaged file is not a crash.
            for length in (0..movie.len()).step_by(7) {
                std::fs::write(&path, &movie[..length]).unwrap();
                let _ = inspect_mov_file(&path).unwrap();
            }
        }
        std::fs::remove_file(&path).unwrap();
    }
}
