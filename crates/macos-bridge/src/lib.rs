#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{c_char, CStr, CString};

use livephoto_core::{
    high_res_cover_size,
    analyze_motion, ClipEdit, ConversionResult, DeviceVideoItem, EditedClip, FrameChange, ImportOutcome,
    MotionAnalysis, PermissionStatus, PulledVideo, ScannedFrame, SourceInfo, VideoMetadata, WriteOptions,
    GIF_FPS, GIF_SIDE, SCAN_FPS, SCAN_SECONDS, SCAN_SIZE,
};
use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("invalid string argument containing interior NUL byte")]
    InvalidString,
    #[error("native bridge returned null pointer")]
    NullResponse,
    #[error("native bridge returned invalid UTF-8")]
    InvalidUtf8,
    #[error("failed to parse native bridge response: {0}")]
    ParseError(#[from] serde_json::Error),
    /// `code` is stable and translated by the UI; `detail` explains it for logs.
    #[error("{code}: {detail}")]
    Native { code: String, detail: String },
}

#[derive(Debug, Deserialize)]
struct BridgeEnvelope<T> {
    ok: bool,
    data: Option<T>,
    code: Option<String>,
    detail: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FramePreview {
    pub data_url: String,
    pub actual_time_sec: f64,
}

extern "C" {
    fn lp_free_string(ptr: *mut c_char);
    fn lp_probe_video(path: *const c_char) -> *mut c_char;
    fn lp_extract_frame_data_url(path: *const c_char, time_sec: f64, max_width: u32) -> *mut c_char;
    fn lp_convert_video_to_live_photo(
        video_path: *const c_char,
        output_dir: *const c_char,
        start_sec: f64,
        duration_sec: f64,
        keyframe_sec: f64,
        lossless_passthrough: bool,
        mute: bool,
        info_json: *const c_char,
    ) -> *mut c_char;
    fn lp_source_info(path: *const c_char) -> *mut c_char;
    fn lp_offer_finder_service();
    fn lp_export_gif(video: *const c_char, output: *const c_char, fps: f64, longest_side: f64) -> *mut c_char;
    fn lp_export_frames(video: *const c_char, folder: *const c_char) -> *mut c_char;
    fn lp_write_cover_from_picture(
        picture: *const c_char,
        width: u32,
        height: u32,
        asset_id: *const c_char,
        info: *const c_char,
        output: *const c_char,
    ) -> *mut c_char;
    fn lp_scan_frames(path: *const c_char, seconds: f64, fps: f64, width: isize, height: isize) -> *mut c_char;
    fn lp_audio_waveform(path: *const c_char, buckets: i32) -> *mut c_char;
    fn lp_copied_exactly(
        source: *const c_char,
        output: *const c_char,
        start_sec: f64,
        duration_sec: f64,
    ) -> *mut c_char;
    fn lp_image_thumbnail_data_url(path: *const c_char, max_size: u32) -> *mut c_char;
    fn lp_render_wallpaper_edit(
        video_path: *const c_char,
        output_path: *const c_char,
        start_sec: f64,
        duration_sec: f64,
        keyframe_sec: f64,
        zoom: f64,
        offset_x: f64,
        offset_y: f64,
        blurred_background: bool,
        settle: f64,
        wake_fit: u32,
        wake_target_sec: f64,
        motion_curve: *const c_char,
        playback: *const c_char,
        quarter_turns: u32,
        mirrored: bool,
        canvas_width: u32,
        canvas_height: u32,
        collage_paths_json: *const c_char,
        collage_columns: bool,
        collage_panels_json: *const c_char,
        repeated_frames_json: *const c_char,
    ) -> *mut c_char;
    fn lp_write_high_res_cover(
        video_path: *const c_char,
        time_sec: f64,
        asset_id: *const c_char,
        has_edit: bool,
        zoom: f64,
        offset_x: f64,
        offset_y: f64,
        blurred_background: bool,
        quarter_turns: u32,
        mirrored: bool,
        canvas_width: u32,
        canvas_height: u32,
        output_image_path: *const c_char,
        pvt_path: *const c_char,
        info_json: *const c_char,
    ) -> *mut c_char;
    fn lp_frame_times(path: *const c_char) -> *mut c_char;
    fn lp_motion_differences(path: *const c_char, start_sec: f64, duration_sec: f64) -> *mut c_char;
    fn lp_write_mp4(input_path: *const c_char, output_path: *const c_char) -> *mut c_char;
    fn lp_import_to_macos_photos(image_path: *const c_char, video_path: *const c_char) -> *mut c_char;
    fn lp_airdrop_live_photo(
        image_path: *const c_char,
        video_path: *const c_char,
        pvt_path: *const c_char,
    ) -> *mut c_char;
    fn lp_reveal_in_finder(path: *const c_char) -> *mut c_char;
    fn lp_list_iphone_videos() -> *mut c_char;
    fn lp_pull_iphone_video(item_name: *const c_char, dest_dir: *const c_char) -> *mut c_char;
    fn lp_check_permissions() -> *mut c_char;
    fn lp_request_photos_permission() -> *mut c_char;
    fn lp_open_privacy_settings() -> *mut c_char;
}

/// [`livephoto_core::read_divider`] for the Swift renderer.
#[unsafe(no_mangle)]
extern "C" fn lp_read_divider(width: f64, height: f64, panel_width: f64, panel_height: f64, zoom: f64) -> u32 {
    livephoto_core::read_divider((width, height), (panel_width, panel_height), zoom)
}

unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut std::ffi::c_void;
    fn objc_autoreleasePoolPop(pool: *mut std::ffi::c_void);
}

