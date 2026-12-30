//! Which moment of the video is on screen when: the motion curve and "Lock Screen Fit". The phones call this file. The Mac
//! renderer (`SettleCurve`), FFmpeg (`settle_filter`) and the page (`settleRate`) follow it, because they need the same
//! curve in another form.

use crate::models::{ClipEdit, MotionCurve, WakeFit};

impl MotionCurve {
    /// The share of the way shown after a share of the time. `strength` is `ClipEdit::settle`.
    pub fn progress(self, strength: f64, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Self::EaseOut => (1.0 + strength) * x - strength * x * x,
            Self::EaseIn => (1.0 - strength) * x + strength * x * x,
            // Two halves that meet at full speed. Unlike a cubic, this can be turned round exactly, which FFmpeg needs.
            Self::EaseInOut if x < 0.5 => Self::EaseIn.progress(strength, 2.0 * x) / 2.0,
            Self::EaseInOut => 0.5 + Self::EaseOut.progress(strength, 2.0 * x - 1.0) / 2.0,
        }
    }

    /// The curve behind the cover. It starts at the speed the other one ended with, so nothing jerks.
    pub fn after_cover(self) -> Self {
        match self {
            Self::EaseOut => Self::EaseIn,
            Self::EaseIn => Self::EaseOut,
            Self::EaseInOut => Self::EaseInOut,
        }
    }

    /// The moment of the source shown at a moment of the clip. The cover, the length and the sound stay in place.
    pub fn source_time(self, strength: f64, duration: f64, cover: f64, time: f64) -> f64 {
        let cover = cover.clamp(0.0, duration);
        if time < cover {
            return cover * self.progress(strength, time / cover);
        }
        let rest = duration - cover;
        if rest <= 0.0 {
            return duration;
        }
        cover + rest * self.after_cover().progress(strength, (time - cover) / rest)
    }
}

/// How a clip runs. `duration` and `cover` are those of the chosen part of the video, in seconds from its start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipTiming {
    pub duration: f64,
    pub cover: f64,
    pub curve: MotionCurve,
    /// 0 keeps the speed even.
    pub strength: f64,
    pub wake_fit: WakeFit,
    /// The length to reach while `wake_fit` is used.
    pub wake_target_sec: f64,
}

impl ClipTiming {
    /// Whether the curve changes the speed. Such a clip is written at 60 pictures a second.
    pub fn changes_speed(&self) -> bool {
        self.strength > 0.001
    }

    /// Length of the finished clip.
    pub fn output_duration(&self) -> f64 {
        let target = ClipEdit::clamped_wake_target(self.wake_target_sec);
        match self.wake_fit {
            WakeFit::Off => self.duration,
            WakeFit::Clip if self.duration > target + 0.01 => target,
            WakeFit::Clip => self.duration,
            WakeFit::Wake => target,
        }
    }

    /// How many times faster the video runs.
    pub fn time_scale(&self) -> f64 {
        match self.wake_fit {
            WakeFit::Off => 1.0,
            WakeFit::Clip => {
                let out = self.output_duration();
                if out > 0.0 { self.duration / out } else { 1.0 }
            }
            WakeFit::Wake => (self.duration / ClipEdit::WAKE_WINDOW_SEC).max(1.0),
        }
    }

    /// Whether the clip becomes shorter than the video. It is then written at `ClipEdit::WAKE_FPS`, without sound.
    pub fn condenses(&self) -> bool {
        self.wake_fit == WakeFit::Wake || self.time_scale() > 1.005
    }

    /// Where the cover lies in the finished clip. It shows the same picture.
    pub fn output_cover(&self) -> f64 {
        match self.wake_fit {
            WakeFit::Off => self.cover.clamp(0.0, self.duration.max(0.0)),
            WakeFit::Clip => (self.cover / self.time_scale()).clamp(0.0, self.output_duration().max(0.0)),
            WakeFit::Wake => {
                let frames = (self.output_duration() * ClipEdit::WAKE_FPS).round() as u32;
                f64::from(frames.saturating_sub(2).max(14)) / ClipEdit::WAKE_FPS
            }
        }
    }

    /// How much faster than normal the part runs that the Lock Screen shows. Too fast, and iOS refuses it.
    pub fn condensed_speed(&self) -> f64 {
        match self.wake_fit {
            WakeFit::Wake => (self.cover.max(0.0) / ClipEdit::WAKE_WINDOW_SEC).max(1.0),
            _ => self.time_scale(),
        }
    }

