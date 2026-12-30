use std::fs;
use std::path::Path;

use livephoto_core::{
    panel_spans, read_divider, ClipEdit, CollageLayout, EditedClip, MotionCurve, PanelFraming, Playback, SourceInfo,
    GIF_FPS, GIF_SIDE,
};

use crate::convert::MAX_RATE;
use crate::exif_apple;
use crate::probe::{clip_times, ensure_complete, frame_times, probe_video, to_sdr};
use crate::{run_command_checked, BridgeError};

/// The FFmpeg filter for a `ClipEdit`. It must place the picture exactly like `FrameComposer` and time it
/// like `SettleCurve` in macos-bridge/swift/WallpaperEdit.swift, because the preview shows that.
pub(crate) fn edit_filter(
    source: (u32, u32),
    (cw, ch): (u32, u32),
    source_fps: f64,
    duration: f64,
    cover: f64,
    edit: &ClipEdit,
    repair: Option<&Repair>,
) -> String {
    let (width, height) = (f64::from(cw), f64::from(ch));
    let (source_w, source_h) = (f64::from(source.0.max(1)), f64::from(source.1.max(1)));
    let scale = (width / source_w).max(height / source_h) * edit.zoom;
    let even = |value: f64| ((value / 2.0).round() * 2.0).max(2.0);
    let (front_w, front_h) = (even(source_w * scale), even(source_h * scale));
    let x = ((width - front_w) / 2.0 + edit.offset_x * width).round();
    let y = ((height - front_h) / 2.0 + edit.offset_y * height).round();

    // Darkened in video levels, where black is 16 and "no colour" is 128.
    let background = if edit.blurred_background {
        "gblur=sigma=44,lutyuv=y='16+(val-16)*0.8':u='128+(val-128)*0.8':v='128+(val-128)*0.8'"
    } else {
        "drawbox=color=black:t=fill"
    };
    let direction = playback_filter(edit.playback, source_fps, duration);
    let out_duration = edit.output_duration(duration);
    let is_wake_pack = edit.wake_fit == livephoto_core::WakeFit::Wake;
    let time_scale = edit.time_scale(duration);
    let condensing = is_wake_pack || time_scale > 1.005;
    let out_cover = edit.output_cover(duration, cover);
    let timing = if is_wake_pack {
        wake_pack_filter(duration, cover, out_duration, out_cover, edit)
    } else if condensing && edit.changes_speed() {
        format!(",setpts=PTS/{time_scale:.6},{},{}", settle_filter(out_duration, out_cover, edit.settle, edit.motion_curve), blended(24))
    } else if condensing {
        format!(",setpts=PTS/{time_scale:.6},{}", blended(24))
    } else if edit.changes_speed() {
        format!(",{},{}", settle_filter(duration, cover, edit.settle, edit.motion_curve), blended(60))
    } else if let Some(target_fps) = livephoto_core::lock_screen_fps(source_fps + if repair.is_some() { 0.5 } else { 0.0 }) {
        let rate = target_fps.round() as u32;
        // Filling up a slow video by repeating frames would stutter, so frames in between are mixed.
        if target_fps > source_fps { format!(",{}", blended(rate)) } else { format!(",fps={rate}") }
    } else if let Some(repair) = repair {
        format!(",fps={:.6}", repair.fps)
    } else {
        String::new()
    };
    format!(
        "[0:v]{}format=yuv420p,split=2[bg][fg];\
         [bg]scale={cw}:{ch}:force_original_aspect_ratio=increase,crop={cw}:{ch},{background}[b];\
         [fg]scale={front_w}:{front_h}[f];\
         [b][f]overlay={x}:{y},setsar=1{direction}{timing}[out]",
        repair.map(|repair| format!("{},", repair.filter)).unwrap_or_default(),
    )
}

/// Turns a video clockwise, then mirrors it, like `Turn` in WallpaperEdit.swift. `turn` is [`ClipEdit::panel_turn`].
fn turn_filter(turn: (u8, bool)) -> &'static str {
    match turn {
        (0, false) => "",
        (0, true) => "hflip,",
        (1, false) => "transpose=clock,",
        (1, true) => "transpose=clock,hflip,",
        (2, false) => "hflip,vflip,",
        (2, true) => "vflip,",
        (_, false) => "transpose=cclock,",
        (_, true) => "transpose=cclock,hflip,",
    }
}

