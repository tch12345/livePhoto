//! The arithmetic of the trimmer on the phones: what a finger takes hold of, where it may go, which part of the video is
//! on screen and when the phone may tap. All times are seconds of the video.

use crate::models::WakeFit;
use crate::timing::ClipTiming;
use crate::wallpaper::{is_ideal_length, ENOUGH_LEAD_IN};

/// What the Lock Screen plays before the main frame.
pub const LEAD_IN_FRAMES: f64 = 14.0;
/// A longer video opens with this much of it on screen.
pub const OPENING_VIEW_SEC: f64 = 30.0;
/// The closest view.
const SHORTEST_VIEW_SEC: f64 = 1.0;
/// A finger can miss a handle by this much, so a target is 44 points wide.
const REACH: f64 = 22.0;
const NEAR: f64 = 1e-6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrimPart {
    Start,
    End,
    /// The bar between the handles moves the whole clip.
    Window,
    /// The main frame.
    Cover,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimClip {
    pub start: f64,
    pub end: f64,
    pub cover: f64,
}

/// The part of the video on the track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimView {
    pub start: f64,
    pub end: f64,
}

/// Where the parts of the clip are on the track, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimPlaces {
    pub start: f64,
    pub end: f64,
    pub cover: f64,
}

/// What a moved clip feels like. The phone taps when one of these changes, and never in between.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrimFeel {
    /// The held part cannot go any further.
    pub at_limit: bool,
    /// The finished clip has the length the Lock Screen likes best.
    pub ideal_length: bool,
    /// Enough frames before the main frame.
    pub enough_lead_in: bool,
}

impl TrimClip {
    pub fn length(&self) -> f64 {
        self.end - self.start
    }
}

impl TrimView {
    pub fn length(&self) -> f64 {
        self.end - self.start
    }

    fn placed(start: f64, length: f64, total: f64) -> Self {
        let length = length.clamp(SHORTEST_VIEW_SEC.min(total), total);
        let start = start.clamp(0.0, total - length);
        Self { start, end: start + length }
    }

    /// The whole video, or `OPENING_VIEW_SEC` of it around the clip.
    pub fn opening(clip: TrimClip, total: f64) -> Self {
        let length = OPENING_VIEW_SEC.min(total);
        Self::placed((clip.start + clip.end - length) / 2.0, length, total)
    }

    /// The clip fills half of the track.
    pub fn close_up(clip: TrimClip, total: f64) -> Self {
        Self::placed(clip.start - clip.length() / 2.0, clip.length() * 2.0, total)
    }

    /// `factor` 2 shows half as much. The moment `around` keeps its place on the track.
    pub fn zoomed(self, factor: f64, around: f64, total: f64) -> Self {
        let factor = if factor.is_finite() { factor.clamp(0.01, 100.0) } else { 1.0 };
        let length = (self.length() / factor).clamp(SHORTEST_VIEW_SEC.min(total), total);
        let share = ((around - self.start) / self.length().max(NEAR)).clamp(0.0, 1.0);
        Self::placed(around - length * share, length, total)
    }

    pub fn scrolled(self, by: f64, total: f64) -> Self {
        Self::placed(self.start + by, self.length(), total)
    }

    /// Moved just far enough to keep `moment` on the track. Its length never changes.
    pub fn showing(self, moment: f64, total: f64) -> Self {
        self.scrolled((moment - self.end).max(0.0) + (moment - self.start).min(0.0), total)
    }

    /// The same for a whole clip, which something else than a finger has moved. Widened only when the clip does not fit.
    pub fn showing_clip(self, clip: TrimClip, total: f64) -> Self {
        Self::placed(self.start, self.length().max(clip.length()), total).showing(clip.end, total).showing(clip.start, total)
    }
}

/// What the video allows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimRange {
    pub total: f64,
    pub min_length: f64,
    pub max_length: f64,
    /// 0 when the frame rate is not known.
    pub fps: f64,
}

impl TrimRange {
    fn snapped(&self, time: f64) -> f64 {
        if self.fps.is_finite() && self.fps > 0.0 { (time * self.fps).round() / self.fps } else { time }
    }

