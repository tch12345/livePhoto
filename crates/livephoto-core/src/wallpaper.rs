use crate::models::{CheckStatus, VideoMetadata, WallpaperCheckItem, WallpaperReadiness};

/// Evaluates iOS 17+ Lock Screen Live Wallpaper compatibility for a video clip window.
pub fn evaluate_wallpaper_readiness(
    meta: &VideoMetadata,
    start_sec: f64,
    duration_sec: f64,
    keyframe_sec: f64,
) -> WallpaperReadiness {
    let mut checks = Vec::with_capacity(4);
    let mut score: u8 = 100;

    // 1. Duration sweet spot: iOS Lock Screen Live Wallpaper works best at 1.5s - 3.0s
    let dur_check = if (1.5..=3.0).contains(&duration_sec) {
        WallpaperCheckItem {
            id: "duration".into(),
            label: "时长区间".into(),
            detail: format!("{:.2}s（处于 iOS 锁屏壁纸最佳区间 1.5s–3.0s）", duration_sec),
            status: CheckStatus::Pass,
        }
    } else if (1.0..=3.5).contains(&duration_sec) {
        score = score.saturating_sub(15);
        WallpaperCheckItem {
            id: "duration".into(),
            label: "时长区间".into(),
            detail: format!("{:.2}s（建议调整至 1.5s–3.0s 以获得最高锁屏识别率）", duration_sec),
            status: CheckStatus::Warn,
        }
    } else {
        score = score.saturating_sub(40);
        WallpaperCheckItem {
            id: "duration".into(),
            label: "时长区间".into(),
            detail: format!("{:.2}s（超出推荐范围，iOS 锁屏可能拒绝开启动态效果）", duration_sec),
            status: CheckStatus::Fail,
        }
    };
    checks.push(dur_check);

    // 2. Lossless passthrough codec compatibility
    let codec_check = if meta.is_passthrough_compatible {
        WallpaperCheckItem {
            id: "codec".into(),
            label: "无损透传编码".into(),
            detail: format!("{}（支持 0 丢帧原流透传，100% 原始画质）", meta.codec.to_uppercase()),
            status: CheckStatus::Pass,
        }
    } else {
        score = score.saturating_sub(10);
        WallpaperCheckItem {
            id: "codec".into(),
            label: "编码转换".into(),
            detail: format!("{}（将自动高码率 HEVC 转码以确保 iPhone 识别）", meta.codec.to_uppercase()),
            status: CheckStatus::Warn,
        }
    };
    checks.push(codec_check);

    // 3. Frame rate & motion continuity
    let fps_check = if meta.fps >= 24.0 {
        WallpaperCheckItem {
            id: "fps".into(),
            label: "帧率连续性".into(),
            detail: format!("{:.1} fps（满足锁屏光流连续性要求）", meta.fps),
            status: CheckStatus::Pass,
        }
    } else {
        score = score.saturating_sub(25);
        WallpaperCheckItem {
            id: "fps".into(),
            label: "帧率连续性".into(),
            detail: format!("{:.1} fps（低于 24fps，锁屏动态可能不够顺滑）", meta.fps),
            status: CheckStatus::Warn,
        }
    };
    checks.push(fps_check);

    // 4. Keyframe placement inside selected clip
    let rel_kf = keyframe_sec - start_sec;
    let kf_check = if rel_kf >= 0.0 && rel_kf <= duration_sec {
        WallpaperCheckItem {
            id: "keyframe".into(),
            label: "封面关键帧对齐".into(),
            detail: format!("位于片段第 {:.2}s（将精准抽取同帧 HEIC 并写入 still-image-time）", rel_kf),
            status: CheckStatus::Pass,
        }
    } else {
        score = score.saturating_sub(35);
        WallpaperCheckItem {
            id: "keyframe".into(),
            label: "封面关键帧对齐".into(),
            detail: "封面时间点超出当前截取区间，请重新选择".into(),
            status: CheckStatus::Fail,
        }
    };
    checks.push(kf_check);

    let has_fail = checks.iter().any(|c| c.status == CheckStatus::Fail);
    let ready = !has_fail && score >= 70;

    let recommended_duration_sec = meta.duration_sec.clamp(0.5, 2.5);
    let recommended_start_sec = 0.0;
    // iOS Lock Screen plays motion leading into the still photo; ~75% is a great default landing frame.
    let recommended_keyframe_sec = (recommended_start_sec + recommended_duration_sec * 0.75)
        .min(meta.duration_sec.max(0.0));

    let summary = if ready && score >= 95 {
        "完全符合 iPhone 锁屏实况壁纸规范 · 0 丢帧 100% 原画质".into()
    } else if ready {
        "符合锁屏壁纸基本规范，可导出为实况照片".into()
    } else {
        "建议先将片段时长调整至 1.5s–3.0s 之间以确保锁屏动态可用".into()
    };

    WallpaperReadiness {
        ready,
        score,
        summary,
        recommended_start_sec,
        recommended_duration_sec,
        recommended_keyframe_sec,
        checks,
    }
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
}
