# Project guide

What the app is and how it fits together. The rules themselves are in `/AGENTS.md`.

## The product

The user opens a video, picks a 1.5–3.0 s clip and a cover frame, and gets a Live Photo that can be
an iPhone Lock Screen wallpaper. Three promises matter most: original quality, honest results, and a
native Mac feel in English and Simplified Chinese.

## Where things live

| Path                                          | Job                                                                                                                             |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `ui/index.html`, `modules/`, `app.js`, `styles/` | The whole interface. Plain JS, no framework, no build step, no npm. `modules/` holds feature modules on `window.LP`, `app.js` wires events and boots. The order of stylesheets and scripts in `index.html` matters |
| `ui/mock.js` | Demo data, used only when the page is opened in a browser |
| `ui/batch.js`, `ui/undo.js` | The list of several videos, and the steps of Undo and Redo. Both know nothing about the page and are tested with Node |
| `ui/quiet.js` | `?` help tips, "More" menus and sections that open by themselves. Styles in `styles/quiet.css`; `styles/responsive.css` is loaded last |
| `ui/i18n/`                                  | `i18n.js` library and one file per language in `locales/`                                                                   |
| `src-tauri/src/commands/`                   | Every command the UI can call (`media`, `convert`, `devices`, `transfer`, `library`). Thin: it calls the crates                 |
| `src-tauri/src/live_tools.rs` | A finished Live Photo as photo and video, frames, GIF, or with another cover (Check page) |
| `src-tauri/src/cli.rs`, `bin/livephoto.rs` | The command line `livephoto`: `convert` and `check`, one line of JSON per result. It never touches history or settings |
| `src-tauri/src/updates.rs` | Asks GitHub for a newer version, only when the user presses the button or turned it on |
| `src-tauri/src/transfer/` | Phone transfer: Wi-Fi servers, Android Motion Photo, USB push |
| `src-tauri/src/error.rs`                    | `CommandError { code, detail }`, the only error shape the UI receives                                                         |
| `src-tauri/tauri.conf.json`                 | Window, CSP and asset protocol                                                                                                  |
| `crates/livephoto-core/`                    | Pure Rust: `models.rs` shared types, `wallpaper.rs` checks and score, `motion_photo.rs` Android Motion Photo (Samsung SEFT + Google XMP v2/v1 + marks for Xiaomi, OPPO and vivo), `source_info.rs` date, place and camera, `highlight.rs` best moment, `storage.rs` paths and history |
| `crates/macos-bridge/`                      | Rust wrapper around `swift/LivePhotoBridge.swift` (AVFoundation, ImageIO, PhotoKit, AirDrop). `build.rs` compiles the Swift |
| `crates/windows-bridge/`                    | Windows FFmpeg conversion, high-res cover still, Apple MakerNote EXIF, and QuickTime Lock Screen metadata injection |
| `crates/device-sync/`                       | Finds iPhones over USB (macOS `system_profiler` + Windows PnP); passes import and AirDrop to the bridge |
| `ios-companion/`                            | Standalone iPhone & iPad native SwiftUI app (Clean/MVVM modules under `Sources/`): on-device Video → Lock Screen Live Photo Studio + iPhone ↔ Android/PC transfers + iPadOS Split View |
| `android-companion/`                        | Standalone Android Phone & Tablet native Kotlin + Jetpack Compose app (Gradle Kotlin DSL): on-device lossless MediaExtractor/MediaMuxer Video → Samsung SEFT/XMP Motion Photo Studio + CameraX/ZXing QR transfers + tablet NavigationRail |
| `packaging/`                                | `build-dmg.sh`, `build-windows.ps1`, `build-ios-ipa.sh`, `build-android-apk.sh`, `generate-icon.swift`, `Info.plist`, `*.lproj` permission text |
| `spec/wallpaper-rules.json` | The Lock Screen limits and example clips. Rust, iPhone, Android and `ui/mock.js` are tested against it. On Android a kept original that is too large only warns |
| `spec/adjustments.json` | Exact results of framing, collage and motion curves. Rust, iPhone and Android are tested against it |
| `spec/best-moment.json`, `spec/android-brands.json` | Which moment is suggested, and the exact bytes of the brand marks. Rust, iPhone and Android are tested against both |
| `spec/clip-repair.json` | Score penalty for uneven motion and expected results for repeated frames, received Android videos and small videos. Rust, iPhone and Android are tested against it (Android: all but `received`) |
| `tests/i18n.test.mjs`, `tests/qr.test.mjs`  | Language, text, error code, and QR SVG tests |
| `.github/`                                  | CI, DMG build, test clip generator                                                                                              |