/// Turns the clip round, or plays its first half forward and back: `Playback::plan` for evenly spaced frames.
/// The input is not cut at `duration` yet, so it is cut here. `reverse` keeps the scaled frames in memory.
pub(crate) fn playback_filter(playback: Playback, fps: f64, duration: f64) -> String {
    let even = format!("fps={fps:.6}:start_time=0,trim=end_frame");
    let restamp = format!("setpts=N/{fps:.6}/TB");
    match playback {
        Playback::Forward => String::new(),
        Playback::Reverse => format!(",{even}={},reverse,{restamp}", even_times(fps, duration).len()),
        Playback::Boomerang => {
            let turn = ((duration / 2.0 + 0.001) * fps).floor() as usize;
            format!(
                ",{even}={},split=2[go][turn];[turn]reverse,trim=start_frame=1,{restamp}[back];\
                 [go][back]concat=n=2:v=1,{restamp}",
                turn + 1
            )
        }
    }
}

/// When the evenly spaced frames of a clip are shown.
pub(crate) fn even_times(fps: f64, duration: f64) -> Vec<f64> {
    let count = (((duration - 0.001) * fps).ceil() as usize).max(1);
    (0..count).map(|frame| frame as f64 / fps).collect()
}

/// Raises the frame rate by mixing neighbouring frames. A moment close to a real frame shows that frame.
fn blended(rate: u32) -> String {
    format!("framerate=fps={rate}:scene=100")
}

/// Repeated frames taken out of a clip and the others spaced evenly.
pub(crate) struct Repair {
    pub(crate) filter: String,
    pub(crate) fps: f64,
    /// When the main frame is shown afterwards.
    pub(crate) cover: f64,
}

/// Joins `terms` with `+` in a balanced tree so FFmpeg's recursive `libavutil/eval.c`
/// parser stays shallow (~log2 N) instead of hitting its ~95-depth limit (`ENOMEM`/`EINVAL`).
fn balanced_sum(terms: &[String]) -> String {
    if terms.len() <= 16 {
        return terms.join("+");
    }
    let mid = terms.len() / 2;
    format!("({}+{})", balanced_sum(&terms[..mid]), balanced_sum(&terms[mid..]))
}

/// Builds an FFmpeg boolean expression matching any sorted frame index in `frames`,
/// collapsing consecutive runs into `between(...)` and balancing the `+` tree.
fn dropped_frames_expr(number: &str, frames: &[usize]) -> String {
    let mut terms = Vec::new();
    let mut idx = 0;
    while idx < frames.len() {
        let start = frames[idx];
        let mut end = start;
        while idx + 1 < frames.len() && frames[idx + 1] == end + 1 {
            idx += 1;
            end = frames[idx];
        }
        if start == end {
            terms.push(format!("eq({number},{start})"));
        } else {
            terms.push(format!("between({number},{start},{end})"));
        }
        idx += 1;
    }
    balanced_sum(&terms)
}

impl Repair {
    /// `None` when nothing is left out.
    /// `loops` is for a video that starts again: its frame numbers go on counting.
    pub(crate) fn new(times: &[f64], repeated: &[f64], wanted_cover: f64, length: f64, loops: bool) -> Option<Self> {
        let number = if loops { format!("mod(n,{})", times.len()) } else { "n".to_string() };
        let left_out = |time: &f64| repeated.iter().any(|repeat| (repeat - time).abs() < 0.001);
        let dropped: Vec<usize> = (0..times.len()).filter(|&frame| left_out(&times[frame])).collect();
        let kept: Vec<f64> = times.iter().copied().filter(|time| !left_out(time)).collect();
        if dropped.is_empty() || kept.is_empty() {
            return None;
        }
        let main = kept.iter().rposition(|&time| time <= wanted_cover + 0.001).unwrap_or(0);
        let step = length / kept.len() as f64;
        Some(Self {
            filter: format!("select='not({})',setpts='N*{step:.9}/TB'", dropped_frames_expr(&number, &dropped)),
            fps: 1.0 / step,
            cover: main as f64 * step,
        })
    }
}

