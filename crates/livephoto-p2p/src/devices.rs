use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use hmac::{Hmac, KeyInit, Mac};
use iroh::SecretKey;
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
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Saved {
    pub name: String,
    key: String,
    /// The person at this device chose to send to it without comparing digits. False when only the other side chose so.
    pub is_trusted: bool,
}

impl Saved {
    fn id(&self) -> String {
        wire::hex(&Sha256::digest(self.key.as_bytes())[..8])
    }

    pub fn key(&self) -> Option<Key> {
        let bytes = Zeroizing::new(data_encoding::HEXLOWER.decode(self.key.as_bytes()).ok()?);
        Some(Zeroizing::new(bytes.as_slice().try_into().ok()?))
    }
}

/// How two devices that remember each other meet without a code. Both work it out from their secret: the sender takes
/// this identity, and the receiver calls it. Nobody else can do either.
pub(crate) struct Meeting {
    pub identity: SecretKey,
    pub token: Token,
}

impl Meeting {
    pub fn new(key: &Key) -> Self {
        let make = |purpose: &[u8]| -> Token {
            let mut mac = Hmac::<Sha256>::new_from_slice(key.as_ref()).expect("any key length works");
            mac.update(purpose);
            Token::new(mac.finalize().into_bytes().into())
        };
        Self { identity: SecretKey::from_bytes(&make(b"livephoto-p2p-meet-v1")), token: make(b"livephoto-p2p-meet-token-v1") }
    }
}

/// The name of a remembered device and how to meet it.
pub(crate) fn find(file: &Path, id: &str) -> Result<(String, Meeting), Problem> {
    let saved = load(file).into_iter().find(|one| one.id() == id).ok_or(Problem::Absent)?;
    let key = saved.key().ok_or(Problem::Absent)?;
    Ok((saved.name, Meeting::new(&key)))
}

/// Two transfers can end at the same time.
static FILE: Mutex<()> = Mutex::new(());

/// A file that cannot be read counts as empty: the only loss is that the digits are compared once more.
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
    write().map_err(|_| Problem::Storage)
}

/// The newest is the first. The same device again takes the place of the old entry.
pub(crate) fn remember(file: &Path, name: &str, key: &Key, is_trusted: bool) -> Result<(), Problem> {
    let new = Saved { name: name.into(), key: wire::hex(key.as_ref()), is_trusted };
    change(file, |list| {
        list.retain(|one| one.key != new.key);
        list.insert(0, new);
        list.truncate(MAX_DEVICES);
    })
}

pub fn remembered_devices(file: &Path) -> Vec<Device> {
    load(file).iter().map(|one| Device { id: one.id(), name: one.name.clone() }).collect()
}

/// From now on the digits are compared again, whatever the other device still has.
pub fn forget_device(file: &Path, id: &str) -> Result<(), Problem> {
    change(file, |list| list.retain(|one| one.id() != id))
}

#[cfg(test)]
mod tests {
    use super::*;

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
