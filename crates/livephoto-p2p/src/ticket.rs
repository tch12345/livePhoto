use std::net::SocketAddr;

use data_encoding::BASE64URL_NOPAD;
use iroh::{EndpointAddr, EndpointId, RelayUrl};
use zeroize::Zeroizing;

use crate::Problem;

const PREFIX: &str = "lp-p2p:v1:";
const MAX_CHARS: usize = 2048;

pub(crate) type Token = Zeroizing<[u8; 32]>;

pub(crate) fn new_token() -> Result<Token, Problem> {
    let mut token = Zeroizing::new([0; 32]);
    getrandom::fill(token.as_mut()).map_err(|_| Problem::Storage)?;
    Ok(token)
}

/// Whether a scanned or pasted text is a code for this kind of transfer.
pub fn is_ticket(text: &str) -> bool {
    text.trim().starts_with(PREFIX)
}

/// Who to call, the secret, and where. With a relay the code has no address of the sender: both find the direct way
/// after they have met there. It also has no end time, because the clocks of two devices can differ: the sender ends it.
pub(crate) fn encode(addr: &EndpointAddr, token: &Token) -> String {
    let mut places: Vec<String> = addr.relay_urls().map(ToString::to_string).collect();
    if places.is_empty() {
        places = addr.ip_addrs().map(ToString::to_string).collect();
    }
    let mut bytes = Zeroizing::new(addr.id.as_bytes().to_vec());
    bytes.extend_from_slice(token.as_ref());
    bytes.extend_from_slice(places.join(" ").as_bytes());
    format!("{PREFIX}{}", BASE64URL_NOPAD.encode(&bytes))
}

pub(crate) fn decode(text: &str) -> Result<(EndpointAddr, Token), Problem> {
    let text = text.trim();
    let body = text.strip_prefix(PREFIX).filter(|_| text.len() <= MAX_CHARS).ok_or(Problem::InvalidCode)?;
    let bytes = Zeroizing::new(BASE64URL_NOPAD.decode(body.as_bytes()).map_err(|_| Problem::InvalidCode)?);
    let (id, rest) = bytes.split_first_chunk::<32>().ok_or(Problem::InvalidCode)?;
    let (token, places) = rest.split_first_chunk::<32>().ok_or(Problem::InvalidCode)?;
    let mut addr = EndpointAddr::new(EndpointId::from_bytes(id).map_err(|_| Problem::InvalidCode)?);
    for place in std::str::from_utf8(places).map_err(|_| Problem::InvalidCode)?.split_whitespace() {
        addr = if place.starts_with("https://") || place.starts_with("http://") {
            addr.with_relay_url(place.parse::<RelayUrl>().map_err(|_| Problem::InvalidCode)?)
        } else {
            addr.with_ip_addr(place.parse::<SocketAddr>().map_err(|_| Problem::InvalidCode)?)
        };
    }
    if addr.is_empty() {
        return Err(Problem::InvalidCode);
    }
    Ok((addr, Zeroizing::new(*token)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_survives_the_way_and_hides_addresses_behind_a_relay() {
        let id = iroh::SecretKey::generate().public();
        let relay: RelayUrl = "https://aps1-1.relay.n0.iroh.link./".parse().unwrap();
        let token = new_token().unwrap();
        let addr = EndpointAddr::new(id).with_relay_url(relay.clone()).with_ip_addr("192.168.1.24:5000".parse().unwrap());
        let text = encode(&addr, &token);
        // ui/qr.js draws at most 213 characters.
        assert!(is_ticket(&text) && text.len() <= 213, "{}", text.len());

        let (back, secret) = decode(&format!(" {text}\n")).unwrap();
        assert_eq!((back.id, back.relay_urls().next(), back.ip_addrs().count()), (id, Some(&relay), 0));
        assert_eq!(secret, token);
    }

    #[test]
    fn other_texts_are_refused_before_anything_is_dialled() {
        let id = iroh::SecretKey::generate().public();
        let good = encode(&EndpointAddr::new(id).with_ip_addr("127.0.0.1:9".parse().unwrap()), &new_token().unwrap());
        let long = format!("{good}{}", "A".repeat(4096));
        for text in ["", "http://192.168.1.24:5000/token/", "lp-p2p:v1:", "lp-p2p:v1:%%%", "lp-p2p:v2:AAAA", &good[..60], &long] {
            assert_eq!(decode(text).err(), Some(Problem::InvalidCode), "{text}");
        }
        let nowhere = encode(&EndpointAddr::new(id), &new_token().unwrap());
        assert_eq!(decode(&nowhere).err(), Some(Problem::InvalidCode));
    }
}
