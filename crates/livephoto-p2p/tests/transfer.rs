//! Two devices in one process, without a relay. `over_the_internet` uses the real relays and runs only when asked.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use livephoto_p2p::{
    forget_device, remembered_devices, start_inbox, start_receive, start_send, Event, Inbox, Item, Kind, Me, Offer, Problem, Relay, Session,
    Timing,
};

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

fn me(name: &str, folder: &Path) -> Me {
    Me { name: name.into(), devices: folder.join("devices.json") }
}

fn item(offers: Vec<Offer>) -> Vec<Item> {
    vec![Item { title: "Sunset".into(), offers }]
}

struct Device {
    session: Session,
    events: Receiver<Event>,
}

impl Device {
    fn send(offers: Vec<Offer>, relay: Relay, timing: Timing) -> Self {
        Self::send_as(me("My Mac", Path::new("/nowhere")), None, offers, relay, timing)
    }

    fn send_as(me: Me, to: Option<&str>, offers: Vec<Offer>, relay: Relay, timing: Timing) -> Self {
        let (sender, events) = channel();
        let session = start_send(item(offers), me, to, relay, timing, move |event| drop(sender.send(event))).unwrap();
        Self { session, events }
    }

    fn receive(code: &str, staging: &Path, accepts: &[Kind], relay: Relay) -> Self {
        Self::receive_as(me("My Phone", Path::new("/nowhere")), code, staging, accepts, relay)
    }

    fn receive_as(me: Me, code: &str, staging: &Path, accepts: &[Kind], relay: Relay) -> Self {
        let (sender, events) = channel();
        let tell = move |event| drop(sender.send(event));
        let session = start_receive(code, staging.into(), me, accepts.into(), relay, tell).unwrap();
        Self { session, events }
    }

    fn next(&self) -> Event {
        self.events.recv_timeout(LIMIT).expect("an event")
    }

