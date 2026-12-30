//! The trimmer. The apps draw it and pass on what the fingers do.

use livephoto_core::{ClipTiming, TrimClip, TrimFeel, TrimPart, TrimPlaces, TrimRange, TrimView};

#[uniffi::remote(Enum)]
pub enum TrimPart {
    Start,
    End,
    Window,
    Cover,
}

/// The chosen clip, in seconds of the video.
#[uniffi::remote(Record)]
pub struct TrimClip {
    pub start: f64,
    pub end: f64,
    pub cover: f64,
}

/// The part of the video on the track.
#[uniffi::remote(Record)]
pub struct TrimView {
    pub start: f64,
    pub end: f64,
}

/// Where the parts of the clip are on the track, in points.
#[uniffi::remote(Record)]
pub struct TrimPlaces {
    pub start: f64,
    pub end: f64,
    pub cover: f64,
}

/// What the video allows. `fps` is 0 when it is not known.
#[uniffi::remote(Record)]
pub struct TrimRange {
    pub total: f64,
    pub min_length: f64,
    pub max_length: f64,
    pub fps: f64,
}

/// The phone taps once when one of these changes.
#[uniffi::remote(Record)]
pub struct TrimFeel {
    pub at_limit: bool,
    pub ideal_length: bool,
    pub enough_lead_in: bool,
}

#[uniffi::export]
fn trim_opening_view(clip: TrimClip, total: f64) -> TrimView {
    TrimView::opening(clip, total)
}

/// The clip fills half of the track.
#[uniffi::export]
fn trim_close_view(clip: TrimClip, total: f64) -> TrimView {
    TrimView::close_up(clip, total)
}

/// `factor` 2 shows half as much of the video. The moment `around` keeps its place on the track.
#[uniffi::export]
fn trim_zoomed_view(view: TrimView, factor: f64, around: f64, total: f64) -> TrimView {
    view.zoomed(factor, around, total)
}

#[uniffi::export]
fn trim_scrolled_view(view: TrimView, by: f64, total: f64) -> TrimView {
    view.scrolled(by, total)
}

/// Moved just far enough to keep `moment` on the track.
#[uniffi::export]
fn trim_view_showing(view: TrimView, moment: f64, total: f64) -> TrimView {
    view.showing(moment, total)
}

/// The same for a clip that something else than a finger has moved.
#[uniffi::export]
fn trim_view_showing_clip(view: TrimView, clip: TrimClip, total: f64) -> TrimView {
    view.showing_clip(clip, total)
}

#[uniffi::export]
fn trim_moved(range: TrimRange, clip: TrimClip, part: TrimPart, by: f64) -> TrimClip {
    range.moved(clip, part, by)
}

#[uniffi::export]
fn trim_stepped(range: TrimRange, clip: TrimClip, part: TrimPart, frames: i32) -> TrimClip {
    range.stepped(clip, part, frames)
}

/// `written_fps` is the frame rate the clip is written at.
#[uniffi::export]
fn trim_feel(range: TrimRange, clip: TrimClip, part: TrimPart, timing: ClipTiming, written_fps: f64) -> TrimFeel {
    range.feel(clip, part, &timing, written_fps)
}

/// What a touch takes hold of. Nothing means that the finger scrolls the track.
#[uniffi::export]
fn trim_part_at(places: TrimPlaces, x: f64, on_grip: bool) -> Option<TrimPart> {
    places.part_at(x, on_grip)
}

/// How long before the main frame the Lock Screen starts to play, in seconds of the chosen clip.
#[uniffi::export]
fn wake_window_sec(timing: ClipTiming, written_fps: f64) -> f64 {
    livephoto_core::wake_window_sec(&timing, written_fps)
}

/// The share of the clip that has to pass before the main frame, so that the Lock Screen has enough to play.
#[uniffi::export]
fn lead_in_share(timing: ClipTiming, written_fps: f64) -> f64 {
    livephoto_core::lead_in_share(&timing, written_fps)
}
