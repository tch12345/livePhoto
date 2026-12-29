use std::fs;
use std::path::Path;

use livephoto_core::StoredInfo;

use crate::BridgeError;

/// Clock of the metadata tracks themselves. Track and edit durations use the movie's own clock instead.
const TIMESCALE: u32 = 600;
const LIVE_PHOTO_INFO_TYPE: &str = "com.apple.quicktime.com.apple.quicktime.live-photo-info";
const LIVE_PHOTO_INFO_VERSION: &str = "446.5.3";

/// Injects Apple Live Photo & iOS 17+ Lock Screen Live Wallpaper metadata directly into a QuickTime `.mov`:
/// 1. Top-level `moov/meta` with `com.apple.quicktime.content.identifier` = `asset_id`
/// 2. Timed metadata track A (`mebx`): `still-image-time` (-1) + `live-photo-still-image-transform` (identity 3x3 f64)
/// 3. Timed metadata track B (`mebx`): `live-photo-info` (`cfgv` CMCaptureCore 446.5.3 + `dims` + per-frame 136-byte v3 records)
///
/// New sample payloads are placed in a newly appended `mdat` box after existing media data,
/// preserving every existing video/audio `stco`/`co64` offset untouched (0 dropped frames, 100% passthrough).
pub fn inject_lock_screen_metadata(
    movie_path: &Path,
    asset_id: &str,
    frame_size: (u32, u32),
    duration_sec: f64,
    frame_times: &[f64],
    keyframe_offset_sec: f64,
    info: &StoredInfo,
) -> Result<(), BridgeError> {
    let bytes = fs::read(movie_path).map_err(|e| BridgeError::native("storage_failed", e))?;
    let updated = inject_into_mov_bytes(
        &bytes,
        asset_id,
        frame_size,
        duration_sec,
        frame_times,
        keyframe_offset_sec,
        info,
    )?;
    fs::write(movie_path, updated).map_err(|e| BridgeError::native("storage_failed", e))?;
    Ok(())
}

pub fn inject_into_mov_bytes(
    mov: &[u8],
    asset_id: &str,
    frame_size: (u32, u32),
    duration_sec: f64,
    frame_times: &[f64],
    keyframe_offset_sec: f64,
    info: &StoredInfo,
) -> Result<Vec<u8>, BridgeError> {
    let top_atoms = parse_atoms(mov)?;
    let moov_atom = top_atoms
        .iter()
        .find(|a| &a.kind == b"moov")
        .ok_or_else(|| BridgeError::native("write_failed", "MOV is missing moov atom"))?;

    // Check if `moov` came BEFORE `mdat` (e.g. +faststart). If so, we replace old `moov` with a `free`
    // atom of the exact same byte size so all existing `mdat` byte offsets remain 100% valid!
    let mut prefix = Vec::with_capacity(mov.len() + 65536);
    for atom in &top_atoms {
        if &atom.kind == b"moov" {
            // Replace with same-size `free` box to preserve every existing chunk offset in the file
            let free_size = atom.end - atom.start;
            if free_size >= 8 {
                prefix.extend_from_slice(&(free_size as u32).to_be_bytes());
                prefix.extend_from_slice(b"free");
                prefix.resize(prefix.len() + (free_size - 8), 0);
            }
        } else {
            prefix.extend_from_slice(&mov[atom.start..atom.end]);
        }
    }

    // Build sample payloads for Track A (still-image-time + transform) and Track B (live-photo-info)
    if frame_times.is_empty() {
        return Err(BridgeError::native("write_failed", "The movie has no frames"));
    }
    let safe_dur = duration_sec.max(0.5);

    let still_sample = build_still_image_sample();
    let frame_samples: Vec<Vec<u8>> =
        frame_times.iter().map(|&secs| build_live_photo_info_sample(secs)).collect();

    // Append a new `mdat` box at the end of `prefix` holding Track A + Track B payloads
    let mdat_start = prefix.len() as u64;
    let mut mdat_payload = Vec::with_capacity(still_sample.len() + frame_samples.len() * 144);
    let still_offset = mdat_start + 8; // 8-byte mdat header
    mdat_payload.extend_from_slice(&still_sample);
    let info_offset = mdat_start + 8 + mdat_payload.len() as u64;
    for s in &frame_samples {
        mdat_payload.extend_from_slice(s);
    }
    let mdat_box = box32(b"mdat", &mdat_payload);
    prefix.extend_from_slice(&mdat_box);

    // Parse children of original `moov`
    let moov_body = &mov[moov_atom.data_start..moov_atom.end];
    let moov_children = parse_atoms(moov_body)?;

    // Determine next free track_id from `mvhd` (or max existing track_id + 1)
    let mut next_track_id = 3u32;
    let mut movie_timescale = None;
    for child in &moov_children {
        if &child.kind == b"mvhd" {
            movie_timescale = read_mvhd_timescale(&moov_body[child.data_start..child.end]);
            if let Some(tid) = read_mvhd_next_track_id(&moov_body[child.data_start..child.end]) {
                next_track_id = next_track_id.max(tid);
            }
        }
    }

    // FFmpeg writes 1000 or 11,289,600 units a second and AVFoundation 600, so this must come from the file.
    let movie_timescale = movie_timescale
        .ok_or_else(|| BridgeError::native("write_failed", "MOV has no usable mvhd atom"))?;
    let movie_units = |secs: f64| (secs * movie_timescale as f64).round() as u32;
    // Floor `still-image-time` start so sub-microsecond rounding can NEVER place the edit list
    // even 1 tick AFTER the target video frame's exact PTS (which causes iOS VCPSettlingEffectAnalyzer
    // to miss the cover frame in `CMTimeRangeContainsTime` and fail with NUError Code=3).
    let movie_units_floor = |secs: f64| (secs * movie_timescale as f64).floor() as u32;

    // The entries count time like the video track, so 29.97 fps is not rounded away from its frames.
    let video_timescale = moov_children
        .iter()
        .filter(|child| &child.kind == b"trak")
        .find_map(|child| read_video_timescale(&moov_body[child.data_start..child.end]))
        .unwrap_or(TIMESCALE)
        .max(TIMESCALE);

    let track_a_id = next_track_id;
    let track_b_id = next_track_id + 1;
    let updated_next_track_id = next_track_id + 2;

    let mut new_moov_body = Vec::with_capacity(moov_body.len() + 8192);
    for child in &moov_children {
        if &child.kind == b"meta" {
            // We write a fresh top-level QuickTime `meta` with `content.identifier` below
            continue;
        }
        if &child.kind == b"udta"
            && (moov_body[child.start..child.end]
                .windows(b"content.identifier".len())
                .any(|w| w == b"content.identifier")
                || moov_body[child.start..child.end]
                    .windows(b"Lavf".len())
                    .any(|w| w == b"Lavf"))
        {
            // Drop FFmpeg's `udta/meta` (encoder=Lavf / duplicate content.identifier) so only our
            // clean top-level QuickTime `moov/meta` exists, matching Apple AVAssetWriter output.
            continue;
        }
        if &child.kind == b"mvhd" {
            let mut mvhd_bytes = moov_body[child.start..child.end].to_vec();
            patch_mvhd_next_track_id(&mut mvhd_bytes, updated_next_track_id);
            patch_mvhd_creation_time(&mut mvhd_bytes);
            new_moov_body.extend_from_slice(&mvhd_bytes);
        } else {
            new_moov_body.extend_from_slice(&moov_body[child.start..child.end]);
        }
    }

    // 1. Top-level `moov/meta` containing `com.apple.quicktime.content.identifier`
    new_moov_body.extend_from_slice(&build_movie_meta(asset_id, info));

    // 2. Track A: `still-image-time` + `live-photo-still-image-transform`
    new_moov_body.extend_from_slice(&build_still_image_track(
        track_a_id,
        movie_units_floor(keyframe_offset_sec.clamp(0.0, safe_dur)),
        movie_timescale.div_ceil(TIMESCALE),
        still_sample.len() as u32,
        still_offset,
    ));

    // 3. Track B: `live-photo-info` (per-frame 144-byte records)
    new_moov_body.extend_from_slice(&build_live_photo_info_track(
        track_b_id,
        movie_units(safe_dur),
        safe_dur,
        frame_size,
        frame_times,
        video_timescale,
        info_offset,
    ));

    let new_moov = box32(b"moov", &new_moov_body);
    prefix.extend_from_slice(&new_moov);
    Ok(prefix)
}

