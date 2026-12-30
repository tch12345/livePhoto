//! `livephoto`: the same conversion without the window, for scripts. Every result is one line of JSON on the
//! standard output and problems go to the standard error, so nothing here has to be translated. It never touches the
//! history or the settings of the app.

use livephoto_core::{
    best_moment, evaluate_clip, AppPaths, CheckStatus, ClipEdit, ConversionRequest, ExportChoices, FolderName, Playback,
    SMOOTH_STRENGTH,
};
use serde_json::{json, Value};

use crate::commands::{audit, export_clip};
use crate::error::CommandError;
use crate::platform;

const USAGE: &str = "\
livephoto convert VIDEO... [options]   make Live Photos
livephoto check LIVE_PHOTO...          check finished Live Photos (.pvt, .heic, .jpg or .mov)

Options for convert:
  --out FOLDER       where to save (an existing folder; default: Pictures/LivePhoto Studio)
  --start SECONDS    start of the clip
  --length SECONDS   length of the clip
  --cover SECONDS    main frame, counted from the start of the video
  --best             look for the best moment in the first minute
  --reverse          play backwards
  --bounce           play forwards, then back
  --keep-original    copy the video even if the Lock Screen may refuse it
  --mute             leave the sound out
  --no-info          do not keep date, place and camera of the video

Each result is one line of JSON. The exit code is 0 when all worked, 1 when one failed, 2 for wrong options.";

#[derive(Debug, Default, PartialEq)]
struct Options {
    out: Option<String>,
    start: Option<f64>,
    length: Option<f64>,
    cover: Option<f64>,
    best: bool,
    playback: Playback,
    keep_original: bool,
    mute: bool,
    no_info: bool,
    files: Vec<String>,
}

fn parse(arguments: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let mut value = || rest.next().cloned().ok_or(format!("{argument} needs a value"));
        let seconds = |text: String| match text.parse::<f64>() {
            Ok(number) if number.is_finite() && number >= 0.0 => Ok(Some(number)),
            _ => Err(format!("{argument}: {text} is not a time in seconds")),
        };
        match argument.as_str() {
            "--out" => options.out = Some(value()?),
            "--start" => options.start = seconds(value()?)?,
            "--length" => options.length = seconds(value()?)?,
            "--cover" => options.cover = seconds(value()?)?,
            "--best" => options.best = true,
            "--reverse" => options.playback = Playback::Reverse,
            "--bounce" => options.playback = Playback::Boomerang,
            "--keep-original" => options.keep_original = true,
            "--mute" => options.mute = true,
            "--no-info" => options.no_info = true,
            unknown if unknown.starts_with("--") => return Err(format!("unknown option {unknown}")),
            file => options.files.push(file.to_string()),
        }
    }
    if options.files.is_empty() {
        return Err("no file given".into());
    }
    if options.keep_original && options.playback != Playback::Forward {
        return Err("--keep-original cannot be used with --reverse or --bounce".into());
    }
    Ok(options)
}

/// The clip a newly opened video starts with in the app, changed by the options.
fn request_for(video: &str, options: &Options) -> Result<ConversionRequest, CommandError> {
    let metadata = platform::probe_video(video)?;
    let total = metadata.duration_sec;
    let first = evaluate_clip(&metadata, 0.0, total.clamp(0.5, 2.5), (total * 0.75).min(1.875), &ExportChoices::default());
    let mut start = first.recommended_start_sec;
    let mut length = first.recommended_duration_sec;
    let mut cover = first.recommended_keyframe_sec;
    if options.best {
        if let Some(found) = best_moment(&platform::scan_frames(video)?, total) {
            (start, length, cover) = (found.start_sec, found.duration_sec, found.keyframe_sec);
        }
    }
    let share = if length > 0.0 { (cover - start) / length } else { 0.75 };
    let moved = options.start.is_some() || options.length.is_some();
    start = options.start.unwrap_or(start).min((total - 0.5).max(0.0));
    length = options.length.unwrap_or(length).clamp(0.5, 3.5).min((total - start).max(0.5));
    cover = options.cover.unwrap_or(if moved { start + share * length } else { cover }).clamp(start, start + length);

    let small = livephoto_core::enlarged_size(metadata.width, metadata.height).is_some();
    let edited = !options.keep_original && (small || options.playback != Playback::Forward);
    let readiness = evaluate_clip(&metadata, start, length, cover, &ExportChoices::default());
    let fits = metadata.is_passthrough_compatible
        && !readiness.checks.iter().any(|check| ["resize", "autofix", "lighter"].contains(&check.id.as_str()));
    // Copied unless leaving out repeated frames makes it move more evenly, as in the app.
    let stutters = || {
        platform::analyze_clip_motion(video, start, length).is_ok_and(|motion| {
            motion.status != CheckStatus::Pass && motion.smoothed.is_some_and(|smooth| smooth.status != motion.status)
        })
    };
    Ok(ConversionRequest {
        video_path: video.to_string(),
        start_sec: start,
        duration_sec: length,
        keyframe_sec: cover,
        lossless_passthrough: options.keep_original || (fits && !stutters()),
        output_dir: None,
        edit: edited.then_some(ClipEdit {
            settle: if small { SMOOTH_STRENGTH } else { 0.0 },
            playback: options.playback,
            ..ClipEdit::UNCHANGED
        }),
        mute: options.mute,
        keep_info: !options.no_info,
    })
}