    fn arrival(&self) -> (Kind, String, Vec<PathBuf>) {
        loop {
            match self.next() {
                Event::Arrived { kind, title, files } => return (kind, title, files),
                Event::Transferring { .. } => {}
                other => panic!("{other:?}"),
            }
        }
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
    sender.session.answer(true, false);
    let total = 1_800_123 + 7_400_001;
    let (kind, title, files) = receiver.arrival();
    assert_eq!((kind, title.as_str()), (Kind::LivePhoto, "Sunset"));
    assert_eq!(receiver.end().0, Event::Completed { count: 1 });
    assert_eq!(sender.end(), (Event::Completed { count: 1 }, total));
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

/// Sends one photo and tells whether the sender was asked to compare the digits.
fn was_asked(folder: &Folder, from: &Me, to: &Me, remember: bool, relay: Relay) -> bool {
    let sender = Device::send_as(from.clone(), None, vec![folder.motion_photo()], relay, Timing::default());
    let receiver = Device::receive_as(to.clone(), &sender.code(), &folder.staging(), ALL, relay);
    sender.session.network_changed();
    receiver.session.network_changed();
    finish(&sender, &receiver, remember)
}

fn finish(sender: &Device, receiver: &Device, remember: bool) -> bool {
    let mut asked = [false; 2];
    loop {
        match sender.next() {
            Event::PairingRequest { .. } => {
                asked[0] = true;
                sender.session.answer(true, remember);
            }
            Event::Transferring { .. } => {}
            Event::Completed { .. } => break,
            other => panic!("{other:?}"),
        }
    }
    loop {
        match receiver.next() {
            Event::WaitingForSender { .. } => asked[1] = true,
            Event::Transferring { .. } | Event::Arrived { .. } => {}
            Event::Completed { .. } => break,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(asked[0], asked[1]);
    asked[0]
}

fn remembering(relay: Relay, name: &str) {
    let folder = Folder::new(name);
    let (mac, phone) = (me("Mac", &folder.0.join("mac")), me("Phone", &folder.0.join("phone")));
    let stranger = me("Phone", &folder.0.join("stranger"));
    assert!(was_asked(&folder, &mac, &phone, false, relay));
    assert!(was_asked(&folder, &mac, &phone, true, relay), "not remembered without a choice");
    assert!(!was_asked(&folder, &mac, &phone, false, relay));
    assert!(was_asked(&folder, &mac, &stranger, false, relay), "a name proves nothing");

    // The phone did not choose anything yet, and choosing does not make a second entry.
    assert!(was_asked(&folder, &phone, &mac, true, relay));
    assert!(!was_asked(&folder, &phone, &mac, false, relay));
    let list = remembered_devices(&mac.devices);
    assert_eq!((list.len(), list[0].name.as_str()), (1, "Phone"));
    assert_eq!(remembered_devices(&phone.devices)[0].name, "Mac");

    forget_device(&mac.devices, &list[0].id).unwrap();
    assert!(was_asked(&folder, &mac, &phone, false, relay));
    assert!(was_asked(&folder, &phone, &mac, false, relay), "forgetting works in both directions");
}

struct Listening {
    inbox: Inbox,
    events: Receiver<Event>,
}

impl Listening {
    fn new(me: &Me, staging: &Path, relay: Relay, timing: Timing) -> Self {
        let (sender, events) = channel();
        let tell = move |event| drop(sender.send(event));
        Self { inbox: start_inbox(staging.into(), me.clone(), ALL.into(), relay, timing, tell).unwrap(), events }
    }

    /// Everything until the last event, without the progress. Accepts when it is asked.
    fn whole(&self, always: bool) -> Vec<Event> {
        let mut all = Vec::new();
        loop {
            let event = self.events.recv_timeout(LIMIT).expect("an event");
            match &event {
                Event::Transferring { .. } => continue,
                Event::Incoming { .. } => self.inbox.answer(true, always),
                _ => {}
            }
            let is_last = matches!(event, Event::Completed { .. } | Event::Failed { .. } | Event::Cancelled);
            all.push(event);
            if is_last {
                return all;
            }
        }
    }
}

/// Two devices that have met once. Nothing is kept but the two files, as after closing and opening both apps.
fn friends(folder: &Folder, relay: Relay) -> (Me, Me) {
    let (mac, phone) = (me("Mac", &folder.0.join("mac")), me("Phone", &folder.0.join("phone")));
    assert!(was_asked(folder, &mac, &phone, true, relay));
    (mac, phone)
}

fn only_id(me: &Me) -> String {
    let list = remembered_devices(&me.devices);
    assert_eq!(list.len(), 1);
    list[0].id.clone()
}

fn asks(events: &[Event]) -> bool {
    events.iter().any(|event| matches!(event, Event::Incoming { .. }))
}

fn pushing(relay: Relay, name: &str) {
    let folder = Folder::new(name);
    let (mac, phone) = friends(&folder, relay);
    let send = |from: &Me| Device::send_as(from.clone(), Some(&only_id(from)), vec![folder.live_photo(), folder.motion_photo()], relay, Timing::default());

    // The sender calls before the app is open there. The phone chose nothing yet, so it compares the digits once.
    let sender = send(&phone);
    assert_eq!(sender.next(), Event::WaitingFor { device_name: "Mac".into() });
    let inbox = Listening::new(&mac, &folder.staging(), relay, Timing::default());
    let Event::PairingRequest { device_name, digits } = sender.next() else { panic!() };
    assert_eq!(device_name, "Mac");
    sender.session.answer(true, false);
    let events = inbox.whole(false);
    assert_eq!(events[0], Event::WaitingForSender { digits });
    assert_eq!(events[1], Event::Incoming { device_name: "Phone".into(), title: "Sunset".into(), count: 1 });
    assert!(matches!(&events[2], Event::Arrived { kind: Kind::LivePhoto, files, .. } if files.len() == 2));
    assert_eq!(events[3..], [Event::Completed { count: 1 }]);
    assert_eq!(sender.next(), Event::WaitingForAccept { device_name: "Mac".into() });
    assert_eq!(sender.end().0, Event::Completed { count: 1 });

    // From now on no digits, and after "do not ask again" no question either. The inbox stays open all the time.
    for (always, is_asked) in [(true, true), (false, false)] {
        let sender = send(&phone);
        let events = inbox.whole(always);
        assert!(!events.iter().any(|event| matches!(event, Event::WaitingForSender { .. })));
        assert_eq!(asks(&events), is_asked);
        assert_eq!(sender.end().0, Event::Completed { count: 1 });
    }

    // The other way at the same time as the first inbox is open.
    let other = Listening::new(&phone, &folder.staging(), relay, Timing::default());
    let sender = send(&mac);
    assert!(asks(&other.whole(false)), "one device's choice does not count for the other");
    assert_eq!(sender.end().0, Event::Completed { count: 1 });
}

#[test]
fn a_remembered_device_is_called() {
    pushing(Relay::Off, "push");
}

#[test]
#[ignore = "needs the internet and the public relays"]
fn calling_over_the_internet() {
    pushing(Relay::Standard, "push-internet");
}

#[test]
fn an_inbox_can_say_no_or_nothing_and_goes_on() {
    let folder = Folder::new("inbox-no");
    let (mac, phone) = friends(&folder, Relay::Off);
    let short = Timing { answer: Duration::from_secs(2), ..Timing::default() };
    let inbox = Listening::new(&phone, &folder.staging(), Relay::Off, short);
    let before = folder.leftovers();
    let send = || Device::send_as(mac.clone(), Some(&only_id(&mac)), vec![folder.motion_photo()], Relay::Off, Timing::default());
    let question = || while !matches!(inbox.events.recv_timeout(LIMIT).unwrap(), Event::Incoming { .. }) {};
    let last = || inbox.events.recv_timeout(LIMIT).unwrap();

    let sender = send();
    question();
    inbox.inbox.answer(false, true);
    assert_eq!((last(), sender.failure()), (Event::Failed { code: Problem::Declined }, Problem::Declined));

    let sender = send();
    question();
    assert_eq!((last(), sender.failure()), (Event::Failed { code: Problem::NoAnswer }, Problem::NoAnswer));

    let sender = send();
    question();
    sender.session.cancel();
    assert_eq!(last(), Event::Failed { code: Problem::Interrupted });

    let sender = send();
    question();
    inbox.inbox.stop();
    assert_eq!((last(), sender.failure()), (Event::Cancelled, Problem::Interrupted));
    assert_eq!(folder.leftovers(), before);
    assert!(!remembered_devices(&phone.devices)[0].accepts_all);

    let sender = send();
    assert!(asks(&inbox.whole(false)));
    assert_eq!(sender.end().0, Event::Completed { count: 1 });
}

#[test]
fn an_inbox_follows_the_list_of_devices() {
    let folder = Folder::new("inbox-list");
    let phone = me("Phone", &folder.0.join("phone"));
    let inbox = Listening::new(&phone, &folder.staging(), Relay::Off, Timing::default());
    let mac = me("Mac", &folder.0.join("mac"));
    assert!(was_asked(&folder, &mac, &phone, true, Relay::Off));
    let id = only_id(&mac);
    let send = |timing| Device::send_as(mac.clone(), Some(&id), vec![folder.motion_photo()], Relay::Off, timing);
    let sender = send(Timing::default());
    assert!(asks(&inbox.whole(false)));
    assert_eq!(sender.end().0, Event::Completed { count: 1 });

    forget_device(&phone.devices, &only_id(&phone)).unwrap();
    let short = Timing { code: Duration::from_secs(3), ..Timing::default() };
    assert_eq!(send(short).failure(), Problem::Absent);
    assert!(inbox.events.recv_timeout(Duration::from_millis(100)).is_err(), "a stranger is not even shown");

    forget_device(&mac.devices, &id).unwrap();
    let again = start_send(item(vec![folder.motion_photo()]), mac, Some(&id), Relay::Off, short, |_| {});
    assert_eq!(again.err(), Some(Problem::Absent));
}

#[test]
fn several_things_go_in_one_transfer_and_whole_ones_are_kept() {
    let folder = Folder::new("batch");
    let photo = |number: usize| {
        let file = folder.file(&format!("{number}.jpg"), &[0xFF, 0xD8, 0xFF, 0xE1], 1_000_000 + number);
        Item { title: format!("Photo {number}"), offers: vec![Offer { kind: Kind::MotionPhoto, files: vec![file] }] }
    };
    let send = |items| {
        let (sender, events) = channel();
        let tell = move |event| drop(sender.send(event));
        let session = start_send(items, me("Mac", Path::new("/nowhere")), None, Relay::Off, Timing::default(), tell);
        session.map(|session| Device { session, events })
    };
    let all_but_last = |device: &Device| {
        let mut titles = Vec::new();
        loop {
            match device.next() {
                Event::Arrived { title, files, .. } => {
                    assert!(files[0].exists());
                    titles.push(title);
                }
                Event::Transferring { item, count, .. } => assert!((1..=count).contains(&item)),
                Event::WaitingForSender { .. } => {}
                last => return (titles, last),
            }
        }
    };
    let sender = send((0..20).map(photo).collect()).unwrap();
    let receiver = Device::receive(&sender.code(), &folder.staging(), ALL, Relay::Off);
    let Event::PairingRequest { .. } = sender.next() else { panic!() };
    sender.session.answer(true, false);
    let (titles, last) = all_but_last(&receiver);
    assert_eq!((titles.len(), titles[19].as_str(), last), (20, "Photo 19", Event::Completed { count: 20 }));
    assert_eq!(sender.end().0, Event::Completed { count: 20 });

    // The third one is not a photo at all.
    let mut items: Vec<_> = (0..5).map(photo).collect();
    items[2].offers[0].files[0] = folder.file("fake.jpg", b"MZ", 1000);
    let sender = send(items).unwrap();
    let receiver = Device::receive(&sender.code(), &folder.staging(), ALL, Relay::Off);
    let Event::PairingRequest { .. } = sender.next() else { panic!() };
    sender.session.answer(true, false);
    assert_eq!(all_but_last(&receiver), (vec!["Photo 0".into(), "Photo 1".into()], Event::Failed { code: Problem::Damaged }));
    assert_eq!(sender.failure(), Problem::Damaged);
    assert_eq!(folder.leftovers(), 22);

    assert_eq!(send((0..51).map(photo).collect()).err(), Some(Problem::TooLarge));
    assert_eq!(send(vec![]).err(), Some(Problem::Unsupported));
}

#[test]
fn a_remembered_device_is_not_asked_again() {
    remembering(Relay::Off, "remember");
}

#[test]
#[ignore = "needs the internet and the public relays"]
fn remembering_over_the_internet() {
    remembering(Relay::Standard, "remember-internet");
}

#[test]
fn a_declined_or_broken_transfer_is_not_remembered() {
    let folder = Folder::new("not-remembered");
    let (mac, phone) = (me("Mac", &folder.0.join("mac")), me("Phone", &folder.0.join("phone")));
    let fake = Offer { kind: Kind::MotionPhoto, files: vec![folder.file("fake.jpg", b"MZ", 1000)] };
    for (offer, allow) in [(folder.motion_photo(), false), (fake, true)] {
        let sender = Device::send_as(mac.clone(), None, vec![offer], Relay::Off, Timing::default());
        let receiver = Device::receive_as(phone.clone(), &sender.code(), &folder.staging(), ALL, Relay::Off);
        let Event::PairingRequest { .. } = sender.next() else { panic!() };
        sender.session.answer(allow, true);
        sender.failure();
        receiver.failure();
        assert!(remembered_devices(&mac.devices).is_empty() && remembered_devices(&phone.devices).is_empty());
    }
}

#[test]
fn the_receiver_gets_the_form_it_can_use() {
    let folder = Folder::new("form");
    let (sender, receiver) =
        pair(vec![folder.live_photo(), folder.motion_photo()], &folder, &[Kind::MotionPhoto, Kind::Video], Relay::Off);
    sender.session.answer(true, false);
    let (kind, _, files) = receiver.arrival();
    assert_eq!((kind, files.len()), (Kind::MotionPhoto, 1));

    let sender = Device::send(vec![folder.live_photo()], Relay::Off, Timing::default());
    let receiver = Device::receive(&sender.code(), &folder.staging(), &[Kind::Video], Relay::Off);
    assert_eq!((sender.failure(), receiver.failure()), (Problem::Unsupported, Problem::Unsupported));
}

#[test]
fn nothing_leaves_the_sender_when_it_says_no() {
    let folder = Folder::new("no");
    let (sender, receiver) = pair(vec![folder.live_photo()], &folder, ALL, Relay::Off);
    sender.session.answer(false, false);
    sender.session.answer(true, false);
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
    sender.session.answer(true, false);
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
    sender.session.answer(true, false);
    assert!(matches!(receiver.end().0, Event::Completed { .. }));
}

#[test]
fn stopping_in_the_middle_leaves_nothing_behind() {
    let folder = Folder::new("stop");
    let video = folder.file("long.mp4", b"\0\0\0\x18ftypisom", 300_000_000);
    let offer = Offer { kind: Kind::Video, files: vec![video] };
    let (sender, receiver) = pair(vec![offer], &folder, ALL, Relay::Off);
    sender.session.answer(true, false);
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
    sender.session.answer(true, false);
    assert_eq!((receiver.failure(), sender.failure()), (Problem::Damaged, Problem::Damaged));
    assert_eq!(folder.leftovers(), 0);
}

#[test]
fn files_that_cannot_be_sent_are_refused_at_once() {
    let folder = Folder::new("refuse");
    let try_offers = |offers| start_send(item(offers), me("", &folder.0), None, Relay::Off, Timing::default(), |_| {}).err();
    let offer = |files| vec![Offer { kind: Kind::Video, files }];
    assert_eq!(try_offers(offer(vec![folder.0.join("missing.mp4")])), Some(Problem::Unreadable));
    assert_eq!(try_offers(offer(vec![folder.file("notes.txt", b"", 10)])), Some(Problem::Unsupported));
    assert_eq!(try_offers(vec![]), Some(Problem::Unsupported));
}