    /// `clip` after moving one part by `delta`. Lands on a frame and never leaves the video or the allowed lengths.
    /// The main frame stays where it is as long as the clip still contains it, and moves with the whole clip.
    pub fn moved(&self, clip: TrimClip, part: TrimPart, delta: f64) -> TrimClip {
        let mut next = clip;
        match part {
            TrimPart::Start => {
                next.start = self
                    .snapped(clip.start + delta)
                    .max((clip.end - self.max_length).max(0.0))
                    .min((clip.end - self.min_length).max(0.0));
            }
            TrimPart::End => {
                next.end = self
                    .snapped(clip.end + delta)
                    .min((clip.start + self.max_length).min(self.total))
                    .max((clip.start + self.min_length).min(self.total));
            }
            TrimPart::Window => {
                next.start = self.snapped(clip.start + delta).max(0.0).min((self.total - clip.length()).max(0.0));
                next.end = next.start + clip.length();
                next.cover = clip.cover + next.start - clip.start;
            }
            TrimPart::Cover => next.cover = self.snapped(clip.cover + delta),
        }
        next.cover = next.cover.max(next.start).min(next.end);
        next
    }

    pub fn stepped(&self, clip: TrimClip, part: TrimPart, frames: i32) -> TrimClip {
        let rate = if self.fps.is_finite() && self.fps > 0.0 { self.fps } else { 30.0 };
        self.moved(clip, part, f64::from(frames) / rate)
    }

    /// `timing` is the chosen speed of this clip, `written_fps` the frame rate it is written at.
    pub fn feel(&self, clip: TrimClip, part: TrimPart, timing: &ClipTiming, written_fps: f64) -> TrimFeel {
        let at = |a: f64, b: f64| (a - b).abs() < 1e-4;
        let length = at(clip.length(), self.min_length) || at(clip.length(), self.max_length);
        TrimFeel {
            at_limit: match part {
                TrimPart::Start => length || at(clip.start, 0.0),
                TrimPart::End => length || at(clip.end, self.total),
                TrimPart::Window => at(clip.start, 0.0) || at(clip.end, self.total),
                TrimPart::Cover => at(clip.cover, clip.start) || at(clip.cover, clip.end),
            },
            ideal_length: is_ideal_length(timing.output_duration()),
            enough_lead_in: timing.output_cover() * written_fps >= ENOUGH_LEAD_IN,
        }
    }
}

impl TrimPlaces {
    /// What a touch at `x` takes hold of, or nothing: then the finger scrolls the track. `on_grip` is a touch on the grip of
    /// the main frame, which hangs below the track. So it can be taken even where the handles are close together.
    pub fn part_at(&self, x: f64, on_grip: bool) -> Option<TrimPart> {
        let to_cover = (x - self.cover).abs();
        if on_grip && to_cover <= REACH * 1.5 {
            return Some(TrimPart::Cover);
        }
        let near = |place: f64| (x - place).abs() <= REACH;
        if x <= self.start {
            return near(self.start).then_some(TrimPart::Start);
        }
        if x >= self.end {
            return near(self.end).then_some(TrimPart::End);
        }
        // Between the handles every part keeps a share, however short the clip is on the track. There the main frame can
        // only be taken at its grip.
        let width = self.end - self.start;
        let share = REACH.min(width / 5.0);
        if width >= REACH * 4.0 && to_cover <= REACH / 2.0 {
            Some(TrimPart::Cover)
        } else if x < self.start + share {
            Some(TrimPart::Start)
        } else if x > self.end - share {
            Some(TrimPart::End)
        } else {
            Some(TrimPart::Window)
        }
    }
}

/// How long before the main frame the Lock Screen starts to play, in seconds of the chosen clip. "Wake" packs everything
/// before the main frame into it.
pub fn wake_window_sec(timing: &ClipTiming, written_fps: f64) -> f64 {
    let cover = timing.cover.max(0.0);
    match timing.wake_fit {
        WakeFit::Wake => cover,
        _ => (LEAD_IN_FRAMES / written_fps.max(1.0) * timing.time_scale()).min(cover),
    }
}