/// Packs `0..cover` into the iOS Lock Screen 14-frame wake window (`wake_lead..out_cover`)
/// using the same monotonic 3-segment mapping as macOS/iOS/Android (no `tpad=start_duration`
/// double-shift and no static-frame cut at `wake_lead`).
fn wake_pack_filter(duration: f64, cover: f64, out_duration: f64, out_cover: f64, edit: &ClipEdit) -> String {
    let wake_lead = (out_cover - ClipEdit::WAKE_WINDOW_SEC).max(0.0);
    let wake_win = (out_cover - wake_lead).max(0.001);
    let tail = (out_duration - out_cover).max(0.001);
    let src_cover = cover.max(0.01);
    let split = (src_cover * 0.08).max(0.001);
    let wake_span = (src_cover - split).max(0.001);
    let src_rest = (duration - cover).max(0.001);
    let lead_expr = format!("(T/{split:.6})*{wake_lead:.6}");
    let wake_share = format!("min(1,max(0,T-{split:.6})/{wake_span:.6})");
    let wake_expr = if edit.changes_speed() {
        format!("{wake_lead:.6}+{wake_win:.6}*({})", time_share(edit.motion_curve, edit.settle, &wake_share))
    } else {
        format!("{wake_lead:.6}+{wake_win:.6}*{wake_share}")
    };
    let after_share = format!("min(1,max(0,T-{cover:.6})/{src_rest:.6})");
    let after_expr = if edit.changes_speed() {
        format!("{out_cover:.6}+{tail:.6}*({})", time_share(edit.motion_curve.after_cover(), edit.settle, &after_share))
    } else {
        format!("{out_cover:.6}+{tail:.6}*{after_share}")
    };
    format!(
        ",setpts='if(lt(T,{split:.6}),{lead_expr},if(lt(T,{cover:.6}),{wake_expr},{after_expr}))/TB',{},tpad=stop_duration=0.12:stop_mode=clone",
        blended(24)
    )
}

/// `MotionCurve::source_time` maps output time to source time. FFmpeg needs the opposite: when to show each source frame.
pub(crate) fn settle_filter(duration: f64, cover: f64, strength: f64, curve: MotionCurve) -> String {
    let rest = (duration - cover).max(0.001);
    let after = format!(
        "{cover:.6}+{rest:.6}*({})",
        time_share(curve.after_cover(), strength, &format!("max(0,T-{cover:.6})/{rest:.6}"))
    );
    if cover < 0.001 {
        return format!("setpts='({after})/TB'");
    }
    let before = format!("{cover:.6}*({})", time_share(curve, strength, &format!("T/{cover:.6}")));
    format!("setpts='if(lt(T,{cover:.6}),{before},{after})/TB'")
}

/// `MotionCurve::progress` turned round, as an FFmpeg expression: the share of the time for `share` of the way.
fn time_share(curve: MotionCurve, k: f64, share: &str) -> String {
    let (fast, slow) = (1.0 + k, 1.0 - k);
    match curve {
        MotionCurve::EaseOut => {
            format!("({fast:.6}-sqrt(max(0,{fast:.6}*{fast:.6}-4*{k:.6}*({share}))))/(2*{k:.6})")
        }
        MotionCurve::EaseIn => format!("(sqrt({slow:.6}*{slow:.6}+4*{k:.6}*({share}))-{slow:.6})/(2*{k:.6})"),
        MotionCurve::EaseInOut => format!(
            "if(lt({share},0.5),({})/2,0.5+({})/2)",
            time_share(MotionCurve::EaseIn, k, &format!("2*({share})")),
            time_share(MotionCurve::EaseOut, k, &format!("2*({share})-1")),
        ),
    }
}

/// Places one video in its collage panel. The movement stops at the edge of the picture, so the crop always
/// lies inside it. A positive offset moves the picture right and down, which moves the crop left and up.
fn panel_filter((pw, ph): (u32, u32), framing: PanelFraming) -> String {
    let PanelFraming { zoom, offset_x, offset_y, .. } = framing;
    let zoomed = |side: u32| ((f64::from(side) * zoom / 2.0).round() as u32 * 2).max(2);
    let (dx, dy) = (offset_x * f64::from(pw), offset_y * f64::from(ph));
    // Smaller than the panel: black around it first.
    let pad = if zoom < 1.0 {
        format!(
            "pad=w='max(iw,{pw})':h='max(ih,{ph})':x='clip((ow-iw)/2+({dx:.2}),0,ow-iw)':y='clip((oh-ih)/2+({dy:.2}),0,oh-ih)':color=black,"
        )
    } else {
        String::new()
    };
    format!(
        "scale={}:{}:force_original_aspect_ratio=increase,{pad}\
         crop={pw}:{ph}:x='clip((iw-ow)/2-({dx:.2}),0,iw-ow)':y='clip((ih-oh)/2-({dy:.2}),0,ih-oh)'",
        zoomed(pw),
        zoomed(ph),
    )
}

