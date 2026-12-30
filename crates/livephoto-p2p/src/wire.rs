use hmac::{Hmac, KeyInit, Mac};
use iroh::endpoint::{Connection, ConnectionError, ReadExactError, RecvStream, SendStream};
use iroh::EndpointId;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::devices::Key;
use crate::files::FileInfo;
use crate::ticket::Token;
use crate::{Kind, Problem};

pub(crate) const ALPN: &[u8] = b"livephoto-studio/p2p/2";
const PROOF: &[u8] = b"livephoto-p2p-proof-v1";
const SENDER_PROOF: &[u8] = b"livephoto-p2p-sender-v1";
const MARK: &[u8] = b"livephoto-p2p-mark-v1";
const LASTING: &[u8] = b"livephoto-p2p-lasting-v1";
const MAX_FRAME_BYTES: usize = 64 * 1024;

/// The first message of the receiver.
#[derive(Serialize, Deserialize)]
pub(crate) struct Hello {
    pub device_name: String,
    pub proof: String,
    /// What the receiver can use, best first.
    pub accepts: Vec<Kind>,
    /// One mark for every device the receiver remembers. The sender finds its own; the others tell it nothing.
    #[serde(default)]
    pub marks: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum FromSender {
    /// The proof was right. Unless this device is remembered, the person at the sender compares the digits now.
    Paired { is_known: bool, proof: String },
    Manifest(Manifest),
    /// Follows the bytes of each file.
    FileEnd { sha256: String },
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Manifest {
    /// The name of the sender, when the person there chose to remember this device.
    pub remember_as: Option<String>,
    pub items: Vec<ItemInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ItemInfo {
    pub kind: Kind,
    pub title: String,
    pub files: Vec<FileInfo>,
}

/// The receiver wants the files now. For a remembered device a person may have to accept first.
#[derive(Serialize, Deserialize)]
pub(crate) struct Ready {}

/// The last message of the receiver: everything is on its disk and correct.
#[derive(Serialize, Deserialize)]
pub(crate) struct Receipt {}

/// What the other side may be told when a connection is closed. The place in the list is the number that is sent.
const TOLD: &[Problem] = &[
    Problem::Interrupted,
    Problem::Expired,
    Problem::Refused,
    Problem::Declined,
    Problem::NoAnswer,
    Problem::Unsupported,
    Problem::Unreadable,
    Problem::TooLarge,
    Problem::Storage,
    Problem::Damaged,
    Problem::Absent,
];

pub(crate) fn close(connection: &Connection, problem: Problem) {
    let number = TOLD.iter().position(|one| *one == problem).unwrap_or(0);
    connection.close((number as u32).into(), b"");
}

/// The reason the other side gave, when a stream ended early.
pub(crate) fn explain(connection: &Connection, problem: Problem) -> Problem {
    match (problem, connection.close_reason()) {
        (Problem::Interrupted, Some(ConnectionError::ApplicationClosed(told))) => {
            TOLD.get(told.error_code.into_inner() as usize).copied().unwrap_or(problem)
        }
        _ => problem,
    }
}

pub(crate) async fn send<T: Serialize>(stream: &mut SendStream, message: &T) -> Result<(), Problem> {
    let body = serde_json::to_vec(message).map_err(|_| Problem::Interrupted)?;
    stream.write_all(&(body.len() as u32).to_be_bytes()).await.map_err(|_| Problem::Interrupted)?;
    stream.write_all(&body).await.map_err(|_| Problem::Interrupted)
}

pub(crate) async fn receive<T: DeserializeOwned>(stream: &mut RecvStream) -> Result<T, Problem> {
    let ended = |_: ReadExactError| Problem::Interrupted;
    let mut length = [0; 4];
    stream.read_exact(&mut length).await.map_err(ended)?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_FRAME_BYTES {
        return Err(Problem::Damaged);
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.map_err(ended)?;
    serde_json::from_slice(&body).map_err(|_| Problem::Damaged)
}

/// Both ends of one connection, and a secret that only these two can derive from it.
pub(crate) struct Channel {
    secret: [u8; 32],
    sender: EndpointId,
    receiver: EndpointId,
}

impl Channel {
    pub fn new(connection: &Connection, sender: EndpointId, receiver: EndpointId) -> Result<Self, Problem> {
        let mut secret = [0; 32];
        connection
            .export_keying_material(&mut secret, b"livephoto-p2p-auth-v1", b"")
            .map_err(|_| Problem::Interrupted)?;
        Ok(Self { secret, sender, receiver })
    }

    fn mac(&self, key: &[u8; 32], purpose: &[u8]) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("any key length works");
        mac.update(purpose);
        for part in [&self.secret, self.sender.as_bytes(), self.receiver.as_bytes()] {
            mac.update(part);
        }
        mac
    }

    /// Shows that the receiver knows the one-time secret, for this connection only.
    pub fn proof(&self, token: &Token) -> String {
        hex(&self.mac(token, PROOF).finalize().into_bytes())
    }

    /// Takes the same time for every wrong proof.
    pub fn is_proof(&self, token: &Token, proof: &str) -> bool {
        self.is_mac(token, PROOF, proof)
    }

    /// The same from the sender. An inbox must not listen to anybody else.
    pub fn sender_proof(&self, token: &Token) -> String {
        hex(&self.mac(token, SENDER_PROOF).finalize().into_bytes())
    }

    pub fn is_sender_proof(&self, token: &Token, proof: &str) -> bool {
        self.is_mac(token, SENDER_PROOF, proof)
    }

    /// Shows that the receiver was remembered before, for this connection only.
    pub fn mark(&self, key: &Key) -> String {
        hex(&self.mac(key, MARK).finalize().into_bytes())
    }

    pub fn is_mark(&self, key: &Key, mark: &str) -> bool {
        self.is_mac(key, MARK, mark)
    }

    /// The secret for the next time. Both ends make it by themselves.
    pub fn lasting_key(&self) -> Key {
        Key::new(self.mac(&self.secret, LASTING).finalize().into_bytes().into())
    }

    fn is_mac(&self, key: &[u8; 32], purpose: &[u8], mac: &str) -> bool {
        data_encoding::HEXLOWER
            .decode(mac.as_bytes())
            .is_ok_and(|mac| self.mac(key, purpose).verify_slice(&mac).is_ok())
    }

    /// Six digits that both screens show. Another device in between would see different ones.
    pub fn digits(&self) -> String {
        let mut hash = Sha256::new_with_prefix(b"livephoto-p2p-sas-v1");
        for part in [&self.secret, self.sender.as_bytes(), self.receiver.as_bytes()] {
            hash.update(part);
        }
        let hash = hash.finalize();
        let code = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]) % 1_000_000;
        format!("{:03}-{:03}", code / 1000, code % 1000)
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(bytes)
}
