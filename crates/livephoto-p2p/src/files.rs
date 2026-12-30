use std::path::{Path, PathBuf};

use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::wire::ItemInfo;
use crate::{wire, Kind, Offer, Problem};

/// The same limit as an upload over Wi-Fi.
pub const MAX_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_ITEMS: usize = 50;
const CHUNK_BYTES: usize = 64 * 1024;
const MAX_TITLE_CHARS: usize = 80;

/// A name from the other side is never used: only its place in the list and one of the known endings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct FileInfo {
    pub ext: String,
    pub size: u64,
}

const PHOTOS: &[&str] = &["heic", "heif", "jpg", "jpeg"];
const JPEGS: &[&str] = &["jpg", "jpeg"];
const MOVIES: &[&str] = &["mov"];
const VIDEOS: &[&str] = &["mov", "mp4", "m4v"];

/// The endings each file of a kind may have.
fn shape(kind: Kind) -> &'static [&'static [&'static str]] {
    match kind {
        Kind::LivePhoto => &[PHOTOS, MOVIES],
        Kind::MotionPhoto => &[JPEGS],
        Kind::Video => &[VIDEOS],
    }
}

/// Both sides check the list: the sender its own files, the receiver what it was told.
pub(crate) fn check(kind: Kind, files: &[FileInfo]) -> Result<u64, Problem> {
    let shape = shape(kind);
    let fits = files.len() == shape.len() && files.iter().zip(shape).all(|(file, endings)| endings.contains(&&*file.ext));
    if !fits || files.iter().any(|file| file.size == 0) {
        return Err(Problem::Unsupported);
    }
    files
        .iter()
        .try_fold(0u64, |sum, file| sum.checked_add(file.size))
        .filter(|total| *total <= MAX_TOTAL_BYTES)
        .ok_or(Problem::TooLarge)
}

/// The same for everything in one transfer.
pub(crate) fn check_all(items: &[ItemInfo]) -> Result<(), Problem> {
    if items.is_empty() {
        return Err(Problem::Unsupported);
    }
    let sum = |sum: u64, item: &ItemInfo| check(item.kind, &item.files).map(|size| sum.saturating_add(size));
    let total = items.iter().try_fold(0, sum)?;
    if items.len() > MAX_ITEMS || total > MAX_TOTAL_BYTES { Err(Problem::TooLarge) } else { Ok(()) }
}