/// Halves an HDR video first when its panel shows no more than that: the conversion needs 12 bytes for each pixel.
/// `sdr` is [`to_sdr`] and `video` the upright size after turning.
pub(crate) fn sdr_for_panel(sdr: &str, video: (u32, u32), panel: (u32, u32), zoom: f64) -> String {
    let size = |(width, height): (u32, u32)| (f64::from(width), f64::from(height));
    if sdr.is_empty() || read_divider(size(video), size(panel), zoom) == 1 {
        sdr.to_string()
    } else {
        format!("scale=trunc(iw/4)*2:trunc(ih/4)*2,{sdr}")
    }
}

/// Builds an FFmpeg `filter_complex` string that puts 2 or 3 videos one above the other or side by side
/// in an iPhone Lock Screen collage (`cw × ch`, black dividers), each with its own turn, size and position.
/// The same panels as `collagePanels` in WallpaperEdit.swift.
#[allow(clippy::too_many_arguments)]
pub(crate) fn collage_filter(
    (cw, ch): (u32, u32),
    panel_count: usize,
    source_fps: f64,
    duration: f64,
    cover: f64,
    edit: &ClipEdit,
    repairs: &[Option<Repair>],
    panel_offsets: &[Option<f64>],
) -> String {
    // The videos have different frame times once repeats are left out, so they meet at 60 fps.
    let meets = repairs.iter().any(Option::is_some);
    let n = panel_count.clamp(2, 3) as u32;
    let columns = edit.collage_layout == CollageLayout::Columns;
    let (spans, gap) = panel_spans(if columns { cw } else { ch }, n, edit.collage_layout);

    let mut parts = Vec::new();
    let mut stack_inputs = String::new();
    for i in 0..n {
        let length = spans[i as usize].1;
        let (pw, ph) = if columns { (length, ch) } else { (cw, length) };
        let divider = match (i + 1 < n, columns) {
            (false, _) => String::new(),
            (true, true) => format!(",pad={}:{ph}:0:0:black", pw + gap),
            (true, false) => format!(",pad={pw}:{}:0:0:black", ph + gap),
        };
        let framing = edit.collage_panels.get(i as usize).copied().unwrap_or_default();
        let even = repairs.get(i as usize).and_then(Option::as_ref).map(|repair| format!("{},", repair.filter)).unwrap_or_default();
        let phase_trim = panel_offsets
            .get(i as usize)
            .copied()
            .flatten()
            .map(|offset| format!("trim=start={offset:.4}:duration={duration:.4},setpts=PTS-STARTPTS,"))
            .unwrap_or_default();
        let turn = turn_filter(edit.panel_turn(i as usize));
        let blend = if meets { format!("{},", blended(60)) } else { String::new() };
        parts.push(format!(
            "[{i}:v]{turn}{even}{phase_trim}{blend}format=yuv420p,{},setsar=1{divider}[p{i}]",
            panel_filter((pw, ph), framing)
        ));
        stack_inputs.push_str(&format!("[p{i}]"));
    }
    let stack = if columns { "hstack" } else { "vstack" };

    let out_duration = edit.output_duration(duration);
    let is_wake_pack = edit.wake_fit == livephoto_core::WakeFit::Wake;
    let time_scale = edit.time_scale(duration);
    let condensing = !is_wake_pack && time_scale > 1.005;
    let out_cover = edit.output_cover(duration, cover);
    let compress = if condensing { format!(",setpts=PTS/{time_scale:.6}") } else { String::new() };
    let timing = if is_wake_pack {
        wake_pack_filter(duration, cover, out_duration, out_cover, edit)
    } else if condensing && edit.changes_speed() {
        format!(",{},{}", settle_filter(out_duration, out_cover, edit.settle, edit.motion_curve), blended(24))
    } else if condensing {
        format!(",{}", blended(24))
    } else if edit.changes_speed() {
        format!(",{},{}", settle_filter(duration, cover, edit.settle, edit.motion_curve), blended(60))
    } else if meets {
        ",fps=60".to_string()
    } else if let Some(target_fps) = livephoto_core::lock_screen_fps(source_fps) {
        format!(",fps={}", target_fps.round() as u32)
    } else {
        ",fps=30".to_string()
    };

    parts.push(format!(
        "{stack_inputs}{stack}=inputs={n}:shortest=1,scale={cw}:{ch},setsar=1{compress}{timing}[out]"
    ));
    parts.join(";")
}

