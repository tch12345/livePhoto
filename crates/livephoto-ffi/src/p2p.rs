use std::sync::{Arc, Mutex, PoisonError};

use livephoto_p2p::{Event, Inbox, Item, Me, Offer, Problem, Relay, Session, Timing};

// Names of their own, because SwiftUI has a `Link` too.
type P2pKind = livephoto_p2p::Kind;
type P2pLink = livephoto_p2p::Link;

#[uniffi::remote(Enum)]
pub enum P2pKind {
    LivePhoto,
    MotionPhoto,
    Video,
}

#[uniffi::remote(Enum)]
pub enum P2pLink {
    Direct,
    Relay,
}

/// One form of the thing that is sent: photo first, then the video.
#[derive(uniffi::Record)]
pub struct P2pOffer {
    pub kind: P2pKind,
    pub paths: Vec<String>,
}

/// One thing to send, in several forms, best first.
#[derive(uniffi::Record)]
pub struct P2pItem {
    pub title: String,
    pub offers: Vec<P2pOffer>,
}

/// See `Event` in `livephoto-p2p`. The last one is `Completed`, `Failed` or `Cancelled`.
#[derive(uniffi::Enum)]
pub enum P2pEvent {
    Waiting { ticket: String, expires_in_sec: u64 },
    WaitingFor { device_name: String },
    PairingRequest { device_name: String, digits: String },
    WaitingForSender { digits: String },
    Incoming { device_name: String, title: String, count: u32 },
    WaitingForAccept { device_name: String },
    Transferring { bytes_done: u64, bytes_total: u64, item: u32, count: u32, link: P2pLink },
    Arrived { kind: P2pKind, title: String, paths: Vec<String> },
    Completed { count: u32 },
    Failed { code: String },
    Cancelled,
}

