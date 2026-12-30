use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr};
use tokio::sync::watch;
use tokio::time::timeout;

use crate::devices::{self, Me, Meeting, Saved, MAX_DEVICES};
use crate::ticket::Token;
use crate::wire::{self, Channel, FromSender, Hello, ItemInfo, Manifest, Ready, Receipt};
use crate::{files, net, ticket, Event, Item, Kind, Offer, Problem, Relay};

/// Enough for a slow phone network. A device that connects and says nothing must not block the sender.
pub(crate) const HELLO_LIMIT: Duration = Duration::from_secs(15);
/// Twice, because the network can change just now.
const CONNECT_LIMIT: Duration = Duration::from_secs(20);
/// The app may not be open there yet, so a remembered device is called again and again.
const CALL_LIMIT: Duration = Duration::from_secs(8);
const CALL_PAUSE: Duration = Duration::from_millis(500);
pub(crate) const GOODBYE_LIMIT: Duration = Duration::from_secs(5);
const REASON_LIMIT: Duration = Duration::from_secs(1);
const MAX_WRONG_PROOFS: usize = 3;
const PROGRESS_STEP: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// How long the code can be used, and how long a remembered device is waited for.
    pub code: Duration,
    /// How long a person may take for an answer.
    pub answer: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { code: Duration::from_secs(300), answer: Duration::from_secs(90) }
    }
}

pub(crate) type Observer = Arc<dyn Fn(Event) + Send + Sync>;

/// A transfer at work in the background. It ends by itself; dropping this value does not stop it.
pub struct Session {
    cancelled: watch::Sender<bool>,
    answer: watch::Sender<Option<Answer>>,
    network: watch::Sender<()>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Answer {
    pub allow: bool,
    /// At the sender: remember the receiver. At an inbox: do not ask about this sender again.
    pub remember: bool,
}

impl Session {
    /// The person at the sender compared the digits. Only the first answer counts. With `remember` this receiver
    /// gets the next things without that question.
    pub fn answer(&self, allow: bool, remember: bool) {
        let new = Answer { allow, remember };
        self.answer.send_if_modified(|answer| answer.is_none() && answer.replace(new).is_none());
    }

    /// The device went from Wi-Fi to 5G or back. Phones have to say so; on a computer the library sees it.
    pub fn network_changed(&self) {
        self.network.send_replace(());
    }