/// Renders the framing and settling choices into a movie of the given size at `output_path` using FFmpeg,
/// matching the macOS `render_wallpaper_edit` contract. Supports 2- or 3-video vertical Lock Screen
/// collages when `edit.collage_videos` is non-empty.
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
    let source = probe_video(video_path)?;
    let start = start_sec.max(0.0);
    let length = duration_sec.min(source.duration_sec - start).max(0.5);
    let start_str = format!("{start:.3}");
    let dur_str = format!("{length:.3}");
    let sanitized = edit.sanitized();
    let out_length = sanitized.output_duration(length);
    let out_dur_str = format!("{out_length:.3}");
    let condensing = sanitized.wake_fit == livephoto_core::WakeFit::Wake || sanitized.time_scale(length) > 1.005;
    let keep_audio = sanitized.playback == Playback::Forward && !condensing;
    let wanted_cover = (keyframe_sec - start).clamp(0.0, length);
    let repair = match repeated_frames.first() {
        Some(own) if !own.is_empty() => Repair::new(&clip_times(video_path, start, length)?, own, wanted_cover, length, false),
        _ => None,
    };
    let source_fps = repair.as_ref().map_or(source.fps, |repair| repair.fps);
    // Slow down into a real frame, not a moment between two.
    let cover = repair.as_ref().map_or_else(
        || ((wanted_cover + 0.001) * source.fps).floor() / source.fps,
        |repair| repair.cover,
    );

    if !sanitized.collage_videos.is_empty() {
        for extra in &sanitized.collage_videos {
            if !Path::new(extra).is_file() {
                return Err(BridgeError::native("file_missing", extra));
            }
        }
        let panel_count = 1 + sanitized.collage_videos.len();
        let panel_cover = |index: usize| sanitized.collage_panels.get(index).and_then(|p| p.cover_sec);
        let mut panel_offsets: Vec<Option<f64>> = Vec::with_capacity(panel_count);
        let main_offset = panel_cover(0).map(|target| livephoto_core::panel_start_offset(target, cover, source.duration_sec));
        panel_offsets.push(main_offset);

        let main_repair = if main_offset.is_some() {
            match repeated_frames.first() {
                Some(own) if !own.is_empty() => {
                    let full = source.duration_sec.max(0.1);
                    Repair::new(&clip_times(video_path, 0.0, full)?, own, 0.0, full, true)
                }
                _ => None,
            }
        } else {
            repair
        };
        let mut repairs = vec![main_repair];
        let mut sizes = vec![sanitized.turned_size(source.width, source.height)];
        for (index, extra) in sanitized.collage_videos.iter().enumerate() {
            let meta = probe_video(extra)?;
            let is_on_side = sanitized.panel_turn(index + 1).0 % 2 == 1;
            sizes.push(if is_on_side { (meta.height, meta.width) } else { (meta.width, meta.height) });
            let extra_dur = meta.duration_sec.max(0.1);
            let extra_offset = panel_cover(index + 1)
                .map(|target| livephoto_core::panel_start_offset(target, cover, extra_dur));
            panel_offsets.push(extra_offset);
            repairs.push(match repeated_frames.get(index + 1) {
                Some(own) if !own.is_empty() => {
                    let used = if extra_offset.is_some() { extra_dur } else { extra_dur.min(length) };
                    Repair::new(&clip_times(extra, 0.0, used)?, own, 0.0, used, true)
                }
                _ => None,
            });
        }
        let mut filter = collage_filter(
            (width, height),
            panel_count,
            source.fps,
            length,
            cover,
            &sanitized,
            &repairs,
            &panel_offsets,
        );
        let columns = sanitized.collage_layout == CollageLayout::Columns;
        let (spans, _) = panel_spans(if columns { width } else { height }, panel_count as u32, sanitized.collage_layout);
        for (index, video) in std::iter::once(video_path).chain(sanitized.collage_videos.iter().map(String::as_str)).enumerate() {
            let zoom = sanitized.collage_panels.get(index).map_or(1.0, |panel| panel.zoom);
            let length = spans[index].1;
            let panel = if columns { (length, height) } else { (width, length) };
            let sdr = sdr_for_panel(&to_sdr(video), sizes[index], panel, zoom);
            filter = filter.replace(&format!("[{index}:v]"), &format!("[{index}:v]{sdr}"));
        }
        let mut args: Vec<String> = vec!["-y".into(), "-v".into(), "error".into()];
        if main_offset.is_some() {
            args.extend(["-stream_loop".into(), "-1".into(), "-i".into(), video_path.to_string()]);
        } else {
            args.extend(["-ss".into(), start_str, "-t".into(), dur_str.clone(), "-i".into(), video_path.to_string()]);
        }
        for (index, extra) in sanitized.collage_videos.iter().enumerate() {
            args.push("-stream_loop".into());
            args.push("-1".into());
            if panel_offsets[index + 1].is_none() {
                args.push("-t".into());
                args.push(dur_str.clone());
            }
            args.push("-i".into());
            args.push(extra.clone());
        }
        args.extend([
            "-filter_complex".into(),
            filter,
            "-map".into(),
            "[out]".into(),
            if keep_audio { "-map".into() } else { "-an".into() },
            if keep_audio { "0:a?".into() } else { "-sn".into() },
            "-t".into(),
            out_dur_str.clone(),
            "-c:v".into(),
            "libx265".into(),
            "-crf".into(),
            "16".into(),
            MAX_RATE[0].into(),
            MAX_RATE[1].into(),
            MAX_RATE[2].into(),
            MAX_RATE[3].into(),
            "-g".into(),
            "30".into(),
            "-tag:v".into(),
            "hvc1".into(),
            "-c:a".into(),
            "aac".into(),
            "-b:a".into(),
            "192k".into(),
            "-map_metadata".into(),
            "-1".into(),
            output_path.to_string(),
        ]);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        run_command_checked("ffmpeg", &arg_refs, "write_failed")?;
    } else {
        let turned = sanitized.turned_size(source.width, source.height);
        let sdr = sdr_for_panel(&to_sdr(video_path), turned, (width, height), sanitized.zoom);
        let filter = edit_filter(
            turned,
            (width, height),
            source_fps,
            length,
            cover,
            &sanitized,
            repair.as_ref(),
        )
        .replace("[0:v]", &format!("[0:v]{sdr}{}", turn_filter(sanitized.panel_turn(0))));

        run_command_checked(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-ss",
                &start_str,
                "-t",
                &dur_str,
                "-i",
                video_path,
                "-filter_complex",
                &filter,
                "-map",
                "[out]",
                // Sound does not fit a picture that runs backwards or is condensed to 1.5 s.
                if keep_audio { "-map" } else { "-an" },
                if keep_audio { "0:a?" } else { "-sn" },
                "-t",
                &out_dur_str,
                "-c:v",
                "libx265",
                "-crf",
                "16",
                MAX_RATE[0],
                MAX_RATE[1],
                MAX_RATE[2],
                MAX_RATE[3],
                "-g",
                "30",
                "-tag:v",
                "hvc1",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-map_metadata",
                "-1",
                output_path,
            ],
            "write_failed",
        )?;
    }

    let times = frame_times(output_path)?;
    ensure_complete(&times, out_length)?;
    let out_cover = sanitized.output_cover(length, cover);
    let plan = sanitized.playback.plan(&even_times(source_fps, length), length);
    let shown = plan.iter().rev().find(|(_, time)| *time <= cover + 0.001).map_or(0, |(frame, _)| *frame);
    // Settling writes 60 frames a second, so the cover can land up to half a frame later.
    Ok(EditedClip {
        video_path: output_path.to_string(),
        duration_sec: times.duration(),
        keyframe_sec: times.shown[times.at(out_cover + times.frame_length() / 2.0)],
        source_keyframe_sec: if sanitized.playback == Playback::Forward { cover } else { shown as f64 / source_fps },
    })
}

