# LivePhoto Studio: agent rules

macOS app that turns videos into Live Photos usable as iPhone lock screen wallpapers.
`ui/` (vanilla JS, no build step) → Tauri commands in `src-tauri/` → `crates/` → Swift bridge.

## Start here
Before your first change, read these three short files completely:
1. `.agents/rules/1-project.md`: what the app does, where things live, how the layers talk
2. `.agents/rules/2-how-to.md`: steps for common changes
3. `.agents/rules/3-traps.md`: mistakes already made, and what is not proven yet

If they disagree with a skill, follow them. If they disagree with the code, trust the code and tell the user.
When your change makes one of them wrong, update it in the same change.

## Honesty
1. Never claim what was not measured. `frame_count`, `dropped_frames` and "wallpaper ready" come from reopening the output file.
2. A skipped test is not a pass. The `blackbox_*` tests skip themselves unless `LP_BLACKBOX_VIDEO` (and `LP_BLACKBOX_HDR_VIDEO` for memory) is set, so say whether they really ran.
3. Only a real iPhone can prove a wallpaper works. Until someone has tested one, say "not tested on iPhone".

## Conversion
4. H.264/HEVC is passed through, never re-encoded. Re-encode only when passthrough is impossible, the user changed the picture, the video is too small (iPhone app) or too large or heavy for the Lock Screen (`lock_screen_size`, `is_too_heavy`), or repeated frames make it stutter (`analyze_motion`), and tell the user when it happens.
5. A partial file is an error, never a success. Keep the reader status check, the audio error check and `verifyPairedMovie`.
6. The HEIC and MOV must share one asset ID, and the cover must be the same frame as `still-image-time`. Keep all three Lock Screen metadata entries (see `3-traps.md`).
7. Any change to conversion needs a real end-to-end run that reopens the output and checks frame count, duration, asset ID and orientation.

## Architecture
8. Wallpaper rules live only in `crates/livephoto-core/src/wallpaper.rs`. Do not copy thresholds into commands or the UI (the browser mock is the only exception).
9. When a command changes, update `commands.rs`, the handler list in `src-tauri/src/lib.rs`, and the call in `ui/app.js` and the mock in `ui/mock.js` together.
10. Slow work runs in `spawn_blocking`. Never call the blocking Swift bridge functions from the main thread; AirDrop would deadlock.
11. Mock data must never appear inside the real Tauri app. Show the real error instead.
12. Only offer file types that AVFoundation can actually open.
12a. **All four platforms ship together**: Every new feature or core conversion/editing fix MUST be implemented across **macOS, Windows, iOS/iPadOS (`ios-companion/`), and Android (`android-companion/`)** in one pass — never ship a macOS-only feature and defer the other platforms. Only genuine OS-impossible APIs may differ (e.g., AirDrop/PhotoKit are Apple-only; Bluetooth OBEX is non-iOS). Keep `spec/wallpaper-rules.json` in sync across all four platforms.

## User data
13. Never overwrite, move or delete the source video.
14. A damaged `history.json` is kept as `history.damaged-*.json` and reported. Never treat it as empty and save over it.
15. Write to staging first, then move finished files to the export folder. Never overwrite an earlier export.

## macOS
16. Support macOS 13 and later. USB detection must handle both `SPUSBDataType` and the newer `SPUSBHostDataType`, whose field names differ. Keep a test for each.
17. Request only the permissions the app uses. Keep the CSP strict, and let the page read only videos the user opened.
18. All user-facing text needs English and Simplified Chinese in `ui/i18n/locales/`. Rust and Swift return codes, never sentences. See `docs/i18n.md`. Code and comments are English.

## Working with other agents
19. Run `git status` before editing. Uncommitted changes you did not make belong to someone else: do not revert, reformat or overwrite them.
20. One agent per area at a time: `ui/`, `src-tauri/`, `crates/`, `packaging/`. Agree before crossing over.
21. Commit or push only when the user asks. Never use `git add -A`; stage your own files by name.
22. Read the matching skill in `.agents/skills/` first, mainly `apple-live-photo`, `rust-unsafe-ffi`, `tauri-ipc`, `macos-design`.

## Done means
- These all pass:
  ```bash
  swift .github/scripts/make-test-clip.swift /tmp/clip.mov
  swift .github/scripts/make-test-clip.swift /tmp/hdr.mov hdr
  LP_BLACKBOX_VIDEO=/tmp/clip.mov LP_BLACKBOX_HDR_VIDEO=/tmp/hdr.mov cargo test --workspace
  cargo clippy --workspace --all-targets -- -D warnings
  node --test tests/*.test.mjs
  bash ios-companion/Tests/run.sh
  ```
- Every bug fix has a test that failed before the fix, where it can be tested.
- UI changes were checked in the real Tauri window, not only in a browser.
- The final report lists what was tested, what was skipped and what is still broken.
