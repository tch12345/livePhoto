//! Finds a good moment in a long video. What makes a moment good is our own preference, not an Apple rule:
//! no hard cut, even motion, movement one can see but that is not shaky, and a sharp cover.

use serde::{Deserialize, Serialize};

use crate::models::FrameChange;
use crate::wallpaper::analyze_motion;

/// The longest part of a video that is looked at, so that a click never takes minutes.
pub const SCAN_SECONDS: f64 = 60.0;
/// Frames looked at each second.
pub const SCAN_FPS: f64 = 30.0;
/// Every frame is made this small first (gray).
pub const SCAN_SIZE: (usize, usize) = (240, 135);

const CLIP: f64 = 2.5;
const STEP: f64 = 0.25;
/// Where the cover may lie in the clip. iOS plays the frames before it.
const COVER: (f64, f64) = (0.6, 0.85);
/// Average change of brightness (0-255) of movement that is easy to see and still calm.
const LIVELY: f64 = 1.5;
const RESTLESS: f64 = 6.0;

/// One frame of a scan: how much it differs from the one before it, and how much fine detail it shows.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScannedFrame {
    pub time: f64,
    pub mean: f64,
    pub peak: f64,
    pub sharp: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BestMoment {
    pub start_sec: f64,
    pub duration_sec: f64,
    pub keyframe_sec: f64,
}

/// `None` when the video is too short to choose from.
pub fn best_moment(frames: &[ScannedFrame], video_sec: f64) -> Option<BestMoment> {
    let last = video_sec.min(frames.last()?.time) - CLIP;
    if last < STEP {
        return None;
    }
    let sharpest = frames.iter().map(|frame| frame.sharp).fold(f64::MIN_POSITIVE, f64::max);
    let mut best: Option<(f64, BestMoment)> = None;
    for step in 0..=(last / STEP).floor() as usize {
        let start = step as f64 * STEP;
        let within = |from: f64, to: f64| {
            let first = frames.partition_point(|frame| frame.time < start + from);
            let end = frames.partition_point(|frame| frame.time <= start + to);
            &frames[first..end.max(first)]
        };
        let clip = within(0.0, CLIP);
        // The first frame is compared with one outside of the clip, which does not matter here.
        let changes: Vec<FrameChange> =
            clip.iter().skip(1).map(|frame| FrameChange { mean: frame.mean, peak: frame.peak }).collect();
        let covers = within(CLIP * COVER.0, CLIP * COVER.1);
        let Some(cover) = covers.iter().copied().reduce(|a, b| if b.sharp > a.sharp { b } else { a }) else { continue };
        if changes.is_empty() {
            continue;
        }
        let motion = analyze_motion(&changes, SCAN_FPS).0;
        let moved = changes.iter().map(|change| change.mean).sum::<f64>() / changes.len() as f64;
        let visible = (moved / LIVELY).min(1.0) - ((moved - RESTLESS) / RESTLESS).clamp(0.0, 1.0);
        let score = -f64::from(motion.penalty) - if motion.jump_spikes > 0 { 60.0 } else { 0.0 }
            + 20.0 * visible
            + 15.0 * cover.sharp / sharpest;
        // The earlier moment wins when two are nearly the same.
        if best.is_none_or(|(found, _)| score > found + 0.5) {
            let moment = BestMoment { start_sec: start, duration_sec: CLIP, keyframe_sec: cover.time };
            best = Some((score, moment));
        }
    }
    best.map(|(_, moment)| moment)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_moments_of_the_shared_examples() {
        let spec: serde_json::Value = serde_json::from_str(include_str!("../../../spec/best-moment.json")).unwrap();
        let fps = spec["fps"].as_f64().unwrap();
        for case in spec["cases"].as_array().unwrap() {
            let mut frames: Vec<ScannedFrame> = Vec::new();
            for part in case["parts"].as_array().unwrap() {
                let number = |key: &str| part[key].as_f64().unwrap();
                for index in 0..(number("seconds") * fps).round() as usize {
                    let cut = part["cut"].as_f64().filter(|_| index == 0);
                    frames.push(ScannedFrame {
                        time: frames.len() as f64 / fps,
                        mean: cut.unwrap_or(number("mean")),
                        peak: cut.unwrap_or(number("peak")),
                        sharp: number("sharp"),
                    });
                }
            }
            if let Some(crisp) = case["crisp"].as_f64() {
                frames[(crisp * fps).round() as usize].sharp *= 2.0;
            }
            let found = best_moment(&frames, frames.len() as f64 / fps);
            let name = &case["name"];
            assert_eq!(found.is_some(), !case["start"].is_null(), "{name}");
            if let Some(found) = found {
                assert!((found.start_sec - case["start"].as_f64().unwrap()).abs() < 0.001, "{name}: {found:?}");
                assert!((found.keyframe_sec - case["keyframe"].as_f64().unwrap()).abs() < 0.001, "{name}: {found:?}");
            }
        }
        assert_eq!(best_moment(&[], 10.0), None);
    }
}