/// Extracts a full-resolution still cover (native 4K when uncropped, or up to 1768x3840 portrait
/// when framed) from the original source video at `time_sec`, injects the shared Apple `asset_id`,
/// and updates both the standalone image and the copy inside the `.pvt` bundle.
pub fn write_high_res_cover(
    source_video_path: &str,
    time_sec: f64,
    asset_id: &str,
    edit: Option<&ClipEdit>,
    output_image_path: &str,
    pvt_path: &str,
    info: &SourceInfo,
) -> Result<(), BridgeError> {
    let source = probe_video(source_video_path)?;
    let seek = format!("{:.4}", time_sec.max(0.0));
    let out_img = Path::new(output_image_path);

    if let Some(clip_edit) = edit {
        let canvas = livephoto_core::high_res_cover_size(clip_edit, source.width, source.height);
        let static_edit = ClipEdit { settle: 0.0, playback: Playback::Forward, ..clip_edit.sanitized() };
        let filter = edit_filter(static_edit.turned_size(source.width, source.height), canvas, 30.0, 1.0, 0.5, &static_edit, None)
            .replace("[0:v]", &format!("[0:v]{}{}", to_sdr(source_video_path), turn_filter(static_edit.panel_turn(0))));
        run_command_checked(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-ss",
                &seek,
                "-i",
                source_video_path,
                "-filter_complex",
                &filter,
                "-map",
                "[out]",
                "-frames:v",
                "1",
                "-q:v",
                "1",
                output_image_path,
            ],
            "frame_failed",
        )?;
    } else {
        run_command_checked(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-ss",
                &seek,
                "-i",
                source_video_path,
                "-vf",
                &format!("{}null", to_sdr(source_video_path)),
                "-frames:v",
                "1",
                "-q:v",
                "1",
                output_image_path,
            ],
            "frame_failed",
        )?;
    }

    exif_apple::inject_apple_content_identifier(out_img, asset_id, &info.stored())?;
    if let Some(name) = out_img.file_name() {
        let pvt_img = Path::new(pvt_path).join(name);
        if Path::new(pvt_path).is_dir() {
            fs::copy(out_img, pvt_img).map_err(|e| BridgeError::native("storage_failed", e))?;
        }
    }
    Ok(())
}