    pub fn cancel(&self) {
        self.cancelled.send_replace(true);
    }
}

/// Offers things to one device. Files that cannot be sent are refused at once. `to` is the `id` of a remembered device,
/// which is called; without it there is a new code for any device.
pub fn start_send(
    items: Vec<Item>,
    me: Me,
    to: Option<&str>,
    relay: Relay,
    timing: Timing,
    observer: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Session, Problem> {
    let parcel = Parcel::new(items)?;
    let known = match to {
        Some(id) => Some(devices::find(&me.devices, id).ok_or(Problem::Absent)?),
        None => None,
    };
    start(relay, observer, move |endpoint, answer, observer| async move {
        let (peer, token) = match &known {
            Some(saved) => {
                let Meeting { identity, token } = Meeting::there(saved).ok_or(Problem::Absent)?;
                observer(Event::WaitingFor { device_name: saved.name.clone() });
                let there = net::meeting_place(relay, identity.public())?;
                match timeout(timing.code, call(&endpoint, &there, &token)).await {
                    Ok(peer) => (peer, token),
                    Err(_) if relay == Relay::Standard && !net::is_online(&endpoint).await => return Err(Problem::Offline),
                    Err(_) => return Err(Problem::Absent),
                }
            }
            None => {
                let token = ticket::new_token()?;
                net::settle(&endpoint, relay).await?;
                let ticket = ticket::encode(&endpoint.addr(), &token);
                observer(Event::Waiting { ticket, expires_in_sec: timing.code.as_secs() });
                let peer = timeout(timing.code, wait_for_receiver(&endpoint, &token)).await;
                (peer.map_err(|_| Problem::Expired)??, token)
            }
        };
        let connection = peer.connection.clone();
        let result = tokio::select! {
            result = deliver(peer, &parcel, &me, known, &token, answer, timing, &observer) => result,
            // A second device hears at once that the code is used.
            _ = async { while let Some(late) = endpoint.accept().await { late.refuse() } } => Err(Problem::Interrupted),
        };
        finish(result, &connection).await
    })
}

/// One form with the size of each file.
type Form = (Offer, Vec<files::FileInfo>);

/// What is sent, already checked: the title and the forms of everything.
struct Parcel(Vec<(String, Vec<Form>)>);

impl Parcel {
    fn new(items: Vec<Item>) -> Result<Self, Problem> {
        if items.is_empty() || items.iter().any(|item| item.offers.is_empty()) {
            return Err(Problem::Unsupported);
        }
        if items.len() > files::MAX_ITEMS {
            return Err(Problem::TooLarge);
        }
        let describe = |offer: Offer| files::describe(&offer).map(|files| (offer, files));
        let item = |item: Item| {
            let forms = item.offers.into_iter().map(describe).collect::<Result<_, _>>()?;
            Ok((files::plain_line(&item.title), forms))
        };
        items.into_iter().map(item).collect::<Result<_, _>>().map(Self)
    }

    /// Everything in the form the receiver likes best.
    fn for_receiver(&self, accepts: &[Kind]) -> Result<(Vec<&Offer>, Vec<ItemInfo>), Problem> {
        let choose = |(title, forms): &(String, Vec<Form>)| {
            let index = accepts.iter().find_map(|kind| forms.iter().position(|(offer, _)| offer.kind == *kind))?;
            Some((index, ItemInfo { kind: forms[index].0.kind, title: title.clone(), files: forms[index].1.clone() }))
        };
        let mut chosen = (Vec::new(), Vec::new());
        for item in &self.0 {
            let (index, info) = choose(item).ok_or(Problem::Unsupported)?;
            chosen.0.push(&item.1[index].0);
            chosen.1.push(info);
        }
        files::check_all(&chosen.1)?;
        Ok(chosen)
    }
}

/// The sender's side after both are connected. `known` is set when a remembered device was called.
#[allow(clippy::too_many_arguments)]
async fn deliver(
    peer: Peer,
    parcel: &Parcel,
    me: &Me,
    known: Option<Saved>,
    token: &Token,
    answer: watch::Receiver<Option<Answer>>,
    timing: Timing,
    observer: &Observer,
) -> Result<Event, Problem> {
    let Peer { connection, mut send, mut recv, hello, channel } = peer;
    let was_called = known.is_some();
    let saved = known.or_else(|| {
        devices::load(&me.devices).into_iter().find(|one| {
            let is_it = |key| hello.marks.iter().take(MAX_DEVICES).any(|mark| channel.is_mark(&key, mark));
            one.key().is_some_and(is_it)
        })
    });
    let (offers, infos) = parcel.for_receiver(&hello.accepts)?;
    let receiver = files::plain_line(&hello.device_name);
    let is_known = saved.as_ref().is_some_and(|one| one.is_trusted);
    wire::send(&mut send, &FromSender::Paired { is_known, proof: channel.sender_proof(token) }).await?;
    let mut remember = false;
    if !is_known {
        observer(Event::PairingRequest { device_name: receiver.clone(), digits: channel.digits() });
        let answer = wait_for_answer(answer, timing.answer, &connection).await?;
        if !answer.allow {
            return Err(Problem::Declined);
        }
        // Nobody wants to compare digits for ever with a device that is in the list already.
        remember = answer.remember || was_called;
    }
    let remember_as = (remember && saved.is_none()).then(|| me.name.clone());
    wire::send(&mut send, &FromSender::Manifest(Manifest { remember_as, items: infos.clone() })).await?;
    if was_called {
        observer(Event::WaitingForAccept { device_name: receiver.clone() });
    }
    wire::receive::<Ready>(&mut recv).await?;
    net::wait_for_direct(&connection).await;

    let mut progress = Progress::new(observer, &connection, &infos);
    for (offer, info) in offers.iter().zip(&infos) {
        progress.next();
        for (path, file) in offer.files.iter().zip(&info.files) {
            files::send_file(path, file, &mut send, &mut |count| progress.add(count)).await?;
        }
    }
    wire::receive::<Receipt>(&mut recv).await?;
    if remember {
        // Not worth failing a transfer that is done: the digits are only compared once more.
        let _ = match saved {
            Some(one) => devices::trust(&me.devices, &one.id()),
            None => devices::remember(&me.devices, &receiver, &channel.lasting_key(), true),
        };
    }
    Ok(Event::Completed { count: infos.len() })
}

/// Fetches what the code stands for. Every item gets a new folder inside `staging`.
pub fn start_receive(
    code: &str,
    staging: PathBuf,
    me: Me,
    accepts: Vec<Kind>,
    relay: Relay,
    observer: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Session, Problem> {
    let (sender, token) = ticket::decode(code)?;
    start(relay, observer, move |endpoint, _, observer| async move {
        let connection = match connect(&endpoint, &sender).await {
            Some(connection) => connection,
            None if relay == Relay::Standard && !net::is_online(&endpoint).await => return Err(Problem::Offline),
            None => return Err(Problem::Unreachable),
        };
        let place = Place { me: &me, staging: &staging, accepts: &accepts };
        let taken = match Channel::new(&connection, sender.id, endpoint.id()) {
            Ok(channel) => take(&connection, channel, &token, place, None, &observer).await,
            Err(problem) => Err(problem),
        };
        finish(taken, &connection).await
    })
}

/// Where received things go, and what this device can use.
#[derive(Clone, Copy)]
pub(crate) struct Place<'a> {
    pub me: &'a Me,
    pub staging: &'a Path,
    pub accepts: &'a [Kind],
}

/// How the person at an inbox answers.
pub(crate) struct Question {
    /// The remembered device that calls.
    pub from: Saved,
    pub answer: watch::Receiver<Option<Answer>>,
    pub limit: Duration,
}

/// The receiver's side after both are connected. With `question` a remembered device called this one.
pub(crate) async fn take(
    connection: &Connection,
    channel: Channel,
    token: &Token,
    place: Place<'_>,
    question: Option<Question>,
    observer: &Observer,
) -> Result<Event, Problem> {
    let Place { me, staging, accepts } = place;
    let (mut send, mut recv) = connection.open_bi().await.map_err(|_| Problem::Interrupted)?;
    let known = if question.is_some() { vec![] } else { devices::load(&me.devices) };
    let hello = Hello {
        device_name: files::plain_line(&me.name),
        proof: channel.proof(token),
        accepts: accepts.to_vec(),
        marks: known.iter().filter_map(|one| Some(channel.mark(&one.key()?))).take(MAX_DEVICES).collect(),
    };
    wire::send(&mut send, &hello).await?;
    let FromSender::Paired { is_known, proof } = wire::receive(&mut recv).await? else { return Err(Problem::Damaged) };
    if !channel.is_sender_proof(token, &proof) {
        return Err(Problem::Refused);
    }
    if !is_known {
        observer(Event::WaitingForSender { digits: channel.digits() });
    }

    let FromSender::Manifest(manifest) = wire::receive(&mut recv).await? else { return Err(Problem::Damaged) };
    files::check_all(&manifest.items)?;
    if manifest.items.iter().any(|item| !accepts.contains(&item.kind)) {
        return Err(Problem::Unsupported);
    }
    let count = manifest.items.len();
    let mut always = None;
    if let Some(Question { from, answer, limit }) = question.filter(|question| !question.from.accepts_all) {
        let title = files::plain_line(&manifest.items[0].title);
        observer(Event::Incoming { device_name: from.name.clone(), title, count });
        let answer = wait_for_answer(answer, limit, connection).await?;
        if !answer.allow {
            return Err(Problem::Declined);
        }
        always = answer.remember.then(|| from.id());
    }
    wire::send(&mut send, &Ready {}).await?;

    let mut progress = Progress::new(observer, connection, &manifest.items);
    for item in &manifest.items {
        progress.next();
        let staged = files::Staging::new(staging)?;
        let mut arrived = Vec::new();
        for (index, info) in item.files.iter().enumerate() {
            arrived.push(staged.receive_file(index, info, &mut recv, &mut |count| progress.add(count)).await?);
        }
        staged.keep();
        observer(Event::Arrived { kind: item.kind, title: files::plain_line(&item.title), files: arrived });
    }
    wire::send(&mut send, &Receipt {}).await?;
    let _ = send.finish();
    // The sender closes the connection when it has read the receipt.
    let _ = timeout(GOODBYE_LIMIT, connection.closed()).await;
    if let Some(name) = &manifest.remember_as {
        // Sending there still asks, until the person at this device compares the digits too.
        let _ = devices::remember(&me.devices, &files::plain_line(name), &channel.lasting_key(), false);
    }
    if let Some(id) = always {
        let _ = devices::set_accepts_all(&me.devices, &id, true);
    }
    Ok(Event::Completed { count })
}

/// Tries again only when nobody answered: a clear no stays a no.
async fn connect(endpoint: &Endpoint, sender: &EndpointAddr) -> Option<Connection> {
    for _ in 0..2 {
        if let Ok(answer) = timeout(CONNECT_LIMIT, endpoint.connect(sender.clone(), wire::ALPN)).await {
            return answer.ok();
        }
    }
    None
}

/// Calls a remembered device until it is there.
async fn call(endpoint: &Endpoint, there: &EndpointAddr, token: &Token) -> Peer {
    loop {
        if let Ok(Ok(connection)) = timeout(CALL_LIMIT, endpoint.connect(there.clone(), wire::ALPN)).await {
            // It may be busy with another device and say nothing for a while.
            if let Ok(Some(peer)) = timeout(HELLO_LIMIT, greet(connection, endpoint)).await {
                if peer.channel.is_proof(token, &peer.hello.proof) {
                    return peer;
                }
            }
        }
        tokio::time::sleep(CALL_PAUSE).await;
    }
}

/// Tells the other side why it ended, or finds out what the other side said.
pub(crate) async fn finish(result: Result<Event, Problem>, connection: &Connection) -> Result<Event, Problem> {
    match result {
        Ok(event) => {
            connection.close(0u32.into(), b"");
            Ok(event)
        }
        Err(problem) => {
            if problem == Problem::Interrupted {
                // The streams end a moment before the reason arrives.
                let _ = timeout(REASON_LIMIT, connection.closed()).await;
            }
            let problem = wire::explain(connection, problem);
            wire::close(connection, problem);
            Err(problem)
        }
    }
}

/// A receiver that has said hello.
struct Peer {
    connection: Connection,
    send: SendStream,
    recv: RecvStream,
    hello: Hello,
    channel: Channel,
}

async fn greet(connection: Connection, endpoint: &Endpoint) -> Option<Peer> {
    let (send, mut recv) = connection.accept_bi().await.ok()?;
    let hello = wire::receive(&mut recv).await.ok()?;
    let channel = Channel::new(&connection, endpoint.id(), connection.remote_id()).ok()?;
    Some(Peer { connection, send, recv, hello, channel })
}

async fn wait_for_receiver(endpoint: &Endpoint, token: &Token) -> Result<Peer, Problem> {
    let mut wrong = 0;
    while wrong < MAX_WRONG_PROOFS {
        let incoming = endpoint.accept().await.ok_or(Problem::Interrupted)?;
        let greeting = async { greet(incoming.await.ok()?, endpoint).await };
        let Ok(Some(peer)) = timeout(HELLO_LIMIT, greeting).await else { continue };
        if peer.channel.is_proof(token, &peer.hello.proof) {
            return Ok(peer);
        }
        wire::close(&peer.connection, Problem::Refused);
        wrong += 1;
    }
    Err(Problem::Refused)
}

async fn wait_for_answer(
    mut answer: watch::Receiver<Option<Answer>>,
    limit: Duration,
    connection: &Connection,
) -> Result<Answer, Problem> {
    let answered = async { answer.wait_for(Option::is_some).await.ok().and_then(|answer| *answer) };
    tokio::select! {
        answer = timeout(limit, answered) => answer.map_err(|_| Problem::NoAnswer)?.ok_or(Problem::Interrupted),
        _ = connection.closed() => Err(Problem::Interrupted),
    }
}

struct Progress<'a> {
    observer: &'a Observer,
    connection: &'a Connection,
    done: u64,
    total: u64,
    item: usize,
    count: usize,
    shown: Instant,
}

impl<'a> Progress<'a> {
    fn new(observer: &'a Observer, connection: &'a Connection, items: &[ItemInfo]) -> Self {
        let total = items.iter().flat_map(|item| &item.files).map(|file| file.size).sum();
        Self { observer, connection, done: 0, total, item: 0, count: items.len(), shown: Instant::now() }
    }

