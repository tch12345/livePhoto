use std::fs;
use std::path::Path;

use livephoto_core::StoredInfo;

use crate::BridgeError;

/// Injects an EXIF APP1 segment containing an Apple iOS MakerNote with tag `0x0011` (17 = ContentIdentifier)
/// directly into a JPEG file without requiring any external `exiftool` binary.
pub fn inject_apple_content_identifier(
    jpeg_path: &Path,
    asset_id: &str,
    info: &StoredInfo,
) -> Result<(), BridgeError> {
    let bytes = fs::read(jpeg_path).map_err(|e| BridgeError::native("storage_failed", e))?;
    let updated = inject_into_jpeg_bytes(&bytes, asset_id, info)?;
    fs::write(jpeg_path, updated).map_err(|e| BridgeError::native("storage_failed", e))?;
    Ok(())
}

pub fn inject_into_jpeg_bytes(jpeg: &[u8], asset_id: &str, info: &StoredInfo) -> Result<Vec<u8>, BridgeError> {
    if jpeg.len() < 2 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return Err(BridgeError::native("write_failed", "Not a valid JPEG image"));
    }

    let app1 = build_exif_app1_segment(asset_id, info);

    // Strip any existing Exif APP1 segment immediately after SOI so we don't duplicate Exif headers.
    let mut pos = 2;
    let mut out = Vec::with_capacity(jpeg.len() + app1.len());
    out.extend_from_slice(&jpeg[..2]); // SOI
    out.extend_from_slice(&app1);

    while pos + 4 <= jpeg.len() && jpeg[pos] == 0xFF {
        let marker = jpeg[pos + 1];
        if marker == 0xDA || marker == 0xD9 {
            // SOS or EOI: copy rest verbatim
            break;
        }
        let seg_len = u16::from_be_bytes([jpeg[pos + 2], jpeg[pos + 3]]) as usize;
        if seg_len < 2 || pos + 2 + seg_len > jpeg.len() {
            break;
        }
        let is_exif_app1 = marker == 0xE1
            && pos + 10 <= jpeg.len()
            && &jpeg[pos + 4..pos + 10] == b"Exif\0\0";
        if !is_exif_app1 {
            out.extend_from_slice(&jpeg[pos..pos + 2 + seg_len]);
        }
        pos += 2 + seg_len;
    }

    out.extend_from_slice(&jpeg[pos..]);
    Ok(out)
}

/// Returns `(exif_datetime_utc, offset_str)` e.g. `("2026:12:25 18:08:00", "+00:00")`.
/// iOS Photos converts UTC + `OffsetTimeOriginal` (`+00:00`) into the iPhone's local timezone.
fn current_utc_exif_timestamp() -> (String, &'static str) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_735_689_600); // 2025-01-01 fallback
    let (year, month, day, hour, min, sec) = unix_secs_to_utc(secs);
    (format!("{year:04}:{month:02}:{day:02} {hour:02}:{min:02}:{sec:02}"), "+00:00")
}

/// Howard Hinnant's civil-from-days algorithm: converts Unix seconds to `(Y, M, D, h, m, s)` UTC.
pub(crate) fn unix_secs_to_utc(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32, hour, min, sec)
}

/// One EXIF entry: its tag, its type number, how many values it has, and their bytes.
type Entry = (u16, u16, u32, Vec<u8>);

fn text(tag: u16, value: &str) -> Entry {
    let mut bytes = value.as_bytes().to_vec();
    bytes.push(0);
    (tag, 2, bytes.len() as u32, bytes)
}

fn long(tag: u16, value: u32) -> Entry {
    (tag, 4, 1, value.to_be_bytes().to_vec())
}

fn rationals(tag: u16, values: &[(u32, u32)]) -> Entry {
    let bytes = values.iter().flat_map(|(top, bottom)| [top.to_be_bytes(), bottom.to_be_bytes()].concat()).collect();
    (tag, 5, values.len() as u32, bytes)
}

/// A big-endian directory that starts at `offset`, followed by the values that do not fit into its entries.
/// `entries` must be in the order of their tags.
fn directory(offset: u32, entries: &[Entry]) -> Vec<u8> {
    let data_start = offset + 2 + entries.len() as u32 * 12 + 4;
    let mut table = (entries.len() as u16).to_be_bytes().to_vec();
    let mut data: Vec<u8> = Vec::new();
    for (tag, kind, count, bytes) in entries {
        table.extend_from_slice(&tag.to_be_bytes());
        table.extend_from_slice(&kind.to_be_bytes());
        table.extend_from_slice(&count.to_be_bytes());
        if bytes.len() <= 4 {
            let mut inline = bytes.clone();
            inline.resize(4, 0);
            table.extend_from_slice(&inline);
        } else {
            table.extend_from_slice(&(data_start + data.len() as u32).to_be_bytes());
            data.extend_from_slice(bytes);
            data.resize(data.len().next_multiple_of(2), 0);
        }
    }
    table.extend_from_slice(&0u32.to_be_bytes()); // no next directory
    table.extend_from_slice(&data);
    table
}

