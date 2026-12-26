# [ARCHIVED] Bundling FFmpeg in the Windows Installer

> **Archived:** Implementation completed (`packaging/build-windows.ps1` + `packaging/tauri.windows.bundle.json` + GitHub Release workflow). Kept here for GPLv3 license and build-process reference.

macOS uses Apple's built-in AVFoundation, so Mac users need no extra dependencies.
On Windows, `crates/windows-bridge` relies on `ffmpeg.exe` and `ffprobe.exe`. Asking end users to run
`winget install Gyan.FFmpeg` is a major barrier — both binaries should be bundled directly inside the
Windows `.exe` / `.msi` installers so the app works out of the box.

## What is already in place

`find_tool()` in `crates/windows-bridge/src/lib.rs` already resolves binaries in this order:

1. `<exe_dir>\ffmpeg.exe` / `<exe_dir>\ffprobe.exe`
2. `<exe_dir>\binaries\ffmpeg.exe` / `<exe_dir>\binaries\ffprobe.exe`
3. System `PATH` (fallback for local development)

No Rust runtime changes are needed to pick up bundled binaries.

## Recommended plan

### 1. Do not commit binaries to Git
`ffmpeg.exe` and `ffprobe.exe` are ~100–150 MB uncompressed. Keep them out of Git by adding to `.gitignore`:

```gitignore
src-tauri/binaries/*.exe
```

### 2. Fetch pinned binaries at build time
In `packaging/build-windows.ps1`, download a pinned FFmpeg Windows x64 essentials release archive (e.g. Gyan `essentials` or BtbN `win64-gpl` static build) into a local cache folder, verify its SHA-256 hash, and extract **only** `ffmpeg.exe` and `ffprobe.exe` (skip `ffplay.exe`) into `src-tauri/binaries/`.

- Skip downloading if `src-tauri/binaries/ffmpeg.exe` and `src-tauri/binaries/ffprobe.exe` already exist locally.
- Verify the archive SHA-256 before extracting so CI builds stay reproducible and safe.
- Expected installer size increase: ~35–55 MB compressed (NSIS/MSI).

### 3. Add a Windows-only Tauri config overlay
Create `packaging/tauri.windows.bundle.json` (kept outside `src-tauri/tauri.windows.conf.json` so normal `cargo test` / `cargo clippy` runs do not auto-merge it before `build-windows.ps1` fetches FFmpeg):

```json
{
  "bundle": {
    "resources": {
      "binaries/ffmpeg.exe": "binaries/ffmpeg.exe",
      "binaries/ffprobe.exe": "binaries/ffprobe.exe"
    }
  }
}
```

Pass `--config packaging/tauri.windows.bundle.json` in `packaging/build-windows.ps1`:

```powershell
Invoke-Checked cargo @("tauri", "build", "--config", "packaging/tauri.windows.bundle.json", "--bundles", "nsis,msi", "--", "--locked")
```

When installed via NSIS or MSI, Tauri places those files at `<install_dir>\binaries\ffmpeg.exe` and `<install_dir>\binaries\ffprobe.exe`, which `find_tool()` finds automatically before checking `PATH`.

*(Alternative: Tauri `bundle.externalBin` sidecars with target-triple suffixes `ffmpeg-x86_64-pc-windows-msvc.exe` and `ffprobe-x86_64-pc-windows-msvc.exe`, which Tauri strips and places directly next to `livephoto-studio.exe`. `bundle.resources` is simpler because it needs no renaming.)*

### 4. License compliance (GPL vs LGPL)
`crates/windows-bridge/src/lib.rs` currently uses `libx265` for re-encoding and `render_wallpaper_edit`.
Because `libx265` is GPL-licensed, any FFmpeg build that includes it is distributed under **GPLv2/v3**:

- Bundle FFmpeg's `LICENSE` file alongside the binaries (e.g. `binaries/FFMPEG-LICENSE.txt`).
- Mention the FFmpeg version, license, and source URL in the README / release notes.
- If a non-GPL (LGPL) build is ever required in the future, replace `libx265` with Windows Media Foundation (`hevc_mf` / `h264_mf`) or OpenH264 and switch to an LGPL FFmpeg build.

### 5. Update Release notes and CI
- Update `.github/workflows/release.yml` release notes to remove the `winget install Gyan.FFmpeg` instruction once bundled.
- In `.github/workflows/windows.yml` (or a smoke test step), verify the installed/bundled app can probe and convert a video **without** `ffmpeg` on `PATH` (e.g. run with a minimal `PATH` that excludes Chocolatey/WinGet FFmpeg).

## Implementation status

- [x] Added `src-tauri/binaries/*.exe` and `src-tauri/binaries/FFMPEG-LICENSE.txt` to `.gitignore`.
- [x] Added `packaging/tauri.windows.bundle.json` with `bundle.resources` for `ffmpeg.exe`, `ffprobe.exe`, and `FFMPEG-LICENSE.txt`.
- [x] Updated `packaging/build-windows.ps1` to download pinned FFmpeg 9.1 essentials (`b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd`), verify SHA-256, extract `ffmpeg.exe` + `ffprobe.exe` + `LICENSE`, and pass `--config packaging/tauri.windows.bundle.json`.
- [x] Updated `.github/workflows/release.yml` and `README.md` to reflect that FFmpeg is bundled inside Windows installers.
- [ ] Verify installed `.exe` / `.msi` on a clean Windows machine without FFmpeg on `PATH`.
