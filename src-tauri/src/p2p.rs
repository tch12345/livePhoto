//! Sending to and receiving from a device on any network, for the page. The transfer itself is in `livephoto-p2p`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use livephoto_core::{HistoryRecord, HistoryStore};
use livephoto_p2p::{
    forget_device, remembered_devices, set_accepts_all, start_inbox, start_receive, start_send, Device, Event, Inbox, Item, Kind, Me,
    Offer, Problem, Relay, Session, Timing,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, UserAttentionType};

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

fn devices_file(state: &AppState) -> PathBuf {
    state.paths.app_support_dir.join("devices.json")
}

fn me(state: &AppState) -> Me {
    Me { name: DEVICE_NAME.into(), devices: devices_file(state) }
}

fn problem(problem: Problem) -> CommandError {
    CommandError::new(&format!("p2p_{}", problem.code()), problem)
}

/// Something that has arrived and is not saved yet.
pub struct Arrived {
    kind: Kind,
    title: String,
    files: Vec<PathBuf>,
}

/// From a transfer or from the inbox. The page asks for it with `take_p2p_files`.
pub type Arrivals = Arc<Mutex<Vec<Arrived>>>;

/// Keeps the last event, and calls `at_end` when there is nothing more to come.
fn keep_last(
    arrivals: Arrivals,
    at_end: impl Fn() + Send + Sync + 'static,
) -> (Arc<Mutex<Option<Event>>>, impl Fn(Event) + Send + Sync) {
    let last = Arc::new(Mutex::new(None));
    let seen = last.clone();
    let keep = move |event: Event| {
        let Some(event) = without_files(event, &arrivals) else { return };
        if matches!(event, Event::Completed { .. } | Event::Failed { .. } | Event::Cancelled) {
            at_end();
        }
        if let Ok(mut last) = seen.lock() {
            *last = Some(event);
        }
    };
    (last, keep)
}

/// Puts files that have arrived aside, so the page never sees a path of them. Returns every other event.
fn without_files(event: Event, arrivals: &Arrivals) -> Option<Event> {
    match event {
        Event::Arrived { kind, title, files } => {
            if let Ok(mut arrivals) = arrivals.lock() {
                arrivals.push(Arrived { kind, title, files });
            }
            None
        }
        other => Some(other),
    }
}

/// Lets remembered devices call this computer while the app is open. The page hears of it as `p2p-inbox`,
/// and calls this once it listens, so that no question is lost.
#[tauri::command]
pub fn open_p2p_inbox(app: AppHandle, state: State<'_, AppState>) -> Result<(), CommandError> {
    let mut slot = state.p2p_inbox.lock().map_err(CommandError::internal)?;
    if slot.is_some() {
        return Ok(());
    }
    let (page, arrivals) = (app.clone(), state.p2p_arrivals.clone());
    let tell = move |event: Event| {
        let Some(event) = without_files(event, &arrivals) else { return };
        if matches!(event, Event::Incoming { .. } | Event::WaitingForSender { .. }) {
            // The window can be behind others.
            if let Some(window) = page.get_webview_window("main") {
                let _ = window.request_user_attention(Some(UserAttentionType::Critical));
            }
        }
        let _ = page.emit("p2p-inbox", event);
    };
    let folder = state.paths.imports_dir();
    *slot = Some(start_inbox(folder, me(&state), ACCEPTS.to_vec(), Relay::Standard, Timing::default(), tell).map_err(problem)?);
    Ok(())
}

fn with_inbox(state: &AppState, work: impl FnOnce(&Inbox)) -> Result<(), CommandError> {
    if let Some(inbox) = state.p2p_inbox.lock().map_err(CommandError::internal)?.as_ref() {
        work(inbox);
    }
    Ok(())
}

/// The answer to a remembered device that wants to send. With `always` it is not asked about again.
#[tauri::command]
pub fn answer_p2p_inbox(allow: bool, always: bool, state: State<'_, AppState>) -> Result<(), CommandError> {
    with_inbox(&state, |inbox| inbox.answer(allow, always))
}

#[tauri::command]
pub fn stop_p2p_inbox(state: State<'_, AppState>) -> Result<(), CommandError> {
    with_inbox(&state, Inbox::stop)
}