## From video to iPhone

1. `pick_video_file` or drag and drop gives a path.
2. `probe_video` reads the metadata, lets the page play that one file, and returns the first wallpaper report.
3. Moving the timeline calls `evaluate_wallpaper` and `extract_frame_preview` (debounced).
4. If the user changed the framing or settling, or the video is too large for the Lock Screen, `render_wallpaper_edit` first renders a phone-shaped movie (see below).
5. `convert_video` works in a staging folder: Swift writes the HEIC, then the MOV, reopens the MOV to verify it,
   and builds the `.pvt`. Rust moves all three to the export folder and adds a history record.
6. The user sends it with `import_to_photos` (then iCloud) or `airdrop_live_photo`.

**The USB cable only detects the iPhone.** Apple gives Mac apps no way to add a Live Photo to the iPhone's
Photos over USB. Never promise it or build a `/DCIM` copy.

## Fit and Motion (`ClipEdit`)
Optional framing (zoom, position, background) and a motion curve (how the speed changes on the way into the cover frame).
Windows does the same with FFmpeg (`edit_filter` and `collage_filter` in `crates/windows-bridge`). Change both together.
A collage shows two or three videos, stacked or side by side (`CollageLayout`); a shorter one starts again. On the Mac see `collagePanels` in `WallpaperEdit.swift`.
Each video has its own zoom and position (`PanelFraming`), as a share of its panel, and always fills it. `layoutCollagePanels` in `app.js` draws the same thing.
- Without an edit the video is passed through untouched. With one it is encoded **once**: `WallpaperEdit.swift`
  renders 884×1920 HEVC, then the normal conversion copies that movie with passthrough.
- A video larger than the limit for its shape (`lock_screen_max_side`: 1920 when narrower than 3:4, otherwise 2208) or 32 Mbit/s, or outside 24–60 fps goes through the same renderer without cropping (normalizing
  low fps to 30 fps and >60 fps to 60 fps), unless the user turns on "Keep original video". `needed_render` in `commands.rs` decides.
- Repeated frames (54 or 24 pictures a second stored as 60) are left out and the real ones spaced evenly around the cover, which
  stays in place. `analyze_motion` finds them, `FrameSchedule` in `WallpaperEdit.swift` spaces them. "Keep original video" turns it off.
  The Mac, Windows (`Repair` in `crates/windows-bridge`), iPhone (`FrameMotion.swift`, `MotionMeter.swift`) and Android apps (the same names in Kotlin) do this. In a collage each video is repaired by itself and they meet at 60 fps, because their frame times differ.
- A curve without framing keeps the video's own shape (`motion_size`); only framing or a collage makes a clip phone-shaped (`ClipEdit::is_framed`).
  Videos below 960 pixels start with a curve and are enlarged with one. A received Android photo is cut and slowed the same way (`received_clip`).
- `offset` is a share of the phone screen, positive is right and down. `zoom` 1 fills the screen.
- `motion_curve` is the shape (fast start, fast end, smooth S), `settle` its strength; 0 is linear. The maths is in `MotionCurve` in `wallpaper.rs`.
  `SettleCurve` (Swift), `settle_filter` (FFmpeg) and `curveProgress`/`curveSpeed` (`app.js`) copy it: change all four together.
- A curve keeps the clip length, the cover time and the sound. Only the picture speed changes, and the movie is written at 60 fps.
- `fit_wake` condenses clips longer than 1.5 s (up to 6 s) into 1.5 s at 30 fps without sound so the iPhone Lock Screen's short wake window (~13–14 frames before the cover) carries 2–4× more of the chosen motion. `fit_wake` in `spec/adjustments.json` has the results.
- The preview must match the export. `PHONE_SHAPE` in `app.js` copies `ClipEdit::CANVAS`.
- `playback` (`Playback` in `models.rs`) plays the clip backwards or there and back. The clip keeps its length and cover time and has no sound.
  The order is repair, direction, curve. A collage always plays forward. `EditedClip.source_keyframe_sec` is the moment of the source shown as the cover.
- `quarter_turns` and `mirrored` turn the main video first, clockwise and then left to right, before everything else. A turned clip keeps its own
  shape. `Turn` (Swift), `turn_filter` (FFmpeg) and `turnPicture` (`app.js`) do the same; `turn` in `spec/adjustments.json` has the results.
- A page plays a file as it is. For another direction or a turned video `preview_playback` renders a small movie into the cache.
- `playPreview` is the only player on the stage. In the phone views it wakes from black, plays up to the main frame and fades onto it.
  `state.playId` changes at every start and stop, so an older playback ends by itself. Check it after every `await`.
