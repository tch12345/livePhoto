# Traps already hit

Each of these cost time once. Do not undo the fixes.

| Trap | What to know |
|---|---|
| **Reader ends early** | `copyNextSampleBuffer()` returns nil at the end *and* on failure. Without checking `reader.status`, a cut-off video was saved as a good one |
| **"Motion Not Available" on the iPhone** | Photos plays a Live Photo with only `still-image-time`, but the Lock Screen refuses it. The MOV also needs `live-photo-still-image-transform` and a `live-photo-info` entry for every frame. See "Lock Screen metadata" below |
| **Writer stops asking** | A failed writer never calls back, so waiting on the group alone hangs. The wait loop checks `writer.status` |
| **Extra frames in passthrough** | A 75-frame clip can hold more, because decoding must start at an earlier key frame. That is correct |
| **Timestamps** | The `apple-live-photo` skill says to retime samples to zero. This code does not: `startSession(atSourceTime:)` does it and keeps B-frame order. Keep the code's way |
| **Washed-out colours when rendering** | `CGColorSpace.itur_709` has a different curve from the 709 space AVFoundation uses. Use `videoColorSpace` in `WallpaperEdit.swift` |
| **Windows movie metadata** | FFmpeg movies count 1000 units a second, AVFoundation 600. Track and edit times must use the clock in `mvhd`. The setup box is `setu` and the transform type is 83; other values give "Motion Not Available" |
| **USB data format** | macOS 26 and later list USB devices under `SPUSBHostDataType` with new field names. The old type comes back empty, with no error |
| **`libswift_Concurrency` crash at launch** | Every package that links the Swift bridge needs the `/usr/lib/swift` rpath in its own `build.rs` |
| **macOS bash is 3.2** | An empty array with `set -u` is an error. Use `${ARR[@]+"${ARR[@]}"}` |
| **AirDrop deadlock** | The bridge waits for the main thread, so never call it from the main thread |
| **Tests that pass by skipping** | `blackbox_*` print ok without `LP_BLACKBOX_VIDEO`. Under a second is normal for a real run; 0.00 s means skipped |
| **Page cannot play a video** | The asset protocol scope is empty on purpose. `probe_video` allows one file at a time. Do not widen it |
| **WKWebView snapshots off screen** | Animations freeze there, so colours look wrong. Turn transitions off before judging |

## Lock Screen metadata
Apple does not document this. It was worked out on 24 December 2026 from Apple's own analyzer in macOS 27.3,
which gives the same refusal (`settlingEffectMissingMetadata`) for a file the iPhone refused.
- Every entry is 136 little-endian bytes, layout version 3. A field counts only if its flag bit is set (`0x2A` and `0x40`).
- Needed: frame transform, frame times and motion blur. We write "no movement", which is true for an ordinary video.
- The track's setup data needs both `dims` (frame size) and `cfgv` (version record). Without either one, iOS ignores the transforms.
- The Mac can check the metadata only. Picture quality, stability and the time range are judged on the iPhone.

## Proven on a real iPhone
- An unedited 1080p 30 fps clip moves as a Lock Screen wallpaper on an iPhone 17 Pro Max (user confirmed, 24 December 2026).

## Not proven yet
Update this list when the user confirms something.
- Clips changed with Fit and Motion as a wallpaper on a real iPhone.
- 4K clips as wallpaper: another project reports that 4K was refused where 1080p worked.
- AirDrop to an iPhone, and import into Photos.
- HDR video: passthrough keeps it, but the re-encoding path reads 8-bit frames and has not been checked.
- The Windows app: its metadata passes the Mac analyzer, but its FFmpeg steps and the app itself have not been run.
- The DMG is signed ad hoc, not notarized, and built for Apple Silicon only.