    /// The moment of the video shown at a moment of the finished clip.
    pub fn source_moment(&self, time: f64) -> f64 {
        let (length, cover) = (self.output_duration(), self.output_cover());
        if self.wake_fit != WakeFit::Wake {
            let even = if self.changes_speed() { self.curve.source_time(self.strength, length, cover, time) } else { time };
            return even * self.time_scale();
        }
        // The short window before the cover shows nearly all of the clip; what comes before it nobody sees on the Lock Screen.
        const BEFORE_WINDOW: f64 = 0.08;
        let source_cover = self.cover.clamp(0.0, self.duration);
        let (lead, split) = (cover - ClipEdit::WAKE_WINDOW_SEC, source_cover * BEFORE_WINDOW);
        let strength = if self.changes_speed() { self.strength } else { 0.0 };
        if time < lead {
            time.max(0.0) / lead * split
        } else if time <= cover {
            split + (source_cover - split) * self.curve.progress(strength, (time - lead) / ClipEdit::WAKE_WINDOW_SEC)
        } else {
            let share = (time - cover) / (length - cover).max(0.001);
            source_cover + (self.duration - source_cover) * self.curve.after_cover().progress(strength, share)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURVES: [MotionCurve; 3] = [MotionCurve::EaseOut, MotionCurve::EaseIn, MotionCurve::EaseInOut];

    #[test]
    fn motion_curves_keep_their_ends_and_never_go_back() {
        for curve in CURVES {
            for strength in [0.0, 0.2, 0.5, 0.8] {
                assert_eq!(curve.progress(strength, 0.0), 0.0);
                assert!((curve.progress(strength, 1.0) - 1.0).abs() < 1e-12);
                let times = |cover: f64| (0..=500).map(move |i| curve.source_time(strength, 2.5, cover, f64::from(i) * 0.005));
                for cover in [0.0, 0.4, 1.9, 2.5] {
                    let all: Vec<f64> = times(cover).collect();
                    assert!(all.windows(2).all(|pair| pair[0] < pair[1]), "{curve:?} {strength} {cover}");
                    assert!(all[0].abs() < 1e-9 && (all[500] - 2.5).abs() < 1e-9, "{curve:?} {strength} {cover}");
                    assert!((curve.source_time(strength, 2.5, cover, cover) - cover).abs() < 1e-9, "the cover moved");
                }
            }
        }
    }

    #[test]
    fn each_motion_curve_is_fast_and_slow_at_the_right_end() {
        let speed = |curve: MotionCurve, x: f64| (curve.progress(0.5, x + 0.001) - curve.progress(0.5, x)) / 0.001;
        let close = |a: f64, b: f64| (a - b).abs() < 0.01;
        assert!(close(speed(MotionCurve::EaseOut, 0.0), 1.5) && close(speed(MotionCurve::EaseOut, 0.999), 0.5));
        assert!(close(speed(MotionCurve::EaseIn, 0.0), 0.5) && close(speed(MotionCurve::EaseIn, 0.999), 1.5));
        assert!(close(speed(MotionCurve::EaseInOut, 0.0), 0.5) && close(speed(MotionCurve::EaseInOut, 0.499), 1.5));
        assert!(close(speed(MotionCurve::EaseInOut, 0.999), 0.5));
        for curve in CURVES {
            assert!(close(speed(curve, 0.999), speed(curve.after_cover(), 0.0)), "{curve:?} jerks at the cover");
        }
    }

    #[test]
    fn a_condensed_clip_shows_everything_and_lands_on_its_cover() {
        for wake_fit in [WakeFit::Off, WakeFit::Clip, WakeFit::Wake] {
            for (curve, strength) in [(MotionCurve::EaseOut, 0.0), (MotionCurve::EaseIn, 0.5), (MotionCurve::EaseInOut, 0.8)] {
                let clip = ClipTiming { duration: 6.0, cover: 4.5, curve, strength, wake_fit, wake_target_sec: 2.0 };
                let at = |time| clip.source_moment(time);
                assert!(at(0.0).abs() < 1e-9, "{clip:?}");
                assert!((at(clip.output_cover()) - 4.5).abs() < 1e-9, "{clip:?}: {}", at(clip.output_cover()));
                assert!((at(clip.output_duration()) - 6.0).abs() < 1e-9, "{clip:?}");
                let moments: Vec<f64> = (0..=100).map(|step| at(clip.output_duration() * f64::from(step) / 100.0)).collect();
                assert!(moments.windows(2).all(|pair| pair[0] <= pair[1] + 1e-9), "{clip:?}");
                assert_eq!(clip.condenses(), wake_fit != WakeFit::Off);
            }
        }
        let wake = ClipTiming {
            duration: 6.0, cover: 4.5, curve: MotionCurve::EaseOut, strength: 0.0, wake_fit: WakeFit::Wake, wake_target_sec: 2.0,
        };
        // 92% of the way to the cover lies in the window of 14 frames.
        assert!((wake.source_moment(wake.output_cover() - ClipEdit::WAKE_WINDOW_SEC) - 0.36).abs() < 1e-9);
        assert!((wake.condensed_speed() - 4.5 / ClipEdit::WAKE_WINDOW_SEC).abs() < 1e-9);
    }
}