// ============================================================================
// Sample Builders (Matching Proven macOS LivePhotoBridge.swift Byte-for-Byte)
// ============================================================================

/// Single boxed sample for Track A:
/// - local key 1 (`still-image-time`, SInt8): value = -1
/// - local key 2 (`live-photo-still-image-transform`, PerspectiveTransformF64): 3x3 identity matrix
fn build_still_image_sample() -> Vec<u8> {
    let mut out = Vec::with_capacity(9 + 80);
    // Item 1: size=9, key_id=1, val=-1i8
    out.extend_from_slice(&9u32.to_be_bytes());
    out.extend_from_slice(&1u32.to_be_bytes());
    out.push(0xFF);

    // Item 2: size=80 (8 + 9*8), key_id=2, 9 big-endian f64 identity matrix
    out.extend_from_slice(&80u32.to_be_bytes());
    out.extend_from_slice(&2u32.to_be_bytes());
    for val in [1.0f64, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] {
        out.extend_from_slice(&val.to_be_bytes());
    }
    out
}

/// One 144-byte boxed sample for Track B (`live-photo-info`):
/// 8-byte header `[0,0,0,144, 0,0,0,1]` + 136-byte little-endian version 3 entry.
fn build_live_photo_info_sample(seconds_into_clip: f64) -> Vec<u8> {
    let mut sample = vec![0u8; 144];
    sample[0..4].copy_from_slice(&144u32.to_be_bytes());
    sample[4..8].copy_from_slice(&1u32.to_be_bytes());

    let entry = &mut sample[8..144];
    entry[0x00..0x04].copy_from_slice(&3u32.to_le_bytes()); // layout version 3
    entry[0x20..0x24].copy_from_slice(&1.0f32.to_bits().to_le_bytes()); // zoom factor
    entry[0x2A..0x2C].copy_from_slice(&0b1_1100u16.to_le_bytes()); // center motion, motion blur, zoom present
    entry[0x40..0x42].copy_from_slice(&0b111u16.to_le_bytes()); // transform + times present
    for diagonal in [0usize, 4, 8] {
        let off = 0x44 + diagonal * 4;
        entry[off..off + 4].copy_from_slice(&1.0f32.to_bits().to_le_bytes());
    }
    let nanos = (seconds_into_clip.max(0.0) * 1_000_000_000.0) as u64;
    entry[0x68..0x70].copy_from_slice(&nanos.to_le_bytes());
    entry[0x70..0x78].copy_from_slice(&nanos.to_le_bytes());
    sample
}

