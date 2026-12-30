//! Two devices in one process, without a relay. `over_the_internet` uses the real relays and runs only when asked.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use livephoto_p2p::{start_receive, start_send, Event, Kind, Offer, Problem, Relay, Session, Timing};

const LIMIT: Duration = Duration::from_secs(60);

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("livephoto-p2p-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("in")).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, head: &[u8], size: usize) -> PathBuf {
        let mut bytes: Vec<u8> = (0..size as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        bytes[..head.len()].copy_from_slice(head);
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn live_photo(&self) -> Offer {
        let photo = self.file("My Photo.HEIC", b"\0\0\0\x18ftypheic", 1_800_123);
        Offer { kind: Kind::LivePhoto, files: vec![photo, self.file("a.mov", b"\0\0\0\x14ftypqt  ", 7_400_001)] }
    }

    fn motion_photo(&self) -> Offer {
        Offer { kind: Kind::MotionPhoto, files: vec![self.file("m.jpg", &[0xFF, 0xD8, 0xFF, 0xE1], 3_000_000)] }
    }

    fn staging(&self) -> PathBuf {
        self.0.join("in")
    }

    fn leftovers(&self) -> usize {
        fs::read_dir(self.staging()).unwrap().count()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Device {
    session: Session,
    events: Receiver<Event>,
}

impl Device {
    fn send(offers: Vec<Offer>, relay: Relay, timing: Timing) -> Self {
        let (sender, events) = channel();
        let session = start_send(offers, "Sunset".into(), relay, timing, move |event| drop(sender.send(event))).unwrap();
        Self { session, events }
    }

    fn receive(code: &str, staging: &Path, accepts: &[Kind], relay: Relay) -> Self {
        let (sender, events) = channel();
        let tell = move |event| drop(sender.send(event));
        let session = start_receive(code, staging.into(), "My Phone".into(), accepts.into(), relay, tell).unwrap();
        Self { session, events }
    }

    fn next(&self) -> Event {
        self.events.recv_timeout(LIMIT).expect("an event")
    }

    fn code(&self) -> String {
        match self.next() {
            Event::Waiting { ticket, .. } => ticket,
            other => panic!("{other:?}"),
        }
    }

    /// The last event, and how many bytes were reported before it.
    fn end(&self) -> (Event, u64) {
        let mut bytes = 0;
        loop {
            match self.next() {
                Event::Transferring { bytes_done, bytes_total, .. } => {
                    assert!(bytes_done >= bytes && bytes_done <= bytes_total);
                    bytes = bytes_done;
                }
                Event::Completed { .. } | Event::Failed { .. } | Event::Cancelled if self.events.recv_timeout(Duration::from_millis(50)).is_ok() => {
                    panic!("something came after the last event")
                }
                last @ (Event::Completed { .. } | Event::Failed { .. } | Event::Cancelled) => return (last, bytes),
                _ => {}
            }
        }
    }

    fn failure(&self) -> Problem {
        match self.end().0 {
            Event::Failed { code } => code,
            other => panic!("{other:?}"),
        }
    }
}

const ALL: &[Kind] = &[Kind::LivePhoto, Kind::MotionPhoto, Kind::Video];

fn pair(offers: Vec<Offer>, folder: &Folder, accepts: &[Kind], relay: Relay) -> (Device, Device) {
    let sender = Device::send(offers, relay, Timing::default());
    let receiver = Device::receive(&sender.code(), &folder.staging(), accepts, relay);
    let Event::PairingRequest { device_name, digits } = sender.next() else { panic!() };
    assert_eq!(device_name, "My Phone");
    assert_eq!(digits.len(), 7);
    assert_eq!(receiver.next(), Event::WaitingForSender { digits });
    (sender, receiver)
}

fn whole_way(relay: Relay, name: &str) {
    let folder = Folder::new(name);
    let offer = folder.live_photo();
    let (sender, receiver) = pair(vec![offer.clone(), folder.motion_photo()], &folder, ALL, relay);
    sender.session.answer(true);
    let total = 1_800_123 + 7_400_001;
    let (Event::Completed { kind, title, files }, got) = receiver.end() else { panic!("not complete") };
    assert_eq!((kind, title.as_str(), got), (Kind::LivePhoto, "Sunset", total));
    let done = Event::Completed { kind, title, files: vec![] };
    assert_eq!(sender.end(), (done, total));
    assert_eq!(files.len(), 2);
    for (here, there) in files.iter().zip(&offer.files) {
        assert!(here.starts_with(folder.staging()));
        assert!(fs::read(here).unwrap() == fs::read(there).unwrap(), "{here:?} differs");
    }
    // Names of the sender are not used.
    assert_eq!(files[0].file_name().unwrap(), "0.heic");
    assert_eq!(files[1].file_name().unwrap(), "1.mov");
}

#[test]
fn a_live_photo_arrives_byte_for_byte() {
    whole_way(Relay::Off, "whole");
}

#[test]
#[ignore = "needs the internet and the public relays"]
fn over_the_internet() {
    whole_way(Relay::Standard, "internet");
}

#[test]
fn the_receiver_gets_the_form_it_can_use() {
    let folder = Folder::new("form");
    let (sender, receiver) =
        pair(vec![folder.live_photo(), folder.motion_photo()], &folder, &[Kind::MotionPhoto, Kind::Video], Relay::Off);
    sender.session.answer(true);
    let Event::Completed { kind, files, .. } = receiver.end().0 else { panic!() };
    assert_eq!((kind, files.len()), (Kind::MotionPhoto, 1));

    let sender = Device::send(vec![folder.live_photo()], Relay::Off, Timing::default());
    let receiver = Device::receive(&sender.code(), &folder.staging(), &[Kind::Video], Relay::Off);
    assert_eq!((sender.failure(), receiver.failure()), (Problem::Unsupported, Problem::Unsupported));
}

#[test]
fn nothing_leaves_the_sender_when_it_says_no() {
    let folder = Folder::new("no");
    let (sender, receiver) = pair(vec![folder.live_photo()], &folder, ALL, Relay::Off);
    sender.session.answer(false);
    sender.session.answer(true);
    assert_eq!(sender.end(), (Event::Failed { code: Problem::Declined }, 0));
    assert_eq!(receiver.end(), (Event::Failed { code: Problem::Declined }, 0));
    assert_eq!(folder.leftovers(), 0);
}

#[test]
fn a_code_ends_by_itself_and_an_unanswered_question_too() {
    let folder = Folder::new("time");
    let short = Timing { code: Duration::from_secs(1), answer: Duration::from_secs(90) };
    let sender = Device::send(vec![folder.motion_photo()], Relay::Off, short);
    sender.code();
    assert_eq!(sender.failure(), Problem::Expired);

    let short = Timing { answer: Duration::from_secs(1), ..Timing::default() };
    let sender = Device::send(vec![folder.motion_photo()], Relay::Off, short);
    let receiver = Device::receive(&sender.code(), &folder.staging(), ALL, Relay::Off);
    assert_eq!((sender.failure(), receiver.failure()), (Problem::NoAnswer, Problem::NoAnswer));
}

#[test]
fn a_code_works_for_one_device_only() {
    let folder = Folder::new("once");
    let sender = Device::send(vec![folder.live_photo()], Relay::Off, Timing::default());
    let code = sender.code();
    let first = Device::receive(&code, &folder.staging(), ALL, Relay::Off);
    let Event::PairingRequest { .. } = sender.next() else { panic!() };
    let second = Device::receive(&code, &folder.staging(), ALL, Relay::Off);
    sender.session.answer(true);
    assert!(matches!(first.end().0, Event::Completed { .. }));
    assert!(matches!(sender.end().0, Event::Completed { .. }));
    assert!(matches!(second.end().0, Event::Failed { .. }));
}

/// The code with another secret in it.
fn with_wrong_secret(code: &str) -> String {
    let (prefix, body) = code.rsplit_once(':').unwrap();
    let mut letters: Vec<char> = body.chars().collect();
    letters[60] = if letters[60] == 'A' { 'B' } else { 'A' };
    format!("{prefix}:{}", letters.into_iter().collect::<String>())
}

#[test]
fn three_wrong_secrets_end_the_session() {
    let folder = Folder::new("wrong");
    let sender = Device::send(vec![folder.motion_photo()], Relay::Off, Timing::default());
    let wrong = with_wrong_secret(&sender.code());
    for _ in 0..3 {
        assert_eq!(Device::receive(&wrong, &folder.staging(), ALL, Relay::Off).failure(), Problem::Refused);
    }
    assert_eq!(sender.failure(), Problem::Refused);
}

#[test]
fn a_wrong_secret_does_not_block_the_right_one() {
    let folder = Folder::new("recover");
    let sender = Device::send(vec![folder.motion_photo()], Relay::Off, Timing::default());
    let code = sender.code();
    assert_eq!(Device::receive(&with_wrong_secret(&code), &folder.staging(), ALL, Relay::Off).failure(), Problem::Refused);
    let receiver = Device::receive(&code, &folder.staging(), ALL, Relay::Off);
    let Event::PairingRequest { .. } = sender.next() else { panic!() };
    sender.session.answer(true);
    assert!(matches!(receiver.end().0, Event::Completed { .. }));
}

#[test]
fn stopping_in_the_middle_leaves_nothing_behind() {
    let folder = Folder::new("stop");
    let video = folder.file("long.mp4", b"\0\0\0\x18ftypisom", 300_000_000);
    let offer = Offer { kind: Kind::Video, files: vec![video] };
    let (sender, receiver) = pair(vec![offer], &folder, ALL, Relay::Off);
    sender.session.answer(true);
    while !matches!(receiver.next(), Event::Transferring { bytes_done: 1.., .. }) {}
    assert_eq!(folder.leftovers(), 1);
    receiver.session.cancel();
    assert_eq!(receiver.end().0, Event::Cancelled);
    assert_eq!(sender.failure(), Problem::Interrupted);
    assert_eq!(folder.leftovers(), 0);
}

#[test]
fn a_file_of_another_kind_is_not_kept() {
    let folder = Folder::new("fake");
    let offer = Offer { kind: Kind::MotionPhoto, files: vec![folder.file("virus.jpg", b"MZ\x90\0", 100_000)] };
    let (sender, receiver) = pair(vec![offer], &folder, ALL, Relay::Off);
    sender.session.answer(true);
    assert_eq!((receiver.failure(), sender.failure()), (Problem::Damaged, Problem::Damaged));
    assert_eq!(folder.leftovers(), 0);
}

#[test]
fn files_that_cannot_be_sent_are_refused_at_once() {
    let folder = Folder::new("refuse");
    let try_offers = |offers| start_send(offers, String::new(), Relay::Off, Timing::default(), |_| {}).err();
    let offer = |files| vec![Offer { kind: Kind::Video, files }];
    assert_eq!(try_offers(offer(vec![folder.0.join("missing.mp4")])), Some(Problem::Unreadable));
    assert_eq!(try_offers(offer(vec![folder.file("notes.txt", b"", 10)])), Some(Problem::Unsupported));
    assert_eq!(try_offers(vec![]), Some(Problem::Unsupported));
}