/// Releases what Apple's frameworks hand out during a call. A Rust thread has no pool of its own, so without this every
/// video and picture stays in memory until the thread ends, and after about 30 videos no more can be decoded.
struct AutoreleasePool(*mut std::ffi::c_void);

impl AutoreleasePool {
    fn new() -> Self {
        // SAFETY: the pool is popped once, on the same thread, because the pointer keeps this type from moving to another.
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        // SAFETY: see `new`.
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

/// Takes ownership of a C string allocated by Swift, copies it into Rust, and frees it via `lp_free_string`.
///
/// # Safety
/// The pointer that `call` returns must either be null or point to a valid, NUL-terminated C string allocated by
/// Swift's `strdup` that can be freed with `lp_free_string` and is not aliased elsewhere.
unsafe fn consume_c_json<T: for<'de> Deserialize<'de>>(call: impl FnOnce() -> *mut c_char) -> Result<T, BridgeError> {
    let _pool = AutoreleasePool::new();
    let ptr = call();
    if ptr.is_null() {
        return Err(BridgeError::NullResponse);
    }
    // SAFETY: Caller guarantees `ptr` is non-null, NUL-terminated, and uniquely owned until freed below.
    let raw = unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map_err(|_| BridgeError::InvalidUtf8)
        .map(|s| s.to_owned());
    // SAFETY: `ptr` was allocated in the Swift bridge via `strdup` and is freed exactly once here.
    unsafe { lp_free_string(ptr) };

    let json_str = raw?;
    let env: BridgeEnvelope<T> = serde_json::from_str(&json_str)?;
    if env.ok {
        env.data.ok_or_else(|| BridgeError::Native {
            code: "internal".into(),
            detail: "Missing data payload".into(),
        })
    } else {
        Err(BridgeError::Native {
            code: env.code.unwrap_or_else(|| "internal".into()),
            detail: env.detail.unwrap_or_default(),
        })
    }
}

pub fn probe_video(path: &str) -> Result<VideoMetadata, BridgeError> {
    let c_path = CString::new(path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: c_path is a valid NUL-terminated string; returned pointer is owned and freed by consume_c_json.
    unsafe { consume_c_json(|| lp_probe_video(c_path.as_ptr())) }
}

/// The date, place and camera the video names. Missing ones stay empty.
pub fn read_source_info(path: &str) -> Result<SourceInfo, BridgeError> {
    let c_path = CString::new(path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: c_path is valid for the duration of the FFI call.
    unsafe { consume_c_json(|| lp_source_info(c_path.as_ptr())) }
}

fn info_json(info: &SourceInfo) -> Result<CString, BridgeError> {
    CString::new(serde_json::to_string(&info.stored())?).map_err(|_| BridgeError::InvalidString)
}

/// Whether the pictures stored in `output` are byte for byte those of the clip in `source`.
pub fn copied_exactly(source: &str, output: &str, start_sec: f64, duration_sec: f64) -> Result<bool, BridgeError> {
    #[derive(Deserialize)]
    struct CopyCheck {
        identical: bool,
    }
    let c_source = CString::new(source).map_err(|_| BridgeError::InvalidString)?;
    let c_output = CString::new(output).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: both C strings remain alive during the synchronous Swift call.
    let check: CopyCheck =
        unsafe { consume_c_json(|| lp_copied_exactly(c_source.as_ptr(), c_output.as_ptr(), start_sec, duration_sec))? };
    Ok(check.identical)
}

pub fn extract_frame_preview(
    path: &str,
    time_sec: f64,
    max_width: u32,
) -> Result<FramePreview, BridgeError> {
    let c_path = CString::new(path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: c_path is valid for the duration of the FFI call.
    unsafe { consume_c_json(|| lp_extract_frame_data_url(c_path.as_ptr(), time_sec, max_width)) }
}

/// When each frame is shown, in seconds, and how many frames the file stores (hidden ones included).
pub fn probe_frame_times(movie_path: &str) -> Result<(Vec<f64>, u32), BridgeError> {
    #[derive(Deserialize)]
    struct FrameTimes {
        times: Vec<f64>,
        packet_count: u32,
    }
    let c_path = CString::new(movie_path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: c_path is valid for the duration of the FFI call.
    let found: FrameTimes = unsafe { consume_c_json(|| lp_frame_times(c_path.as_ptr()))? };
    Ok((found.times, found.packet_count))
}

/// Measures frozen frames and hard cuts in the selected part of a video.
pub fn analyze_clip_motion(
    video_path: &str,
    start_sec: f64,
    duration_sec: f64,
) -> Result<MotionAnalysis, BridgeError> {
    Ok(measure_motion(video_path, start_sec, duration_sec)?.0)
}

/// Times, from the start of the clip, of frames that only repeat the one before. Leaving them out and
/// spacing the others evenly makes the motion smoother.
pub fn find_repeated_frames(video_path: &str, start_sec: f64, duration_sec: f64) -> Result<Vec<f64>, BridgeError> {
    Ok(measure_motion(video_path, start_sec, duration_sec)?.1)
}

fn measure_motion(
    video_path: &str,
    start_sec: f64,
    duration_sec: f64,
) -> Result<(MotionAnalysis, Vec<f64>), BridgeError> {
    #[derive(Deserialize)]
    struct Motion {
        times: Vec<f64>,
        changes: Vec<FrameChange>,
    }
    let c_path = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: c_path is valid for the duration of the FFI call.
    let motion: Motion =
        unsafe { consume_c_json(|| lp_motion_differences(c_path.as_ptr(), start_sec, duration_sec))? };
    let shown_for = motion.times.last().zip(motion.times.first()).map_or(0.0, |(last, first)| last - first);
    let fps = motion.changes.len() as f64 / shown_for.max(0.001);
    let (analysis, repeated) = analyze_motion(&motion.changes, fps);
    Ok((analysis, repeated.into_iter().filter_map(|frame| motion.times.get(frame).copied()).collect()))
}

/// Looks quickly through the beginning of a video, for `livephoto_core::best_moment`.
pub fn scan_frames(video_path: &str) -> Result<Vec<ScannedFrame>, BridgeError> {
    let c_path = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    let (width, height) = SCAN_SIZE;
    // SAFETY: c_path is valid for the duration of the FFI call.
    unsafe {
        consume_c_json(|| lp_scan_frames(c_path.as_ptr(), SCAN_SECONDS, SCAN_FPS, width as isize, height as isize))
    }
}

/// Mono peak amplitude envelope across the full video duration (0..1), or empty when the source has no audio.
pub fn audio_waveform(video_path: &str, buckets: usize) -> Result<Vec<f32>, BridgeError> {
    let c_path = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    let count = buckets.clamp(16, 360) as i32;
    // SAFETY: c_path is valid for the duration of the FFI call.
    unsafe { consume_c_json(|| lp_audio_waveform(c_path.as_ptr(), count)) }
}

#[derive(serde::Deserialize)]
struct WrittenFiles {
    count: u32,
}

/// Picture formats that can become a cover, and the format a cover is written in.
pub const PICTURE_TYPES: &[&str] = &["heic", "heif", "jpg", "jpeg", "png", "tif", "tiff"];
pub const COVER_TYPE: &str = "heic";

/// Lets Finder show "Create Live Photo" for videos.
pub fn offer_finder_service() {
    // SAFETY: takes nothing and only schedules work on the main thread.
    unsafe { lp_offer_finder_service() }
}

/// Writes a repeating GIF and returns how many pictures it has.
pub fn export_gif(video_path: &str, output_path: &str) -> Result<u32, BridgeError> {
    let c_video = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    let c_out = CString::new(output_path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: both C strings remain alive during the synchronous Swift call.
    let written: WrittenFiles =
        unsafe { consume_c_json(|| lp_export_gif(c_video.as_ptr(), c_out.as_ptr(), GIF_FPS, f64::from(GIF_SIDE)))? };
    Ok(written.count)
}

/// Writes every frame as a JPEG into `folder` and returns how many there are.
pub fn export_frames(video_path: &str, folder: &str) -> Result<u32, BridgeError> {
    let c_video = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    let c_folder = CString::new(folder).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: both C strings remain alive during the synchronous Swift call.
    let written: WrittenFiles = unsafe { consume_c_json(|| lp_export_frames(c_video.as_ptr(), c_folder.as_ptr()))? };
    Ok(written.count)
}

/// Makes a cover for the movie with `asset_id` from any picture, cut to the shape of the movie.
pub fn write_cover_from_picture(
    picture_path: &str,
    (width, height): (u32, u32),
    asset_id: &str,
    info: &SourceInfo,
    output_path: &str,
) -> Result<(), BridgeError> {
    let c_picture = CString::new(picture_path).map_err(|_| BridgeError::InvalidString)?;
    let c_id = CString::new(asset_id).map_err(|_| BridgeError::InvalidString)?;
    let c_info = CString::new(serde_json::to_string(&info.stored())?).map_err(|_| BridgeError::InvalidString)?;
    let c_out = CString::new(output_path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: all C strings remain alive during the synchronous Swift call.
    let _: WrittenFiles = unsafe {
        consume_c_json(|| lp_write_cover_from_picture(
            c_picture.as_ptr(), width, height, c_id.as_ptr(), c_info.as_ptr(), c_out.as_ptr(),
        ))?
    };
    Ok(())
}

/// Copies a movie into a plain MP4 for Android, without encoding the picture again.
pub fn write_mp4(input_path: &str, output_path: &str) -> Result<(), BridgeError> {
    let c_in = CString::new(input_path).map_err(|_| BridgeError::InvalidString)?;
    let c_out = CString::new(output_path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: both C strings remain alive during the synchronous Swift call.
    let _: serde_json::Value = unsafe { consume_c_json(|| lp_write_mp4(c_in.as_ptr(), c_out.as_ptr()))? };
    Ok(())
}

/// A small JPEG data URL of an image file, no longer than `max_size` pixels on its long side.
pub fn image_thumbnail(path: &str, max_size: u32) -> Result<String, BridgeError> {
    let c_path = CString::new(path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: c_path is valid for the duration of the FFI call.
    unsafe { consume_c_json(|| lp_image_thumbnail_data_url(c_path.as_ptr(), max_size)) }
}

pub fn convert_video_to_live_photo(
    video_path: &str,
    output_dir: &str,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    options: impl Into<WriteOptions>,
) -> Result<ConversionResult, BridgeError> {
    let options = options.into();
    let c_info = info_json(&options.info)?;
    let c_video = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    let c_out = CString::new(output_dir).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: all C strings remain alive during the synchronous Swift call.
    unsafe {
        consume_c_json(|| lp_convert_video_to_live_photo(
            c_video.as_ptr(),
            c_out.as_ptr(),
            start_sec,
            duration_sec,
            keyframe_sec,
            options.passthrough,
            options.mute,
            c_info.as_ptr(),
        ))
    }
}

/// Renders the framing and settling choices into a movie of the given size at `output_path`.
/// The clip in that movie starts at 0; convert it with passthrough so it is encoded only once.
/// `repeated_frames` (from `find_repeated_frames`, one list for each video, the main one first) are left out.
#[allow(clippy::too_many_arguments)]
pub fn render_wallpaper_edit(
    video_path: &str,
    output_path: &str,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
    edit: &ClipEdit,
    (width, height): (u32, u32),
    repeated_frames: &[Vec<f64>],
) -> Result<EditedClip, BridgeError> {
    let c_video = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    let c_out = CString::new(output_path).map_err(|_| BridgeError::InvalidString)?;
    let edit = edit.sanitized();
    let c_collage = CString::new(serde_json::to_string(&edit.collage_videos)?)
        .map_err(|_| BridgeError::InvalidString)?;
    let c_curve = CString::new(serde_json::to_string(&edit.motion_curve)?.trim_matches('"'))
        .map_err(|_| BridgeError::InvalidString)?;
    let c_playback = CString::new(serde_json::to_string(&edit.playback)?.trim_matches('"'))
        .map_err(|_| BridgeError::InvalidString)?;
    let c_panels = CString::new(serde_json::to_string(&edit.collage_panels)?)
        .map_err(|_| BridgeError::InvalidString)?;
    let c_repeated = CString::new(serde_json::to_string(repeated_frames)?).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: all C strings remain alive during the synchronous Swift call.
    unsafe {
        consume_c_json(|| lp_render_wallpaper_edit(
            c_video.as_ptr(),
            c_out.as_ptr(),
            start_sec,
            duration_sec,
            keyframe_sec,
            edit.zoom,
            edit.offset_x,
            edit.offset_y,
            edit.blurred_background,
            edit.settle,
            match edit.wake_fit {
                livephoto_core::WakeFit::Off => 0,
                livephoto_core::WakeFit::Clip => 1,
                livephoto_core::WakeFit::Wake => 2,
            },
            edit.wake_target_sec,
            c_curve.as_ptr(),
            c_playback.as_ptr(),
            u32::from(edit.quarter_turns),
            edit.mirrored,
            width,
            height,
            c_collage.as_ptr(),
            edit.collage_layout == livephoto_core::CollageLayout::Columns,
            c_panels.as_ptr(),
            c_repeated.as_ptr(),
        ))
    }
}

pub fn write_high_res_cover(
    source_video_path: &str,
    time_sec: f64,
    asset_id: &str,
    edit: Option<&ClipEdit>,
    output_image_path: &str,
    pvt_path: &str,
    info: &SourceInfo,
) -> Result<(), BridgeError> {
    let c_info = info_json(info)?;
    let source = probe_video(source_video_path)?;
    let c_video = CString::new(source_video_path).map_err(|_| BridgeError::InvalidString)?;
    let c_asset = CString::new(asset_id).map_err(|_| BridgeError::InvalidString)?;
    let c_image = CString::new(output_image_path).map_err(|_| BridgeError::InvalidString)?;
    let c_pvt = CString::new(pvt_path).map_err(|_| BridgeError::InvalidString)?;
    let (has_edit, sanitized, (cw, ch)) = match edit {
        Some(e) => (true, e.sanitized(), high_res_cover_size(e, source.width, source.height)),
        None => (false, ClipEdit::UNCHANGED, (source.width, source.height)),
    };
    // SAFETY: all C strings remain alive during the synchronous Swift call.
    let _: serde_json::Value = unsafe {
        consume_c_json(|| lp_write_high_res_cover(
            c_video.as_ptr(),
            time_sec,
            c_asset.as_ptr(),
            has_edit,
            sanitized.zoom,
            sanitized.offset_x,
            sanitized.offset_y,
            sanitized.blurred_background,
            u32::from(sanitized.quarter_turns),
            sanitized.mirrored,
            cw,
            ch,
            c_image.as_ptr(),
            c_pvt.as_ptr(),
            c_info.as_ptr(),
        ))?
    };
    Ok(())
}

pub fn import_to_macos_photos(
    image_path: &str,
    video_path: &str,
) -> Result<ImportOutcome, BridgeError> {
    let c_img = CString::new(image_path).map_err(|_| BridgeError::InvalidString)?;
    let c_vid = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: both C strings remain alive during the synchronous Swift call.
    unsafe { consume_c_json(|| lp_import_to_macos_photos(c_img.as_ptr(), c_vid.as_ptr())) }
}

pub fn airdrop_live_photo(
    image_path: &str,
    video_path: &str,
    pvt_path: &str,
) -> Result<ImportOutcome, BridgeError> {
    let c_img = CString::new(image_path).map_err(|_| BridgeError::InvalidString)?;
    let c_vid = CString::new(video_path).map_err(|_| BridgeError::InvalidString)?;
    let c_pvt = CString::new(pvt_path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: all C strings remain alive during the synchronous Swift call.
    unsafe {
        consume_c_json(|| lp_airdrop_live_photo(
            c_img.as_ptr(),
            c_vid.as_ptr(),
            c_pvt.as_ptr(),
        ))
    }
}

pub fn reveal_in_finder(path: &str) -> Result<ImportOutcome, BridgeError> {
    let c_path = CString::new(path).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: c_path remains alive during the call.
    unsafe { consume_c_json(|| lp_reveal_in_finder(c_path.as_ptr())) }
}

pub fn list_iphone_videos() -> Result<Vec<DeviceVideoItem>, BridgeError> {
    // SAFETY: lp_list_iphone_videos returns an owned strdup JSON string freed by consume_c_json.
    unsafe { consume_c_json(|| lp_list_iphone_videos()) }
}

pub fn pull_iphone_video(item_name: &str, dest_dir: &str) -> Result<PulledVideo, BridgeError> {
    let c_name = CString::new(item_name).map_err(|_| BridgeError::InvalidString)?;
    let c_dir = CString::new(dest_dir).map_err(|_| BridgeError::InvalidString)?;
    // SAFETY: both C strings remain alive during the synchronous Swift call.
    unsafe { consume_c_json(|| lp_pull_iphone_video(c_name.as_ptr(), c_dir.as_ptr())) }
}

pub fn check_permissions() -> Result<PermissionStatus, BridgeError> {
    // SAFETY: lp_check_permissions returns an owned strdup JSON string freed by consume_c_json.
    unsafe { consume_c_json(|| lp_check_permissions()) }
}

pub fn request_photos_permission() -> Result<PermissionStatus, BridgeError> {
    // SAFETY: lp_request_photos_permission returns an owned strdup JSON string freed by consume_c_json.
    unsafe { consume_c_json(|| lp_request_photos_permission()) }
}

pub fn open_privacy_settings() -> Result<ImportOutcome, BridgeError> {
    // SAFETY: lp_open_privacy_settings returns an owned strdup JSON string freed by consume_c_json.
    unsafe { consume_c_json(|| lp_open_privacy_settings()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_interior_nul_argument() {
        let err = probe_video("/tmp/bad\0path.mov").unwrap_err();
        assert!(matches!(err, BridgeError::InvalidString));
        let err2 = pull_iphone_video("bad\0name.mov", "/tmp").unwrap_err();
        assert!(matches!(err2, BridgeError::InvalidString));
    }

    #[test]
    fn consume_null_response_returns_error() {
        // SAFETY: Passing a null pointer is explicitly permitted by `consume_c_json`.
        let err = unsafe { consume_c_json::<VideoMetadata>(std::ptr::null_mut) }.unwrap_err();
        assert!(matches!(err, BridgeError::NullResponse));
    }

    #[test]
    fn probe_missing_file_roundtrips_swift_ffi_error() {
        let err = probe_video("/tmp/livephoto_nonexistent_test_file_12345.mov").unwrap_err();
        assert!(matches!(err, BridgeError::Native { code, .. } if code == "file_missing"));
    }
}
