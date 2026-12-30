//! How a clip looks and runs.

use livephoto_core::{ClipEdit, ClipTiming, CollageLayout, MotionCurve, PanelFraming, PixelRect, Playback, WakeFit};

#[uniffi::remote(Enum)]
pub enum MotionCurve {
    EaseOut,
    EaseIn,
    EaseInOut,
}

#[uniffi::remote(Enum)]
pub enum WakeFit {
    Off,
    Clip,
    Wake,
}

#[uniffi::remote(Enum)]
pub enum Playback {
    Forward,
    Reverse,
    Boomerang,
}

#[uniffi::remote(Enum)]
pub enum CollageLayout {
    Rows,
    Columns,
}

/// Size and position of one video in its panel. Zoom 1 fills it. The offset is a share of the panel, positive is right and
/// down. `cover_sec` is the frame of a collage video that is shown at the main frame. An added video is first turned
/// clockwise by `quarter_turns`, then `mirrored` left to right; the turn of the main video is kept with the edit.
#[uniffi::remote(Record)]
pub struct PanelFraming {
    #[uniffi(default = 1.0)]
    pub zoom: f64,
    #[uniffi(default = 0.0)]
    pub offset_x: f64,
    #[uniffi(default = 0.0)]
    pub offset_y: f64,
    #[uniffi(default = None)]
    pub cover_sec: Option<f64>,
    #[uniffi(default = 0)]
    pub quarter_turns: u8,
    #[uniffi(default = false)]
    pub mirrored: bool,
}

/// In pixels, y counted downwards.
#[uniffi::remote(Record)]
pub struct PixelRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How a clip runs. `duration` and `cover` are those of the chosen part of the video, in seconds from its start.
#[uniffi::remote(Record)]
pub struct ClipTiming {
    pub duration: f64,
    pub cover: f64,
    pub curve: MotionCurve,
    pub strength: f64,
    pub wake_fit: WakeFit,
    pub wake_target_sec: f64,
}

/// The finished clip of a [`ClipTiming`].
#[derive(uniffi::Record)]
pub struct TimedClip {
    pub duration: f64,
    pub cover: f64,
    /// How many times faster the video runs.
    pub time_scale: f64,
    /// Shorter than the video: written at the Lock Screen's own rate and without sound.
    pub condenses: bool,
}

/// A frame of a clip and the moment it is shown at.
#[derive(uniffi::Record)]
pub struct PlannedFrame {
    pub index: i32,
    pub time: f64,
}

/// The numbers the apps need for sliders and encoders.
#[derive(uniffi::Record)]
pub struct EditLimits {
    pub canvas_width: i32,
    pub canvas_height: i32,
    pub max_zoom: f64,
    pub max_strength: f64,
    /// The curve a small video starts with.
    pub smooth_strength: f64,
    pub wake_min_target_sec: f64,
    pub wake_max_target_sec: f64,
    /// The longest clip that can be chosen, without and with Lock Fit.
    pub max_clip_sec: f64,
    pub wake_max_source_sec: f64,
    pub wake_fps: f64,
    /// What the Lock Screen plays before the main frame, in a condensed clip.
    pub wake_window_sec: f64,
}

#[uniffi::export]
fn edit_limits() -> EditLimits {
    EditLimits {
        canvas_width: ClipEdit::CANVAS.0 as i32,
        canvas_height: ClipEdit::CANVAS.1 as i32,
        max_zoom: livephoto_core::MAX_ZOOM,
        max_strength: ClipEdit::MAX_STRENGTH,
        smooth_strength: livephoto_core::SMOOTH_STRENGTH,
        wake_min_target_sec: ClipEdit::WAKE_DURATION_SEC,
        wake_max_target_sec: ClipEdit::WAKE_MAX_TARGET_SEC,
        max_clip_sec: ClipEdit::MAX_CLIP_SEC,
        wake_max_source_sec: ClipEdit::WAKE_MAX_SOURCE_SEC,
        wake_fps: ClipEdit::WAKE_FPS,
        wake_window_sec: ClipEdit::WAKE_WINDOW_SEC,
    }
}

#[uniffi::export]
fn timed_clip(timing: ClipTiming) -> TimedClip {
    TimedClip {
        duration: timing.output_duration(),
        cover: timing.output_cover(),
        time_scale: timing.time_scale(),
        condenses: timing.condenses(),
    }
}

/// The moments of the video shown at these moments of the finished clip. One call for a whole clip.
#[uniffi::export]
fn source_moments(timing: ClipTiming, times: Vec<f64>) -> Vec<f64> {
    times.into_iter().map(|time| timing.source_moment(time)).collect()
}

/// Which frame of `times` is shown when. `times` are the moments of the frames of a clip of `length` seconds.
#[uniffi::export]
fn playback_plan(playback: Playback, times: Vec<f64>, length: f64) -> Vec<PlannedFrame> {
    playback.plan(&times, length).into_iter().map(|(index, time)| PlannedFrame { index: index as i32, time }).collect()
}

/// Where a looping collage video starts, so that it shows `cover_sec` at the main frame of the clip.
#[uniffi::export]
fn panel_start_offset(cover_sec: f64, clip_cover: f64, video_duration: f64) -> f64 {
    livephoto_core::panel_start_offset(cover_sec, clip_cover, video_duration)
}

/// The part of the canvas for each video, from top to bottom or left to right.
#[uniffi::export]
fn place_panels(count: i32, layout: CollageLayout) -> Vec<PixelRect> {
    livephoto_core::panel_rects(count.max(1) as u32, layout)
}

/// Where the whole picture lands, from the corner of its panel. The source is its size after turning.
#[uniffi::export]
fn place_picture(
    source_width: f64,
    source_height: f64,
    panel_width: f64,
    panel_height: f64,
    framing: PanelFraming,
    stays_inside: bool,
) -> PixelRect {
    livephoto_core::drawn_rect((source_width, source_height), (panel_width, panel_height), framing, stays_inside)
}

/// The zoom that shows the whole picture.
#[uniffi::export]
fn whole_picture_zoom(source_width: f64, source_height: f64, panel_width: f64, panel_height: f64) -> f64 {
    livephoto_core::fit_zoom((source_width, source_height), (panel_width, panel_height))
}

/// The framing within its limits: the picture cannot leave its panel, and in a collage it always fills it.
#[uniffi::export]
fn limited_framing(
    framing: PanelFraming,
    source_width: f64,
    source_height: f64,
    panel_width: f64,
    panel_height: f64,
    in_collage: bool,
) -> PanelFraming {
    livephoto_core::limited_framing(framing, (source_width, source_height), (panel_width, panel_height), in_collage)
}
