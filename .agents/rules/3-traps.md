# Traps already hit

Each of these cost time once. Do not undo the fixes.

| Trap | What to know |
|---|---|
| **Reader ends early** | `copyNextSampleBuffer()` returns nil at the end *and* on failure. Without checking `reader.status`, a cut-off video was saved as a good one |
| **Reader says completed anyway** | On a busy Mac, `reader.status` was `.completed` for a cut-off file (about 1 run in 30). `requireFrames` also checks that the frames reach the end of the clip |
| **"Motion Not Available" on the iPhone** | Photos plays a Live Photo with only `still-image-time`, but the Lock Screen refuses it. The MOV also needs `live-photo-still-image-transform` and a `live-photo-info` entry for every frame. See "Lock Screen metadata" below |
| **Video too large for the Lock Screen** | The iPhone log says `[FRC] High Quality Mode does not support resolution >= 4K` for 1440×2560, and the Lock Screen shows "Motion Not Available". The Mac analyzer does not notice. The limit depends on the shape, measured with the iPhone's own analyzer (see "Asking the iPhone" below). Any side over 2208 is refused. Pictures narrower than 3:4 and taller than 1920 are accepted but then fail the motion check, so 1242×2208 is worse than 1080×1920. Bigger is not better: never raise a limit without that test. "Lossless passthrough" keeps the original |
| **Movie too heavy for the Lock Screen** | A clip with a curve (2208×1242 at 60 fps, 43 Mbit/s) scored 100 and passed Apple's motion check, but showed "Motion Not Available". See "The 10 MB limit" below. Every renderer encodes at 24 Mbit/s, a video above 32 is encoded again, and a kept one fails the `bitrate` check (Android warns). Never raise the rate for quality |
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
| **Page cannot play a video** | The asset protocol scope is empty on purpose. `probe_video` allows one file at a time. Do not widen it. An added collage video needs `probe_video` with `collage: true`, or the page cannot play it |
| **WKWebView snapshots off screen** | Animations freeze there, so colours look wrong. Turn transitions off before judging. Timers and `requestAnimationFrame` slow down or stop too, so playback can only be judged in a window that is on screen |
| **Samsung Gallery ignores Motion Photo without SEFT** | Google XMP alone plays in Google Photos, but Samsung One UI Gallery requires the Samsung SEF trailer (`MotionPhoto_Data` tag `00 00 30 0A` + `MotionPhoto_Version="mpv3"` tag `00 00 31 0A` + `SEFH` v107 + `SEFT`), with XMP `Primary Item:Padding="24"` and `MotionPhoto Item:Length = V + 75`. Always write both |
| **iOS HEIC -> JPEG MPF HDR Gain Map** | `CGImageDestinationAddImageFromSource` copies Apple's secondary HDR Gain Map JPEG after primary `FF D9`, corrupting Android Motion Photo container offsets. Decode `CGImage` and copy only clean EXIF/TIFF/GPS/Orientation |
| **iOS `AVAssetExportPresetPassthrough` `.mp4` fails on `.mov`** | Silently falling back to raw `.mov` (`ftypqt`) makes Android galleries treat the Motion Photo as static. Use `AVAssetReader` + `AVAssetWriter(fileType: .mp4)` passthrough with H.264 `.mp4` fallback and verify the brand is not `qt  ` |
| **Kotlin nested `/*` in KDoc** | Kotlin nests `/* ... */` block comments. Never write `video/*` or `image/*` inside `/** ... */` KDoc comments |
| **Windows accepted socket inherits `nonblocking`** | On Windows Winsock2 (and BSD/macOS), `TcpListener::set_nonblocking(true)` makes every accepted `TcpStream` non-blocking too. Always call `stream.set_nonblocking(false)?` inside `handle_connection` and `handle_upload_connection`, or real Wi-Fi uploads/downloads immediately abort with `WSAEWOULDBLOCK` / `10053` |
| **`still-image-time` +354ns rounding breaks Lock Screen FRC Pair 13** | Proven from real iPadOS 27 `mediaanalysisd`/`PhotosPosterProvider` Unified Logs: `ffprobe packet=pts_time` rounds repeating fractions like `56/30 = 1.866666...` or `68/30 = 2.266666...` UP to 6 decimals (`1.866667`, +333ns late). On FFmpeg's `11,289,600` Hz `mvhd` timescale that puts `elst[0]` +4 ticks (+354ns) AFTER the cover frame, so `CMTimeRangeContainsTime(stillRange, pts)` returns false and Apple's `VCPSettlingEffectAnalyzer` stops at 32 interpolated frames and cancels `RemoteWriter` (`NUError Code=3 Missing settling effect video results`). Always compute exact rational `pts * time_base` and `floor()` `elst[0]` so `elst_start <= exact_frame_pts < elst_end` |
| **Windows font fallback & cramped pill buttons** | `--font-mono: "SF Mono", "Menlo", "Monaco", ui-monospace` falls back to blocky serif/Courier on Windows 10 WebView2, and fixed short `height: 28px` on tab/pill buttons causes 2-line wrapped text (e.g. `Readiness & Export`) to touch/clip borders. Always include `"Segoe UI Variable", "Segoe UI", "Microsoft YaHei UI"` in `--font-sans` and `"Cascadia Mono", "Consolas"` in `--font-mono`, keep tab/pill buttons `white-space: nowrap` with `min-height` and comfortable padding, and never squeeze complex editing tools (framing, collage, 2D curves) inside a 296 px right sidebar — dock them full-width below the video stage |
| **All 8 Lock Screen conditions stay one click away** | The user first wanted every condition visible, then (28 December 2026) asked for passed checks to be folded. So: the verdict is shown once next to Create, a warning or failure is listed by itself, and passed checks sit in a closed section with their measured values. Never remove one from that section: (1) duration `1.5–3.0s`, (2) size: tall `≤ 1920`, others `≤ 2208`, (3) `24–60 fps`, (4) `≥ 14` frames before the main frame, (5) main frame position, (6) smooth motion, (7) Lock Screen metadata, (8) data rate `≤ 32 Mbit/s` |
| **A picture that fills its frame widens a SwiftUI page** | `.aspectRatio(contentMode: .fill)` as an ordinary child made the iPhone Studio 456 pt wide on a 390 pt screen. Draw it as an `.overlay` of `Color.clear` and clip it. Type-checking cannot show this: look at the screen |
| **Landscape orientation is NOT a Lock Screen failure (Device Categories)** | Apple iPadOS Lock Screen is landscape (`4:3` / `16:10`) and iPhone Lock Screen also animates landscape Live Photos cleanly without rejecting them. Never deduct readiness points, mark `RISK`, or let `Auto-adjust` forcibly crop landscape videos into portrait; organize **Device Category Fit** broadly by screen class (`Portrait Phones 9:19.5`, `Landscape Tablets 4:3/16:10`, `Foldables & Vertical Tablets 3:4`, `Widescreen / StandBy 16:9`) as its own section (“Other Screens”, closed by default) with clickable live preview modes |
| **Toggling `hidden` inside flex dock bars causes sudden width/height jumps** | Dynamically toggling `dom.adjustBackgroundRow.hidden` while dragging the Size slider made the entire bottom dock and stage column jump wider/narrower and clip cards on the right. Always keep `.studio-stage-column` and `.studio-bottom-dock` bounded with `min-width: 0; overflow: hidden;`, and dim/disable (`is-disabled`) inactive controls in-place instead of mounting/unmounting them during slider drags |
| **Repeated frames counted by brightness alone** | A 4K 60 fps clip repeated every tenth picture (54 real ones a second). Calm real movement also changes the average brightness by less than 0.15, so it was counted as frozen. Compare the block that changed most too, and compare with the neighbouring frames: grain makes even two copies differ a little |
| **Measuring motion with fewer pixels** | The iPhone app once sampled 12 by 12 pixels a block to save time. Compression noise then hid 2 of 15 repeated frames, and it was not faster. Average every pixel |
| **A copied clip starts at a key frame** | Android copied from the key frame before the chosen start, so the clip was longer than the app said. The phones now encode a clip that starts after 0.05 s; only "Keep original video" still copies it, with its real length shown |
| **Cover between two frames on the Mac** | Until v0.7.1 the Mac wrote `still-image-time` at the chosen moment, which lay beside a frame in 12 of 16 exports. The cover now is the frame on screen at that moment, and its time is rounded **down** to 1/600 s. Do not round to nearest |
| **An iPhone's own photo breaks our rules** | A real iPhone 17 Pro Max Live Photo averages 22.6 fps and has its still 36.7 ms from the nearest frame. Below 24 fps, a cover between frames and a missing date only warn. Only a cover up to 1 ms late (the rounding bug above) fails |
| **Audit names** | Found in macOS 27.3: `settlingEffectInvalidTimeRange`, `…LivePhotoKeyFrameTimeOutOfBoundFailure`, `…FRCGatingFailure`, `…MetadataIntegrityFailure`, `…VideoQualityGatingFailure`. Size, duration, frame rate and date have no Apple name, so they are `app…` checks. The names are Apple's, the thresholds are ours. Never invent a `settlingEffect…` name |
| **QuickTime video inside an Android photo** | `mp4_copy` (`transfer/android.rs`) must return an error rather than fall back to the `.mov` (brand `qt  `): the photo would not move |
| **Apple's analyzer on the Mac is not complete** | In macOS 27.3 `+[VCPSettlingEffectAnalyzer getSettlingEffectTimeRange:]` always returns an invalid range, so it answers `settlingEffectInvalidTimeRange` even for an iPhone's own photo. The real algorithm is only in iOS. Never call the audit "the same as Apple" |
| **Moving the picture or moving the crop** | A positive offset moves the picture right and down. FFmpeg's `crop` moves the window instead, so the sign is the opposite: `(iw-ow)/2 - offset`. With `+` the export moves the other way than the preview |
| **Dragging inside a SwiftUI `ScrollView`** | The page scrolls away under the finger. Use `highPriorityGesture`, switch scrolling off while the finger is down, and keep that state in `@GestureState`: `onEnded` is not called when iOS cancels a touch, so scrolling would stay off. See `ClipTrimmer.swift` |
| **A drag that stops after one step (Android)** | The motion graph had the main frame and strength as keys of `pointerInput`. Dragging changes both, so Compose restarted the gesture at once and the finger was lost. Give `pointerInput` only keys that a drag cannot change, and read the rest through `rememberUpdatedState` |
| **The page jumped while dragging (iPhone)** | A bar was shown or hidden by the clip length, which the finger was changing, so everything below it moved. Never add or remove a view because of a value that is being dragged. The verdict line keeps one height in every state |
| **The track jumped when a handle was released** | The view was centred on the clip again after every drag. It may move only to keep the handle in view, or when something else moved the clip (`trim_view_showing`, `trim_view_showing_clip`) |
| **The phone buzzed all the time while trimming** | `selectionChanged()` ran for every frame. Tap only when a value of `TrimFeel` changes |
| **A small preview squeezed the clock (iPhone)** | The Lock Screen drawing had fixed heights and pushed the phone out of shape. Draw it at one size and scale it |
| **Rendering on Android** | Never call `eglTerminate`: the UI shares the display. Set `KEY_ROTATION` to 0 and rotate in the shader. Set `KEY_ALLOW_FRAME_DROP` to 0 and wait for every SurfaceTexture frame, or frames go missing |
| **Cover in other colours than the movie** | The iPhone app took the cover from a BT.2020 source as it was, but encoded the movie in Rec. 709. The iPhone refused all of them ("Interpolation is gated (brightness)"). The cover of an encoded movie must come from the same decoded frame, in the same colours |
| **Received Android photos were copied as they were** | A phone's own photo looks different from its video (brightness, crop), so iOS refused it ("gated (brightness)"), and shaky or long videos failed too. Every received photo was still marked "wallpaper ready". `LivePhotoAssembler` now uses the Studio's own engine (`VideoStudioEngine`) with a frame of the video as the photo; the switch "Fit for Lock Screen" turns that off. Judged on an iPhone, 28 December 2026: old code 3 of 5 refused, new code 5 of 5 passed. Never write a second converter for a new way in |
| **Metadata on a finer clock than the frames** | The iPhone app wrote `live-photo-info` at 60000 units a second and the frames at 600. A difference of 1/60000 s gave `settlingEffectMetadataIntegrityFailure`. Round both to the 600 clock first |
| **A sent photo lands between old ones on Android** | Galleries sort by the EXIF date, and the copy kept the old date of the source. Every way to Android sets the dates to now, in the copy only: `PhotoDates` given to `write_motion_photo_file` (Mac, Windows, iPhone), `setPhotoDates` (when Android saves). A new way needs it too |
| **A video that does not say its frame rate (Android)** | It counts as 0 fps, and the core would give such a video 30. Android must not encode a video again only for that: use `StudioVideoInfo.adaptation()`, not `neededAdaptation` |
| **A name in Rust that Swift already has** | UniFFI makes global Swift functions in the app itself, so a method with the same name hides them. Give a new function in `crates/livephoto-ffi` a name that no Swift type uses |
| **Score 100 beside a warning** | Uneven motion was added to the checks but not to the score. `score_penalty` in `spec/clip-repair.json` is the same for all apps |
| **HDR encoded without a conversion** | The Windows app looked washed out. The usual tone mapping (hable, mobius) is much brighter than macOS. `to_sdr` in `crates/windows-bridge` and the shader in `GlFrames.kt` copy the curves measured from macOS: HLG light to the power of 0.402, PQ as a share of 205 nits to the power of 0.51 with softer highlights |
| **Two exports in one second** | They shared one folder, so the second could replace the first. `move_entry_atomic` and the folder name now add a number |
| **GIF header from ImageIO** | It writes `GIF87a` although pauses and repeating need `GIF89a`. `Extras.swift` corrects the header |
| **Rust threads have no memory pool** | Until v0.8 every picture and video stayed in memory until the thread ended: 50 MB a video, conversions stopped for ever after 31 in a row, and covers failed with "Could not write the HEIC file". `consume_c_json` in `crates/macos-bridge` opens a pool around every call. Call Swift only through it |
| **A Live Photo with another cover** | iOS compares cover and movie, which nothing here can judge. Such a copy is `new_cover` and never "ready" |
| **`AVAssetReader` keeps 19 pictures of a video** | It decodes ahead: 480 MB for one 4K video, 1.5 GB for a collage, whatever the pixel format. `FrameDecoder.swift` (one file for the Mac and iPhone apps) reads compressed frames, decodes them one by one with VideoToolbox and draws each into its panel at once. Three 4K HDR videos went from 1630 to 450 MB in total and are not slower (30 December 2026, M4). Do not decode video for an export with `AVAssetReader` again, and do not keep a decoded frame: draw it, or ask for a copy (`format(isHDR:isDrawn:)`) |
| **Decoder memory hides in another process** | On a Mac videos are decoded in `VTDecoderXPCService`, so the memory of our own process misses it: 102 MB here, 1530 MB there. An earlier fix (`FullRange`, "2156 MB became 149 MB") only moved the pictures over there. GitHub's virtual Mac counted 1249 to 1349 MB in the process itself. `blackbox_hdr_memory` adds both; never judge memory by `phys_footprint` of the app alone |
| **Setting `player.rate` for every picture** | AVPlayer stopped for up to 0.25 s, and a 30 fps video showed 10 to 22 pictures instead of 14 to 29. `StudioPlayer` stretches the movie in a composition instead. Players of several videos also drift apart, so a collage is played as one movie. WebKit copes better, but change its speed only in steps (`setRate`) |
| **Libraries for processors we do not build** | JNA brings x86 and MIPS versions. On such a phone the app would start without the Rust core and close. Keep `abiFilters` the same as the list in `build-mobile-core.sh` |
| **FFmpeg `select='not(eq(n,...)+...)'` fails with `Cannot allocate memory` at ~100+ terms** | `libavutil/eval.c` parses a flat chain of ~100+ `+` operators recursively and aborts with `EINVAL`/`ENOMEM` (`Error while parsing expression ... Cannot allocate memory`), breaking 60 fps anime/2:1 clips with 100+ duplicate frames. Collapse consecutive dropped frames into `between(n,a,b)` and join terms with a balanced binary tree (`balanced_sum`) so AST depth stays `O(log N)` |
| **This Mac blocks its own Wi-Fi address** | Two P2P devices in one process could not reach each other: UDP to the computer's own LAN address is dropped, `127.0.0.1` works. `Relay::Off` (tests only) therefore listens on loopback |
| **The network code expects Java on Android** | `iroh` asks Android for its name servers through a Java context that this app never sets, and would stop there. `SystemNames` in `crates/livephoto-p2p/src/net.rs` asks the system directly. Do not go back to the default resolver, and do not turn on `platform-verifier` |
| **Rust names that SwiftUI has** | An FFI type called `Link` hides SwiftUI's `Link` in the whole app. The types of a transfer are called `P2p…` |
| **Android gives the share intent again after a rotation** | The shared file was opened a second time. `MainActivity` handles it only when `savedInstanceState` is null |
| **A P2P code belongs to one relay** | The library may move to a nearer relay after a change of network, and a code already on the screen then leads nowhere. `settle` in `crates/livephoto-p2p/src/net.rs` stays with the first one. The phones must call `network_changed`: Android tells Rust nothing, iOS not in every case |
| **Two devices that remember each other** | The receiver listens (`inbox.rs`) with a key both derive from their secret (`Meeting` in `devices.rs`). The sender does not know its relay and calls all of them, so both must be built with the same relay list |
| **A relay is about 1000 times slower** | Measured 30 December 2026: 450 Mbit/s direct, 0.4 through the free relay. Before looking for a slow transfer in our code, see which way it went: the app shows it |
| **"Interrupted" instead of the real reason (P2P)** | The streams end a moment before the reason for closing arrives. `finish` in `session.rs` waits up to one second for it |
| **Windows takes `a:` for a drive** | `Path::file_stem` of a name from another device lost its beginning. Replace the forbidden characters first (`stem` in `src-tauri/src/p2p.rs`) |