// ============================================================================
// QuickTime Atom Builders
// ============================================================================

fn box32(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

fn full_box(kind: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(4 + payload.len());
    body.push(version);
    body.extend_from_slice(&flags.to_be_bytes()[1..4]);
    body.extend_from_slice(payload);
    box32(kind, &body)
}

/// The top-level `meta`: the shared ID, the date (of the video when it is known, otherwise now), and the
/// place and camera when the video names them.
fn build_movie_meta(asset_id: &str, info: &StoredInfo) -> Vec<u8> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_735_689_600);
    let (year, month, day, hour, min, sec) = crate::exif_apple::unix_secs_to_utc(secs);
    let now = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}+0000");

    let items: Vec<(&str, &str)> = [
        ("com.apple.quicktime.content.identifier", Some(asset_id)),
        ("com.apple.quicktime.creationdate", Some(info.movie_date.as_deref().unwrap_or(&now))),
        ("com.apple.quicktime.location.ISO6709", info.location.as_deref()),
        ("com.apple.quicktime.make", info.make.as_deref()),
        ("com.apple.quicktime.model", info.model.as_deref()),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key, value?)))
    .collect();

    // hdlr (mdta)
    let mut hdlr_body = vec![0u8; 20];
    hdlr_body[4..8].copy_from_slice(b"mdta");
    let hdlr = full_box(b"hdlr", 0, 0, &hdlr_body);

    let mut keys_body = (items.len() as u32).to_be_bytes().to_vec();
    let mut ilst_body = Vec::new();
    for (index, (key, value)) in items.iter().enumerate() {
        keys_body.extend_from_slice(&box32(b"mdta", key.as_bytes()));
        let mut data_body = 1u32.to_be_bytes().to_vec(); // UTF-8
        data_body.extend_from_slice(&0u32.to_be_bytes()); // locale
        data_body.extend_from_slice(value.as_bytes());
        ilst_body.extend_from_slice(&box32(&(index as u32 + 1).to_be_bytes(), &box32(b"data", &data_body)));
    }
    let keys = full_box(b"keys", 0, 0, &keys_body);
    let ilst = box32(b"ilst", &ilst_body);
    box32(b"meta", &[hdlr, keys, ilst].concat())
}

/// Sets QuickTime `mvhd` creation_time and modification_time to the current Mac epoch (1904-01-01)
/// when FFmpeg wrote 0 (which causes iOS Photos to display "30 November 1979").
fn patch_mvhd_creation_time(mvhd_box: &mut [u8]) {
    if mvhd_box.len() < 24 {
        return;
    }
    const UNIX_TO_MAC_EPOCH: u64 = 2_082_844_800;
    let mac_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() + UNIX_TO_MAC_EPOCH)
        .unwrap_or(3_818_534_400);
    let version = mvhd_box[8];
    if version == 0 && mvhd_box.len() >= 20 {
        let cur = u32::from_be_bytes([mvhd_box[12], mvhd_box[13], mvhd_box[14], mvhd_box[15]]);
        if cur == 0 {
            let v = (mac_secs.min(u32::MAX as u64) as u32).to_be_bytes();
            mvhd_box[12..16].copy_from_slice(&v);
            mvhd_box[16..20].copy_from_slice(&v);
        }
    } else if version == 1 && mvhd_box.len() >= 28 {
        let cur = u64::from_be_bytes([
            mvhd_box[12], mvhd_box[13], mvhd_box[14], mvhd_box[15],
            mvhd_box[16], mvhd_box[17], mvhd_box[18], mvhd_box[19],
        ]);
        if cur == 0 {
            let v = mac_secs.to_be_bytes();
            mvhd_box[12..20].copy_from_slice(&v);
            mvhd_box[20..28].copy_from_slice(&v);
        }
    }
}

