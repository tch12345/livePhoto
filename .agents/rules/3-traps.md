# Traps already hit

Each of these cost time once. Do not undo the fixes.

| Trap | What to know |
|---|---|
| **Reader ends early** | `copyNextSampleBuffer()` returns nil at the end *and* on failure. Without checking `reader.status`, a cut-off video was saved as a good one |
| **Reader says completed anyway** | On a busy Mac, `reader.status` was `.completed` for a cut-off file (about 1 run in 30). `requireFrames` also checks that the frames reach the end of the clip |
| **"Motion Not Available" on the iPhone** | Photos plays a Live Photo with only `still-image-time`, but the Lock Screen refuses it. The MOV also needs `live-photo-still-image-transform` and a `live-photo-info` entry for every frame. See "Lock Screen metadata" below |
| **Video too large for the Lock Screen** | The iPhone log says `[FRC] High Quality Mode does not support resolution >= 4K` for 1440×2560, and the Lock Screen shows "Motion Not Available". The Mac analyzer does not notice. Larger videos are made to fit 1920×1440 by default, the frame size an iPhone 17 Pro Max uses for its own Live Photos (its photo is 3024×4032, its video is stored at 1440×1920); "Lossless passthrough" keeps the original |
| **Writer stops asking** | A failed writer never calls back, so waiting on the group alone hangs. The wait loop checks `writer.status` |
| **Extra frames in passthrough** | A 75-frame clip can hold more, because decoding must start at an earlier key frame. That is correct |
| **Timestamps** | The `apple-live-photo` skill says to retime samples to zero. This code does not: `startSession(atSourceTime:)` does it and keeps B-frame order. Keep the code's way |
| **Stored time is not shown time** | Copied samples keep their stored time, which an edit list can shift by some frames (common in downloaded videos). Use `CMSampleBufferGetOutputPresentationTimeStamp`, or the Lock Screen metadata starts late and rendered movies start blank |
| **Washed-out colours when rendering** | `CGColorSpace.itur_709` has a different curve from the 709 space AVFoundation uses. Use `videoColorSpace` in `WallpaperEdit.swift` |
| **Windows movie metadata** | FFmpeg movies count 1000 units a second, AVFoundation 600. Track and edit times must use the clock in `mvhd`. The setup box is `setu` and the transform type is 83; other values give "Motion Not Available" |
| **USB data format** | macOS 26 and later list USB devices under `SPUSBHostDataType` with new field names. The old type comes back empty, with no error |
| **`libswift_Concurrency` crash at launch** | Every package that links the Swift bridge needs the `/usr/lib/swift` rpath in its own `build.rs` |
| **macOS bash is 3.2** | An empty array with `set -u` is an error. Use `${ARR[@]+"${ARR[@]}"}` |
| **AirDrop deadlock** | The bridge waits for the main thread, so never call it from the main thread |
| **Tests that pass by skipping** | `blackbox_*` print ok without `LP_BLACKBOX_VIDEO`. Under a second is normal for a real run; 0.00 s means skipped |
| **Page cannot play a video** | The asset protocol scope is empty on purpose. `probe_video` allows one file at a time. Do not widen it |
| **WKWebView snapshots off screen** | Animations freeze there, so colours look wrong. Turn transitions off before judging |
| **Samsung Gallery ignores Motion Photo without SEFT** | Google XMP alone plays in Google Photos, but Samsung One UI Gallery requires the Samsung SEF trailer (`MotionPhoto_Data` tag `00 00 30 0A` + `MotionPhoto_Version="mpv3"` tag `00 00 31 0A` + `SEFH` v107 + `SEFT`), with XMP `Primary Item:Padding="24"` and `MotionPhoto Item:Length = V + 75`. Always write both |
| **iOS HEIC -> JPEG MPF HDR Gain Map** | `CGImageDestinationAddImageFromSource` copies Apple's secondary HDR Gain Map JPEG after primary `FF D9`, corrupting Android Motion Photo container offsets. Decode `CGImage` and copy only clean EXIF/TIFF/GPS/Orientation |
| **iOS `AVAssetExportPresetPassthrough` `.mp4` fails on `.mov`** | Silently falling back to raw `.mov` (`ftypqt`) makes Android galleries treat the Motion Photo as static. Use `AVAssetReader` + `AVAssetWriter(fileType: .mp4)` passthrough with H.264 `.mp4` fallback and verify the brand is not `qt  ` |
| **Kotlin nested `/*` in KDoc** | Kotlin nests `/* ... */` block comments. Never write `video/*` or `image/*` inside `/** ... */` KDoc comments |
| **Windows accepted socket inherits `nonblocking`** | On Windows Winsock2 (and BSD/macOS), `TcpListener::set_nonblocking(true)` makes every accepted `TcpStream` non-blocking too. Always call `stream.set_nonblocking(false)?` inside `handle_connection` and `handle_upload_connection`, or real Wi-Fi uploads/downloads immediately abort with `WSAEWOULDBLOCK` / `10053` |
| **`still-image-time` +354ns rounding breaks Lock Screen FRC Pair 13** | Proven from real iPadOS 27 `mediaanalysisd`/`PhotosPosterProvider` Unified Logs: `ffprobe packet=pts_time` rounds repeating fractions like `56/30 = 1.866666...` or `68/30 = 2.266666...` UP to 6 decimals (`1.866667`, +333ns late). On FFmpeg's `11,289,600` Hz `mvhd` timescale that puts `elst[0]` +4 ticks (+354ns) AFTER the cover frame, so `CMTimeRangeContainsTime(stillRange, pts)` returns false and Apple's `VCPSettlingEffectAnalyzer` stops at 32 interpolated frames and cancels `RemoteWriter` (`NUError Code=3 Missing settling effect video results`). Always compute exact rational `pts * time_base` and `floor()` `elst[0]` so `elst_start <= exact_frame_pts < elst_end` |
| **Windows font fallback & cramped pill buttons** | `--font-mono: "SF Mono", "Menlo", "Monaco", ui-monospace` falls back to blocky serif/Courier on Windows 10 WebView2, and fixed short `height: 28px` on tab/pill buttons causes 2-line wrapped text (e.g. `Readiness & Export`) to touch/clip borders. Always include `"Segoe UI Variable", "Segoe UI", "Microsoft YaHei UI"` in `--font-sans` and `"Cascadia Mono", "Consolas"` in `--font-mono`, keep tab/pill buttons `white-space: nowrap` with `min-height` and comfortable padding, and never squeeze complex editing tools (framing, collage, 2D curves) inside a 296 px right sidebar — dock them full-width below the video stage |
| **iOS Lock Screen Check must list all 7 gating conditions explicitly** | Never collapse iOS readiness into a single opaque `iOS Lock Screen: PASS` pill or hide passing checks (such as Resolution `size`). Always render all 7 Apple iOS Lock Screen gating conditions explicitly with live status + measured value: (1) Duration `1.5–3.0s`, (2) Resolution `≤ 1920×1440`, (3) Frame Rate `24–60 fps`, (4) FRC Lead-in `≥ 14 frames`, (5) Cover Frame / PTS Alignment, (6) Motion Smoothness (no freezes/hard cuts), (7) Lock Screen 3 Metadata Atoms |
| **Landscape orientation is NOT a Lock Screen failure (Device Categories)** | Apple iPadOS Lock Screen is landscape (`4:3` / `16:10`) and iPhone Lock Screen also animates landscape Live Photos cleanly without rejecting them. Never deduct readiness points, mark `RISK`, or let `Auto-adjust` forcibly crop landscape videos into portrait; organize **Device Category Fit** broadly by screen class (`Portrait Phones 9:19.5`, `Landscape Tablets 4:3/16:10`, `Foldables & Vertical Tablets 3:4`, `Widescreen / StandBy 16:9`) as its own section with clickable live preview modes |
| **Toggling `hidden` inside flex dock bars causes sudden width/height jumps** | Dynamically toggling `dom.adjustBackgroundRow.hidden` while dragging the Size slider made the entire bottom dock and stage column jump wider/narrower and clip cards on the right. Always keep `.studio-stage-column` and `.studio-bottom-dock` bounded with `min-width: 0; overflow: hidden;`, and dim/disable (`is-disabled`) inactive controls in-place instead of mounting/unmounting them during slider drags |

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
- Large clips made smaller by the app (1440×2560 to 1080×1920) as a wallpaper on a real iPhone.
- AirDrop to an iPhone, and import into Photos.
- HDR video: passthrough keeps it, but the re-encoding path reads 8-bit frames and has not been checked.
- The Windows app: its metadata passes the Mac analyzer, but its FFmpeg steps and the app itself have not been run.
- The DMG is signed ad hoc, not notarized, and built for Apple Silicon only.