## Lock Screen metadata
Apple does not document this. It was worked out on 24 December 2026 from Apple's own analyzer in macOS 27.3,
which gives the same refusal (`settlingEffectMissingMetadata`) for a file the iPhone refused.
- Every entry is 136 little-endian bytes, layout version 3. A field counts only if its flag bit is set (`0x2A` and `0x40`).
- Needed: frame transform, frame times and motion blur. We write "no movement", which is true for an ordinary video.
- The track's setup data needs both `dims` (frame size) and `cfgv` (version record). Without either one, iOS ignores the transforms.
- The Mac can check the metadata only. Picture quality, stability and the time range are judged on the iPhone.

## Asking the iPhone
The complete analyzer is only in iOS, but a small development app on a connected iPhone can load the private
`MediaAnalysis` framework and run `VCPMovieAnalyzer` (type `0x4000000000`) on bundled files. For testing only, never ship it.
- Give `AVAssetWriter` a URL in the app's own temporary folder, or the analysis stops without a result.
- On 28 December 2026 (iPhone 17 Pro Max, iOS 27.3.1) it judged 110 clips cut from three videos. Taller than 1920 and narrower
  than 3:4: 38 of 44 failed `settlingEffectFRCGatingFailure`. 3:4, square and landscape up to 2208: all passed.
