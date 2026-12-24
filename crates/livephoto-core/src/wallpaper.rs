use crate::models::{CheckStatus, ClipEdit, VideoMetadata, WallpaperCheckItem, WallpaperReadiness};

/// The UI words each check from its id and status (`check.*` in ui/i18n/locales).
/// Evaluates iOS 17+ Lock Screen Live Wallpaper compatibility for a video clip window.
pub fn evaluate_wallpaper_readiness(
    meta: &VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
) -> WallpaperReadiness {
    let mut checks = Vec::with_capacity(5);
    let mut score: u8 = 100;

    // 1. Duration sweet spot: iOS Lock Screen Live Wallpaper works best at 1.5s - 3.0s
    let dur_check = if (1.5..=3.0).contains(&duration_sec) {
        WallpaperCheckItem {
            id: "duration".into(),
            status: CheckStatus::Pass,
        }
    } else if (1.0..=3.5).contains(&duration_sec) {
        score = score.saturating_sub(15);
        WallpaperCheckItem {
            id: "duration".into(),
            status: CheckStatus::Warn,
        }
    } else {
        score = score.saturating_sub(40);
        WallpaperCheckItem {
            id: "duration".into(),
            status: CheckStatus::Fail,
        }
    };
    checks.push(dur_check);

    // 2. Lossless passthrough codec compatibility
    let codec_check = if meta.is_passthrough_compatible {
        WallpaperCheckItem {
            id: "codec".into(),
            status: CheckStatus::Pass,
        }
    } else {
        score = score.saturating_sub(10);
        WallpaperCheckItem {
            id: "codec".into(),
            status: CheckStatus::Warn,
        }
    };
    checks.push(codec_check);

    // 3. Frame rate & motion continuity
    let fps_check = if meta.fps >= 24.0 {
        WallpaperCheckItem {
            id: "fps".into(),
            status: CheckStatus::Pass,
        }
    } else {
        score = score.saturating_sub(25);
        WallpaperCheckItem {
            id: "fps".into(),
            status: CheckStatus::Warn,
        }
    };
    checks.push(fps_check);

    // 4. Keyframe placement inside selected clip
    let rel_kf = keyframe_sec - start_sec;
    let kf_check = if rel_kf >= 0.0 && rel_kf <= duration_sec {
        WallpaperCheckItem {
            id: "keyframe".into(),
            status: CheckStatus::Pass,
        }
    } else {
        score = score.saturating_sub(35);
        WallpaperCheckItem {
            id: "keyframe".into(),
            status: CheckStatus::Fail,
        }
    };
    checks.push(kf_check);

    // 5. The Lock Screen is portrait, so a landscape clip loses most of its width.
    let is_portrait = meta.height >= meta.width;
    if !is_portrait {
        score = score.saturating_sub(10);
    }
    checks.push(WallpaperCheckItem {
        id: "aspect".into(),
        status: if is_portrait { CheckStatus::Pass } else { CheckStatus::Warn },
    });

    let has_fail = checks.iter().any(|c| c.status == CheckStatus::Fail);
    let ready = !has_fail && score >= 70;

    let recommended_duration_sec = meta.duration_sec.clamp(0.5, 2.5);
    let recommended_start_sec = 0.0;
    // iOS Lock Screen plays motion leading into the still photo; ~75% is a great default landing frame.
    let recommended_keyframe_sec = (recommended_start_sec + recommended_duration_sec * 0.75)
        .min(meta.duration_sec.max(0.0));

    WallpaperReadiness {
        ready,
        score,
        recommended_start_sec,
        recommended_duration_sec,
        recommended_keyframe_sec,
        output_width: meta.width,
        output_height: meta.height,
        checks,
    }
}

/// Same checks for a clip the user has framed or settled: it is exported phone-shaped, encoded once.
pub fn evaluate_edited_readiness(
    meta: &VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
) -> WallpaperReadiness {
    let (width, height) = ClipEdit::CANVAS;
    let exported = VideoMetadata { width, height, is_passthrough_compatible: true, ..meta.clone() };
    let mut report = evaluate_wallpaper_readiness(&exported, start_sec, duration_sec, keyframe_sec);
    for check in report.checks.iter_mut().filter(|check| check.id == "codec") {
        check.id = "edit".into();
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideal_hevc_clip_is_wallpaper_ready() {
        let meta = VideoMetadata {
            path: "/tmp/demo.mov".into(),
            file_name: "demo.mov".into(),
            file_size_bytes: 4_000_000,
            duration_sec: 5.0,
            width: 1179,
            height: 2556,
            fps: 60.0,
            codec: "hevc".into(),
            is_passthrough_compatible: true,
            is_hdr: true,
            rotation_degrees: 0,
            has_audio: true,
        };
        let report = evaluate_wallpaper_readiness(&meta, 0.5, 2.5, 2.2);
        assert!(report.ready);
        assert_eq!(report.score, 100);
    }

    #[test]
    fn overly_long_clip_warns_or_fails() {
        let meta = VideoMetadata {
            path: "/tmp/long.mp4".into(),
            file_name: "long.mp4".into(),
            file_size_bytes: 10_000_000,
            duration_sec: 12.0,
            width: 1080,
            height: 1920,
            fps: 30.0,
            codec: "h264".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: true,
        };
        let report = evaluate_wallpaper_readiness(&meta, 0.0, 8.0, 4.0);
        assert!(!report.ready);
    }

    #[test]
    fn landscape_clip_is_warned_about_but_still_usable() {
        let meta = VideoMetadata {
            path: "/tmp/wide.mp4".into(),
            file_name: "wide.mp4".into(),
            file_size_bytes: 2_700_000,
            duration_sec: 5.7,
            width: 1920,
            height: 1080,
            fps: 30.0,
            codec: "h264".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: true,
        };
        let report = evaluate_wallpaper_readiness(&meta, 0.0, 2.5, 1.8);
        let aspect = report.checks.iter().find(|c| c.id == "aspect").unwrap();
        assert_eq!(aspect.status, CheckStatus::Warn);
        assert!(report.ready);
        assert_eq!(report.score, 90);

        // Once framed for the phone nothing is cropped, and the report must not promise passthrough.
        let edited = evaluate_edited_readiness(&meta, 0.0, 2.5, 1.8);
        assert_eq!((edited.score, edited.output_width, edited.output_height), (100, 884, 1920));
        assert!(edited.checks.iter().any(|c| c.id == "edit"));
        assert!(!edited.checks.iter().any(|c| c.id == "codec"));
    }

    #[test]
    fn broken_edit_values_fall_back_to_safe_ones() {
        let edit = ClipEdit {
            zoom: f64::NAN,
            offset_x: f64::INFINITY,
            offset_y: -90.0,
            blurred_background: true,
            settle: 5.0,
        }
        .sanitized();
        assert_eq!((edit.zoom, edit.offset_x, edit.offset_y, edit.settle), (1.0, 0.0, -4.0, 0.8));
    }
}
