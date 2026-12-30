//! Alone in its file, because it measures the memory of its whole process.
#![cfg(target_os = "macos")]

use livephoto_core::ClipEdit;
use macos_bridge::render_wallpaper_edit;

unsafe extern "C" {
    fn proc_pid_rusage(pid: i32, flavor: i32, info: *mut u64) -> i32;
}

/// The most memory this process ever used, in MB.
fn peak_mb() -> u64 {
    const RUSAGE_INFO_V4: i32 = 4;
    const LIFETIME_MAX_PHYS_FOOTPRINT: usize = 30;
    let mut info = [0u64; 64];
    // SAFETY: `rusage_info_v4` has 37 fields of 8 bytes, so it fits into `info`.
    assert_eq!(unsafe { proc_pid_rusage(std::process::id() as i32, RUSAGE_INFO_V4, info.as_mut_ptr()) }, 0);
    info[LIFETIME_MAX_PHYS_FOOTPRINT] / 1_000_000
}

/// Three 4K HDR videos needed more than 2 GB, and the iPhone app, which renders the same way, closed by itself.
#[test]
fn blackbox_a_collage_of_hdr_videos_needs_little_memory() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_HDR_VIDEO") else {
        eprintln!("Skipping blackbox_hdr_memory (LP_BLACKBOX_HDR_VIDEO not set)");
        return;
    };
    let movie = std::env::temp_dir().join(format!("lp-hdr-memory-{}.mov", std::process::id()));
    let mut edit = ClipEdit { collage_videos: vec![clip.clone(), clip.clone()], ..ClipEdit::UNCHANGED };
    // Zoomed in, so that the videos are read at their full size.
    edit.collage_panels = vec![livephoto_core::PanelFraming { zoom: 3.0, ..Default::default() }; 3];
    render_wallpaper_edit(&clip, &movie.to_string_lossy(), 0.0, 1.5, 1.0, &edit, ClipEdit::CANVAS, &[]).unwrap();
    let _ = std::fs::remove_file(&movie);
    let peak = peak_mb();
    println!("peak {peak} MB");
    assert!((20..500).contains(&peak), "{peak} MB");
}
