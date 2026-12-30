# How to make common changes

## Run and build
```bash
bash packaging/build-dmg.sh --locked      # builds dist/LivePhoto Studio.app and the DMG
open "dist/LivePhoto Studio.app"
cargo test -p device-sync -- --ignored    # with an iPhone on a cable
```
Opening `ui/index.html` in a browser shows demo data. It is useful for layout only and proves nothing about the app.
The checks to run before finishing are in `/AGENTS.md` under "Done means".

## Add or change text
1. Add the key to **every** file in `ui/i18n/locales/`.
2. Use `data-i18n="key"` in HTML or `t('key')` in JS. Never write a sentence directly in HTML, JS, Rust or Swift.
3. If `app.js` draws it, make sure `renderAll()` redraws it, so switching language works.

4. Keep it to one short line. Put a longer explanation in its own key and show it with `<button class="help-tip" data-help="key">?</button>`.

To add a language, follow `docs/i18n.md`.

## Add a command
1. Write it in `commands.rs`, returning `Result<_, CommandError>`. Use `spawn_blocking` if it touches files, video or the bridge.
2. Register it in `src-tauri/src/lib.rs`.
3. Call it with `invokeCommand` in `app.js`, and add a mock case with the same shape in `mock.js`.

## Change a rule the phones take from Rust
1. Change it in `crates/livephoto-core` with its example in `spec/`. Export new functions in `crates/livephoto-ffi/src/lib.rs`.
2. The phone builds make the Swift and Kotlin code again. After a new name run `bash packaging/build-mobile-core.sh kotlin` once for the editor.
3. The builds need Rust from rustup and, for Android, an NDK. The script takes the newest one that is complete.

## Add an error
Return a new `code` from Swift (`BridgeFailure`, `jsonError`) or Rust (`CommandError`), then add `problem.<code>` to every language.

## Add a wallpaper check
1. Add it in `wallpaper.rs` with a test, and an example clip in `spec/wallpaper-rules.json`. The phones get it from Rust and only need words:
   `Words` in `WallpaperReadiness.swift`, `checkText` in `Inspector.kt`. All apps are tested against that file
   (iPhone: `bash ios-companion/Tests/run.sh`). Warn lowers the score; Fail also blocks "ready".
2. Add `check.<id>.<status>.label` and `.detail` to every language.
3. Copy the rule into `mockEvaluateWallpaper` in `mock.js`.

## Change conversion
1. Read `.agents/skills/apple-live-photo/SKILL.md`, then `3-traps.md`: the code differs from the skill on purpose.
2. Run the `blackbox_*` tests with a real clip. They cover passthrough, re-encoding and a cut-off file.
3. Try a real video in the app too, then ask the user to test the wallpaper on an iPhone.

## Commits
One feature or fix per commit, named `feat(area):`, `fix(area):`, `ci:` or `docs:`. Say what was wrong and why it matters.
Commit and push only when the user asks.