fn build_still_image_track(
    track_id: u32,
    keyframe_offset_units: u32,
    still_units: u32,
    sample_size: u32,
    chunk_offset: u64,
) -> Vec<u8> {
    // mebx sample description with 2 keys:
    // 1: mdta/com.apple.quicktime.still-image-time (SInt8 = 65)
    // 2: mdta/com.apple.quicktime.live-photo-still-image-transform (PerspectiveTransformF64 = 83)
    let key1 = build_mebx_key(1, b"com.apple.quicktime.still-image-time", 0, &65u32.to_be_bytes(), None);
    let key2 = build_mebx_key(
        2,
        b"com.apple.quicktime.live-photo-still-image-transform",
        0,
        &83u32.to_be_bytes(),
        None,
    );
    let mut keys_payload = Vec::with_capacity(key1.len() + key2.len());
    keys_payload.extend_from_slice(&key1);
    keys_payload.extend_from_slice(&key2);
    let mebx = build_mebx_entry(&keys_payload);

    // Edit list: empty edit until keyframe_offset_units (if > 0), then the 1-tick metadata item.
    // Always write `elst` so `still-image-time` duration stays 1/600s even at offset 0.
    let edts = if keyframe_offset_units > 0 {
        let mut elst_body = Vec::with_capacity(4 + 24);
        elst_body.extend_from_slice(&2u32.to_be_bytes());
        // Entry 1: empty edit
        elst_body.extend_from_slice(&keyframe_offset_units.to_be_bytes());
        elst_body.extend_from_slice(&(-1i32).to_be_bytes());
        elst_body.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        // Entry 2: still-image-time sample
        elst_body.extend_from_slice(&still_units.to_be_bytes());
        elst_body.extend_from_slice(&0u32.to_be_bytes());
        elst_body.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        Some(box32(b"edts", &full_box(b"elst", 0, 0, &elst_body)))
    } else {
        let mut elst_body = Vec::with_capacity(4 + 12);
        elst_body.extend_from_slice(&1u32.to_be_bytes());
        elst_body.extend_from_slice(&still_units.to_be_bytes());
        elst_body.extend_from_slice(&0u32.to_be_bytes());
        elst_body.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        Some(box32(b"edts", &full_box(b"elst", 0, 0, &elst_body)))
    };

    build_metadata_track(
        track_id,
        keyframe_offset_units + still_units,
        1,
        edts.as_deref(),
        &mebx,
        &[(1, 1)],
        sample_size,
        1,
        TIMESCALE,
        chunk_offset,
    )
}

fn build_live_photo_info_track(
    track_id: u32,
    movie_dur: u32,
    duration_sec: f64,
    frame_size: (u32, u32),
    frame_times: &[f64],
    timescale: u32,
    chunk_offset: u64,
) -> Vec<u8> {
    let setup_data = build_live_photo_setup_data(frame_size);
    let key1 = build_mebx_key(
        1,
        b"com.apple.quicktime.live-photo-info",
        1, // custom registered type namespace
        LIVE_PHOTO_INFO_TYPE.as_bytes(),
        Some(&setup_data),
    );
    let mebx = build_mebx_entry(&key1);

    // Each entry lasts until the next frame. Rounding the positions, not the lengths, avoids drift.
    let ticks = |secs: f64| (secs * timescale as f64).round() as u32;
    let stts: Vec<(u32, u32)> = frame_times
        .iter()
        .enumerate()
        .map(|(i, &time)| {
            let start = if i == 0 { 0 } else { ticks(time) };
            let end = ticks(frame_times.get(i + 1).copied().unwrap_or(duration_sec));
            (1, end.saturating_sub(start).max(1))
        })
        .collect();
    let media_dur = stts.iter().map(|(_, delta)| delta).sum();
    build_metadata_track(
        track_id,
        movie_dur,
        media_dur,
        None,
        &mebx,
        &stts,
        144,
        frame_times.len() as u32,
        timescale,
        chunk_offset,
    )
}

fn build_mebx_key(
    local_id: u32,
    identifier: &[u8],
    dtyp_namespace: u32,
    dtyp_value: &[u8],
    setup_data: Option<&[u8]>,
) -> Vec<u8> {
    let mut keyd_payload = Vec::with_capacity(4 + identifier.len());
    keyd_payload.extend_from_slice(b"mdta");
    keyd_payload.extend_from_slice(identifier);
    let keyd = box32(b"keyd", &keyd_payload);

    let mut dtyp_payload = Vec::with_capacity(4 + dtyp_value.len());
    dtyp_payload.extend_from_slice(&dtyp_namespace.to_be_bytes());
    dtyp_payload.extend_from_slice(dtyp_value);
    let dtyp = box32(b"dtyp", &dtyp_payload);

    let mut body = Vec::with_capacity(keyd.len() + dtyp.len() + setup_data.map_or(0, |s| s.len() + 8));
    body.extend_from_slice(&keyd);
    body.extend_from_slice(&dtyp);
    if let Some(setup) = setup_data {
        body.extend_from_slice(&box32(b"setu", setup));
    }
    box32(&local_id.to_be_bytes(), &body)
}

fn build_mebx_entry(keys_payload: &[u8]) -> Vec<u8> {
    let keys = box32(b"keys", keys_payload);
    let mut payload = Vec::with_capacity(8 + keys.len());
    payload.extend_from_slice(&[0u8; 6]);
    payload.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index = 1
    payload.extend_from_slice(&keys);
    box32(b"mebx", &payload)
}

/// Builds `cfgv` (valid Apple binary plist `bplist00` with `CMCaptureCore = "446.5.3"`) + `dims` (width, height).
fn build_live_photo_setup_data(frame_size: (u32, u32)) -> Vec<u8> {
    let bplist = build_cmcapture_version_bplist();
    let cfgv = box32(b"cfgv", &bplist);

    let mut dims_payload = Vec::with_capacity(8);
    dims_payload.extend_from_slice(&frame_size.0.to_be_bytes());
    dims_payload.extend_from_slice(&frame_size.1.to_be_bytes());
    let dims = box32(b"dims", &dims_payload);

    let mut out = Vec::with_capacity(cfgv.len() + dims.len());
    out.extend_from_slice(&cfgv);
    out.extend_from_slice(&dims);
    out
}

