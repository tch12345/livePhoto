//! Alone in its file, because it measures the memory of its whole process and of the helpers that decode for it.
#![cfg(target_os = "macos")]

use livephoto_core::ClipEdit;
use macos_bridge::render_wallpaper_edit;
use std::collections::HashMap;

unsafe extern "C" {
    fn proc_pid_rusage(pid: i32, flavor: i32, info: *mut u64) -> i32;
}

/// The most memory a process ever used, in MB. None when it has ended.
fn peak_mb(pid: u32) -> Option<u64> {
    const RUSAGE_INFO_V4: i32 = 4;
    const LIFETIME_MAX_PHYS_FOOTPRINT: usize = 30;
    let mut info = [0u64; 64];
    // SAFETY: `rusage_info_v4` has 37 fields of 8 bytes, so it fits into `info`.
    let status = unsafe { proc_pid_rusage(pid as i32, RUSAGE_INFO_V4, info.as_mut_ptr()) };
    (status == 0).then(|| info[LIFETIME_MAX_PHYS_FOOTPRINT] / 1_000_000)
}

/// macOS decodes and encodes videos in processes of its own. Their memory is not counted as ours.
fn helpers() -> Vec<u32> {
    let list = std::process::Command::new("/usr/bin/pgrep").args(["-f", "VT(De|En)coderXPCService"]).output().unwrap();
    String::from_utf8_lossy(&list.stdout).lines().filter_map(|pid| pid.trim().parse().ok()).collect()
}

/// Three 4K HDR videos needed more than 2 GB, and the iPhone app, which renders the same way, closed by itself.
/// Later the app looked small, but only because its pictures lay in the decoder's process.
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

    let others = helpers();
    let output = movie.to_string_lossy().into_owned();
    let work = std::thread::spawn(move || {
        render_wallpaper_edit(&clip, &output, 0.0, 1.5, 1.0, &edit, ClipEdit::CANVAS, &[]).map(|_| ())
    });
    // A helper can end before the export does, so its peak is noted all the time.
    let mut seen = HashMap::new();
    while !work.is_finished() {
        for pid in helpers().into_iter().filter(|pid| !others.contains(pid)) {
            if let Some(peak) = peak_mb(pid) {
                seen.insert(pid, peak);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    work.join().unwrap().unwrap();
    let _ = std::fs::remove_file(&movie);
    let (own, helping) = (peak_mb(std::process::id()).unwrap(), seen.values().sum::<u64>());
    println!("peak {own} MB, helpers {helping} MB");
    let peak = own + helping;
    assert!((20..500).contains(&peak), "{peak} MB");
}
