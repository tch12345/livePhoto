use std::sync::Arc;

use livephoto_p2p::{Event, Offer, Problem, Relay, Session, Timing};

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
    pub fn answer(&self, allow: bool) {
        self.0.answer(allow);
    }

    pub fn stop(&self) {
        self.0.cancel();
    }
}

#[uniffi::export]
fn is_p2p_code(text: String) -> bool {
    livephoto_p2p::is_ticket(&text)
}

#[uniffi::export]
fn start_p2p_send(offers: Vec<P2pOffer>, title: String, observer: Box<dyn P2pObserver>) -> Result<Arc<P2pSession>, P2pError> {
    let offers = offers
        .into_iter()
        .map(|offer| Offer { kind: offer.kind, files: offer.paths.into_iter().map(Into::into).collect() })
        .collect();
    let tell = move |event: Event| observer.on_event(event.into());
    Ok(Arc::new(P2pSession(livephoto_p2p::start_send(offers, title, Relay::Standard, Timing::default(), tell)?)))
}

/// `accepts` is what this device can use, best first. The files are put into a new folder inside `folder`.
#[uniffi::export]
fn start_p2p_receive(
    code: String,
    folder: String,
    device_name: String,
    accepts: Vec<P2pKind>,
    observer: Box<dyn P2pObserver>,
) -> Result<Arc<P2pSession>, P2pError> {
    let tell = move |event: Event| observer.on_event(event.into());
    let session = livephoto_p2p::start_receive(&code, folder.into(), device_name, accepts, Relay::Standard, tell)?;
    Ok(Arc::new(P2pSession(session)))
}
