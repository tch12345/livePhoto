use std::sync::Arc;

use livephoto_p2p::{Event, Me, Offer, Problem, Relay, Session, Source, Timing};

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

/// See `Event` in `livephoto-p2p`. The last one is `Completed`, `Failed` or `Cancelled`.
#[derive(uniffi::Enum)]
pub enum P2pEvent {
    Waiting { ticket: String, expires_in_sec: u64 },
    WaitingFor { device_name: String },
    PairingRequest { device_name: String, digits: String },
    WaitingForSender { digits: String },
    Transferring { bytes_done: u64, bytes_total: u64, link: P2pLink },
    Completed { kind: P2pKind, title: String, paths: Vec<String> },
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
            Event::Transferring { bytes_done, bytes_total, link } => Self::Transferring { bytes_done, bytes_total, link },
            Event::Completed { kind, title, files } => {
                let paths = files.into_iter().map(|path| path.to_string_lossy().into_owned()).collect();
                Self::Completed { kind, title, paths }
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
}

/// Where to get something from: any device that shows a code, or the `id` of a remembered one.
#[derive(uniffi::Enum)]
pub enum P2pSource {
    Code { code: String },
    Device { id: String },
}

#[uniffi::export]
fn remembered_p2p_devices(devices_file: String) -> Vec<P2pDevice> {
    let list = livephoto_p2p::remembered_devices(devices_file.as_ref());
    list.into_iter().map(|one| P2pDevice { id: one.id, name: one.name }).collect()
}

#[uniffi::export]
fn forget_p2p_device(devices_file: String, id: String) -> Result<(), P2pError> {
    Ok(livephoto_p2p::forget_device(devices_file.as_ref(), &id)?)
}

#[uniffi::export]
fn is_p2p_code(text: String) -> bool {
    livephoto_p2p::is_ticket(&text)
}

/// `to` is the `id` of a remembered device; without it there is a new code.
#[uniffi::export]
fn start_p2p_send(
    offers: Vec<P2pOffer>,
    title: String,
    me: P2pMe,
    to: Option<String>,
    observer: Box<dyn P2pObserver>,
) -> Result<Arc<P2pSession>, P2pError> {
    let offers = offers
        .into_iter()
        .map(|offer| Offer { kind: offer.kind, files: offer.paths.into_iter().map(Into::into).collect() })
        .collect();
    let tell = move |event: Event| observer.on_event(event.into());
    let session =
        livephoto_p2p::start_send(offers, title, me.into(), to.as_deref(), Relay::Standard, Timing::default(), tell)?;
    Ok(Arc::new(P2pSession(session)))
}

/// `accepts` is what this device can use, best first. The files are put into a new folder inside `folder`.
#[uniffi::export]
fn start_p2p_receive(
    from: P2pSource,
    folder: String,
    me: P2pMe,
    accepts: Vec<P2pKind>,
    observer: Box<dyn P2pObserver>,
) -> Result<Arc<P2pSession>, P2pError> {
    let tell = move |event: Event| observer.on_event(event.into());
    let from = match from {
        P2pSource::Code { code } => Source::Code(code),
        P2pSource::Device { id } => Source::Device(id),
    };
    let session =
        livephoto_p2p::start_receive(&from, folder.into(), me.into(), accepts, Relay::Standard, Timing::default(), tell)?;
    Ok(Arc::new(P2pSession(session)))
}