- It plays about 13 frames before the main frame (0.41 s at 30 fps).
- With the limits above, 12 of 12 clips passed: 1080×1920, 1920×1080, 2208×1242, and 884×1920 framed with settling.
- Shaky movement fails `settlingEffectFRCGatingFailure` ("deformation"). A shaky 360×480 clip passed at 0 of 10 cover positions as it was, 2 of 10
  enlarged to 720×960, 2 of 12 slowed only, and 20 of 20 enlarged and slowed (settling 0.4 and 0.8). The iPhone app does both for videos
  below 960 pixels. In its own final output one of 7 positions still failed. Small size alone is not the cause: a calm clip passed at 360×480.
- Curves, 28 December 2026, made by the iPhone app from two real videos: all 16 clips with a curve at 50% passed (Fast Start, Fast End, Smooth S,
  whole video on a blurred background, collage). Without a curve, the small shaky video failed, alone and in a collage.
- It also judges the motion itself. One of seven 884×1920 clips failed for that, and our audit cannot see it.

## The 10 MB limit
Found on 29 December 2026 (iPhone 17 Pro Max) in the iPhone's own log. After the motion check, iOS makes a movie of its own from
the clip (`frc-tmp-….MOV`, always 2.27 s, 68 frames) and loads it into memory. That fails above 10,485,760 bytes, about 37 Mbit/s:
`Failed to load video asset from file`, then "Motion Not Available".
- Its data rate follows the clip: 25.5 Mbit/s became 7.2 MB and moved, 44.2 became 11.6 MB and was refused. 30 to 37 was not tried.
  With the fix, 6 of 6 clips with a strong curve (2208×1242, 60 fps, 21.5 Mbit/s) became 5.6 to 6.2 MB and passed both checks below.