/// Writes a repeating GIF and returns how many pictures it has.
pub fn export_gif(video_path: &str, output_path: &str) -> Result<u32, BridgeError> {
    let filter = format!(
        "[0:v]{}fps={GIF_FPS},scale='min(iw,if(gt(iw,ih),{GIF_SIDE},-2))':'min(ih,if(gt(iw,ih),-2,{GIF_SIDE}))':flags=lanczos,\
         split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a[out]",
        to_sdr(video_path)
    );
    run_command_checked(
        "ffmpeg",
        &["-y", "-v", "error", "-i", video_path, "-filter_complex", &filter, "-map", "[out]", "-loop", "0", output_path],
        "write_failed",
    )?;
    Ok(frame_times(output_path)?.shown.len() as u32)
}

/// Writes every frame as a JPEG into `folder` and returns how many there are.
pub fn export_frames(video_path: &str, folder: &str) -> Result<u32, BridgeError> {
    let folder = Path::new(folder);
    let pattern = folder.join("frame_%03d.jpg").to_string_lossy().into_owned();
    let filter = format!("{}null", to_sdr(video_path));
    run_command_checked(
        "ffmpeg",
        &["-y", "-v", "error", "-i", video_path, "-an", "-vf", &filter, "-fps_mode", "passthrough", "-q:v", "2", &pattern],
        "write_failed",
    )?;
    let written = fs::read_dir(folder).map_err(|e| BridgeError::native("storage_failed", e))?.count() as u32;
    let wanted = frame_times(video_path)?.shown.len() as u32;
    if written < wanted {
        return Err(BridgeError::native("read_failed", format!("{written} of {wanted} frames")));
    }
    Ok(written)
}

/// Makes a cover for the movie with `asset_id` from any picture, cut to the shape of the movie.
pub fn write_cover_from_picture(
    picture_path: &str,
    (width, height): (u32, u32),
    asset_id: &str,
    info: &SourceInfo,
    output_path: &str,
) -> Result<(), BridgeError> {
    let crop = format!("crop='min(iw,trunc(ih*{width}/{height}))':'min(ih,trunc(iw*{height}/{width}))'");
    run_command_checked(
        "ffmpeg",
        &["-y", "-v", "error", "-i", picture_path, "-vf", &crop, "-frames:v", "1", "-q:v", "1", output_path],
        "picture_unreadable",
    )?;
    exif_apple::inject_apple_content_identifier(Path::new(output_path), asset_id, &info.stored())
}