    fn next(&mut self) {
        self.item += 1;
        self.show();
    }

    fn add(&mut self, count: u64) {
        self.done += count;
        if self.done == self.total || self.shown.elapsed() >= PROGRESS_STEP {
            self.shown = Instant::now();
            self.show();
        }
    }

    fn show(&self) {
        let link = net::link(self.connection);
        (self.observer)(Event::Transferring {
            bytes_done: self.done,
            bytes_total: self.total,
            item: self.item,
            count: self.count,
            link,
        });
    }
}

/// Runs a session on a thread of its own, so the apps need no async runtime. The last event is always `Completed`,
/// `Failed` or `Cancelled`, and it comes after everything is closed and unfinished files are deleted.
fn start<Work>(
    relay: Relay,
    observer: impl Fn(Event) + Send + Sync + 'static,
    work: impl FnOnce(Endpoint, watch::Receiver<Option<Answer>>, Observer) -> Work + Send + 'static,
) -> Result<Session, Problem>
where
    Work: Future<Output = Result<Event, Problem>>,
{
    let observer: Observer = Arc::new(observer);
    let (cancelled, mut stop) = watch::channel(false);
    let (answer, answers) = watch::channel(None);
    let (network, mut changes) = watch::channel(());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("livephoto-p2p")
        .enable_all()
        .build()
        .map_err(|_| Problem::Storage)?;
    // Kept here so that a dropped `Session` does not look like an answer or a stop.
    let kept = (cancelled.clone(), answer.clone(), network.clone());
    std::thread::Builder::new()
        .name("livephoto-p2p".into())
        .spawn(move || {
            let _kept = kept;
            let last = runtime.block_on(async {
                let mut stopped = std::pin::pin!(async move { drop(stop.wait_for(|stop| *stop).await) });
                let endpoint = tokio::select! {
                    endpoint = net::endpoint(relay, None) => match endpoint {
                        Ok(endpoint) => endpoint,
                        Err(code) => return Event::Failed { code },
                    },
                    _ = &mut stopped => return Event::Cancelled,
                };
                let last = tokio::select! {
                    result = work(endpoint.clone(), answers, observer.clone()) => {
                        result.unwrap_or_else(|code| Event::Failed { code })
                    }
                    _ = &mut stopped => Event::Cancelled,
                    // Never ends before the others, because `kept` holds the other side.
                    _ = async { while changes.changed().await.is_ok() { endpoint.network_change().await } } => Event::Cancelled,
                };
                let _ = timeout(GOODBYE_LIMIT, endpoint.close()).await;
                last
            });
            runtime.shutdown_timeout(Duration::from_secs(1));
            observer(last);
        })
        .map_err(|_| Problem::Storage)?;
    Ok(Session { cancelled, answer, network })
}
