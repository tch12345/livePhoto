use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use hmac::{Hmac, KeyInit, Mac};
use iroh::SecretKey;
use tokio::sync::watch;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::ticket::Token;
use crate::{wire, Problem};

pub(crate) const MAX_DEVICES: usize = 32;

/// A secret that only two devices have. Both made it from their encrypted connection; it is never sent.
pub(crate) type Key = Zeroizing<[u8; 32]>;

/// Who this device is, and where it keeps the devices it remembers.
#[derive(Debug, Clone)]
pub struct Me {
    pub name: String,
    /// A file only this app can read. It is made when it is needed and must not be part of a backup.
    pub devices: PathBuf,
}

/// A remembered device, for the list in the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// What it sends arrives without a question.
    pub accepts_all: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Saved {
    pub name: String,
    key: String,
    /// The person at this device chose to send to it without comparing digits. False when only the other side chose so.
    pub is_trusted: bool,
    /// What it sends is taken without asking the person at this device.
    #[serde(default)]
    pub accepts_all: bool,
    /// This device showed the code when the two met. It gives each of them an address of its own.
    is_first: bool,
}

impl Saved {
    pub fn id(&self) -> String {
        wire::hex(&Sha256::digest(self.key.as_bytes())[..8])
    }

    pub fn key(&self) -> Option<Key> {
        let bytes = Zeroizing::new(data_encoding::HEXLOWER.decode(self.key.as_bytes()).ok()?);
        Some(Zeroizing::new(bytes.as_slice().try_into().ok()?))
    }
}

/// Where a remembered device listens. Both work it out from their secret, so nothing has to be sent or published, and
/// only the two of them can listen there or call.
pub(crate) struct Meeting {
    pub identity: SecretKey,
    pub token: Token,
}

impl Meeting {
    /// Where this device waits for the other one.
    pub fn here(saved: &Saved) -> Option<Self> {
        Some(Self::new(&saved.key()?, saved.is_first))
    }

    /// Where the other one waits for this device.
    pub fn there(saved: &Saved) -> Option<Self> {
        Some(Self::new(&saved.key()?, !saved.is_first))
    }

    fn new(key: &Key, is_first: bool) -> Self {
        let make = |purpose: &[u8]| -> Token {
            let mut mac = Hmac::<Sha256>::new_from_slice(key.as_ref()).expect("any key length works");
            mac.update(purpose);
            mac.update(&[u8::from(is_first)]);
            Token::new(mac.finalize().into_bytes().into())
        };
        Self { identity: SecretKey::from_bytes(&make(b"livephoto-p2p-inbox-v1")), token: make(b"livephoto-p2p-inbox-token-v1") }
    }
}

pub(crate) fn find(file: &Path, id: &str) -> Option<Saved> {
    load(file).into_iter().find(|one| one.id() == id)
}

/// Tells an open inbox that the list is another one now.
pub(crate) static CHANGED: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::Sender::new(()));

/// Two transfers can end at the same time.
static FILE: Mutex<()> = Mutex::new(());

/// A file that cannot be read counts as empty: the only loss is that the devices meet with a code once more. That is also
/// what happens to a file from before `is_first`.
pub(crate) fn load(file: &Path) -> Vec<Saved> {
    fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn change(file: &Path, edit: impl FnOnce(&mut Vec<Saved>)) -> Result<(), Problem> {
    let _one = FILE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut list = load(file);
    edit(&mut list);
    let write = || -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("new");
        let _ = fs::remove_file(&new);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut out = options.open(&new)?;
        out.write_all(&serde_json::to_vec(&list)?)?;
        out.sync_all()?;
        fs::rename(&new, file)
    };
    write().map_err(|_| Problem::Storage)?;
    CHANGED.send_replace(());
    Ok(())
}

/// The newest is the first. The device that showed the code chose to remember, so only there it is trusted already.
pub(crate) fn remember(file: &Path, name: &str, key: &Key, is_first: bool) -> Result<(), Problem> {
    let key = wire::hex(key.as_ref());
    let new = Saved { name: name.into(), key, is_trusted: is_first, accepts_all: false, is_first };
    change(file, |list| {
        list.retain(|one| one.key != new.key);
        list.insert(0, new);
        list.truncate(MAX_DEVICES);
    })
}

/// Does nothing when the device was removed in the meantime.
fn update(file: &Path, id: &str, edit: impl FnOnce(&mut Saved)) -> Result<(), Problem> {
    change(file, |list| {
        if let Some(one) = list.iter_mut().find(|one| one.id() == id) {
            edit(one);
        }
    })
}

/// The person at this device compared the digits, so sending there needs no question any more.
pub(crate) fn trust(file: &Path, id: &str) -> Result<(), Problem> {
    update(file, id, |one| one.is_trusted = true)
}

/// Whether what this device sends arrives without a question.
pub fn set_accepts_all(file: &Path, id: &str, accepts_all: bool) -> Result<(), Problem> {
    update(file, id, |one| one.accepts_all = accepts_all)
}

pub fn remembered_devices(file: &Path) -> Vec<Device> {
    load(file).iter().map(|one| Device { id: one.id(), name: one.name.clone(), accepts_all: one.accepts_all }).collect()
}

/// From now on the digits are compared again, whatever the other device still has.
pub fn forget_device(file: &Path, id: &str) -> Result<(), Problem> {
    change(file, |list| list.retain(|one| one.id() != id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_of_two_devices_waits_where_the_other_one_calls() {
        let of = |is_first| Saved { name: String::new(), key: "07".repeat(32), is_trusted: true, accepts_all: false, is_first };
        let (first, second) = (of(true), of(false));
        let place = |meeting: Option<Meeting>| meeting.unwrap().identity.public();
        assert_eq!(place(Meeting::here(&first)), place(Meeting::there(&second)));
        assert_eq!(place(Meeting::there(&first)), place(Meeting::here(&second)));
        assert_ne!(place(Meeting::here(&first)), place(Meeting::here(&second)));
    }

    #[test]
    fn devices_are_kept_in_order_and_forgotten_one_by_one() {
        let folder = std::env::temp_dir().join(format!("livephoto-p2p-devices-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let file = folder.join("deep/devices.json");
        assert_eq!(remembered_devices(&file), []);
        for number in 0..40u8 {
            remember(&file, &format!("Phone {number}"), &Zeroizing::new([number; 32]), false).unwrap();
        }
        remember(&file, "Again", &Zeroizing::new([20; 32]), true).unwrap();
        let list = remembered_devices(&file);
        set_accepts_all(&file, &list[0].id, true).unwrap();
        assert!(remembered_devices(&file)[0].accepts_all && !remembered_devices(&file)[1].accepts_all);
        set_accepts_all(&file, &list[0].id, false).unwrap();
        assert_eq!((list.len(), &*list[0].name, &*list[1].name), (MAX_DEVICES, "Again", "Phone 39"));
        assert!(list.iter().all(|one| one.name != "Phone 20"));
        forget_device(&file, &list[0].id).unwrap();
        assert_eq!(remembered_devices(&file), list[1..]);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);

        fs::write(&file, b"{ broken").unwrap();
        assert_eq!(remembered_devices(&file), []);
        remember(&file, "New", &Zeroizing::new([1; 32]), true).unwrap();
        assert_eq!(remembered_devices(&file).len(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
