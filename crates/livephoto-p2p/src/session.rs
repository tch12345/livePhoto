use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointAddr, SecretKey};
use tokio::sync::watch;
use tokio::time::timeout;

use crate::devices::{self, Me, Meeting, MAX_DEVICES};
use crate::ticket::Token;
use crate::wire::{self, Channel, FromSender, Hello, Manifest, Receipt};
use crate::{files, net, ticket, Event, Kind, Offer, Problem, Relay};

/// Enough for a slow phone network. A device that connects and says nothing must not block the sender.
const HELLO_LIMIT: Duration = Duration::from_secs(15);
/// Twice, because the network can change just now.
const CONNECT_LIMIT: Duration = Duration::from_secs(20);
/// A remembered sender may not be there yet, so the receiver calls again and again.
const CALL_LIMIT: Duration = Duration::from_secs(8);
const CALL_PAUSE: Duration = Duration::from_millis(500);
const GOODBYE_LIMIT: Duration = Duration::from_secs(5);
const MAX_WRONG_PROOFS: usize = 3;
const PROGRESS_STEP: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// How long the code can be used, and how long a remembered device is waited for.
    pub code: Duration,
    /// How long the sender may look at the six digits.
    pub answer: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { code: Duration::from_secs(300), answer: Duration::from_secs(90) }
    }
}

type Observer = Arc<dyn Fn(Event) + Send + Sync>;

/// A transfer at work in the background. It ends by itself; dropping this value does not stop it.
pub struct Session {
    cancelled: watch::Sender<bool>,
    answer: watch::Sender<Option<Answer>>,
    network: watch::Sender<()>,
}