- **Passing the motion check is not enough.** `VCPMovieAnalyzer` accepts such a clip. Its output must also be below 10 MB, and
  `+[PIPosterSettlingEffectLoader _canLoadVideoAtURL:]` (private `PhotoImaging`, also on the Mac) must accept it.
- `AVVideoAverageBitRateKey` is only a wish: a very detailed picture came out at 44 Mbit/s instead of 24. `DataRateLimits` stops it at 30.
  Android has no such limit, so the finished video is measured.
- iOS keeps the refusal with the photo. After a fix, create a new Live Photo: setting the old one again changes nothing.

## Proven on a real iPhone
- An unedited 1080p 30 fps clip moves as a Lock Screen wallpaper on an iPhone 17 Pro Max (user confirmed, 24 December 2026).

## Not proven yet
Update this list when the user confirms something.
- "Anywhere" between two real devices on two networks, on every platform. An iPhone on 5G failed once and then worked (30 December 2026); not tried since the fix.
  The question of a remembered device, "Don't ask again", several things at once and the port of the router have not been tried on real devices; between two separate programs the first three worked. Tested so far: two devices in one process on a Mac, also over the public relays, and
  the iPhone code as a Mac app receiving a video. Details in `docs/p2p-transfer-plan.md`.
- Opening a file in the iPhone app from the share sheet of another app.
- That the three-video 4K collage no longer closes the iPhone app. Memory was the likely cause (`docs/rust-memory-core-plan.md`), but iOS kept no log of it. The new
  `FrameDecoder` was measured with the iPhone code on a Mac only; how iOS counts the decoder's pictures is not known.
