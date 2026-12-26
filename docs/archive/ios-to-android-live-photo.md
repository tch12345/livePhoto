# [ARCHIVED] iOS Live Photo to Android Motion Photo

> **Archived:** Implementation completed across Desktop (macOS & Windows), iOS/iPadOS, and Android apps (Samsung SEFT + Google XMP v2 + legacy MicroVideo v1). Kept here for historical technical reference.

Design notes for adding **iOS → Android** conversion (turning an Apple Live Photo or a video clip into an Android Motion Photo `.jpg`).

## Goal

Let users:
1. Drop an existing iPhone Live Photo (`.pvt` bundle, or a paired `.heic`/`.jpg` + `.mov`) and convert it into a single Android Motion Photo `.jpg`.
2. Export any video clip from Studio as an **iPhone Live Photo**, an **Android Motion Photo**, or **both**.

## Target format: Android Motion Photo (XMP v2)

Unlike Apple Live Photos (two separate files linked by a UUID), an Android Motion Photo is a **single `.jpg` file** with an `.mp4` appended right after the JPEG `EOI` (`FF D9`) marker and described by an XMP block in the JPEG `APP1` segment.

### Required XMP fields (Google Motion Photo v2)
Supported by Android 11+, Google Photos, Pixel, Xiaomi, OPPO, vivo, OnePlus, and modern Samsung One UI:

- `Camera:MotionPhoto="1"`
- `Camera:MotionPhotoVersion="1"`
- `Camera:MotionPhotoPresentationTimestampUs="<microseconds>"` (mapped from Apple's `still-image-time`)
- `Container:Directory` with two `rdf:li` items:
  1. Primary image: `Item:Mime="image/jpeg"`, `Item:Semantic="Primary"`, `Item:Length="0"`, `Item:Padding="0"`
  2. Appended video: `Item:Mime="video/mp4"`, `Item:Semantic="MotionPhoto"`, `Item:Length="<exact_mp4_byte_size>"`, `Item:Padding="0"`

*(Optional legacy compatibility: also check whether Samsung Gallery on older One UI needs `MotionPhoto_Data` or if standard XMP v2 suffices on target devices.)*

## Conversion pipeline

1. **Input pairing**
   - Accept a `.pvt` folder/bundle, or a `.heic`/`.jpg` + `.mov` pair (match by filename stem or Apple `ContentIdentifier` UUID).
   - Never modify, move, or delete source files.
2. **Read keyframe timestamp**
   - Extract `still-image-time` from the `.mov` metadata track and convert to microseconds for `MotionPhotoPresentationTimestampUs` (fall back to `-1` if unavailable).
3. **Prepare the still image (`.jpg`)**
   - If the still is `.heic`, decode to high-quality JPEG while preserving EXIF metadata (orientation, capture date, GPS, ICC color profile).
   - If already `.jpg`, reuse it cleanly without re-compressing when possible.
4. **Remux the video (`.mov` → `.mp4`)**
   - Strip Apple-only QuickTime metadata tracks (`mdta` / `live-photo-info` / `still-image-time`) that some Android decoders reject.
   - Remux video + audio into `.mp4` with `-c copy -movflags +faststart` (passthrough first; only re-encode to H.264/AAC if the codec is unsupported or user requests maximum Android compatibility).
5. **Inject XMP and concatenate**
   - Insert/merge the XMP `APP1` segment into the JPEG with `Item:Length` set to the exact byte length of the `.mp4`.
   - Write `[JPEG bytes] + [MP4 bytes]` into staging first, then move atomically to the export folder (never overwriting earlier exports).
6. **Verify output**
   - Reopen the finished `.jpg`, parse its XMP `Container:Directory`, slice the trailing `Item:Length` bytes, confirm the slice begins with a valid ISO BMFF `ftyp` box, and probe the embedded MP4 to verify frame count and duration.

## Where this fits in the codebase

| Area | Responsibility |
| --- | --- |
| `crates/livephoto-core/src/motion_photo.rs` (new) | Pure Rust JPEG `APP1` XMP writer/reader and `[JPEG + MP4]` assembler + verifier (shared by macOS and Windows) |
| `crates/macos-bridge/` | HEIC → JPEG decode (ImageIO), `.mov` → `.mp4` remux (AVFoundation), reading `still-image-time` |
| `crates/windows-bridge/` | HEIC → JPEG decode and `.mov` → `.mp4` remux via bundled FFmpeg |
| `src-tauri/src/commands.rs` & `lib.rs` | Export target option (`ios` / `android` / `both`) + `convert_live_photo_to_android` command (`spawn_blocking`) |
| `ui/index.html`, `app.js`, `ui/i18n/locales/` | Format picker UI, `.pvt` / paired-file drop handling, and English + Simplified Chinese copy |

## Implementation status

- [x] Implemented pure-Rust XMP Motion Photo v2 + legacy MicroVideo v1 injector & verifier in `crates/livephoto-core/src/motion_photo.rs` with unit tests.
- [x] Added `.mov` → `.mp4` remux and `.heic` → `.jpg` conversion helpers plus `.pvt` / paired-file resolver in `src-tauri/src/transfer.rs`.
- [x] Wired `pick_live_photo_file`, `export_android_motion_photo`, `convert_live_photo_to_android`, `push_to_android` (USB `adb`), and Wi-Fi QR `/android.jpg` endpoint, plus browser mocks in `ui/app.js` and `en.js` + `zh-CN.js` copy.
- [x] Added unit tests covering XMP replacement, `.pvt` & paired-file resolution, collision-safe export, and HTTP `/android.jpg` verification.
- [ ] Test generated `MVIMG_*.jpg` on real Android devices (Google Photos, Samsung Gallery, Xiaomi/OPPO/vivo Gallery) before claiming full Android compatibility.
