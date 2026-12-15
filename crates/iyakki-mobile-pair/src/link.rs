//! The client link an instance shows today (Settings, Remote access, Connect a client): `https://HOST[:PORT]/connect?pin=HEX#TOKEN`, as
//! `iyakki-shared::clientlink::link_url_pinned` writes it. The phone reads it from the QR code so it can pair with an instance that
//! does not make signed offers ([`crate::offer`]) yet.
//!
//! The link is not signed: what the phone trusts is that the person pointed the camera at the instance's own screen, and from then on
//! the certificate fingerprint in the link. A link without a fingerprint (an instance behind a public certificate) is accepted and
//! marked so; the shell then relies on the phone's certificate store for that host and says so on the screen.
//! A link may also carry the computer's other addresses (`&alt=HOST:PORT,..`, written by `clientlink::link_url_all`): the phone tries them
//! all and uses the first that shows the pinned certificate, so they are taken only beside a fingerprint.
//! The token is a secret until it is used: `Debug` never prints it.

use crate::offer::Addr;
use iyakki_mobile_proto::bytes::{hex, unhex};
use iyakki_mobile_proto::route::Via;

/// The path of the instance's client page.
pub const PATH: &str = "/connect";
/// The most other addresses a link may carry (`alt=`); the instance writes at most three (`clientlink::MAX_ALT`).
pub const MAX_ALT: usize = 4;
/// The longest link that is looked at.
pub const MAX_LEN: usize = 512;

#[derive(Clone, PartialEq, Eq)]
pub struct ClientLink {
    /// `host:port` (the port is 443 when the link names none).
    pub addr: String,
    /// SHA-256 of the instance's certificate, when the link carries it.
    pub pin: Option<[u8; 32]>,
    /// The one-time token (lower-case hex).
    pub token: String,
    /// The computer's other addresses (`host:port`), from the link's `alt` field; believed only beside a fingerprint.
    pub alt: Vec<String>,
}

impl std::fmt::Debug for ClientLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClientLink({}, pin {}, token hidden)", self.addr, if self.pin.is_some() { "given" } else { "none" })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// Not a client link at all (another QR code).
    NotALink,
    /// A client link over plain `http`: never followed.
    NotHttps,
    BadHost,
    /// A `pin=` that is not 64 hex digits, other addresses that are not plain or come without a fingerprint, or a field this reader does not know.
    BadPin,
    /// No token, or one that is not 32 to 128 hex digits.
    BadToken,
}

impl LinkError {
    /// The sentence a screen shows.
    pub fn sentence(&self) -> String {
        match self {
            LinkError::NotALink => "This QR code is not an IYAKKI connect code.".into(),
            LinkError::NotHttps => "This connect code does not use a secure connection, so it is not followed.".into(),
            _ => "This connect code could not be read. Make a new one on the computer.".into(),
        }
    }
}

/// Read a client link. Everything it does not know (another path, more query fields, a user name in the host) is refused.
pub fn parse(text: &str) -> Result<ClientLink, LinkError> {
    let text = text.trim();
    if text.len() > MAX_LEN {
        return Err(LinkError::NotALink);
    }
    let rest = match text.strip_prefix("https://") {
        Some(r) => r,
        None if text.starts_with("http://") && text.contains("/connect") => return Err(LinkError::NotHttps),
        None => return Err(LinkError::NotALink),
    };
    let (before, token) = rest.split_once('#').unwrap_or((rest, ""));
    let (host, tail) = before.split_at(before.find('/').ok_or(LinkError::NotALink)?);
    let (path, query) = tail.split_once('?').unwrap_or((tail, ""));
    if path != PATH {
        return Err(LinkError::NotALink);
    }
    // from here on it is a client link, so a fault is named
    let with_port = if host.rsplit_once(':').is_some_and(|(_, p)| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit())) { host.to_string() } else { format!("{host}:443") };
    let addr = Addr::parse(Via::Direct, &with_port).map_err(|_| LinkError::BadHost)?;
    let mut pin: Option<[u8; 32]> = None;
    let mut alt: Option<Vec<String>> = None;
    for field in query.split('&').filter(|_| !query.is_empty()) {
        match field.split_once('=') {
            Some(("pin", h)) if pin.is_none() => pin = Some(unhex(h).and_then(|b| b.try_into().ok()).ok_or(LinkError::BadPin)?),
            Some(("alt", list)) if alt.is_none() => {
                let mut others = Vec::new();
                for a in list.split(',') {
                    let a = Addr::parse(Via::Direct, a).map_err(|_| LinkError::BadPin)?.text();
                    if a != addr.text() && !others.contains(&a) {
                        others.push(a);
                    }
                }
                if list.split(',').count() > MAX_ALT {
                    return Err(LinkError::BadPin);
                }
                alt = Some(others);
            }
            // a field this reader does not know, or one of its own twice: the whole link is refused
            _ => return Err(LinkError::BadPin),
        }
    }
    // other addresses are believed only beside a fingerprint
    if alt.is_some() && pin.is_none() {
        return Err(LinkError::BadPin);
    }
    if !(32..=128).contains(&token.len()) || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(LinkError::BadToken);
    }
    Ok(ClientLink { addr: addr.text(), pin, token: token.to_ascii_lowercase(), alt: alt.unwrap_or_default() })
}

impl ClientLink {
    /// The link again, written one way (lower case, the port always named), for the shell to open.
    pub fn url(&self) -> String {
        match &self.pin {
            Some(p) => format!("https://{}{PATH}?pin={}#{}", self.addr, hex(p), self.token),
            None => format!("https://{}{PATH}#{}", self.addr, self.token),
        }
    }
}