- The new preview on a real iPhone. How even it is was measured with the same player code on a Mac.
- HDR videos in the Android app: the emulator cannot decode them. A 1080p collage with three videos, its preview and the note after a closed export worked there (Android 14).
- Clips changed with Fit and Motion as a wallpaper on a real iPhone. With a curve they failed until 29 December 2026 (10 MB limit); not tried since.
- Large clips made smaller by the app (1440×2560 to 1080×1920), and 3:4 or landscape clips longer than 1920, set as a wallpaper on a real iPhone.
- Reverse, Bounce, turned videos (also inside a collage) and copies with another cover as a wallpaper on a real iPhone.
- The marks for Xiaomi, OPPO and vivo: written from public notes, never tried on such a phone. OPPO's own box in the MP4 is not written.
- "Create Live Photo" in the Finder menu.
- The newer Android and iPhone screens (batch, undo, tools, direction) with real fingers, pickers and share sheets.
- Framing, collage and motion on a real Android device: only the drawing and timing were checked, on a Mac with fake codecs.
- Dragging and pinching the picture in the iPhone app, the new trimmer and its taps on real phones.
- Android with one bar at the lower edge, and Back closing the video: compiled only, never seen on a device.
- How the Material 3 Android screens look: they compile and their logic is tested, but nobody has seen them on a device yet.
- AirDrop to an iPhone, and import into Photos.
- HDR: on the Mac and in the iPhone code a generated HLG clip keeps its brightness, and cover and movie match (28 December 2026). Not checked:
  a real HDR recording as a wallpaper, HDR on Android devices, and the Windows filters until the Windows job in CI has passed.
- The Live Photo check in the iPhone app with the real photo picker, and the photo check on a real Android device.
- Whether a shaky clip will pass: more clips must be judged on an iPhone before the app warns about it. Never guess a limit.
- The Windows app: core conversion has been confirmed by the user on a real Windows PC; the newest `Lock Fit` (`All`/`Wake`) filters have not yet been run on Windows.
- The DMG is signed ad hoc, not notarized, and built for Apple Silicon only.