#[derive(Debug, Clone, Copy)]
struct Answer {
    allow: bool,
    remember: bool,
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

/// Where to get something from.
#[derive(Debug, Clone)]
pub enum Source {
    /// The one-time code of the sender.
    Code(String),
    /// The `id` of a remembered device. It has to send to this one, now or within the time.
    Device(String),
}

/// Offers one thing in several forms, best first. Files that cannot be sent are refused at once. `to` is the `id`
/// of a remembered device; without it there is a new code for any device.
pub fn start_send(
    offers: Vec<Offer>,
    title: String,
    me: Me,
    to: Option<&str>,
    relay: Relay,
    timing: Timing,
    observer: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Session, Problem> {
    let offers = offers
        .into_iter()
        .map(|offer| files::describe(&offer).map(|files| (offer, files)))
        .collect::<Result<Vec<_>, _>>()?;
    if offers.is_empty() {
        return Err(Problem::Unsupported);
    }
    let (name, identity, token) = match to {
        Some(id) => {
            let (name, Meeting { identity, token }) = devices::find(&me.devices, id)?;
            (Some(name), Some(identity), token)
        }
        None => (None, None, ticket::new_token()?),
    };
    start(relay, identity, observer, move |endpoint, answer, observer| async move {
        net::settle(&endpoint, relay).await?;
        let too_late = if name.is_some() { Problem::Absent } else { Problem::Expired };
        observer(match name {
            Some(device_name) => Event::WaitingFor { device_name },
            None => {
                Event::Waiting { ticket: ticket::encode(&endpoint.addr(), &token), expires_in_sec: timing.code.as_secs() }
            }
        });
        let peer = tokio::time::timeout(timing.code, wait_for_receiver(&endpoint, &token));
        let (connection, mut stream, hello, channel) = peer.await.map_err(|_| too_late)??;
        // One use: nobody else can come in, and the secret is gone.
        drop(token);
        let done = async {
            let (offer, list) = hello
                .accepts
                .iter()
                .find_map(|kind| offers.iter().find(|(offer, _)| offer.kind == *kind))
                .ok_or(Problem::Unsupported)?;
            let receiver = files::plain_line(&hello.device_name);
            let saved = devices::load(&me.devices).into_iter().find(|one| {
                let is_it = |key| hello.marks.iter().take(MAX_DEVICES).any(|mark| channel.is_mark(&key, mark));
                one.key().is_some_and(is_it)
            });
            let is_known = saved.as_ref().is_some_and(|one| one.is_trusted);
            wire::send(&mut stream.0, &FromSender::Paired { is_known }).await?;
            let mut remember = false;
            if !is_known {
                observer(Event::PairingRequest { device_name: receiver.clone(), digits: channel.digits() });
                let answer = wait_for_answer(answer, timing.answer, &connection).await?;
                if !answer.allow {
                    return Err(Problem::Declined);
                }
                remember = answer.remember;
            }
            let remember_as = (remember && saved.is_none()).then(|| me.name.clone());
            let manifest = Manifest { kind: offer.kind, title: files::plain_line(&title), remember_as, files: list.clone() };
            let mut progress = Progress::new(&observer, &connection, list.iter().map(|file| file.size).sum());
            wire::send(&mut stream.0, &FromSender::Manifest(manifest)).await?;
            for (path, info) in offer.files.iter().zip(list) {
                files::send_file(path, info, &mut stream.0, &mut |count| progress.add(count)).await?;
            }
            wire::receive::<Receipt>(&mut stream.1).await?;
            if remember {
                // Not worth failing a transfer that is done: the digits are only compared once more.
                let key = saved.and_then(|one| one.key()).unwrap_or_else(|| channel.lasting_key());
                let _ = devices::remember(&me.devices, &receiver, &key, true);
            }
            Ok(Event::Completed { kind: offer.kind, title: files::plain_line(&title), files: vec![] })
        };
        let result = tokio::select! {
            result = done => result,
            // A second device hears at once that the code is used.
            _ = async { while let Some(late) = endpoint.accept().await { late.refuse() } } => Err(Problem::Interrupted),
        };
        finish(result, &connection)
    })
}

/// Fetches what is offered there into a new folder inside `staging`.
pub fn start_receive(
    from: &Source,
    staging: PathBuf,
    me: Me,
    accepts: Vec<Kind>,
    relay: Relay,
    timing: Timing,
    observer: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Session, Problem> {
    let (name, sender, token) = match from {
        Source::Code(code) => ticket::decode(code).map(|(sender, token)| (None, sender, token))?,
        Source::Device(id) => {
            let (name, Meeting { identity, token }) = devices::find(&me.devices, id)?;
            (Some(name), net::meeting_place(relay, identity.public())?, token)
        }
    };
    start(relay, None, observer, move |endpoint, _, observer| async move {
        let id = sender.id;
        let is_code = name.is_none();
        let connected = match name {
            Some(device_name) => {
                observer(Event::WaitingFor { device_name });
                timeout(timing.code, call(&endpoint, &sender)).await.ok()
            }
            None => connect(&endpoint, &sender).await,
        };
        let connection = match connected {
            Some(connection) => connection,
            None if relay == Relay::Standard && !net::is_online(&endpoint).await => return Err(Problem::Offline),
            None => return Err(if is_code { Problem::Unreachable } else { Problem::Absent }),
        };
        let done = async {
            let channel = Channel::new(&connection, id, endpoint.id())?;
            let (mut send, mut recv) = connection.open_bi().await.map_err(|_| Problem::Interrupted)?;
            let known = devices::load(&me.devices);
            let hello = Hello {
                device_name: files::plain_line(&me.name),
                proof: channel.proof(&token),
                accepts: accepts.clone(),
                marks: known.iter().filter_map(|one| Some(channel.mark(&one.key()?))).take(MAX_DEVICES).collect(),
            };
            wire::send(&mut send, &hello).await?;
            let FromSender::Paired { is_known } = wire::receive(&mut recv).await? else { return Err(Problem::Damaged) };
            if !is_known {
                observer(Event::WaitingForSender { digits: channel.digits() });
            }

            let FromSender::Manifest(manifest) = wire::receive(&mut recv).await? else { return Err(Problem::Damaged) };
            let total = files::check(manifest.kind, &manifest.files)?;
            if !accepts.contains(&manifest.kind) {
                return Err(Problem::Unsupported);
            }
            let staged = files::Staging::new(&staging)?;
            let mut progress = Progress::new(&observer, &connection, total);
            let mut arrived = Vec::new();
            for (index, info) in manifest.files.iter().enumerate() {
                arrived.push(staged.receive_file(index, info, &mut recv, &mut |count| progress.add(count)).await?);
            }
            wire::send(&mut send, &Receipt {}).await?;
            let _ = send.finish();
            // The sender closes the connection when it has read the receipt.
            let _ = timeout(GOODBYE_LIMIT, connection.closed()).await;
            staged.keep();
            if let Some(name) = &manifest.remember_as {
                // Sending there still asks, until the person at this device chooses it too.
                let _ = devices::remember(&me.devices, &files::plain_line(name), &channel.lasting_key(), false);
            }
            Ok(Event::Completed { kind: manifest.kind, title: files::plain_line(&manifest.title), files: arrived })
        };
        finish(done.await, &connection)
    })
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
async fn call(endpoint: &Endpoint, sender: &EndpointAddr) -> Connection {
    loop {
        if let Ok(Ok(connection)) = timeout(CALL_LIMIT, endpoint.connect(sender.clone(), wire::ALPN)).await {
            return connection;
        }
        tokio::time::sleep(CALL_PAUSE).await;
    }
}

/// Tells the other side why it ended, or finds out what the other side said.
fn finish(result: Result<Event, Problem>, connection: &Connection) -> Result<Event, Problem> {
    match result {
        Ok(event) => {
            connection.close(0u32.into(), b"");
            Ok(event)
        }
        Err(problem) => {
            let problem = wire::explain(connection, problem);
            wire::close(connection, problem);
            Err(problem)
        }
    }
}

type Stream = (iroh::endpoint::SendStream, iroh::endpoint::RecvStream);

async fn wait_for_receiver(
    endpoint: &Endpoint,
    token: &Token,
) -> Result<(Connection, Stream, Hello, Channel), Problem> {
    let mut wrong = 0;
    while wrong < MAX_WRONG_PROOFS {
        let incoming = endpoint.accept().await.ok_or(Problem::Interrupted)?;
        let greeting = async {
            let connection = incoming.await.ok()?;
            let (send, mut recv) = connection.accept_bi().await.ok()?;
            let hello: Hello = wire::receive(&mut recv).await.ok()?;
            let channel = Channel::new(&connection, endpoint.id(), connection.remote_id()).ok()?;
            Some((connection, (send, recv), hello, channel))
        };
        let Ok(Some(peer)) = timeout(HELLO_LIMIT, greeting).await else { continue };
        if peer.3.is_proof(token, &peer.2.proof) {
            return Ok(peer);
        }
        wire::close(&peer.0, Problem::Refused);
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
    shown: Instant,
}

impl<'a> Progress<'a> {
    fn new(observer: &'a Observer, connection: &'a Connection, total: u64) -> Self {
        let progress = Self { observer, connection, done: 0, total, shown: Instant::now() };
        progress.show();
        progress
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
        (self.observer)(Event::Transferring { bytes_done: self.done, bytes_total: self.total, link });
    }
}

/// Runs a session on a thread of its own, so the apps need no async runtime. The last event is always `Completed`,
/// `Failed` or `Cancelled`, and it comes after everything is closed and unfinished files are deleted.
fn start<Work>(
    relay: Relay,
    identity: Option<SecretKey>,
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
                    endpoint = net::endpoint(relay, identity) => match endpoint {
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