fn stem(name: &str) -> String {
    // The name can come from another device, and Windows allows less than macOS. The signs go before the name is read as
    // a path: Windows would take "a:" for a drive.
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = name.chars().map(|c| if c.is_control() || r#":*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let clean = Path::new(&clean).file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() { "LivePhoto".into() } else { clean.into() }
}

/// A Live Photo, or with `motion_jpg_path` a finished Motion Photo.
#[derive(Debug, Deserialize)]
pub struct ToSend {
    image_path: Option<String>,
    video_path: Option<String>,
    motion_jpg_path: Option<String>,
    keyframe_offset_sec: Option<f64>,
    title: Option<String>,
}

impl ToSend {
    /// A Live Photo for iPhones and computers, and the same as a Motion Photo at `made` for Android.
    fn item(self, made: PathBuf) -> Result<Item, CommandError> {
        let offers = match (self.motion_jpg_path, self.image_path, self.video_path) {
            (Some(motion), ..) => vec![Offer { kind: Kind::MotionPhoto, files: vec![motion.into()] }],
            (None, Some(image), Some(video)) => {
                let (image, video) = (PathBuf::from(image), PathBuf::from(video));
                write_android_motion_photo(&image, &video, self.keyframe_offset_sec.unwrap_or(-1.0), &made)?;
                vec![
                    Offer { kind: Kind::LivePhoto, files: vec![image, video] },
                    Offer { kind: Kind::MotionPhoto, files: vec![made] },
                ]
            }
            _ => return Err(problem(Problem::Unreadable)),
        };
        Ok(Item { title: stem(&self.title.unwrap_or_default()), offers })
    }
}

/// `device_id` is a remembered device; without it there is a new code.
#[tauri::command]
pub async fn start_p2p_send(
    items: Vec<ToSend>,
    device_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), CommandError> {
    let (slot, paths, me, arrivals) = (state.p2p.clone(), state.paths.clone(), me(&state), state.p2p_arrivals.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let staging = paths.create_staging_dir()?;
        let made = |number: usize| staging.join(format!("android-{number}.jpg"));
        let items = items.into_iter().enumerate().map(|(number, one)| one.item(made(number))).collect::<Result<Vec<_>, _>>();
        let folder = staging.clone();
        let (last, keep) = keep_last(arrivals, move || drop(fs::remove_dir_all(&folder)));
        let started = items.and_then(|items| {
            start_send(items, me, device_id.as_deref(), Relay::Standard, Timing::default(), keep).map_err(problem)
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
    let (last, keep) = keep_last(state.p2p_arrivals.clone(), || {});
    let (folder, me) = (state.paths.imports_dir(), me(&state));
    let session = start_receive(&code, folder, me, ACCEPTS.to_vec(), Relay::Standard, keep).map_err(problem)?;
    *state.p2p.lock().map_err(CommandError::internal)? = Some(P2pTransfer { session, last });
    Ok(())
}

/// The answer to the question whether both screens show the same digits. With `remember` this device is not asked
/// about again.
#[tauri::command]
pub fn answer_p2p(allow: bool, remember: bool, state: State<'_, AppState>) -> Result<(), CommandError> {
    if let Some(transfer) = state.p2p.lock().map_err(CommandError::internal)?.as_ref() {
        transfer.session.answer(allow, remember);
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

#[tauri::command]
pub fn list_p2p_devices(state: State<'_, AppState>) -> Vec<Device> {
    remembered_devices(&devices_file(&state))
}

/// Returns the devices that are left.
#[tauri::command]
pub fn forget_p2p_device(id: String, state: State<'_, AppState>) -> Result<Vec<Device>, CommandError> {
    let file = devices_file(&state);
    forget_device(&file, &id).map_err(problem)?;
    Ok(remembered_devices(&file))
}

/// Whether what this device sends arrives without a question.
#[tauri::command]
pub fn set_p2p_accepts_all(id: String, accepts_all: bool, state: State<'_, AppState>) -> Result<Vec<Device>, CommandError> {
    let file = devices_file(&state);
    set_accepts_all(&file, &id, accepts_all).map_err(problem)?;
    Ok(remembered_devices(&file))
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

#[derive(Serialize)]
pub struct P2pSaved {
    pub saved: Vec<P2pArrival>,
    /// Why the rest could not be saved. It is kept, so it can be tried again.
    pub problem: Option<CommandError>,
}

/// Puts everything that has arrived where the user finds it. The paths come from the transfer, never from the page.
#[tauri::command]
pub async fn take_p2p_files(state: State<'_, AppState>) -> Result<P2pSaved, CommandError> {
    // First, so that a missing export folder does not lose what has arrived.
    let to = Destination::of(&state)?;
    let (arrivals, cache_use, history) = (state.p2p_arrivals.clone(), state.cache_use.clone(), state.history.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let _using_cache = cache_use.read().map_err(CommandError::internal)?;
        let mut done = P2pSaved { saved: vec![], problem: None };
        for one in std::mem::take(&mut *arrivals.lock().map_err(CommandError::internal)?) {
            match save(&one, &to, &history) {
                Ok(arrival) => done.saved.push(arrival),
                Err(problem) => {
                    done.problem = Some(problem);
                    arrivals.lock().map_err(CommandError::internal)?.push(one);
                }
            }
        }
        Ok(done)
    })
    .await
    .map_err(CommandError::internal)?
}

fn save(one: &Arrived, to: &Destination, history: &Mutex<HistoryStore>) -> Result<P2pArrival, CommandError> {
    let (kind, name) = (one.kind, stem(&format!("{}.x", one.title)));
    match (kind, &one.files[..]) {
        (Kind::LivePhoto, [photo, movie]) => {
            let record = save_received_pair(photo, movie, &name, to)?;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_other_devices_make_safe_file_names() {
        assert_eq!(stem("Sunset.HEIC"), "Sunset");
        assert_eq!(stem("a:b*c.mov"), "a_b_c");
        assert_eq!(stem("..\\..\\evil.x"), "evil");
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