pub(crate) fn describe(offer: &Offer) -> Result<Vec<FileInfo>, Problem> {
    let files = offer
        .files
        .iter()
        .map(|path| {
            let meta = std::fs::metadata(path).ok().filter(|meta| meta.is_file()).ok_or(Problem::Unreadable)?;
            let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase();
            Ok(FileInfo { ext, size: meta.len() })
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    check(offer.kind, &files)?;
    Ok(files)
}

/// A name for the screen, from the other device: one short line without control or direction marks.
pub(crate) fn plain_line(text: &str) -> String {
    let clean: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
        .take(MAX_TITLE_CHARS)
        .collect();
    clean.trim().to_string()
}

pub(crate) async fn send_file(
    path: &Path,
    info: &FileInfo,
    stream: &mut SendStream,
    progress: &mut impl FnMut(u64),
) -> Result<(), Problem> {
    let mut file = File::open(path).await.map_err(|_| Problem::Unreadable)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; CHUNK_BYTES];
    let mut left = info.size;
    while left > 0 {
        let wanted = left.min(CHUNK_BYTES as u64) as usize;
        let count = file.read(&mut buffer[..wanted]).await.map_err(|_| Problem::Unreadable)?;
        if count == 0 {
            return Err(Problem::Unreadable);
        }
        hash.update(&buffer[..count]);
        stream.write_all(&buffer[..count]).await.map_err(|_| Problem::Interrupted)?;
        left -= count as u64;
        progress(count as u64);
    }
    wire::send(stream, &wire::FromSender::FileEnd { sha256: wire::hex(&hash.finalize()) }).await
}

/// A new folder for one item. It disappears with everything in it unless the item is complete.
pub(crate) struct Staging {
    folder: PathBuf,
    is_kept: bool,
}

impl Staging {
    pub fn new(parent: &Path) -> Result<Self, Problem> {
        let mut name = [0; 16];
        getrandom::fill(&mut name).map_err(|_| Problem::Storage)?;
        let folder = parent.join(format!("p2p-{}", wire::hex(&name)));
        std::fs::create_dir_all(&folder).map_err(|_| Problem::Storage)?;
        Ok(Self { folder, is_kept: false })
    }

    pub fn keep(mut self) {
        self.is_kept = true;
    }

    pub async fn receive_file(
        &self,
        index: usize,
        info: &FileInfo,
        stream: &mut RecvStream,
        progress: &mut impl FnMut(u64),
    ) -> Result<PathBuf, Problem> {
        let path = self.folder.join(format!("{index}.{}", info.ext));
        let mut file = File::create_new(&path).await.map_err(|_| Problem::Storage)?;
        let mut hash = Sha256::new();
        let mut head = Vec::with_capacity(12);
        let mut buffer = vec![0; CHUNK_BYTES];
        let mut left = info.size;
        while left > 0 {
            let wanted = left.min(CHUNK_BYTES as u64) as usize;
            let count = stream.read(&mut buffer[..wanted]).await.map_err(|_| Problem::Interrupted)?;
            let count = count.filter(|count| *count > 0).ok_or(Problem::Interrupted)?;
            let bytes = &buffer[..count];
            head.extend(bytes.iter().take(12 - head.len()));
            hash.update(bytes);
            file.write_all(bytes).await.map_err(|_| Problem::Storage)?;
            left -= count as u64;
            progress(count as u64);
        }
        file.sync_all().await.map_err(|_| Problem::Storage)?;
        match wire::receive(stream).await? {
            wire::FromSender::FileEnd { sha256 } if sha256 == wire::hex(&hash.finalize()) => {}
            _ => return Err(Problem::Damaged),
        }
        if !looks_like(&info.ext, &head) {
            return Err(Problem::Damaged);
        }
        Ok(path)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.is_kept {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

fn looks_like(ext: &str, head: &[u8]) -> bool {
    if JPEGS.contains(&ext) {
        return head.starts_with(&[0xFF, 0xD8, 0xFF]);
    }
    let Some(name) = head.get(4..8) else { return false };
    // Old QuickTime movies start with another box.
    name == b"ftyp" || (ext == "mov" && [b"moov", b"mdat", b"wide", b"free", b"skip"].iter().any(|one| name == *one))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(ext: &str, size: u64) -> FileInfo {
        FileInfo { ext: ext.into(), size }
    }

    #[test]
    fn only_the_known_kinds_of_files_pass() {
        assert_eq!(check(Kind::LivePhoto, &[file("heic", 5), file("mov", 7)]), Ok(12));
        assert_eq!(check(Kind::MotionPhoto, &[file("jpg", 5)]), Ok(5));
        assert_eq!(check(Kind::Video, &[file("mp4", MAX_TOTAL_BYTES)]), Ok(MAX_TOTAL_BYTES));
        for (kind, files) in [
            (Kind::LivePhoto, vec![]),
            (Kind::LivePhoto, vec![file("mov", 5), file("heic", 7)]),
            (Kind::LivePhoto, vec![file("heic", 5)]),
            (Kind::MotionPhoto, vec![file("jpg", 5), file("jpg", 5)]),
            (Kind::MotionPhoto, vec![file("jpg", 0)]),
            (Kind::Video, vec![file("exe", 5)]),
            (Kind::Video, vec![file("../mp4", 5)]),
            (Kind::Video, vec![file("MP4", 5)]),
        ] {
            assert_eq!(check(kind, &files), Err(Problem::Unsupported), "{kind:?} {files:?}");
        }
        assert_eq!(check(Kind::Video, &[file("mp4", MAX_TOTAL_BYTES + 1)]), Err(Problem::TooLarge));
        assert_eq!(check(Kind::LivePhoto, &[file("heic", u64::MAX), file("mov", 2)]), Err(Problem::TooLarge));
    }

    #[test]
    fn names_from_the_other_device_are_one_plain_line() {
        assert_eq!(plain_line("  My\n\tMum's\u{202e} iPhone\u{0} "), "My  Mum's iPhone");
        assert_eq!(plain_line(&"长".repeat(500)).chars().count(), 80);
    }

    #[test]
    fn a_file_has_to_begin_like_its_kind() {
        assert!(looks_like("jpg", &[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(looks_like("heic", b"\0\0\0\x18ftypheic"));
        assert!(looks_like("mov", b"\0\0\0\x08wide\0\0\0\0"));
        assert!(!looks_like("mp4", b"\0\0\0\x08wide\0\0\0\0"));
        assert!(!looks_like("jpg", b"MZ\x90\0"));
        assert!(!looks_like("mov", b"\0\0"));
    }
}