/// Constructs a minimal, spec-compliant Apple `bplist00` binary plist representing:
/// `{ "LivePhotoMetadataSetupDataVersion": 1, "FrameworkVersions": { "CMCaptureCore": "446.5.3" } }`
fn build_cmcapture_version_bplist() -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"bplist00");

    let mut offsets: Vec<u64> = Vec::new();
    let push_ascii = |buf: &mut Vec<u8>, offsets: &mut Vec<u64>, s: &str| {
        offsets.push(buf.len() as u64);
        let bytes = s.as_bytes();
        if bytes.len() < 15 {
            buf.push(0x50 | (bytes.len() as u8));
        } else {
            buf.push(0x5F);
            buf.push(0x10); // 1-byte int length
            buf.push(bytes.len() as u8);
        }
        buf.extend_from_slice(bytes);
    };

    // Obj 0: root dict (2 entries): keys [1, 2], vals [3, 4]
    offsets.push(buf.len() as u64);
    buf.extend_from_slice(&[0xD2, 1, 2, 3, 4]);
    // Obj 1: "LivePhotoMetadataSetupDataVersion"
    push_ascii(&mut buf, &mut offsets, "LivePhotoMetadataSetupDataVersion");
    // Obj 2: "FrameworkVersions"
    push_ascii(&mut buf, &mut offsets, "FrameworkVersions");
    // Obj 3: int 1
    offsets.push(buf.len() as u64);
    buf.extend_from_slice(&[0x10, 0x01]);
    // Obj 4: sub-dict (1 entry): key [5], val [6]
    offsets.push(buf.len() as u64);
    buf.extend_from_slice(&[0xD1, 5, 6]);
    // Obj 5: "CMCaptureCore"
    push_ascii(&mut buf, &mut offsets, "CMCaptureCore");
    // Obj 6: "446.5.3"
    push_ascii(&mut buf, &mut offsets, LIVE_PHOTO_INFO_VERSION);

    let offset_table_offset = buf.len() as u64;
    for off in &offsets {
        buf.push(*off as u8);
    }

    // 32-byte trailer
    buf.extend_from_slice(&[0u8; 6]); // unused
    buf.push(1); // offset_int_size = 1 byte
    buf.push(1); // object_ref_size = 1 byte
    buf.extend_from_slice(&(offsets.len() as u64).to_be_bytes()); // num_objects
    buf.extend_from_slice(&0u64.to_be_bytes()); // top_object = 0
    buf.extend_from_slice(&offset_table_offset.to_be_bytes());
    buf
}

#[allow(clippy::too_many_arguments)]
fn build_metadata_track(
    track_id: u32,
    movie_dur: u32,
    media_dur: u32,
    edts: Option<&[u8]>,
    mebx_entry: &[u8],
    stts_entries: &[(u32, u32)],
    fixed_sample_size: u32,
    sample_count: u32,
    timescale: u32,
    chunk_offset: u64,
) -> Vec<u8> {
    // tkhd (version 0, flags = 0x00000F enabled + in_movie + in_preview)
    let mut tkhd_body = vec![0u8; 80];
    tkhd_body[8..12].copy_from_slice(&track_id.to_be_bytes());
    tkhd_body[16..20].copy_from_slice(&movie_dur.to_be_bytes());
    // Identity matrix
    tkhd_body[36..40].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    tkhd_body[52..56].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    tkhd_body[68..72].copy_from_slice(&0x4000_0000u32.to_be_bytes());
    let tkhd = full_box(b"tkhd", 0, 0x0F, &tkhd_body);

    // mdhd
    let mut mdhd_body = vec![0u8; 20];
    mdhd_body[8..12].copy_from_slice(&timescale.to_be_bytes());
    mdhd_body[12..16].copy_from_slice(&media_dur.to_be_bytes());
    let mdhd = full_box(b"mdhd", 0, 0, &mdhd_body);

    // hdlr (meta)
    let mut hdlr_body = vec![0u8; 21];
    hdlr_body[0..4].copy_from_slice(b"mhlr");
    hdlr_body[4..8].copy_from_slice(b"meta");
    let hdlr = full_box(b"hdlr", 0, 0, &hdlr_body);

    // nmhd + dinf(dref(url ))
    let nmhd = full_box(b"nmhd", 0, 0, &[]);
    let url_atom = full_box(b"url ", 0, 1, &[]);
    let mut dref_body = Vec::with_capacity(4 + url_atom.len());
    dref_body.extend_from_slice(&1u32.to_be_bytes());
    dref_body.extend_from_slice(&url_atom);
    let dinf = box32(b"dinf", &full_box(b"dref", 0, 0, &dref_body));

    // stsd
    let mut stsd_body = Vec::with_capacity(4 + mebx_entry.len());
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(mebx_entry);
    let stsd = full_box(b"stsd", 0, 0, &stsd_body);

    // stts
    let mut stts_body = Vec::with_capacity(4 + stts_entries.len() * 8);
    stts_body.extend_from_slice(&(stts_entries.len() as u32).to_be_bytes());
    for (count, delta) in stts_entries {
        stts_body.extend_from_slice(&count.to_be_bytes());
        stts_body.extend_from_slice(&delta.to_be_bytes());
    }
    let stts = full_box(b"stts", 0, 0, &stts_body);

    // stsc (1 chunk holding all `sample_count` samples)
    let mut stsc_body = Vec::with_capacity(16);
    stsc_body.extend_from_slice(&1u32.to_be_bytes());
    stsc_body.extend_from_slice(&1u32.to_be_bytes());
    stsc_body.extend_from_slice(&sample_count.to_be_bytes());
    stsc_body.extend_from_slice(&1u32.to_be_bytes());
    let stsc = full_box(b"stsc", 0, 0, &stsc_body);

    // stsz (fixed size per sample)
    let mut stsz_body = Vec::with_capacity(8);
    stsz_body.extend_from_slice(&fixed_sample_size.to_be_bytes());
    stsz_body.extend_from_slice(&sample_count.to_be_bytes());
    let stsz = full_box(b"stsz", 0, 0, &stsz_body);

    // co64 (64-bit chunk offset so large >4GB files are also safe)
    let mut co64_body = Vec::with_capacity(12);
    co64_body.extend_from_slice(&1u32.to_be_bytes());
    co64_body.extend_from_slice(&chunk_offset.to_be_bytes());
    let co64 = full_box(b"co64", 0, 0, &co64_body);

    let mut stbl_body = Vec::new();
    stbl_body.extend_from_slice(&stsd);
    stbl_body.extend_from_slice(&stts);
    stbl_body.extend_from_slice(&stsc);
    stbl_body.extend_from_slice(&stsz);
    stbl_body.extend_from_slice(&co64);
    let stbl = box32(b"stbl", &stbl_body);

    let mut minf_body = Vec::new();
    minf_body.extend_from_slice(&nmhd);
    minf_body.extend_from_slice(&dinf);
    minf_body.extend_from_slice(&stbl);
    let minf = box32(b"minf", &minf_body);

    let mut mdia_body = Vec::new();
    mdia_body.extend_from_slice(&mdhd);
    mdia_body.extend_from_slice(&hdlr);
    mdia_body.extend_from_slice(&minf);
    let mdia = box32(b"mdia", &mdia_body);

    let mut trak_body = Vec::new();
    trak_body.extend_from_slice(&tkhd);
    if let Some(e) = edts {
        trak_body.extend_from_slice(e);
    }
    trak_body.extend_from_slice(&mdia);
    box32(b"trak", &trak_body)
}

