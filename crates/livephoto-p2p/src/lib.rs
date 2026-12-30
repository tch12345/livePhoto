//! Sends Live Photos, Motion Photos and videos straight from one device to another over any network.
//!
//! The sender shows a one-time code. The receiver connects with it, both show the same six digits, and the sender allows
//! it. Connections are encrypted end to end (`iroh`, QUIC with TLS 1.3). When no direct way exists the encrypted bytes
//! pass through a relay, which cannot read them. See `docs/p2p-transfer-plan.md`.
//!
//! - `ticket`: the one-time code
//! - `wire`: the messages, the proof and the six digits
//! - `devices`: the devices that may receive without comparing digits
//! - `files`: what may be sent, and writing it safely
//! - `net`: the endpoint and its name lookup
//! - `session`: one transfer from start to end
//! - `inbox`: listens for remembered devices while the app is open

mod devices;
mod files;
mod inbox;
mod net;
mod session;
mod ticket;
mod wire;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use devices::{forget_device, remembered_devices, set_accepts_all, Device, Me};
pub use files::{MAX_ITEMS, MAX_TOTAL_BYTES};
pub use inbox::{start_inbox, Inbox};
pub use net::Relay;
pub use session::{start_receive, start_send, Session, Timing};
pub use ticket::is_ticket;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A photo and a QuickTime movie.
    LivePhoto,
    /// One JPEG with the video inside.
    MotionPhoto,
    Video,
}

/// One thing to send.
#[derive(Debug, Clone)]
pub struct Item {
    pub title: String,
    /// The same thing in several forms, best first.
    pub offers: Vec<Offer>,
}

/// One form of the thing that is sent. The receiver takes the first form it can use.
#[derive(Debug, Clone)]
pub struct Offer {
    pub kind: Kind,
    /// Photo first, then the video.
    pub files: Vec<PathBuf>,
}

/// How the bytes travel right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Direct,
    Relay,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Event {
    /// The sender shows this code.
    Waiting { ticket: String, expires_in_sec: u64 },
    /// The sender calls a remembered device, which has to have the app open. Instead of `Waiting`.
    WaitingFor { device_name: String },
    /// The sender has to compare the digits and call `answer`. Not for a remembered device.
    PairingRequest { device_name: String, digits: String },
    /// The receiver shows the digits until the sender has answered. Not for a remembered device.
    WaitingForSender { digits: String },
    /// A remembered device wants to send. The receiver has to call `answer`. `title` is that of the first item.
    Incoming { device_name: String, title: String, count: usize },
    /// The sender waits until the person at the remembered device has accepted.
    WaitingForAccept { device_name: String },
    /// `item` counts from 1.
    Transferring { bytes_done: u64, bytes_total: u64, item: usize, count: usize, link: Link },
    /// One item is whole and checked. The receiver owns the files and their folder now, whatever happens to the rest.
    Arrived { kind: Kind, title: String, files: Vec<PathBuf> },
    /// Everything arrived.
    Completed { count: usize },
    Failed { code: Problem },
    Cancelled,
}

/// Codes, never sentences: the apps have the words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    #[error("not a code of this app")]
    InvalidCode,
    #[error("no way to the internet")]
    Offline,
    #[error("the other device does not answer")]
    Unreachable,
    #[error("nobody used the code in time")]
    Expired,
    #[error("the code is wrong or was used before")]
    Refused,
    #[error("the other person said no")]
    Declined,
    #[error("nobody answered in time")]
    NoAnswer,
    #[error("the other device cannot use this kind of file")]
    Unsupported,
    #[error("a file cannot be read")]
    Unreadable,
    #[error("the files are too large")]
    TooLarge,
    #[error("the received file cannot be saved")]
    Storage,
    #[error("what arrived is not what was sent")]
    Damaged,
    #[error("the remembered device did not join in time")]
    Absent,
    #[error("the connection ended")]
    Interrupted,
}

impl Problem {
    pub fn code(self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(code)) => code,
            _ => "interrupted".into(),
        }
    }
}
