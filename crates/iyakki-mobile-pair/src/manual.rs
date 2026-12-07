//! A computer the person adds on the phone by typing its address (EXPERIMENTAL), for when there is no code to scan: a name, a host or
//! IP address, a port, and optionally the certificate fingerprint and a one-time code as the computer's Settings show them.
//!
//! Without a fingerprint the phone has nothing to pin yet: the shell then looks at the certificate the address shows, the screen
//! shows its fingerprint next to the instruction to compare it with the one on the computer, and only the person's yes pins it
//! (trust on first use, said as such). Nothing typed here is believed beyond its form.

use crate::offer::{Addr, NAME_MAX};
use iyakki_mobile_proto::bytes::{hex, unhex};
use iyakki_mobile_proto::route::Via;

/// The port of an IYAKKI computer's remote access when the person names none.
pub const DEFAULT_PORT: u16 = 8443;

#[derive(Clone, PartialEq, Eq)]
pub struct Manual {
    pub name: String,
    /// `host:port`.
    pub addr: String,
    pub pin: Option<[u8; 32]>,
    /// The one-time code (lower-case hex), when one was typed.
    pub token: Option<String>,
}

impl std::fmt::Debug for Manual {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Manual({:?}, {}, pin {}, code {})", self.name, self.addr, if self.pin.is_some() { "given" } else { "none" }, if self.token.is_some() { "hidden" } else { "none" })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManualError {
    NoHost,
    BadHost,
    BadPort,
    /// Not 64 hex digits (colons and spaces between them are fine).
    BadPin,
    BadCode,
    BadName,
    /// An address that starts with `http://`.
    NotHttps,
}

impl ManualError {
    /// The sentence a screen shows.
    pub fn sentence(&self) -> String {
        match self {
            ManualError::NoHost => "Type the address of the computer (for example 192.168.1.20 or its name).".into(),
            ManualError::BadHost => "This is not an address the phone can connect to. Use an IP address like 192.168.1.20 or a name like box.local.".into(),
            ManualError::BadPort => "The port is a number from 1 to 65535 (8443 when you leave it empty).".into(),
            ManualError::BadPin => "The fingerprint is 64 letters and digits (0 to 9, A to F), as the computer shows it. Leave it empty to compare it on the next screen.".into(),
            ManualError::BadCode => "The one-time code is the long row of letters and digits the computer shows. Leave it empty if this phone was connected before.".into(),
            ManualError::BadName => "The name is too long or has characters that cannot be shown (at most 24).".into(),
            ManualError::NotHttps => "An IYAKKI computer is only reached over a secure connection (https).".into(),
        }
    }
}

/// A fingerprint from what a person typed or pasted: 64 hex digits, with colons, spaces or dashes between them or not, either case.
pub fn pin_from_text(text: &str) -> Option<[u8; 32]> {
    let plain: String = text.chars().filter(|c| !matches!(c, ':' | ' ' | '-' | '\t' | '\n' | '\r')).collect();
    unhex(&plain).and_then(|b| b.try_into().ok())
}

/// A fingerprint as the computer's Settings show it: `AB:CD:..`.
pub fn pin_text(pin: &[u8; 32]) -> String {
    hex(pin).to_ascii_uppercase().as_bytes().chunks(2).map(|p| String::from_utf8_lossy(p).into_owned()).collect::<Vec<_>>().join(":")
}

/// Check what the person typed. `host` may be a bare host, `host:port`, or a pasted `https://host:port/...` address (the path is
/// dropped); `port` is used when `host` names none and may be empty. An empty `name` becomes the host.
pub fn check(name: &str, host: &str, port: &str, pin: &str, code: &str) -> Result<Manual, ManualError> {
    let mut host = host.trim();
    if host.is_empty() {
        return Err(ManualError::NoHost);
    }
    if let Some(rest) = host.strip_prefix("https://") {
        host = rest;
    } else if host.starts_with("http://") {
        return Err(ManualError::NotHttps);
    }
    let host = host.split(['/', '?', '#']).next().unwrap_or("");
    let port = port.trim();
    let (bare, port_text) = match host.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) => (h, p.to_string()),
        Some(_) => return Err(ManualError::BadHost),
        None if port.is_empty() => (host, DEFAULT_PORT.to_string()),
        None => (host, port.to_string()),
    };
    if bare.is_empty() {
        return Err(ManualError::NoHost);
    }
    if port_text.parse::<u16>().ok().filter(|p| *p != 0).is_none() || !port_text.bytes().all(|c| c.is_ascii_digit()) {
        return Err(ManualError::BadPort);
    }
    let addr = Addr::parse(Via::Direct, &format!("{bare}:{port_text}")).map_err(|_| ManualError::BadHost)?;
    let pin = match pin.trim() {
        "" => None,
        p => Some(pin_from_text(p).ok_or(ManualError::BadPin)?),
    };
    let token = match code.trim() {
        "" => None,
        c if (32..=128).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_hexdigit()) => Some(c.to_ascii_lowercase()),
        _ => return Err(ManualError::BadCode),
    };
    let name = match name.trim() {
        "" => bare.to_ascii_lowercase().chars().take(NAME_MAX).collect(),
        n if n.len() <= NAME_MAX && !n.chars().any(|c| c.is_control()) => n.to_string(),
        _ => return Err(ManualError::BadName),
    };
    Ok(Manual { name, addr: addr.text(), pin, token })
}
