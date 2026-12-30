//! While the app is open it can be called by the devices it remembers. Each of them has a place of its own to call, which
//! only the two devices know (`Meeting`). One transfer at a time: another device tries again until it is its turn.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use iroh::endpoint::Connection;
use iroh::Endpoint;
use tokio::sync::{watch, Mutex as Turn};
use tokio::time::timeout;

use crate::devices::{self, Me, Meeting, Saved, CHANGED};
use crate::session::{self, Answer, Observer, Place, Question, Timing, GOODBYE_LIMIT, HELLO_LIMIT};
use crate::wire::Channel;
use crate::{net, Event, Kind, Problem, Relay};

/// Each place keeps a connection to a relay, so only the devices remembered last have one.
const MAX_PLACES: usize = 8;
const RETRY: Duration = Duration::from_secs(10);

/// Listens until it is dropped. The observer hears of one transfer after the other, each with a last event of
/// `Completed`, `Failed` or `Cancelled`.
pub struct Inbox {
    shared: Arc<Shared>,
    closed: watch::Sender<bool>,
}

struct Shared {
    me: Me,
    staging: PathBuf,
    accepts: Vec<Kind>,
    relay: Relay,
    timing: Timing,
    observer: Observer,
    turn: Turn<()>,
    now: Mutex<Option<Controls>>,
    network: watch::Sender<()>,
}

struct Controls {
    answer: watch::Sender<Option<Answer>>,
    stop: watch::Sender<bool>,
}

impl Inbox {
    /// The answer to `Incoming`. With `always` this device is not asked about again.
    pub fn answer(&self, allow: bool, always: bool) {
        self.with_transfer(|now| {
            let new = Answer { allow, remember: always };
            now.answer.send_if_modified(|answer| answer.is_none() && answer.replace(new).is_none());
        });
    }

    /// Ends the transfer that is at work. The inbox stays open.
    pub fn stop(&self) {
        self.with_transfer(|now| {
            now.stop.send_replace(true);
        });
    }

    /// See `Session::network_changed`.
    pub fn network_changed(&self) {
        self.shared.network.send_replace(());
    }

    fn with_transfer(&self, work: impl FnOnce(&Controls)) {
        if let Some(now) = self.shared.now.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            work(now);
        }
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        self.closed.send_replace(true);
    }
}

pub fn start_inbox(
    staging: PathBuf,
    me: Me,
    accepts: Vec<Kind>,
    relay: Relay,
    timing: Timing,
    observer: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Inbox, Problem> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("livephoto-inbox")
        .enable_all()
        .build()
        .map_err(|_| Problem::Storage)?;
    let shared = Arc::new(Shared {
        me,
        staging,
        accepts,
        relay,
        timing,
        observer: Arc::new(observer),
        turn: Turn::new(()),
        now: Mutex::new(None),
        network: watch::Sender::new(()),
    });
    let (closed, mut is_closed) = watch::channel(false);
    let inbox = Inbox { shared: shared.clone(), closed };
    std::thread::Builder::new()
        .name("livephoto-inbox".into())
        .spawn(move || {
            runtime.block_on(async {
                tokio::select! {
                    _ = listen_for_all(shared) => {}
                    _ = is_closed.wait_for(|closed| *closed) => {}
                }
            });
            runtime.shutdown_timeout(Duration::from_secs(1));
        })
        .map_err(|_| Problem::Storage)?;
    Ok(inbox)
}

/// One task for every remembered device. The list can change at any time.
async fn listen_for_all(shared: Arc<Shared>) {
    let mut changes = CHANGED.subscribe();
    let mut places: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();
    loop {
        let list: Vec<Saved> = devices::load(&shared.me.devices).into_iter().take(MAX_PLACES).collect();
        places.retain(|id, task| {
            let is_kept = list.iter().any(|one| one.id() == *id);
            if !is_kept {
                task.abort();
            }
            is_kept
        });
        for one in list {
            places.entry(one.id()).or_insert_with(|| tokio::spawn(listen(shared.clone(), one)));
        }
        if changes.changed().await.is_err() {
            return;
        }
    }
}

async fn listen(shared: Arc<Shared>, from: Saved) {
    let Some(Meeting { identity, token }) = Meeting::here(&from) else { return };
    let id = from.id();
    let mut network = shared.network.subscribe();
    loop {
        if let Ok(endpoint) = net::endpoint(shared.relay, Some(identity.clone())).await {
            let calls = async {
                while let Some(incoming) = endpoint.accept().await {
                    let Ok(Ok(connection)) = timeout(HELLO_LIMIT, async { incoming.await }).await else { continue };
                    let _turn = shared.turn.lock().await;
                    // Read again, because the person may have changed it.
                    let Some(from) = devices::find(&shared.me.devices, &id) else { return };
                    transfer(&shared, &endpoint, &connection, &token, from).await;
                }
            };
            tokio::select! {
                _ = calls => {}
                _ = async { while network.changed().await.is_ok() { endpoint.network_change().await } } => {}
            }
            let _ = timeout(GOODBYE_LIMIT, endpoint.close()).await;
        }
        tokio::time::sleep(RETRY).await;
    }
}

async fn transfer(shared: &Shared, endpoint: &Endpoint, connection: &Connection, token: &crate::ticket::Token, from: Saved) {
    let (answer, answers) = watch::channel(None);
    let (stop, mut stopped) = watch::channel(false);
    *shared.now.lock().unwrap_or_else(PoisonError::into_inner) = Some(Controls { answer, stop });
    let mut last = Last { shared, was_heard: Arc::default(), event: Event::Cancelled };
    let observer: Observer = {
        let (tell, was_heard) = (shared.observer.clone(), last.was_heard.clone());
        Arc::new(move |event| {
            was_heard.store(true, Ordering::Relaxed);
            tell(event);
        })
    };
    let place = Place { me: &shared.me, staging: &shared.staging, accepts: &shared.accepts };
    let question = Question { from, answer: answers, limit: shared.timing.answer };
    let taken = async {
        let channel = Channel::new(connection, connection.remote_id(), endpoint.id())?;
        session::take(connection, channel, token, place, Some(question), &observer).await
    };
    last.event = tokio::select! {
        result = async { session::finish(taken.await, connection).await } => result.unwrap_or_else(|code| Event::Failed { code }),
        _ = stopped.wait_for(|stop| *stop) => {
            crate::wire::close(connection, Problem::Interrupted);
            Event::Cancelled
        }
    };
}

/// Says how it ended, also when the inbox is closed or the device is removed in the middle. A call that ended before the
/// person heard of it stays silent.
struct Last<'a> {
    shared: &'a Shared,
    was_heard: Arc<AtomicBool>,
    event: Event,
}

impl Drop for Last<'_> {
    fn drop(&mut self) {
        *self.shared.now.lock().unwrap_or_else(PoisonError::into_inner) = None;
        if self.was_heard.load(Ordering::Relaxed) {
            (self.shared.observer)(self.event.clone());
        }
    }
}
