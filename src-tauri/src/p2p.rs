//! Sending to and receiving from a device on any network, for the page. The transfer itself is in `livephoto-p2p`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use livephoto_core::HistoryRecord;
use livephoto_p2p::{start_receive, start_send, Event, Kind, Offer, Problem, Relay, Session, Timing};
use serde::Serialize;
use tauri::State;

use crate::error::CommandError;
use crate::live_tools::{save_received_pair, Destination};
use crate::state::AppState;
use crate::transfer::write_android_motion_photo;

/// Best first. An Android photo becomes a Live Photo after it arrived.
const ACCEPTS: [Kind; 3] = [Kind::LivePhoto, Kind::MotionPhoto, Kind::Video];
const DEVICE_NAME: &str = if cfg!(target_os = "macos") { "Mac" } else { "Windows PC" };

/// The transfer at work and the last thing it reported. The page asks for it regularly.
pub struct P2pTransfer {
    session: Session,
    last: Arc<Mutex<Option<Event>>>,
}

impl Drop for P2pTransfer {
    fn drop(&mut self) {
        self.session.cancel();
    }
}

fn problem(problem: Problem) -> CommandError {
    CommandError::new(&format!("p2p_{}", problem.code()), problem)
}

/// Keeps the last event, and calls `at_end` when there is nothing more to come.
fn keep_last(at_end: impl Fn() + Send + Sync + 'static) -> (Arc<Mutex<Option<Event>>>, impl Fn(Event) + Send + Sync) {
    let last = Arc::new(Mutex::new(None));
    let seen = last.clone();
    let keep = move |event: Event| {
        if matches!(event, Event::Completed { .. } | Event::Failed { .. } | Event::Cancelled) {
            at_end();
        }
        if let Ok(mut last) = seen.lock() {
            *last = Some(event);
        }
    };
    (last, keep)
}

fn stem(name: &str) -> String {
    let stem = Path::new(name).file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    // The name can come from another device, and Windows allows less than macOS.
    let clean: String = stem.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() { "LivePhoto".into() } else { clean.into() }
}

