use std::fs;
use std::path::Path;

use crate::BridgeError;

/// Injects an EXIF APP1 segment containing an Apple iOS MakerNote with tag `0x0011` (17 = ContentIdentifier)
/// directly into a JPEG file without requiring any external `exiftool` binary.
pub fn inject_apple_content_identifier(jpeg_path: &Path, asset_id: &str) -> Result<(), BridgeError> {
    let bytes = fs::read(jpeg_path).map_err(|e| BridgeError::native("storage_failed", e))?;
    let updated = inject_into_jpeg_bytes(&bytes, asset_id)?;
    fs::write(jpeg_path, updated).map_err(|e| BridgeError::native("storage_failed", e))?;
    Ok(())
}

pub fn inject_into_jpeg_bytes(jpeg: &[u8], asset_id: &str) -> Result<Vec<u8>, BridgeError> {
    if jpeg.len() < 2 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return Err(BridgeError::native("write_failed", "Not a valid JPEG image"));
    }

    let app1 = build_exif_app1_segment(asset_id);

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

/// Builds a Big-Endian TIFF EXIF APP1 segment containing:
/// - IFD0: Orientation (0x0112), Software (0x0131), DateTime (0x0132), ExifIFDPointer (0x8769)
/// - ExifIFD: ExifVersion (0x9000 = "0232"), DateTimeOriginal (0x9003), DateTimeDigitized (0x9004),
///   OffsetTime (0x9010), OffsetTimeOriginal (0x9011), OffsetTimeDigitized (0x9012),
///   MakerNote (0x927C = Apple iOS tag 17)
fn build_exif_app1_segment(asset_id: &str) -> Vec<u8> {
    let (dt_str, tz_str) = current_utc_exif_timestamp();
    let software_bytes = b"LivePhoto Studio\0";
    let mut dt_bytes = dt_str.into_bytes();
    dt_bytes.push(0); // 20 bytes including NUL
    let mut tz_bytes = tz_str.as_bytes().to_vec();
    tz_bytes.push(0); // 7 bytes including NUL
    let maker_note = build_apple_maker_note(asset_id);

    let align2 = |n: u32| (n + 1) & !1;

    // TIFF header (8 bytes)
    // IFD0: 2 + 4*12 + 4 = 54 bytes (at offset 8..62)
    // ExifIFD: 2 + 7*12 + 4 = 90 bytes (at offset 62..152)
    // Data pool starts at offset 152 (word-aligned for strict TIFF/ImageIO readers)
    let ifd0_offset: u32 = 8;
    let exif_ifd_offset: u32 = 62;
    let data_start: u32 = 152;

    let software_off = data_start;
    let dt_off = align2(software_off + software_bytes.len() as u32);
    let tz_off = align2(dt_off + dt_bytes.len() as u32);
    let maker_note_off = align2(tz_off + tz_bytes.len() as u32);

    let mut tiff = Vec::with_capacity(maker_note_off as usize + maker_note.len());
    // TIFF Header ("MM", 42, ifd0_offset)
    tiff.extend_from_slice(b"MM");
    tiff.extend_from_slice(&42u16.to_be_bytes());
    tiff.extend_from_slice(&ifd0_offset.to_be_bytes());

    let push_entry = |buf: &mut Vec<u8>, tag: u16, kind: u16, count: u32, val_or_off: u32| {
        buf.extend_from_slice(&tag.to_be_bytes());
        buf.extend_from_slice(&kind.to_be_bytes());
        buf.extend_from_slice(&count.to_be_bytes());
        buf.extend_from_slice(&val_or_off.to_be_bytes());
    };

    // IFD0 (4 entries in ascending tag order: 0x0112, 0x0131, 0x0132, 0x8769)
    tiff.extend_from_slice(&4u16.to_be_bytes());
    // 0x0112 Orientation (SHORT = 3, count = 1, value = 1 left-aligned in 4-byte BE field = 0x0001_0000)
    push_entry(&mut tiff, 0x0112, 3, 1, 0x0001_0000);
    // 0x0131 Software (ASCII = 2)
    push_entry(&mut tiff, 0x0131, 2, software_bytes.len() as u32, software_off);
    // 0x0132 DateTime (ASCII = 2)
    push_entry(&mut tiff, 0x0132, 2, dt_bytes.len() as u32, dt_off);
    // 0x8769 ExifIFDPointer (LONG = 4)
    push_entry(&mut tiff, 0x8769, 4, 1, exif_ifd_offset);
    tiff.extend_from_slice(&0u32.to_be_bytes()); // next IFD = 0

    // ExifIFD (7 entries in ascending tag order: 0x9000, 0x9003, 0x9004, 0x9010, 0x9011, 0x9012, 0x927C)
    tiff.extend_from_slice(&7u16.to_be_bytes());
    // 0x9000 ExifVersion (UNDEFINED = 7, count = 4, inline "0232")
    push_entry(&mut tiff, 0x9000, 7, 4, u32::from_be_bytes(*b"0232"));
    push_entry(&mut tiff, 0x9003, 2, dt_bytes.len() as u32, dt_off); // DateTimeOriginal
    push_entry(&mut tiff, 0x9004, 2, dt_bytes.len() as u32, dt_off); // DateTimeDigitized
    push_entry(&mut tiff, 0x9010, 2, tz_bytes.len() as u32, tz_off); // OffsetTime
    push_entry(&mut tiff, 0x9011, 2, tz_bytes.len() as u32, tz_off); // OffsetTimeOriginal
    push_entry(&mut tiff, 0x9012, 2, tz_bytes.len() as u32, tz_off); // OffsetTimeDigitized
    push_entry(&mut tiff, 0x927C, 7, maker_note.len() as u32, maker_note_off); // MakerNote
    tiff.extend_from_slice(&0u32.to_be_bytes()); // next IFD = 0

    debug_assert_eq!(tiff.len(), data_start as usize);
    tiff.extend_from_slice(software_bytes);
    tiff.resize(dt_off as usize, 0);
    tiff.extend_from_slice(&dt_bytes);
    tiff.resize(tz_off as usize, 0);
    tiff.extend_from_slice(&tz_bytes);
    tiff.resize(maker_note_off as usize, 0);
    tiff.extend_from_slice(&maker_note);

    // Wrap in JPEG APP1 segment: 0xFF 0xE1, u16 length (includes the 2 length bytes), "Exif\0\0", tiff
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
        let out = inject_into_jpeg_bytes(&minimal_jpeg, asset_id).unwrap();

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

    #[test]
    fn converts_unix_seconds_to_utc_calendar() {
        assert_eq!(unix_secs_to_utc(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(unix_secs_to_utc(1_735_689_600), (2025, 1, 1, 0, 0, 0));
        assert_eq!(unix_secs_to_utc(1_709_164_800), (2024, 2, 29, 0, 0, 0)); // leap day
    }
}