fn gps_entries(info: &StoredInfo) -> Option<Vec<Entry>> {
    let (latitude, longitude) = (info.latitude?, info.longitude?);
    let degrees = |value: f64| {
        let units = (value.abs() * 36_000_000.0).round() as u64; // 1/10000 of a second
        let part = |value: u64| value as u32;
        [(part(units / 36_000_000), 1), (part(units / 600_000 % 60), 1), (part(units % 600_000), 10_000)]
    };
    let mut entries = vec![
        (0x0000, 1, 4, vec![2, 3, 0, 0]),
        text(0x0001, if latitude < 0.0 { "S" } else { "N" }),
        rationals(0x0002, &degrees(latitude)),
        text(0x0003, if longitude < 0.0 { "W" } else { "E" }),
        rationals(0x0004, &degrees(longitude)),
    ];
    if let Some(altitude) = info.altitude {
        entries.push((0x0005, 1, 1, vec![u8::from(altitude < 0.0)]));
        entries.push(rationals(0x0006, &[((altitude.abs() * 100.0).round() as u32, 100)]));
    }
    Some(entries)
}

/// Builds a big-endian EXIF segment: the date (of the video when it is known, otherwise now), the place and
/// camera when the video names them, and the Apple MakerNote with the ID shared with the movie.
fn build_exif_app1_segment(asset_id: &str, info: &StoredInfo) -> Vec<u8> {
    let (now, utc) = current_utc_exif_timestamp();
    let (date, offset) = match &info.exif_date {
        Some(date) => (date.clone(), info.exif_offset.as_deref().unwrap_or(utc)),
        None => (now, utc),
    };
    let maker_note = build_apple_maker_note(asset_id);
    let exif = [
        (0x9000, 7, 4, b"0232".to_vec()),
        text(0x9003, &date),
        text(0x9004, &date),
        text(0x9010, offset),
        text(0x9011, offset),
        text(0x9012, offset),
        (0x927C, 7, maker_note.len() as u32, maker_note),
    ];
    let gps = gps_entries(info);

    let main = |exif_at: u32, gps_at: u32| {
        let mut entries = Vec::new();
        entries.extend(info.make.as_deref().map(|make| text(0x010F, make)));
        entries.extend(info.model.as_deref().map(|model| text(0x0110, model)));
        entries.push((0x0112, 3, 1, vec![0, 1])); // upright
        entries.push(text(0x0131, "LivePhoto Studio"));
        entries.push(text(0x0132, &date));
        entries.push(long(0x8769, exif_at));
        entries.extend(gps.as_ref().map(|_| long(0x8825, gps_at)));
        directory(8, &entries)
    };
    let exif_at = 8 + main(0, 0).len() as u32; // the length does not depend on the offsets
    let exif = directory(exif_at, &exif);
    let gps_at = exif_at + exif.len() as u32;

    let mut tiff = b"MM\x00\x2A\x00\x00\x00\x08".to_vec();
    tiff.extend_from_slice(&main(exif_at, gps_at));
    tiff.extend_from_slice(&exif);
    if let Some(entries) = &gps {
        tiff.extend_from_slice(&directory(gps_at, entries));
    }

    // 0xFF 0xE1, the length (which counts its own 2 bytes), "Exif\0\0", then the directories
    let payload_len = 2 + 6 + tiff.len();
    let mut app1 = Vec::with_capacity(2 + payload_len);
    app1.push(0xFF);
    app1.push(0xE1);
    app1.extend_from_slice(&(payload_len as u16).to_be_bytes());
    app1.extend_from_slice(b"Exif\0\0");
    app1.extend_from_slice(&tiff);
    app1
}