// ============================================================================
// Minimal QuickTime Top-Level Box Parser
// ============================================================================

struct AtomSpan {
    kind: [u8; 4],
    start: usize,
    data_start: usize,
    end: usize,
}

fn parse_atoms(buf: &[u8]) -> Result<Vec<AtomSpan>, BridgeError> {
    let mut atoms = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let raw_size = u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as u64;
        let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let (header_len, total_size) = if raw_size == 1 {
            if pos + 16 > buf.len() {
                return Err(BridgeError::native("write_failed", "Truncated 64-bit QuickTime atom"));
            }
            let ext = u64::from_be_bytes(buf[pos + 8..pos + 16].try_into().unwrap());
            (16usize, ext)
        } else if raw_size == 0 {
            (8usize, (buf.len() - pos) as u64)
        } else {
            (8usize, raw_size)
        };
        if total_size < header_len as u64 || pos + (total_size as usize) > buf.len() {
            return Err(BridgeError::native("write_failed", "Invalid QuickTime atom size"));
        }
        let end = pos + total_size as usize;
        atoms.push(AtomSpan {
            kind,
            start: pos,
            data_start: pos + header_len,
            end,
        });
        pos = end;
    }
    Ok(atoms)
}

fn read_mvhd_timescale(mvhd_data: &[u8]) -> Option<u32> {
    let offset = if *mvhd_data.first()? == 1 { 20 } else { 12 };
    let bytes = mvhd_data.get(offset..offset + 4)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?)).filter(|&scale| scale > 0)
}

/// The clock of a `trak` body, when it is the video track. `mdhd` keeps it at the same place as `mvhd`.
fn read_video_timescale(trak: &[u8]) -> Option<u32> {
    let child = |body: &[u8], kind: &[u8; 4]| {
        let atoms = parse_atoms(body).ok()?;
        atoms.into_iter().find(|atom| &atom.kind == kind).map(|atom| (atom.data_start, atom.end))
    };
    let (start, end) = child(trak, b"mdia")?;
    let mdia = &trak[start..end];
    let (start, end) = child(mdia, b"hdlr")?;
    if mdia[start..end].get(8..12)? != b"vide" {
        return None;
    }
    let (start, end) = child(mdia, b"mdhd")?;
    read_mvhd_timescale(&mdia[start..end])
}

fn read_mvhd_next_track_id(mvhd_data: &[u8]) -> Option<u32> {
    if mvhd_data.len() < 4 {
        return None;
    }
    let version = mvhd_data[0];
    let offset = if version == 1 { 108 } else { 96 };
    if mvhd_data.len() >= offset + 4 {
        Some(u32::from_be_bytes(mvhd_data[offset..offset + 4].try_into().ok()?))
    } else {
        None
    }
}

