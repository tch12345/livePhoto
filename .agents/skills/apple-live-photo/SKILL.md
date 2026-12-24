---
name: apple-live-photo
description: >-
  Technical specification and engineering rules for lossless Video-to-Live-Photo
  conversion (0 dropped frames, 100% original quality) and iOS 17+ Lock Screen
  Live Wallpaper compatibility on macOS/iOS using AVFoundation, ImageIO, and PhotoKit.
---

# Apple Live Photo & Lock Screen Live Wallpaper Engineering Skill

Use this skill whenever implementing, modifying, or debugging video probing,
lossless passthrough remuxing, keyframe extraction, Live Photo metadata writing,
or iOS Lock Screen Live Wallpaper validation.

## 1. Non-Negotiable Quality Contract (0 Dropped Frames, 100% Quality)

1. **Default to Passthrough Remuxing**:
   - When the source video codec is iOS-native (`avc1` / H.264 or `hvc1` / `hev1` / HEVC), **never re-encode**.
   - Use `AVAssetReader` (`AVAssetReaderTrackOutput(track:, outputSettings: nil)`) paired with `AVAssetWriter` (`AVAssetWriterInput(mediaType: .video, outputSettings: nil, sourceFormatHint: formatDescription)`).
   - Copy compressed `CMSampleBuffer` payloads verbatim to guarantee **0 dropped frames** and **100% original bitrate/quality/HDR**.
   - Preserve the source track's `preferredTransform` on the writer input.
2. **Timestamp Normalization**:
   - Retime copied sample buffers so the trimmed clip starts cleanly at `CMTime.zero` using `CMSampleBufferCreateCopyWithNewTiming` (adjusting both PTS and DTS by subtracting the first sample's presentation timestamp).
   - Never drop frames or leave gaps in PTS/DTS; continuous monotonic timestamps are required for iOS optical-flow wallpaper validation.
3. **Fallback Re-encoding**:
   - Only fall back to HEVC encoding if the source codec is unsupported by iOS (e.g., VP9, AV1, ProRes in non-standard profile). Even then, preserve original resolution, frame rate, and color properties at maximum quality.

## 2. Apple Live Photo Paired File Specification

A valid Apple Live Photo consists of two files linked by a shared uppercase UUID (`assetIdentifier`):

### A. Still Image (`.heic` or `.jpg`)
- Extract the exact video frame at `keyframe_sec` using `AVAssetImageGenerator` with:
  - `requestedTimeToleranceBefore = .zero`
  - `requestedTimeToleranceAfter = .zero`
  - `appliesPreferredTrackTransform = true`
- Encode via `CGImageDestinationCreateWithURL` (`UTType.heic.identifier`, `kCGImageDestinationLossyCompressionQuality: 1.0`).
- Inject Apple MakerNote metadata:
  - `kCGImagePropertyMakerAppleDictionary`: `["17": assetIdentifier]`

### B. Paired QuickTime Movie (`.mov`)
- Container: `AVFileType.mov`.
- Top-level QuickTime metadata item:
  - `identifier = .quickTimeMetadataContentIdentifier` (`com.apple.quicktime.content.identifier`)
  - `dataType = kCMMetadataBaseDataType_UTF8`
  - `value = assetIdentifier`
- Timed Metadata Track (`mdta` atom for `still-image-time`):
  - Spec: `kCMMetadataFormatDescriptionMetadataSpecificationKey_Identifier = "mdta/com.apple.quicktime.still-image-time"`, `DataType = kCMMetadataBaseDataType_SInt8`.
  - Write a single `AVTimedMetadataGroup` with `value = 0 as NSNumber` at relative time `keyframe_offset = clamp(keyframe_sec - start_sec, 0, duration)` with short duration `CMTime(value: 1, timescale: 600)`.

### C. `.pvt` Live Photo Bundle (macOS Finder / AirDrop)
- Directory named `<name>.pvt` containing:
  - `<name>.heic`
  - `<name>.mov`
  - `metadata.plist` with `PFVideoComplementMetadataVersionKey = "1"`.

## 3. iOS 17+ Lock Screen Live Wallpaper Compliance Checklist

iOS rejects Live Photos for Lock Screen Motion ("Motion not available") if any of these fail:
1. **Duration Sweet Spot**: 1.5s – 3.0s (ideal: ~2.0s–2.5s). Warn user if < 1.0s or > 3.5s.
2. **Exact Keyframe Alignment**: The `.heic` cover image must visually match the exact video frame at `still-image-time`, including orientation (`preferredTransform`) and color space.
3. **Frame Continuity**: Consistent frame rate (ideally 24–60 fps), no hard scene cuts, and no dropped/duplicated PTS jumps.
4. **Native Import Path**:
   - **macOS PhotoKit (`PHAssetCreationRequest`)**: Add `.photo` + `.pairedVideo` resources together so Photos.app indexes it as a native Live Photo and syncs losslessly via iCloud Photos.
   - **AirDrop (`NSSharingService.sendViaAirDrop`)**: Share the paired Live Photo resources / `.pvt` bundle directly to iPhone.
   - **Never claim raw USB `/DCIM` file copy works**: iOS sandboxes `Photos.sqlite`; always use PhotoKit, AirDrop, or a sanctioned iOS receiver.
