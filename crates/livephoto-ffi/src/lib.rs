//! The rules of `livephoto-core` for the iPhone and Android apps. Only numbers and file names cross over: decoding, HDR
//! colours, drawing and encoding stay native, and no picture is ever copied through here.
//!
//! - `clip`: framing, collage, motion curves, Lock Screen Fit and direction
//! - `lock_screen`: the Lock Screen checks, "Fix for Lock Screen" and the check of a finished Live Photo
//! - `photo`: Android Motion Photos, from file to file
//! - `p2p`: sending to another device over any network
//! - `trim`: what a finger does on the timeline

use livephoto_core::{BestMoment, CheckStatus, FrameChange, ScannedFrame};

mod clip;
mod lock_screen;
mod p2p;
mod photo;
mod trim;

uniffi::setup_scaffolding!();

/// How much one frame differs from the one before it, in brightness steps of 0-255.
#[uniffi::remote(Record)]
pub struct FrameChange {
    pub mean: f64,
    pub peak: f64,
}

/// One frame of a scan: how much it differs from the one before it, and how much fine detail it shows.
#[uniffi::remote(Record)]
pub struct ScannedFrame {
    pub time: f64,
    pub mean: f64,
    pub peak: f64,
    pub sharp: f64,
}

#[uniffi::remote(Record)]
pub struct BestMoment {
    pub start_sec: f64,
    pub duration_sec: f64,
    pub keyframe_sec: f64,
}

#[uniffi::remote(Enum)]
pub enum CheckStatus {
    Pass,
    Warn,
    Fail,
}

/// How evenly a clip moves.
#[derive(uniffi::Record)]
pub struct FrameMotion {
    pub status: CheckStatus,
    pub total_frames: i32,
    pub frozen_frames: i32,
    pub jumps: i32,
    /// What is left after the repeated frames are taken out.
    pub smoothed: Option<SmoothedMotion>,
    /// Numbers of the frames that only repeat the one before.
    pub repeated: Vec<i32>,
}

#[derive(uniffi::Record)]
pub struct SmoothedMotion {
    pub status: CheckStatus,
    pub fps: f64,
}

/// 2 when half of the width and height of a video is enough for its panel, otherwise 1.
#[uniffi::export]
fn read_divider(video_width: f64, video_height: f64, panel_width: f64, panel_height: f64, zoom: f64) -> i32 {
    livephoto_core::read_divider((video_width, video_height), (panel_width, panel_height), zoom) as i32
}

#[uniffi::export]
fn analyze_motion(changes: Vec<FrameChange>, fps: f64) -> FrameMotion {
    let (motion, repeated) = livephoto_core::analyze_motion(&changes, fps);
    FrameMotion {
        status: motion.status,
        total_frames: motion.total_frames as i32,
        frozen_frames: motion.frozen_frames as i32,
        jumps: motion.jump_spikes as i32,
        smoothed: motion.smoothed.map(|left| SmoothedMotion { status: left.status, fps: left.fps }),
        repeated: repeated.into_iter().map(|frame| frame as i32).collect(),
    }
}

/// Nothing when the video is too short to choose from.
#[uniffi::export]
fn best_moment(frames: Vec<ScannedFrame>, video_sec: f64) -> Option<BestMoment> {
    livephoto_core::best_moment(&frames, video_sec)
}
