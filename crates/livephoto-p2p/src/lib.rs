//! Sends one Live Photo, Motion Photo or video straight from one device to another over any network.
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

mod devices;
mod files;
mod net;
mod session;
mod ticket;
mod wire;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use devices::{forget_device, remembered_devices, Device, Me};
pub use files::MAX_TOTAL_BYTES;
pub use net::Relay;
pub use session::{start_receive, start_send, Session, Source, Timing};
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
    /// A remembered device has to join: the receiver by asking for it, the sender by sending. Instead of `Waiting`.
    WaitingFor { device_name: String },
    /// The sender has to compare the digits and call `answer`. Not for a remembered device.
    PairingRequest { device_name: String, digits: String },
    /// The receiver shows the digits until the sender has answered. Not for a remembered device.
    WaitingForSender { digits: String },
    Transferring { bytes_done: u64, bytes_total: u64, link: Link },
    /// Everything arrived. `files` is empty for the sender; the receiver owns them and their folder now.
    Completed { kind: Kind, title: String, files: Vec<PathBuf> },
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
    #[error("the sender said no")]
    Declined,
    #[error("the sender did not answer in time")]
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
