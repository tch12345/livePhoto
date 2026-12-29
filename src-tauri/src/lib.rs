mod commands;
mod error;
mod live_tools;
mod platform;
mod state;
mod transfer;

use state::AppState;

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
        .run(tauri::generate_context!())
        .expect("error while running LivePhoto Studio");
}