impl From<Event> for P2pEvent {
    fn from(event: Event) -> Self {
        match event {
            Event::Waiting { ticket, expires_in_sec } => Self::Waiting { ticket, expires_in_sec },
            Event::WaitingFor { device_name } => Self::WaitingFor { device_name },
            Event::PairingRequest { device_name, digits } => Self::PairingRequest { device_name, digits },
            Event::WaitingForSender { digits } => Self::WaitingForSender { digits },
            Event::Incoming { device_name, title, count } => Self::Incoming { device_name, title, count: count as u32 },
            Event::WaitingForAccept { device_name } => Self::WaitingForAccept { device_name },
            Event::Transferring { bytes_done, bytes_total, item, count, link } => {
                Self::Transferring { bytes_done, bytes_total, item: item as u32, count: count as u32, link }
            }
            Event::Completed { count } => Self::Completed { count: count as u32 },
            Event::Arrived { kind, title, files } => {
                let paths = files.into_iter().map(|path| path.to_string_lossy().into_owned()).collect();
                Self::Arrived { kind, title, paths }
            }
            Event::Failed { code } => Self::Failed { code: code.code() },
            Event::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum P2pError {
    #[error("{code}")]
    CannotStart { code: String },
}

impl From<Problem> for P2pError {
    fn from(problem: Problem) -> Self {
        Self::CannotStart { code: problem.code() }
    }
}

/// Called on a thread of the transfer.
#[uniffi::export(callback_interface)]
pub trait P2pObserver: Send + Sync {
    fn on_event(&self, event: P2pEvent);
}

/// A transfer at work. It goes on when the app forgets this object.
#[derive(uniffi::Object)]
pub struct P2pSession(Session);

#[uniffi::export]
impl P2pSession {
    /// With `remember` this device is not asked about again.
    pub fn answer(&self, allow: bool, remember: bool) {
        self.0.answer(allow, remember);
    }

    /// Call it when the phone goes from Wi-Fi to 5G or back.
    pub fn network_changed(&self) {
        self.0.network_changed();
    }

    pub fn stop(&self) {
        self.0.cancel();
    }
}

/// Listens for the devices this phone remembers, until `close`. See `Inbox` in `livephoto-p2p`.
#[derive(uniffi::Object)]
pub struct P2pInbox(Mutex<Option<Inbox>>);

#[uniffi::export]
impl P2pInbox {
    /// The answer to `Incoming`. With `always` this device is not asked about again.
    pub fn answer(&self, allow: bool, always: bool) {
        self.with(|inbox| inbox.answer(allow, always));
    }

    /// Ends the transfer that is at work.
    pub fn stop(&self) {
        self.with(Inbox::stop);
    }

    pub fn network_changed(&self) {
        self.with(Inbox::network_changed);
    }

    /// Nobody can call any more.
    pub fn end(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl P2pInbox {
    fn with(&self, work: impl FnOnce(&Inbox)) {
        if let Some(inbox) = self.0.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            work(inbox);
        }
    }
}

/// Who this phone is, and the file with the devices it remembers. Keep that file out of backups.
#[derive(uniffi::Record)]
pub struct P2pMe {
    pub name: String,
    pub devices_file: String,
}

impl From<P2pMe> for Me {
    fn from(me: P2pMe) -> Self {
        Self { name: me.name, devices: me.devices_file.into() }
    }
}

#[derive(uniffi::Record)]
pub struct P2pDevice {
    pub id: String,
    pub name: String,
    /// What it sends arrives without a question.
    pub accepts_all: bool,
}

#[uniffi::export]
fn remembered_p2p_devices(devices_file: String) -> Vec<P2pDevice> {
    let list = livephoto_p2p::remembered_devices(devices_file.as_ref());
    list.into_iter().map(|one| P2pDevice { id: one.id, name: one.name, accepts_all: one.accepts_all }).collect()
}

#[uniffi::export]
fn forget_p2p_device(devices_file: String, id: String) -> Result<(), P2pError> {
    Ok(livephoto_p2p::forget_device(devices_file.as_ref(), &id)?)
}

#[uniffi::export]
fn set_p2p_accepts_all(devices_file: String, id: String, accepts_all: bool) -> Result<(), P2pError> {
    Ok(livephoto_p2p::set_accepts_all(devices_file.as_ref(), &id, accepts_all)?)
}

/// The most things in one transfer.
#[uniffi::export]
fn p2p_max_items() -> u32 {
    livephoto_p2p::MAX_ITEMS as u32
}

#[uniffi::export]
fn is_p2p_code(text: String) -> bool {
    livephoto_p2p::is_ticket(&text)
}

/// `to` is the `id` of a remembered device; without it there is a new code.
#[uniffi::export]
fn start_p2p_send(
    items: Vec<P2pItem>,
    me: P2pMe,
    to: Option<String>,
    observer: Box<dyn P2pObserver>,
) -> Result<Arc<P2pSession>, P2pError> {
    let offer = |offer: P2pOffer| Offer { kind: offer.kind, files: offer.paths.into_iter().map(Into::into).collect() };
    let item = |item: P2pItem| Item { title: item.title, offers: item.offers.into_iter().map(offer).collect() };
    let items = items.into_iter().map(item).collect();
    let tell = move |event: Event| observer.on_event(event.into());
    let session = livephoto_p2p::start_send(items, me.into(), to.as_deref(), Relay::Standard, Timing::default(), tell)?;
    Ok(Arc::new(P2pSession(session)))
}

/// `accepts` is what this device can use, best first. The files of every item are put into a new folder inside `folder`.
#[uniffi::export]
fn start_p2p_receive(
    code: String,
    folder: String,
    me: P2pMe,
    accepts: Vec<P2pKind>,
    observer: Box<dyn P2pObserver>,
) -> Result<Arc<P2pSession>, P2pError> {
    let tell = move |event: Event| observer.on_event(event.into());
    let session = livephoto_p2p::start_receive(&code, folder.into(), me.into(), accepts, Relay::Standard, tell)?;
    Ok(Arc::new(P2pSession(session)))
}

/// Lets the remembered devices call this phone while the app is open. The list may change at any time.
#[uniffi::export]
fn start_p2p_inbox(
    folder: String,
    me: P2pMe,
    accepts: Vec<P2pKind>,
    observer: Box<dyn P2pObserver>,
) -> Result<Arc<P2pInbox>, P2pError> {
    let tell = move |event: Event| observer.on_event(event.into());
    let inbox = livephoto_p2p::start_inbox(folder.into(), me.into(), accepts, Relay::Standard, Timing::default(), tell)?;
    Ok(Arc::new(P2pInbox(Mutex::new(Some(inbox)))))
}