fn patch_mvhd_next_track_id(mvhd_box: &mut [u8], next_id: u32) {
    if mvhd_box.len() < 12 {
        return;
    }
    let version = mvhd_box[8];
    let offset = 8 + if version == 1 { 108 } else { 96 };
    if mvhd_box.len() >= offset + 4 {
        mvhd_box[offset..offset + 4].copy_from_slice(&next_id.to_be_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the exact same Lock Screen byte-level verification that `macos-bridge` uses!
    #[test]
    fn injects_all_three_lock_screen_metadata_entries_matching_macos_spec() {
        // Minimal valid QuickTime movie: ftyp + mdat + moov(mvhd)
        let ftyp = box32(b"ftyp", b"qt  \x00\x00\x02\x00qt  ");
        let mdat = box32(b"mdat", &[0u8; 32]);
        let mut mvhd_body = vec![0u8; 96];
        mvhd_body[8..12].copy_from_slice(&1000u32.to_be_bytes()); // FFmpeg's movie clock
        mvhd_body[92..96].copy_from_slice(&2u32.to_be_bytes());
        let mvhd = full_box(b"mvhd", 0, 0, &mvhd_body);
        let moov = box32(b"moov", &mvhd);
        let mut mov = Vec::new();
        mov.extend_from_slice(&ftyp);
        mov.extend_from_slice(&mdat);
        mov.extend_from_slice(&moov);

        let times: Vec<f64> = (0..75).map(|i| f64::from(i) / 30.0).collect();
        let asset_id = "7ED8E3F1-C435-45F8-AB78-79EDB2206F9E";
        let bytes = inject_into_mov_bytes(&mov, asset_id, (1080, 1920), 2.5, &times, 1.7, &StoredInfo::default()).unwrap();

        let count = |needle: &[u8]| bytes.windows(needle.len()).filter(|w| *w == needle).count();
        assert!(count(asset_id.as_bytes()) > 0, "asset_id missing");
        assert_eq!(count(b"com.apple.quicktime.creationdate"), 1, "creationdate missing");
        for key in ["still-image-time", "live-photo-still-image-transform", "live-photo-info"] {
            assert!(count(format!("com.apple.quicktime.{key}").as_bytes()) > 0, "{key} is missing");
        }

        // Verify mvhd creation_time was patched from 0 to a modern Mac-epoch timestamp (past 2024).
        let moov_atom = parse_atoms(&bytes).unwrap().into_iter().find(|a| &a.kind == b"moov").unwrap();
        let moov_body = &bytes[moov_atom.data_start..moov_atom.end];
        let mvhd_atom = parse_atoms(moov_body).unwrap().into_iter().find(|a| &a.kind == b"mvhd").unwrap();
        let creation_time = u32::from_be_bytes(
            moov_body[mvhd_atom.data_start + 4..mvhd_atom.data_start + 8].try_into().unwrap(),
        );
        assert!(creation_time > 3_786_825_600, "mvhd creation_time should not stay 0 (1904/1979)");
        assert!(count(b"CMCaptureCore") > 0, "the version record is missing");
        let dimensions = [&b"dims"[..], &1080u32.to_be_bytes(), &1920u32.to_be_bytes()].concat();
        assert_eq!(count(&dimensions), 1, "the frame size is missing");

        // iOS ignores the data when either label differs from what Apple writes.
        assert_eq!(count(b"setu\0\0\0\x8fcfgv"), 1, "the setup data needs Apple's label");
        let transform = b"live-photo-still-image-transform\0\0\0\x10dtyp\0\0\0\0\0\0\0S";
        assert_eq!(count(transform), 1, "the transform must be typed as float64 perspective");
        // The cover is at 1.7 s on the movie's own clock: 1700 of 1000 per second.
        let empty_edit = [&2u32.to_be_bytes()[..], &1700u32.to_be_bytes(), &(-1i32).to_be_bytes()].concat();
        assert_eq!(count(&empty_edit), 1, "the cover is marked at the wrong time");

        // Each entry: 144-byte item, local key 1, then a 136-byte version 3 record.
        let header = [0, 0, 0, 144, 0, 0, 0, 1, 3, 0, 0, 0];
        let entries: Vec<&[u8]> = bytes
            .windows(144)
            .filter(|w| w.starts_with(&header))
            .map(|w| &w[8..])
            .collect();
        assert_eq!(entries.len(), 75, "expected one entry per frame (75)");

        let mut previous = None;
        for entry in entries {
            assert_eq!(entry[0x40], 0b111, "transform and times must be marked as present");
            assert_ne!(entry[0x2A] & 0b1000, 0, "motion blur must be marked as present");
            let time = u64::from_le_bytes(entry[0x68..0x70].try_into().unwrap());
            assert!(previous < Some(time), "frame times must increase");
            previous = Some(time);
        }
    }

    #[test]
    fn frame_entries_count_time_like_the_video_track() {
        let mut mvhd_body = vec![0u8; 96];
        mvhd_body[8..12].copy_from_slice(&1000u32.to_be_bytes());
        mvhd_body[92..96].copy_from_slice(&2u32.to_be_bytes());
        let mut mdhd_body = vec![0u8; 20];
        mdhd_body[8..12].copy_from_slice(&30_000u32.to_be_bytes());
        let hdlr = full_box(b"hdlr", 0, 0, b"mhlrvide\0\0\0\0\0\0\0\0\0\0\0\0\0");
        let mdia = box32(b"mdia", &[full_box(b"mdhd", 0, 0, &mdhd_body), hdlr].concat());
        let moov = box32(b"moov", &[full_box(b"mvhd", 0, 0, &mvhd_body), box32(b"trak", &mdia)].concat());
        let mov = [box32(b"ftyp", b"qt  \x00\x00\x02\x00qt  "), box32(b"mdat", &[0u8; 32]), moov].concat();

        let times: Vec<f64> = (0..75).map(|i| f64::from(i) * 1001.0 / 30_000.0).collect();
        let bytes = inject_into_mov_bytes(&mov, "ID", (1080, 1920), 2.5025, &times, 1.5, &StoredInfo::default()).unwrap();
        // Every frame lasts exactly 1001 of 30000 a second. At 600 a second it would be 20.02.
        let entry = [1u32.to_be_bytes(), 1001u32.to_be_bytes()].concat();
        assert!(bytes.windows(8 * 74).any(|w| w == entry.repeat(74)), "the entries drift from the frames");
    }

    #[test]
    fn offset_zero_still_image_writes_one_tick_elst_and_strips_duplicate_udta() {
        let ftyp = box32(b"ftyp", b"qt  \x00\x00\x02\x00qt  ");
        let mdat = box32(b"mdat", &[0u8; 32]);
        let mut mvhd_body = vec![0u8; 96];
        mvhd_body[8..12].copy_from_slice(&1000u32.to_be_bytes());
        mvhd_body[92..96].copy_from_slice(&2u32.to_be_bytes());
        let mvhd = full_box(b"mvhd", 0, 0, &mvhd_body);
        let duplicate_udta = box32(b"udta", b"com.apple.quicktime.content.identifier=DUPLICATE");
        let mut moov_body = Vec::new();
        moov_body.extend_from_slice(&mvhd);
        moov_body.extend_from_slice(&duplicate_udta);
        let moov = box32(b"moov", &moov_body);

        let mut mov = Vec::new();
        mov.extend_from_slice(&ftyp);
        mov.extend_from_slice(&mdat);
        mov.extend_from_slice(&moov);

        let times: Vec<f64> = (0..60).map(|i| f64::from(i) / 30.0).collect();
        let asset_id = "11111111-2222-3333-4444-555555555555";
        let bytes = inject_into_mov_bytes(&mov, asset_id, (1080, 1920), 2.0, &times, 0.0, &StoredInfo::default()).unwrap();

        assert!(!bytes.windows(b"DUPLICATE".len()).any(|w| w == b"DUPLICATE"));
        assert_eq!(
            bytes.windows(b"com.apple.quicktime.content.identifier".len())
                .filter(|w| *w == b"com.apple.quicktime.content.identifier")
                .count(),
            1,
            "content.identifier should appear exactly once"
        );
        // elst at offset 0 has 1 entry with still_units = ceil(1000/600) = 2 ticks, media_time = 0
        let single_elst = [&1u32.to_be_bytes()[..], &2u32.to_be_bytes(), &0u32.to_be_bytes()].concat();
        assert!(
            bytes.windows(single_elst.len()).any(|w| w == single_elst.as_slice()),
            "offset 0 must still emit a 1-entry elst so still-image-time stays 1 tick"
        );
    }

    #[test]
    fn still_image_time_range_always_contains_exact_repeating_fraction_frame_pts() {
        // FFmpeg's real mvhd timescale for 30/60fps video + 44.1kHz audio is 11,289,600 Hz.
        // Repeating fractions 56/30 (1.866666...), 68/30 (2.266666...), and 112/60 must land
        // AT OR BEFORE the exact frame tick so iOS `CMTimeRangeContainsTime(stillRange, pts)` is true.
        let mvhd_ts = 11_289_600u32;
        let ftyp = box32(b"ftyp", b"qt  \x00\x00\x02\x00qt  ");
        let mdat = box32(b"mdat", &[0u8; 32]);
        let mut mvhd_body = vec![0u8; 96];
        mvhd_body[8..12].copy_from_slice(&mvhd_ts.to_be_bytes());
        mvhd_body[92..96].copy_from_slice(&2u32.to_be_bytes());
        let mvhd = full_box(b"mvhd", 0, 0, &mvhd_body);
        let lavf_udta = box32(b"udta", b"encoder=Lavf63.16.100");
        let mut moov_body = Vec::new();
        moov_body.extend_from_slice(&mvhd);
        moov_body.extend_from_slice(&lavf_udta);
        let moov = box32(b"moov", &moov_body);
        let mut mov = Vec::new();
        mov.extend_from_slice(&ftyp);
        mov.extend_from_slice(&mdat);
        mov.extend_from_slice(&moov);

        let times: Vec<f64> = (0..90).map(|i| f64::from(i) / 30.0).collect();
        let still_units = mvhd_ts.div_ceil(TIMESCALE); // 18,816 ticks = 1/600s
        for (frame_idx, exact_ticks) in [(56usize, 21_073_920u32), (68usize, 25_589_760u32)] {
            let bytes = inject_into_mov_bytes(
                &mov,
                "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE",
                (1920, 1080),
                3.0,
                &times,
                times[frame_idx],
                &StoredInfo::default(),
            )
            .unwrap();
            assert!(!bytes.windows(b"Lavf".len()).any(|w| w == b"Lavf"), "Lavf udta should be stripped");
            // Locate 2-entry elst inside Track A
            let elst_pos = bytes.windows(8).position(|w| w == b"elst\0\0\0\0").unwrap();
            let elst_start = u32::from_be_bytes(bytes[elst_pos + 12..elst_pos + 16].try_into().unwrap());
            assert!(
                elst_start <= exact_ticks && exact_ticks < elst_start + still_units,
                "frame #{frame_idx} exact tick {exact_ticks} fell outside stillRange [{elst_start}, {})",
                elst_start + still_units
            );
        }
    }
}