fn convert(video: &str, options: &Options, paths: &AppPaths) -> Result<Value, CommandError> {
    let video = std::path::absolute(video).map_err(CommandError::storage)?.to_string_lossy().into_owned();
    let request = request_for(&video, options)?;
    let made = export_clip(request, options.out.clone(), FolderName::default(), paths)?.history_record;
    Ok(json!({
        "video": video,
        "live_photo": made.pvt_path,
        "image": made.image_path,
        "movie": made.video_path,
        "mode": made.mode,
        "duration_sec": made.duration_sec,
        "width": made.width,
        "height": made.height,
        "fps": made.fps,
        "wallpaper_ready": made.wallpaper_ready,
        "wallpaper_score": made.wallpaper_score,
    }))
}

fn check(live_photo: &str) -> Result<Value, CommandError> {
    let report = audit(live_photo)?;
    let problems: Vec<_> = report.flags.iter().filter(|flag| flag.status != CheckStatus::Pass).map(|flag| &flag.id).collect();
    Ok(json!({
        "live_photo": live_photo,
        "can_enable_settling": report.can_enable_settling,
        "score": report.score,
        "problems": problems,
    }))
}

/// Runs one command and returns the exit code.
pub fn run(arguments: Vec<String>) -> i32 {
    let command = arguments.first().map_or("", String::as_str);
    if matches!(command, "" | "help" | "--help" | "-h") {
        println!("{USAGE}");
        return 0;
    }
    if matches!(command, "--version" | "-V") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    if !matches!(command, "convert" | "check") {
        eprintln!("unknown command {command}\n\n{USAGE}");
        return 2;
    }
    let options = match parse(&arguments[1..]) {
        Ok(options) => options,
        Err(problem) => {
            eprintln!("{problem}\n\n{USAGE}");
            return 2;
        }
    };
    let mut paths = match AppPaths::resolve() {
        Ok(paths) => paths,
        Err(problem) => {
            eprintln!("{problem}");
            return 1;
        }
    };
    // The app empties its own staging folder whenever it starts.
    let own = std::env::temp_dir().join(format!("livephoto-{}", uuid::Uuid::new_v4()));
    paths.staging_root = own.clone();
    let mut code = 0;
    for file in &options.files {
        let result = if command == "convert" { convert(file, &options, &paths) } else { check(file) };
        match result {
            Ok(line) => println!("{line}"),
            Err(problem) => {
                eprintln!("{}", json!({ "file": file, "error": problem }));
                code = 1;
            }
        }
    }
    let _ = std::fs::remove_dir_all(own);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn options_are_read_and_mistakes_are_named() {
        let read = parse(&arguments("a.mov --start 1.5 --bounce b.mov --mute --out /tmp")).unwrap();
        assert_eq!(read.files, ["a.mov", "b.mov"]);
        assert_eq!((read.start, read.playback, read.mute, read.out.as_deref()), (Some(1.5), Playback::Boomerang, true, Some("/tmp")));
        for wrong in ["--start", "a.mov --start x", "a.mov --length -1", "a.mov --loud", "--mute", "a.mov --keep-original --reverse"] {
            assert!(parse(&arguments(wrong)).is_err(), "{wrong}");
        }
    }

    #[test]
    fn blackbox_a_video_becomes_a_checked_live_photo() {
        let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
            eprintln!("Skipping blackbox_command_line (LP_BLACKBOX_VIDEO not set)");
            return;
        };
        let out = std::env::temp_dir().join(format!("lp-cli-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&out).unwrap();
        let mut paths = AppPaths::resolve().unwrap();
        paths.staging_root = out.join("staging");
        let options = Options { out: Some(out.to_string_lossy().into_owned()), start: Some(0.5), length: Some(2.0), ..Default::default() };
        let made = convert(&clip, &options, &paths).unwrap();
        assert!((made["duration_sec"].as_f64().unwrap() - 2.0).abs() < 0.05, "{made}");
        assert!(made["movie"].as_str().unwrap().starts_with(out.to_str().unwrap()), "{made}");
        let checked = check(made["live_photo"].as_str().unwrap()).unwrap();
        assert_eq!(checked["can_enable_settling"], true, "{checked}");
        assert!(convert("/nowhere.mov", &options, &paths).is_err());
        let _ = std::fs::remove_dir_all(&out);
    }
}
