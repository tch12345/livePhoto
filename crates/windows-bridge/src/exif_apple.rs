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

/// Builds a Big-Endian TIFF EXIF APP1 segment containing:
/// IFD0 -> ExifIFDPointer (0x8769) -> MakerNote (0x927C) -> Apple iOS MakerNote -> tag 0x0011 (17) = asset_id.
fn build_exif_app1_segment(asset_id: &str) -> Vec<u8> {
    let maker_note = build_apple_maker_note(asset_id);

    // TIFF layout (all offsets relative to start of TIFF header "MM\0*"):
    // 0..8:    TIFF header ("MM", 0x002A, offset_ifd0 = 8)
    // 8..26:   IFD0 (count=1, 1 entry of 12 bytes for ExifIFDPointer=0x8769 -> offset 26, next_ifd=0)
    // 26..44:  ExifIFD (count=1, 1 entry of 12 bytes for MakerNote=0x927C -> offset 44, next_ifd=0)
    // 44..:    maker_note bytes
    let ifd0_offset: u32 = 8;
    let exif_ifd_offset: u32 = 26;
    let maker_note_offset: u32 = 44;

    let mut tiff = Vec::with_capacity(44 + maker_note.len());
    // TIFF Header
    tiff.extend_from_slice(b"MM");
    tiff.extend_from_slice(&42u16.to_be_bytes());
    tiff.extend_from_slice(&ifd0_offset.to_be_bytes());

    // IFD0: 1 entry (ExifIFDPointer = 0x8769, LONG = 4, count = 1, value = exif_ifd_offset)
    tiff.extend_from_slice(&1u16.to_be_bytes());
    tiff.extend_from_slice(&0x8769u16.to_be_bytes());
    tiff.extend_from_slice(&4u16.to_be_bytes());
    tiff.extend_from_slice(&1u32.to_be_bytes());
    tiff.extend_from_slice(&exif_ifd_offset.to_be_bytes());
    tiff.extend_from_slice(&0u32.to_be_bytes()); // next IFD = 0

    // ExifIFD: 1 entry (MakerNote = 0x927C, UNDEFINED = 7, count = maker_note.len(), offset = maker_note_offset)
    tiff.extend_from_slice(&1u16.to_be_bytes());
    tiff.extend_from_slice(&0x927Cu16.to_be_bytes());
    tiff.extend_from_slice(&7u16.to_be_bytes());
    tiff.extend_from_slice(&(maker_note.len() as u32).to_be_bytes());
    tiff.extend_from_slice(&maker_note_offset.to_be_bytes());
    tiff.extend_from_slice(&0u32.to_be_bytes()); // next IFD = 0

    // MakerNote payload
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
        assert_eq!(&out[out.len() - 2..], &[0xFF, 0xD9]);
    }
}