/// Offers a Live Photo to iPhones and computers, and the same as a Motion Photo to Android. With `motion_jpg_path` it
/// offers only that finished Motion Photo.
#[tauri::command]
pub async fn start_p2p_send(
    image_path: Option<String>,
    video_path: Option<String>,
    motion_jpg_path: Option<String>,
    keyframe_offset_sec: Option<f64>,
    title: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), CommandError> {
    let (slot, paths) = (state.p2p.clone(), state.paths.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let staging = paths.create_staging_dir()?;
        let made = staging.join("android.jpg");
        let offers = match (motion_jpg_path, image_path, video_path) {
            (Some(motion), ..) => Ok(vec![Offer { kind: Kind::MotionPhoto, files: vec![motion.into()] }]),
            (None, Some(image), Some(video)) => {
                let (image, video) = (PathBuf::from(image), PathBuf::from(video));
                write_android_motion_photo(&image, &video, keyframe_offset_sec.unwrap_or(-1.0), &made).map(|()| {
                    vec![
                        Offer { kind: Kind::LivePhoto, files: vec![image, video] },
                        Offer { kind: Kind::MotionPhoto, files: vec![made] },
                    ]
                })
            }
            _ => Err(problem(Problem::Unreadable)),
        };
        let folder = staging.clone();
        let (last, keep) = keep_last(move || drop(fs::remove_dir_all(&folder)));
        let started = offers.and_then(|offers| {
            start_send(offers, stem(&title.unwrap_or_default()), Relay::Standard, Timing::default(), keep).map_err(problem)
        });
        if started.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        *slot.lock().map_err(CommandError::internal)? = Some(P2pTransfer { session: started?, last });
        Ok(())
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub fn start_p2p_receive(code: String, state: State<'_, AppState>) -> Result<(), CommandError> {
    let (last, keep) = keep_last(|| {});
    let folder = state.paths.imports_dir();
    let session = start_receive(&code, folder, DEVICE_NAME.into(), ACCEPTS.to_vec(), Relay::Standard, keep).map_err(problem)?;
    *state.p2p.lock().map_err(CommandError::internal)? = Some(P2pTransfer { session, last });
    Ok(())
}

/// The answer to the question whether both screens show the same digits.
#[tauri::command]
pub fn answer_p2p(allow: bool, state: State<'_, AppState>) -> Result<(), CommandError> {
    if let Some(transfer) = state.p2p.lock().map_err(CommandError::internal)?.as_ref() {
        transfer.session.answer(allow);
    }
    Ok(())
}

#[tauri::command]
pub fn stop_p2p(state: State<'_, AppState>) -> Result<(), CommandError> {
    *state.p2p.lock().map_err(CommandError::internal)? = None;
    Ok(())
}

#[tauri::command]
pub fn get_p2p_status(state: State<'_, AppState>) -> Result<Option<Event>, CommandError> {
    let slot = state.p2p.lock().map_err(CommandError::internal)?;
    let Some(transfer) = slot.as_ref() else { return Ok(None) };
    let last = transfer.last.lock().map_err(CommandError::internal)?.clone();
    Ok(last)
}

#[derive(Debug, Serialize)]
pub struct P2pArrival {
    pub kind: Kind,
    pub name: String,
    /// A Live Photo, already in the export folder and the history.
    pub history_record: Option<HistoryRecord>,
    /// A Motion Photo or video, still in the cache.
    pub path: Option<String>,
}

/// Puts what has arrived where the user finds it. The paths come from the transfer, never from the page.
#[tauri::command]
pub async fn take_p2p_files(state: State<'_, AppState>) -> Result<P2pArrival, CommandError> {
    // First, so that a missing export folder does not lose what has arrived.
    let to = Destination::of(&state)?;
    let done = state.p2p.lock().map_err(CommandError::internal)?.take();
    let last = match &done {
        Some(transfer) => transfer.last.lock().map_err(CommandError::internal)?.clone(),
        None => None,
    };
    let Some(Event::Completed { kind, title, files }) = last else {
        return Err(problem(Problem::Interrupted));
    };
    let (cache_use, history) = (state.cache_use.clone(), state.history.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let name = stem(&format!("{title}.x"));
        match (kind, &files[..]) {
            (Kind::LivePhoto, [photo, movie]) => {
                let record = save_received_pair(photo, movie, &name, &to)?;
                history.lock().map_err(CommandError::internal)?.append(record.clone())?;
                if let Some(folder) = photo.parent() {
                    let _ = fs::remove_dir_all(folder);
                }
                Ok(P2pArrival { kind, name, history_record: Some(record), path: None })
            }
            (Kind::MotionPhoto | Kind::Video, [file]) => {
                let named = file.with_file_name(format!("{name}.{}", file.extension().unwrap_or_default().to_string_lossy()));
                fs::rename(file, &named).map_err(CommandError::storage)?;
                Ok(P2pArrival { kind, name, history_record: None, path: Some(named.to_string_lossy().into_owned()) })
            }
            _ => Err(problem(Problem::Damaged)),
        }
    })
    .await
    .map_err(CommandError::internal)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_other_devices_make_safe_file_names() {
        assert_eq!(stem("Sunset.HEIC"), "Sunset");
        assert_eq!(stem("a:b*c.mov"), "a_b_c");
        assert_eq!(stem("..\\..\\evil.x"), "_.._evil");
        assert_eq!(stem("../../evil.x"), "evil");
        assert_eq!(stem(""), "LivePhoto");
        assert_eq!(stem("....x"), "LivePhoto");
        assert_eq!(stem("日落.mov"), "日落");
    }

    #[test]
    fn the_page_gets_a_state_and_codes() {
        let state = |event: Event| serde_json::to_value(event).unwrap();
        assert_eq!(state(Event::Failed { code: Problem::NoAnswer }), serde_json::json!({"state": "failed", "code": "no_answer"}));
        assert_eq!(state(Event::Cancelled)["state"], "cancelled");
        assert_eq!(state(Event::WaitingForSender { digits: "1".into() })["state"], "waiting_for_sender");
    }
}
