---
name: data-management
description: >-
  Local data management, file lifecycle, atomic persistence, caching, and privacy
  rules for macOS desktop media applications built in Rust and Tauri.
---

# Data Management & Media Lifecycle Skill

Use this skill whenever designing state stores, file export pipelines, temp/cache
directories, conversion history, or user data persistence.

## 1. macOS Standard Directory Layout

Follow Apple File System Programming Guide conventions — never dump app data in the user's home root or next to the `.app` bundle:
- **Persistent App Data** (`history.json`, preferences): `~/Library/Application Support/com.livephotostudio.app/`
- **Ephemeral Cache & Thumbnails**: `~/Library/Caches/com.livephotostudio.app/`
- **Default Export Output**: `~/Pictures/LivePhoto Studio/` (user-overridable per export or in settings)
- **Temporary Staging**: inside Cache under `staging/<uuid>/`, cleaned up automatically on failure or completion.

## 2. Non-Destructive Media Handling

1. **Read-Only Source Guarantee**: Never modify, rename, or move the user's original video file.
2. **Atomic Output Generation**:
   - Stage `.mov`, `.heic`, and `.pvt` outputs into a temporary staging folder first.
   - Only move/publish to the final export directory after all files and metadata pass verification.
   - On error or cancellation, delete the incomplete staging directory so no corrupt half-written Live Photos remain.
3. **Collision-Safe Naming**: Include a clean stem + short timestamp/suffix if a target filename already exists, never silently overwrite a previous export.

## 3. Atomic JSON Persistence (History & Settings)

- Every persisted file must include a `schema_version: u32` field for safe forward migration.
- Write updates using **write-to-temp + fsync + atomic rename** (`history.json.tmp` → `history.json`) so crashes or power loss can never corrupt user history.
- Keep history entries lightweight (metadata + file paths, never base64 blobs), and automatically mark entries whose output files were moved/deleted on disk as `missing` rather than crashing.

## 4. Cache & Memory Discipline

- Never load entire video files into RAM; stream via `AVFoundation` file URLs.
- Bound preview thumbnail cache size and purge stale cache entries on app startup.
- All processing runs 100% locally on-device with zero telemetry or cloud upload outside explicit Apple PhotoKit / AirDrop actions triggered by the user.
