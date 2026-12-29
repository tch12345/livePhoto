//! Alone in its file, because it counts the open files of its whole process.
#![cfg(target_os = "macos")]

use livephoto_core::ClipEdit;
use macos_bridge::render_wallpaper_edit;

/// Pictures and videos used to stay open until the thread ended, and a list of 31 videos stopped for ever.
#[test]
fn blackbox_a_finished_conversion_leaves_nothing_open() {
    let Ok(clip) = std::env::var("LP_BLACKBOX_VIDEO") else {
        eprintln!("Skipping blackbox_memory (LP_BLACKBOX_VIDEO not set)");
        return;
    };
    let movie = std::env::temp_dir().join(format!("lp-memory-{}.mov", std::process::id()));
    let open_files = || std::fs::read_dir("/dev/fd").unwrap().count();
    let convert = || {
        let _ = std::fs::remove_file(&movie);
        render_wallpaper_edit(&clip, &movie.to_string_lossy(), 0.0, 1.0, 0.5, &ClipEdit::UNCHANGED, (270, 480), &[]).unwrap();
        // Readers close their files a moment later on another thread.
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    // The first ones open what the system keeps for good.
    (0..2).for_each(|_| convert());
    let before = open_files();
    (0..8).for_each(|_| convert());
    let after = open_files();
    let _ = std::fs::remove_file(&movie);
    assert!(after <= before + 2, "{before} files were open, then {after}");
}
