use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::endpoint::Connection;
use iroh::Endpoint;
use tokio::sync::watch;
use tokio::time::timeout;

use crate::ticket::Token;
use crate::wire::{self, Channel, FromSender, Hello, Manifest, Receipt};
use crate::{files, net, ticket, Event, Kind, Offer, Problem, Relay};

/// Enough for a slow phone network. A device that connects and says nothing must not block the sender.
const HELLO_LIMIT: Duration = Duration::from_secs(15);
const CONNECT_LIMIT: Duration = Duration::from_secs(30);
const GOODBYE_LIMIT: Duration = Duration::from_secs(5);
const MAX_WRONG_PROOFS: usize = 3;
const PROGRESS_STEP: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// How long the code can be used.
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
    answer: watch::Sender<Option<bool>>,
}

impl Session {
    /// The person at the sender compared the digits. Only the first answer counts.
    pub fn answer(&self, allow: bool) {
        self.answer.send_if_modified(|answer| answer.is_none() && answer.replace(allow).is_none());
    }

    pub fn cancel(&self) {
        self.cancelled.send_replace(true);
    }
}

/// Offers one thing in several forms, best first. Files that cannot be sent are refused at once.
pub fn start_send(
    offers: Vec<Offer>,
    title: String,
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
    let token = ticket::new_token()?;
    start(relay, observer, move |endpoint, answer, observer| async move {
        let peer = tokio::time::timeout(timing.code, wait_for_receiver(&endpoint, &token, timing, &observer));
        let (connection, mut stream, hello, channel) = peer.await.map_err(|_| Problem::Expired)??;
        // One use: nobody else can come in, and the secret is gone.
        drop(token);
        let done = async {
            let (offer, list) = hello
                .accepts
                .iter()
                .find_map(|kind| offers.iter().find(|(offer, _)| offer.kind == *kind))
                .ok_or(Problem::Unsupported)?;
            wire::send(&mut stream.0, &FromSender::Paired).await?;
            observer(Event::PairingRequest { device_name: files::plain_line(&hello.device_name), digits: channel.digits() });
            if !wait_for_answer(answer, timing.answer, &connection).await? {
                return Err(Problem::Declined);
            }
            let manifest = Manifest { kind: offer.kind, title: files::plain_line(&title), files: list.clone() };
            let mut progress = Progress::new(&observer, &connection, list.iter().map(|file| file.size).sum());
            wire::send(&mut stream.0, &FromSender::Manifest(manifest)).await?;
            for (path, info) in offer.files.iter().zip(list) {
                files::send_file(path, info, &mut stream.0, &mut |count| progress.add(count)).await?;
            }
            wire::receive::<Receipt>(&mut stream.1).await?;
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

/// Fetches what the code stands for into a new folder inside `staging`.
pub fn start_receive(
    code: &str,
    staging: PathBuf,
    device_name: String,
    accepts: Vec<Kind>,
    relay: Relay,
    observer: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Session, Problem> {
    let (sender, token) = ticket::decode(code)?;
    start(relay, observer, move |endpoint, _, observer| async move {
        let id = sender.id;
        let connection = timeout(CONNECT_LIMIT, endpoint.connect(sender, wire::ALPN))
            .await
            .map_err(|_| Problem::Unreachable)?
            .map_err(|_| Problem::Unreachable)?;
        let done = async {
            let channel = Channel::new(&connection, id, endpoint.id())?;
            let (mut send, mut recv) = connection.open_bi().await.map_err(|_| Problem::Interrupted)?;
            let device_name = files::plain_line(&device_name);
            wire::send(&mut send, &Hello { device_name, proof: channel.proof(&token), accepts: accepts.clone() }).await?;
            let FromSender::Paired = wire::receive(&mut recv).await? else { return Err(Problem::Damaged) };
            observer(Event::WaitingForSender { digits: channel.digits() });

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
            Ok(Event::Completed { kind: manifest.kind, title: files::plain_line(&manifest.title), files: arrived })
        };
        finish(done.await, &connection)
    })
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
    timing: Timing,
    observer: &Observer,
) -> Result<(Connection, Stream, Hello, Channel), Problem> {
    observer(Event::Waiting { ticket: ticket::encode(&endpoint.addr(), token), expires_in_sec: timing.code.as_secs() });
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
    mut answer: watch::Receiver<Option<bool>>,
    limit: Duration,
    connection: &Connection,
) -> Result<bool, Problem> {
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
    observer: impl Fn(Event) + Send + Sync + 'static,
    work: impl FnOnce(Endpoint, watch::Receiver<Option<bool>>, Observer) -> Work + Send + 'static,
) -> Result<Session, Problem>
where
    Work: Future<Output = Result<Event, Problem>>,
{
    let observer: Observer = Arc::new(observer);
    let (cancelled, mut stop) = watch::channel(false);
    let (answer, answers) = watch::channel(None);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("livephoto-p2p")
        .enable_all()
        .build()
        .map_err(|_| Problem::Storage)?;
    // Kept here so that a dropped `Session` does not look like an answer or a stop.
    let kept = (cancelled.clone(), answer.clone());
    std::thread::Builder::new()
        .name("livephoto-p2p".into())
        .spawn(move || {
            let _kept = kept;
            let last = runtime.block_on(async {
                let mut stopped = std::pin::pin!(async move { drop(stop.wait_for(|stop| *stop).await) });
                let endpoint = tokio::select! {
                    endpoint = net::endpoint(relay) => match endpoint {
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
                };
                let _ = timeout(GOODBYE_LIMIT, endpoint.close()).await;
                last
            });
            runtime.shutdown_timeout(Duration::from_secs(1));
            observer(last);
        })
        .map_err(|_| Problem::Storage)?;
    Ok(Session { cancelled, answer })
}
