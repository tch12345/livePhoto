//! `spec/wallpaper-rules.json` is shared by all apps. This checks the Rust side against it.
use livephoto_core::{evaluate_wallpaper_readiness, lock_screen_fps, lock_screen_size, wallpaper, CheckStatus, VideoMetadata};
use serde_json::{json, Value};

#[test]
fn rust_follows_the_shared_rules() {
    let spec: Value = serde_json::from_str(include_str!("../../../spec/wallpaper-rules.json")).unwrap();
    let limit = |name: &str| spec["limits"][name].as_f64().unwrap();
    assert_eq!(f64::from(wallpaper::lock_screen_max_side(1080, 1920)), limit("tall_max_side"));
    assert_eq!(f64::from(wallpaper::lock_screen_max_side(1920, 1080)), limit("other_max_side"));
    assert_eq!(lock_screen_fps(limit("min_fps")), None);
    assert_eq!(lock_screen_fps(limit("min_fps") - 0.01), Some(limit("low_fps_becomes")));
    assert_eq!(lock_screen_fps(1000.0), Some(limit("max_fps")));

    assert_eq!(wallpaper::LOCK_SCREEN_MAX_BIT_RATE, limit("max_mbps") * 1e6);
    assert_eq!(wallpaper::LOCK_SCREEN_ENCODED_BIT_RATE, limit("encoded_mbps") * 1e6);

    let cases = spec["cases"].as_array().unwrap();
    assert!(cases.len() >= 18);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let number = |key: &str| case[key].as_f64().unwrap();
        let (width, height) = (number("width") as u32, number("height") as u32);
        let meta = VideoMetadata {
            path: String::new(),
            file_name: String::new(),
            // Of the 10 seconds below.
            file_size_bytes: (case["mbps"].as_f64().unwrap_or(0.0) * 1e6 / 8.0 * 10.0) as u64,
            duration_sec: 10.0,
            width,
            height,
            fps: number("fps"),
            codec: "hevc".into(),
            is_passthrough_compatible: true,
            is_hdr: false,
            rotation_degrees: 0,
            has_audio: true,
        };
        let report = evaluate_wallpaper_readiness(&meta, 0.0, number("duration_sec"), number("keyframe_sec"));
        let not_passed: serde_json::Map<String, Value> = report
            .checks
            .iter()
            .filter(|check| check.status != CheckStatus::Pass && check.id != "aspect")
            .map(|check| (check.id.clone(), json!(check.status)))
            .collect();
        assert_eq!(Value::Object(not_passed), case["not_passed"], "{name}");
        assert_eq!((json!(report.score), json!(report.ready)), (case["score"].clone(), case["ready"].clone()), "{name}");
        assert_eq!(json!(lock_screen_size(width, height)), case["resized"], "{name}");
        assert_eq!(lock_screen_fps(meta.fps), case["adjusted_fps"].as_f64(), "{name}");
    }
}
