mod cli;
mod commands;
mod error;
mod live_tools;
mod p2p;
mod platform;
mod state;
mod transfer;
mod updates;

use state::AppState;
use tauri::{Emitter, Manager};

pub use cli::run as run_command_line;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = AppState::init().expect("failed to initialize LivePhoto Studio state");

    tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::pick_video_file,
            commands::pick_video_files,
            commands::pick_video_folder,
            commands::list_videos,
            commands::pick_live_photo_file,
            commands::pick_android_motion_photo,
            live_tools::export_from_live_photo,
            live_tools::pick_cover_picture,
            live_tools::replace_live_photo_cover,
            commands::probe_video,
            commands::evaluate_wallpaper,
            commands::analyze_clip_motion,
            commands::find_best_moment,
            commands::get_audio_waveform,
            commands::take_opened_files,
            updates::check_for_update,
            updates::open_download_page,
            updates::set_check_updates,
            commands::preview_playback,
            commands::audit_live_photo,
            commands::extract_frame_preview,
            commands::convert_video,
            commands::import_to_photos,
            commands::airdrop_live_photo,
            commands::send_via_bluetooth,
            commands::get_platform_info,
            commands::start_phone_transfer,
            commands::stop_phone_transfer,
            commands::get_phone_transfer_status,
            p2p::start_p2p_send,
            p2p::start_p2p_receive,
            p2p::answer_p2p,
            p2p::stop_p2p,
            p2p::get_p2p_status,
            p2p::take_p2p_files,
            p2p::list_p2p_devices,
            p2p::forget_p2p_device,
            p2p::set_p2p_accepts_all,
            p2p::open_p2p_inbox,
            p2p::answer_p2p_inbox,
            p2p::stop_p2p_inbox,
            commands::start_phone_upload,
            commands::stop_phone_upload,
            commands::get_phone_upload_status,
            commands::copy_to_icloud_photos,
            commands::push_to_android,
            commands::start_android_file_transfer,
            commands::push_android_file,
            commands::export_android_motion_photo,
            commands::convert_live_photo_to_android,
            commands::convert_android_motion_photo_to_ios,
            commands::reveal_in_finder,
            commands::open_photos_app,
            commands::open_image_capture_app,
            commands::check_permissions,
            commands::request_photos_permission,
            commands::open_privacy_settings,
            commands::list_connected_iphones,
            commands::list_iphone_videos,
            commands::pull_iphone_video,
            commands::get_history,
            commands::delete_history_record,
            commands::get_history_thumbnail,
            commands::get_settings,
            commands::pick_export_dir,
            commands::reset_export_dir,
            commands::set_folder_name,
            commands::get_cache_summary,
            commands::clear_cache,
        ])
        .setup(|app| {
            // Windows hands over a file as an argument.
            add_opened(app.handle(), std::env::args().skip(1).filter(|path| std::path::Path::new(path).exists()).collect());
            platform::offer_finder_service();
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running LivePhoto Studio")
        .run(|_app, _event| {
            // "Open With", the Finder service, or a file dropped on the Dock icon
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                let paths = urls.iter().filter_map(|url| url.to_file_path().ok());
                add_opened(_app, paths.map(|path| path.to_string_lossy().into_owned()).collect());
            }
        });
}

/// Keeps the files until the page asks, because it may still be loading.
fn add_opened(app: &tauri::AppHandle, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    if let Ok(mut opened) = app.state::<AppState>().opened.lock() {
        opened.extend(paths);
    }
    let _ = app.emit("opened-files", ());
}