- iOS adds its own settling animation, and apps cannot control it. Never claim otherwise.

### The same on every device
The desktop, iPhone and Android apps have the same framing, collage and motion choices. `spec/adjustments.json` holds exact results
(curves, panel sizes, placement); Rust, iPhone and Android are tested against it. Change a rule there first, then in every app.
- **iPhone and iPad:** `ClipEdit.swift` has the maths, `VideoStudioEngine.swift` renders, `StudioStage.swift` draws the preview and takes the
  touches, `StudioPlayer.swift` plays it. A curve without framing keeps the video's own shape. Videos below 960 pixels start with a curve
  and are enlarged with one (`SmoothMotion.swift`).
- **Android:** `domain/ClipEdit.kt` has the maths, `media/EditRenderer.kt` renders an edited clip once with MediaCodec and OpenGL. The
  same videos are encoded or enlarged as on the iPhone; all others, or with "Keep original video", are copied.
  Uses native Material 3 dynamic colors, `NavigationBar`/`NavigationRail`, `ModalBottomSheet` pickers, and `SingleChoiceSegmentedButtonRow`.
- "Keep original video" on the iPhone switches all adjustments off.

### Date, place and sound
- "Keep date and place" (on by default) copies date, place and camera of the video. Missing values are left out, never invented.
  Photos then sorts the Live Photo by the day the video was filmed. A copy for Android is always dated today and keeps the place.
- "Remove sound" leaves the audio track out and still copies the picture. `copied_exactly` compares the copied frames with the source.
- Several videos at once: each starts with what the Studio would choose. A failed one never stops the others.

### Checking a finished Live Photo
The desktop has the Check page (`live_audit.rs`). The iPhone has the same rules in a shorter form (`LivePhotoChecker.swift`, `evaluateFinished`),
opened from Recent. Android checks a moving photo as the iPhone would see it (`checkFinishedPhoto`). All only read the photo.

## Contracts between layers

- **UI to Rust:** top-level arguments are camelCase in JS (`timeSec`) and snake_case in Rust (`time_sec`).
  Fields inside an object such as `request` stay snake_case.
- **Swift to Rust:** a JSON string, `{ok: true, data}` or `{ok: false, code, detail}`, freed with `lp_free_string`.
  A field added in Swift must also be added in `models.rs`, and in `ui/mock.js`.
- **Errors:** `code` becomes the text `problem.<code>`. `detail` is for logs, and shown only where that text has `{detail}`.
- **Wallpaper checks:** Rust returns `id` and `status`. The UI words them from `check.<id>.<status>.label` and `.detail`.

## Files the app writes

| What                       | Where                                                                  |
| -------------------------- | ---------------------------------------------------------------------- |
| Exports                    | `~/Pictures/LivePhoto Studio/<name>_<date>_<time>/`                  |
| History (newest 100)       | `~/Library/Application Support/com.livephotostudio.app/history.json` |
| Settings                   | `~/Library/Application Support/com.livephotostudio.app/settings.json` |
| Videos copied from iPhone  | `~/Library/Caches/com.livephotostudio.app/imports/`                  |
| Staging, emptied at launch | `~/Library/Caches/com.livephotostudio.app/staging/`                  |

The user can choose another export folder in Settings. If it is missing, exporting stops with an error instead of
saving somewhere else. Work that uses the cache holds `AppState::cache_use`, so clearing it can never break a conversion.

These are the user's real files. Do not delete or edit them while testing.

## Look and feel

- Use the colour variables at the top of `styles/base.css`, never fixed colours. Check light and dark.
- Blue is the accent, gold marks the cover frame, green means good, orange is a warning, red is an error.
- The icon shows video frames becoming a photo. The sidebar symbol matches it. Edit `generate-icon.swift`, never the PNGs, and run it for Android too (`--android`): Android once kept an old logo.
- The Create button must stay visible, and messages must not cover controls.
- **Quiet by default**, the same on every screen of the desktop, iPhone and iPad apps:
  1. One short line per thing. A longer explanation goes behind `?` (`data-help` in HTML, `HelpTip` in SwiftUI).
  2. Show each state once, in the clearest place.
  3. Passed checks and technical details are closed. A warning or failure opens by itself (`Quiet.autoOpen`).
  4. Colour is for the main action and for problems. One blue button per screen.
  5. Every screen fits a wide window, a tablet and a phone (`styles/responsive.css`). Touch targets are 44 px, and keyboard hints appear only with a mouse.
- `tests/i18n.test.mjs` fails when a visible text is too long or no longer used.
- Write short, plain labels. Say what happened and what to do next.