/// Builds an Apple iOS MakerNote block ("Apple iOS\0\0\x01MM") with a single IFD entry:
/// tag 0x0011 (17 = ContentIdentifier), ASCII (type 2), NUL-terminated UUID string.
/// Note: offsets inside Apple iOS MakerNote are relative to the start of the MakerNote block.
fn build_apple_maker_note(asset_id: &str) -> Vec<u8> {
    let mut id_bytes = asset_id.as_bytes().to_vec();
    id_bytes.push(0); // NUL terminator

    // Layout inside MakerNote (offsets relative to byte 0 of "Apple iOS..."):
    // 0..14:  "Apple iOS\0\0\x01MM" (14 bytes)
    // 14..16: entry count = 1 (u16 BE)
    // 16..28: entry 0: tag=0x0011 (17), type=2 (ASCII), count=id_bytes.len(), offset=32
    // 28..32: next_ifd = 0 (u32 BE)
    // 32..:   id_bytes (NUL-terminated)
    let value_offset: u32 = 32;
    let mut mn = Vec::with_capacity(32 + id_bytes.len());
    mn.extend_from_slice(b"Apple iOS\0\0\x01MM");
    mn.extend_from_slice(&1u16.to_be_bytes());
    mn.extend_from_slice(&0x0011u16.to_be_bytes());
    mn.extend_from_slice(&2u16.to_be_bytes());
    mn.extend_from_slice(&(id_bytes.len() as u32).to_be_bytes());
    mn.extend_from_slice(&value_offset.to_be_bytes());
    mn.extend_from_slice(&0u32.to_be_bytes());
    mn.extend_from_slice(&id_bytes);
    mn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injects_apple_maker_note_content_identifier_into_jpeg() {
        // Minimal valid JPEG SOI + EOI
        let minimal_jpeg = [0xFF, 0xD8, 0xFF, 0xD9];
        let asset_id = "7ED8E3F1-C435-45F8-AB78-79EDB2206F9E";
        let out = inject_into_jpeg_bytes(&minimal_jpeg, asset_id, &StoredInfo::default()).unwrap();

        assert_eq!(&out[0..2], &[0xFF, 0xD8]);
        assert_eq!(&out[2..4], &[0xFF, 0xE1]);
        assert!(out.windows(b"Apple iOS".len()).any(|w| w == b"Apple iOS"));
        assert!(out.windows(asset_id.len()).any(|w| w == asset_id.as_bytes()));
        assert!(out.windows(b"LivePhoto Studio\0".len()).any(|w| w == b"LivePhoto Studio\0"));
        assert!(out.windows(b"+00:00\0".len()).any(|w| w == b"+00:00\0"));
        assert!(out.windows(b"0232".len()).any(|w| w == b"0232"));
        // Verify ExifIFD contains DateTimeOriginal (0x9003) and OffsetTimeOriginal (0x9011)
        assert!(out.windows(2).any(|w| w == 0x9003u16.to_be_bytes()));
        assert!(out.windows(2).any(|w| w == 0x9011u16.to_be_bytes()));
        assert_eq!(&out[out.len() - 2..], &[0xFF, 0xD9]);
    }

    /// Set `LP_KEEP_EXIF` to a real JPEG to write a file that `sips` or Photos can open.
    #[test]
    fn writes_the_date_place_and_camera_of_the_video() {
        const ID: &str = "7ED8E3F1-C435-45F8-AB78-79EDB2206F9E";
        let info = livephoto_core::SourceInfo {
            created: Some("2024-05-01T18:30:00+0800".into()),
            location: Some("-33.8568+151.2153+004.500/".into()),
            make: Some("Google".into()),
            model: Some("Pixel 9".into()),
        }
        .stored();
        let out = inject_into_jpeg_bytes(&[0xFF, 0xD8, 0xFF, 0xD9], ID, &info).unwrap();
        let found = livephoto_core::inspect_still_asset_id(&out);
        assert_eq!(found.asset_id.as_deref(), Some(ID));
        assert_eq!(found.exif_date.as_deref(), Some("2024:05:01 18:30:00"));
        for part in ["+08:00", "Google", "Pixel 9"] {
            assert!(out.windows(part.len()).any(|w| w == part.as_bytes()), "{part}");
        }
        let degrees: Vec<u8> = [33u32, 1, 51, 1, 244_800, 10_000].iter().flat_map(|v| v.to_be_bytes()).collect();
        assert!(out.windows(degrees.len()).any(|w| w == degrees), "33 degrees 51 minutes 24.48 seconds");
        if let Ok(photo) = std::env::var("LP_KEEP_EXIF") {
            inject_apple_content_identifier(Path::new(&photo), ID, &info).unwrap();
        }
    }

    #[test]
    fn converts_unix_seconds_to_utc_calendar() {
        assert_eq!(unix_secs_to_utc(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(unix_secs_to_utc(1_735_689_600), (2025, 1, 1, 0, 0, 0));
        assert_eq!(unix_secs_to_utc(1_709_164_800), (2024, 2, 29, 0, 0, 0)); // leap day
    }
}
