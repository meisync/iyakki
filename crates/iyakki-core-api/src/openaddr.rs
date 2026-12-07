//! Opening an address that an app shows (F-SDK-3904): a link in the rich body of a dialog, pressed by the person.
//!
//! The dialog opens nothing itself. The shell asks the core ([`OpenAddress::ask`]) with the app's name and the address; the core checks the address
//! (http or https only, at most [`MAX_ADDRESS`] bytes, plain ASCII, a host, no user name or password in it, no backslash), puts ONE waiting request
//! in the person's list and answers with the card in words: who asks, which address, and what to look at. Nothing is opened by the ask. The
//! shell shows the card; the person's answer goes back with [`OpenAddress::answer`], which gives the checked address back ONLY for a yes, ONCE, and
//! only for the person who was asked (a request of another account, an answered one and an old one are refused alike). Every ask and every answer
//! is a line of the core's audit log by the app's name and the HOST only (never the path, the query or anything after it).
//!
//! Limits (the core's, stricter than a browser's): [`MAX_PER_APP`] waiting requests per app, [`MAX_WAITING`] per person, each kept [`KEEP_MS`]
//! (two minutes: a card the person did not see is not answered later by a stray key).
//!
//! To remove: delete this module, `Core::open_address` and the shell's card; apps then keep the link for themselves as before.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The version of this facet (additive changes only).
pub const OPEN_ADDRESS_FACET_VERSION: u32 = 1;
pub const MAX_ADDRESS: usize = 2048;
pub const MAX_PER_APP: usize = 3;
pub const MAX_WAITING: usize = 8;
pub const KEEP_MS: u64 = 120_000;
pub const NO_OPEN_ADDRESS: &str = "this core does not open addresses for apps";

/// What the person is shown before an address is opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressCard {
    /// The id the answer carries (one use).
    pub id: String,
    pub app: String,
    /// The address as it will be opened (the same bytes the app gave; nothing is rewritten).
    pub address: String,
    /// The host part, lower case.
    pub host: String,
    /// The card in words: who asks, which address, and what to check.
    pub words: String,
    /// Something to look at twice: an international name written as `xn--`, or a bare number address.
    pub warn: bool,
}

pub trait OpenAddress: Send + Sync {
    /// An app asks to open `address` for the person. Nothing is opened; the card comes back and waits for [`OpenAddress::answer`].
    fn ask(&self, _user: &str, _app: &str, _address: &str) -> Result<AddressCard, String> {
        Err(NO_OPEN_ADDRESS.into())
    }
    /// The person's answer to the card `id`. `Ok(Some(address))` only for a yes, once; a no gives `Ok(None)`.
    fn answer(&self, _user: &str, _id: &str, _allow: bool) -> Result<Option<String>, String> {
        Err(NO_OPEN_ADDRESS.into())
    }
}

/// The core that opens nothing (the quiet default of `Core::open_address`).
#[derive(Default)]
pub struct NoOpenAddress;
impl OpenAddress for NoOpenAddress {}

/// An address that passed [`check_address`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub address: String,
    pub host: String,
    pub warn: bool,
}

/// Is this an address the core may put on a card? http or https only; the reason in words when not.
pub fn check_address(address: &str) -> Result<Checked, String> {
    if address.is_empty() {
        return Err("there is no address to open".into());
    }
    if address.len() > MAX_ADDRESS {
        return Err(format!("the address is too long (at most {MAX_ADDRESS} characters)"));
    }
    // plain ASCII, no space, no control character, no direction mark: what is shown is what is opened (an international name is written as xn--)
    if !address.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err("the address has a space, a control character or a letter outside plain ASCII in it (an international name is written in its xn-- form)".into());
    }
    // a browser reads a backslash as a slash, so `https://good.example\@evil.example` would reach another host than the one read here
    if address.contains('\\') {
        return Err("the address has a backslash in it".into());
    }
    let lower = address.to_ascii_lowercase();
    let rest_at = if lower.starts_with("https://") {
        "https://".len()
    } else if lower.starts_with("http://") {
        "http://".len()
    } else {
        return Err("only http and https addresses are opened".into());
    };
    let rest = &address[rest_at..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("the address has no host".into());
    }
    if authority.contains('@') {
        return Err("an address with a user name or password in it is not opened".into());
    }
    if authority.contains(['[', ']']) {
        return Err("an address written with brackets is not opened".into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if let Some(p) = port {
        let n: u32 = if p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()) { 0 } else { p.parse().unwrap_or(0) };
        if !(1..=65535).contains(&n) {
            return Err("the port of the address is not a number from 1 to 65535".into());
        }
    }
    let host = host.to_ascii_lowercase();
    if host.is_empty() {
        return Err("the address has no host".into());
    }
    if host.len() > 253 || host.split('.').any(|l| l.is_empty() || l.len() > 63 || l.starts_with('-') || l.ends_with('-') || !l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
        return Err("the host of the address is not a valid name".into());
    }
    let numeric = host.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let warn = numeric || host.split('.').any(|l| l.starts_with("xn--"));
    Ok(Checked { address: address.to_string(), host, warn })
}

/// The waiting requests of every person (pure: the real core wraps it with the audit).
#[derive(Default)]
pub struct OpenBook {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    by_user: BTreeMap<String, Vec<Waiting>>,
}

struct Waiting {
    card: AddressCard,
    at_ms: u64,
}

impl OpenBook {
    pub fn new() -> OpenBook {
        OpenBook::default()
    }
    /// Check the request and put it in the person's list; nothing is opened. The card says who asks, which address and what to look at.
    pub fn ask(&self, user: &str, app: &str, address: &str, now: u64) -> Result<AddressCard, String> {
        if user.is_empty() {
            return Err("no person is signed in".into());
        }
        crate::assistant::check_app(app)?;
        let c = check_address(address)?;
        let mut g = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let list = g.by_user.entry(user.to_string()).or_default();
        list.retain(|w| now.saturating_sub(w.at_ms) <= KEEP_MS);
        if list.iter().filter(|w| w.card.app == app).count() >= MAX_PER_APP {
            return Err(format!("{app} already has {MAX_PER_APP} addresses waiting for your answer"));
        }
        if list.len() >= MAX_WAITING {
            return Err("too many addresses are waiting for your answer".into());
        }
        g.next += 1;
        let id = format!("oa{}", g.next);
        let look = if c.warn { " Please look twice: the name is written in an unusual way (an international name or a bare number)." } else { "" };
        let words = format!("{app} asks to open this address in your Browser:\n{}\nThe site is {}. Open it only if you expect it.{look}", c.address, c.host);
        let card = AddressCard { id, app: app.into(), address: c.address, host: c.host, words, warn: c.warn };
        g.by_user.entry(user.to_string()).or_default().push(Waiting { card: card.clone(), at_ms: now });
        Ok(card)
    }
    /// The person's answer. The request leaves the list either way; the address comes back only for a yes, and only for the person asked.
    pub fn answer(&self, user: &str, id: &str, allow: bool, now: u64) -> Result<Option<String>, String> {
        let mut g = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let list = g.by_user.get_mut(user).ok_or("that request is no longer waiting")?;
        let i = list.iter().position(|w| w.card.id == id && now.saturating_sub(w.at_ms) <= KEEP_MS).ok_or("that request is no longer waiting")?;
        let w = list.remove(i);
        Ok(allow.then_some(w.card.address))
    }
}

#[cfg(test)]
#[path = "openaddr_tests.rs"]
mod tests;
