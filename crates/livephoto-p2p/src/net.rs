use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::time::Duration;

use iroh::dns::{BoxIter, DnsError, DnsResolver, Resolver, TxtRecordData};
use iroh::endpoint::{presets, Connection, PortmapperConfig};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey};

use crate::{wire, Link, Problem};

/// Finding the nearest relay can take 10 seconds on a phone network that blocks UDP.
const ONLINE_LIMIT: Duration = Duration::from_secs(25);

const DIRECT_LIMIT: Duration = Duration::from_secs(4);

/// Set `LIVEPHOTO_P2P_RELAY` while building to use a relay of your own.
const OWN_RELAY: Option<&str> = option_env!("LIVEPHOTO_P2P_RELAY");

/// The meeting point of two devices that cannot reach each other directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relay {
    /// The relay of this build, or the public ones of iroh. Those are meant for testing: slow at times, no guarantee.
    Standard,
    /// Only for tests on one computer.
    Off,
}

/// A new identity for every session. Nothing is published anywhere: only the code says how to reach it.
///
/// With `identity` it is where a remembered device calls this one. Only a relay and those two see it.
pub(crate) async fn endpoint(relay: Relay, identity: Option<SecretKey>) -> Result<Endpoint, Problem> {
    let mode = mode(relay)?;
    let mut builder = Endpoint::builder(presets::Minimal);
    if relay == Relay::Off {
        // A firewall can block the computer's own Wi-Fi address.
        let port = identity.as_ref().map_or(0, |one| local_port(one.public()));
        builder = builder.clear_ip_transports().bind_addr((Ipv4Addr::LOCALHOST, port)).map_err(|_| Problem::Offline)?;
        builder = builder.portmapper_config(PortmapperConfig::Disabled);
    }
    if let Some(identity) = identity {
        builder = builder.secret_key(identity);
    }
    builder
        .relay_mode(mode)
        .dns_resolver(DnsResolver::custom(SystemNames))
        .alpns(vec![wire::ALPN.to_vec()])
        .bind()
        .await
        .map_err(|_| Problem::Offline)
}

fn mode(relay: Relay) -> Result<RelayMode, Problem> {
    Ok(match (relay, OWN_RELAY.filter(|url| !url.is_empty())) {
        (Relay::Off, _) => RelayMode::Disabled,
        (Relay::Standard, None) => RelayMode::Default,
        (Relay::Standard, Some(url)) => RelayMode::custom([url.parse::<RelayUrl>().map_err(|_| Problem::Offline)?]),
    })
}

/// Where a remembered device may be. It is at the relay nearest to it, which the caller does not know: it asks all.
pub(crate) fn meeting_place(relay: Relay, id: EndpointId) -> Result<EndpointAddr, Problem> {
    let addr = EndpointAddr::new(id);
    if relay == Relay::Off {
        return Ok(addr.with_ip_addr((Ipv4Addr::LOCALHOST, local_port(id)).into()));
    }
    Ok(mode(relay)?.relay_map().urls::<Vec<_>>().into_iter().fold(addr, EndpointAddr::with_relay_url))
}

/// Only for tests on one computer, where no relay can help.
fn local_port(id: EndpointId) -> u16 {
    20_000 + u16::from_be_bytes([id.as_bytes()[0], id.as_bytes()[1]]) % 20_000
}

/// Waits until the sender can be reached through a relay, and stays with that one. The code names it, so moving to
/// another relay after a change from Wi-Fi to 5G would make a code useless that is already on the screen.
pub(crate) async fn settle(endpoint: &Endpoint, relay: Relay) -> Result<(), Problem> {
    if relay == Relay::Off {
        return Ok(());
    }
    tokio::time::timeout(ONLINE_LIMIT, endpoint.online()).await.map_err(|_| Problem::Offline)?;
    let addr = endpoint.addr();
    let home = addr.relay_urls().next().ok_or(Problem::Offline)?;
    for other in mode(relay)?.relay_map().urls::<Vec<_>>().iter().filter(|url| *url != home) {
        endpoint.remove_relay(other).await;
    }
    Ok(())
}

/// Whether this device itself has a way to the internet right now.
pub(crate) async fn is_online(endpoint: &Endpoint) -> bool {
    tokio::time::timeout(Duration::from_millis(100), endpoint.online()).await.is_ok()
}

/// The free relays are about a thousand times slower than a direct way, which is often found a moment later.
pub(crate) async fn wait_for_direct(connection: &Connection) {
    let direct = async {
        while link(connection) == Link::Relay {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let _ = tokio::time::timeout(DIRECT_LIMIT, direct).await;
}

pub(crate) fn link(connection: &Connection) -> Link {
    let relayed = connection.paths().iter().any(|path| path.is_selected() && path.is_relay());
    if relayed { Link::Relay } else { Link::Direct }
}

/// Asks the system for addresses. iroh's own way needs Java objects on Android.
#[derive(Debug)]
struct SystemNames;

type Answer<T> = Pin<Box<dyn Future<Output = Result<BoxIter<T>, DnsError>> + Send>>;

async fn lookup(host: String) -> Result<Vec<SocketAddr>, DnsError> {
    // The dot at the end of a full name confuses some systems.
    let found = tokio::net::lookup_host((host.trim_end_matches('.'), 0)).await;
    found.map(Iterator::collect).map_err(|error| n0_error::e!(DnsError::Resolve, n0_error::AnyError::from_std(error)))
}

impl Resolver for SystemNames {
    fn lookup_ipv4(&self, host: String) -> Answer<Ipv4Addr> {
        Box::pin(async move {
            let found: Vec<_> = lookup(host).await?.into_iter().filter_map(|one| match one {
                SocketAddr::V4(one) => Some(*one.ip()),
                SocketAddr::V6(_) => None,
            }).collect();
            Ok(Box::new(found.into_iter()) as BoxIter<_>)
        })
    }

    fn lookup_ipv6(&self, host: String) -> Answer<Ipv6Addr> {
        Box::pin(async move {
            let found: Vec<_> = lookup(host).await?.into_iter().filter_map(|one| match one {
                SocketAddr::V4(_) => None,
                SocketAddr::V6(one) => Some(*one.ip()),
            }).collect();
            Ok(Box::new(found.into_iter()) as BoxIter<_>)
        })
    }

    /// Only needed to find devices by name, which this app never does.
    fn lookup_txt(&self, _host: String) -> Answer<TxtRecordData> {
        Box::pin(async { Err(n0_error::e!(DnsError::NoResponse)) })
    }

    fn clear_cache(&self) {}

    fn reset(&self) -> Box<dyn Resolver> {
        Box::new(SystemNames)
    }
}
