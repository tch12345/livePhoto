use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::time::Duration;

use iroh::dns::{BoxIter, DnsError, DnsResolver, Resolver, TxtRecordData};
use iroh::endpoint::{presets, Connection};
use iroh::{Endpoint, RelayMode, RelayUrl};

use crate::{wire, Link, Problem};

const ONLINE_LIMIT: Duration = Duration::from_secs(15);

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
pub(crate) async fn endpoint(relay: Relay) -> Result<Endpoint, Problem> {
    let mode = match (relay, OWN_RELAY.filter(|url| !url.is_empty())) {
        (Relay::Off, _) => RelayMode::Disabled,
        (Relay::Standard, None) => RelayMode::Default,
        (Relay::Standard, Some(url)) => RelayMode::custom([url.parse::<RelayUrl>().map_err(|_| Problem::Offline)?]),
    };
    let mut builder = Endpoint::builder(presets::Minimal);
    if relay == Relay::Off {
        // A firewall can block the computer's own Wi-Fi address.
        builder = builder.clear_ip_transports().bind_addr((Ipv4Addr::LOCALHOST, 0)).map_err(|_| Problem::Offline)?;
    }
    let endpoint = builder
        .relay_mode(mode)
        .dns_resolver(DnsResolver::custom(SystemNames))
        .alpns(vec![wire::ALPN.to_vec()])
        .bind()
        .await
        .map_err(|_| Problem::Offline)?;
    if relay == Relay::Standard && tokio::time::timeout(ONLINE_LIMIT, endpoint.online()).await.is_err() {
        endpoint.close().await;
        return Err(Problem::Offline);
    }
    Ok(endpoint)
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