/// The share of the clip that has to pass before the main frame, so that the Lock Screen has enough to play.
pub fn lead_in_share(timing: &ClipTiming, written_fps: f64) -> f64 {
    match timing.wake_fit {
        WakeFit::Wake => 0.0,
        _ => (LEAD_IN_FRAMES / (written_fps.max(1.0) * timing.output_duration().max(NEAR))).min(1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MotionCurve;

    const RANGE: TrimRange = TrimRange { total: 60.0, min_length: 0.5, max_length: 6.0, fps: 30.0 };
    const CLIP: TrimClip = TrimClip { start: 10.0, end: 12.5, cover: 12.0 };

    fn timing(clip: TrimClip, wake_fit: WakeFit) -> ClipTiming {
        let (duration, cover) = (clip.length(), clip.cover - clip.start);
        ClipTiming { duration, cover, curve: MotionCurve::EaseOut, strength: 0.0, wake_fit, wake_target_sec: 1.5 }
    }

    #[test]
    fn moving_stays_inside_the_video_and_the_allowed_lengths() {
        let moved = |part, by| RANGE.moved(CLIP, part, by);
        assert_eq!(moved(TrimPart::Window, 3.0), TrimClip { start: 13.0, end: 15.5, cover: 15.0 });
        assert_eq!(moved(TrimPart::Window, 999.0).end, 60.0);
        assert_eq!(moved(TrimPart::Window, -999.0), TrimClip { start: 0.0, end: 2.5, cover: 2.0 });
        assert_eq!(moved(TrimPart::Start, 9.0), TrimClip { start: 12.0, end: 12.5, cover: 12.0 });
        assert_eq!(moved(TrimPart::End, 9.0).end, 16.0);
        assert_eq!(moved(TrimPart::End, -9.0), TrimClip { start: 10.0, end: 10.5, cover: 10.5 });
        assert_eq!(moved(TrimPart::Start, 0.04).start, 301.0 / 30.0, "lands on a frame");
        assert_eq!((moved(TrimPart::Cover, 9.0).cover, moved(TrimPart::Cover, -9.0).cover), (12.5, 10.0));
        let unknown = TrimRange { fps: 0.0, ..RANGE };
        assert!((unknown.moved(CLIP, TrimPart::Start, 0.04).start - 10.04).abs() < 1e-9);
    }

    #[test]
    fn a_step_is_exactly_one_frame_of_the_held_part() {
        for part in [TrimPart::Start, TrimPart::End, TrimPart::Cover] {
            let there = RANGE.stepped(CLIP, part, 1);
            assert_ne!(there, CLIP);
            assert_eq!(RANGE.stepped(there, part, -1), CLIP, "{part:?}");
        }
        assert!((RANGE.stepped(CLIP, TrimPart::Cover, 1).cover - 12.0 - 1.0 / 30.0).abs() < 1e-9);
    }

    #[test]
    fn the_view_never_jumps_back_to_the_clip() {
        let short = TrimView::opening(TrimClip { start: 20.0, end: 22.5, cover: 22.0 }, 28.0);
        assert_eq!(short, TrimView { start: 0.0, end: 28.0 }, "a short video is shown whole");
        let view = TrimView::opening(CLIP, 60.0);
        assert_eq!(view, TrimView { start: 0.0, end: 30.0 });
        // As long as the held part is in sight, the view stays exactly where it is, at any length of the clip.
        assert_eq!(view.showing(29.9, 60.0), view);
        assert_eq!(view.showing(31.0, 60.0), TrimView { start: 1.0, end: 31.0 });
        assert_eq!(TrimView { start: 20.0, end: 30.0 }.showing(18.0, 60.0), TrimView { start: 18.0, end: 28.0 });
        let close = TrimView::close_up(CLIP, 60.0);
        assert_eq!(close, TrimView { start: 8.75, end: 13.75 });
        assert_eq!(close.showing_clip(CLIP, 60.0), close);
        assert_eq!(close.showing_clip(TrimClip { start: 20.0, end: 22.0, cover: 21.0 }, 60.0), TrimView { start: 17.0, end: 22.0 });
        assert_eq!(close.showing_clip(TrimClip { start: 1.0, end: 9.0, cover: 5.0 }, 60.0), TrimView { start: 1.0, end: 9.0 });
    }

    #[test]
    fn zooming_keeps_the_moment_under_the_fingers() {
        let view = TrimView { start: 10.0, end: 30.0 };
        assert_eq!(view.zoomed(2.0, 15.0, 60.0), TrimView { start: 12.5, end: 22.5 });
        assert_eq!(view.zoomed(0.001, 15.0, 60.0), TrimView { start: 0.0, end: 60.0 });
        assert!((view.zoomed(999.0, 15.0, 60.0).length() - SHORTEST_VIEW_SEC).abs() < 1e-9);
        assert_eq!(TrimView { start: 0.0, end: 0.4 }.zoomed(4.0, 0.2, 0.4), TrimView { start: 0.0, end: 0.4 });
        assert_eq!(view.scrolled(999.0, 60.0), TrimView { start: 40.0, end: 60.0 });
    }

    #[test]
    fn every_part_can_be_taken_even_when_the_clip_is_narrow() {
        // From 2.5 s of a 30 s video on a small phone to a clip that fills an iPad.
        for width in [22.0, 60.0, 120.0, 500.0] {
            for share in [0.0, 0.4, 0.75, 1.0] {
                let places = TrimPlaces { start: 100.0, end: 100.0 + width, cover: 100.0 + width * share };
                let touched = |on_grip| (0..=700).map(|x| places.part_at(f64::from(x), on_grip)).collect::<Vec<_>>();
                let count = |on_grip, part| touched(on_grip).iter().filter(|one| **one == Some(part)).count();
                assert!(count(true, TrimPart::Cover) >= 44, "cover, {width} {share}");
                assert!(count(false, TrimPart::Start) >= 22 && count(false, TrimPart::End) >= 22, "handles, {width} {share}");
                assert!(count(false, TrimPart::Window) >= 12, "bar, {width} {share}");
            }
        }
        let places = TrimPlaces { start: 100.0, end: 160.0, cover: 140.0 };
        assert_eq!((places.part_at(60.0, false), places.part_at(300.0, true)), (None, None), "beside the clip the track scrolls");
    }

    #[test]
    fn the_phone_taps_only_where_something_changes() {
        let feel = |clip: TrimClip, part, fit| RANGE.feel(clip, part, &timing(clip, fit), 30.0);
        assert_eq!(
            feel(CLIP, TrimPart::Start, WakeFit::Off),
            TrimFeel { at_limit: false, ideal_length: true, enough_lead_in: true }
        );
        let longest = RANGE.moved(CLIP, TrimPart::End, 99.0);
        assert!(feel(longest, TrimPart::End, WakeFit::Off).at_limit);
        assert!(!feel(longest, TrimPart::End, WakeFit::Off).ideal_length);
        assert!(feel(longest, TrimPart::End, WakeFit::Clip).ideal_length, "condensed to 1.5 s");
        let early = |frames: f64| feel(TrimClip { cover: 10.0 + frames / 30.0, ..CLIP }, TrimPart::Cover, WakeFit::Off);
        assert!(!early(13.0).enough_lead_in && early(14.0).enough_lead_in);
        assert!(early(0.0).at_limit && !early(1.0).at_limit);
    }

    #[test]
    fn the_yellow_window_is_what_the_lock_screen_plays() {
        let window = |fit, fps| wake_window_sec(&timing(CLIP, fit), fps);
        assert!((window(WakeFit::Off, 30.0) - 14.0 / 30.0).abs() < 1e-9);
        assert!((window(WakeFit::Clip, 24.0) - 14.0 / 24.0 * 2.5 / 1.5).abs() < 1e-9);
        assert_eq!(window(WakeFit::Wake, 24.0), 2.0, "everything before the main frame");
        assert!((lead_in_share(&timing(CLIP, WakeFit::Off), 30.0) - 14.0 / 75.0).abs() < 1e-9);
        assert_eq!(lead_in_share(&timing(CLIP, WakeFit::Wake), 24.0), 0.0);
        assert_eq!(wake_window_sec(&timing(TrimClip { cover: 10.1, ..CLIP }, WakeFit::Off), 30.0), 10.1 - 10.0);
    }
}
