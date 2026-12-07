//! Opening a link of a dialog through the core (F-SDK-3904): the shell hook of `Dialog::take_link` (in `modal`).
//!
//! The dialog opens nothing. An app that takes a pressed link gives it to a [`LinkOpener`]: it refuses what is not a web address, asks the core through
//! the [`OpenAddressPort`] (which checks the address and puts a card in words), shows the card as a [`Dialog`] and, ONLY after the person's yes,
//! asks the port to open the address the core gave back. A no, Esc and a link pressed while a card waits all answer "no" to the core; nothing is
//! opened. The port is the shell's over the core's `open_address` call; [`MemOpenAddress`] is the in-memory one for tests and the browser preview.
//!
//! The keyboard starts on "Don't open" (a stray Enter opens nothing), like every dialog whose main button does something the person cannot take back.

use std::cell::RefCell;
use std::rc::Rc;

use crate::modal::{Dialog, DialogEvent, DialogLink};

/// The card the core made for one link: who asks, which address, what to look at, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCard {
    pub id: String,
    pub words: String,
    pub address: String,
    pub warn: bool,
}

/// What an app asks of the rest of the system to open a link. Every refusal is a sentence.
pub trait OpenAddressPort {
    /// Ask to open `address` for the app: the core checks it (http or https, length, characters) and answers with the card, or a sentence.
    fn ask(&mut self, app: &str, address: &str) -> Result<OpenCard, String>;
    /// The person's answer to the card `id`. The address comes back only for a yes, once.
    fn answer(&mut self, id: &str, allow: bool) -> Result<Option<String>, String>;
    /// Open an address the core gave back after a yes (the shell shows it in the Browser).
    fn open(&mut self, address: &str) -> Result<(), String>;
}

/// What the app shows after a step: a sentence for the person (or nothing).
pub type Said = Option<String>;

/// The card of one pressed link, from the ask to the answer.
pub struct LinkOpener {
    app: String,
    base: u32,
    waiting: Option<(OpenCard, Dialog)>,
}

impl LinkOpener {
    /// `app` is the app's name as the core knows it; `base` is the first action number the card dialog may use.
    pub fn new(app: &str, base: u32) -> LinkOpener {
        LinkOpener { app: app.to_string(), base, waiting: None }
    }

    /// The card dialog the person has to answer, to be drawn and given the events (`None`: nothing waits).
    pub fn dialog(&mut self) -> Option<&mut Dialog> {
        self.waiting.as_mut().map(|(_, d)| d)
    }

    /// The same, to draw it (no change).
    pub fn dialog_ref(&self) -> Option<&Dialog> {
        self.waiting.as_ref().map(|(_, d)| d)
    }

    /// A link was pressed (`Dialog::take_link`): ask the core and show its card. Returns a sentence when nothing is shown.
    pub fn link(&mut self, port: &mut dyn OpenAddressPort, link: &DialogLink) -> Said {
        // a link still waiting for its answer is turned down first: one card at a time
        if let Some((old, _)) = self.waiting.take() {
            let _ = port.answer(&old.id, false);
        }
        if !link.web {
            return Some("That link is not a web address, so it is not opened.".into());
        }
        match port.ask(&self.app, &link.url) {
            Ok(card) => {
                // the keyboard starts on "Don't open": a stray Enter opens nothing
                let d = Dialog::confirm(self.base, "Open this address?", &card.words, "Open", true);
                self.waiting = Some((card, d));
                None
            }
            Err(why) => Some(why),
        }
    }

    /// The card dialog's event: the answer goes to the core, and a yes opens the address the core gave back.
    pub fn answered(&mut self, port: &mut dyn OpenAddressPort, ev: DialogEvent) -> Said {
        let allow = match ev {
            DialogEvent::Button(1) => true,
            DialogEvent::Button(_) | DialogEvent::Cancel => false,
            DialogEvent::Answer(_) | DialogEvent::None => return None,
        };
        let (card, _) = self.waiting.take()?;
        match port.answer(&card.id, allow) {
            Ok(Some(address)) => match port.open(&address) {
                Ok(()) => Some(format!("Opened {address} in your Browser.")),
                Err(why) => Some(why),
            },
            Ok(None) => Some("Not opened.".into()),
            Err(why) => Some(why),
        }
    }
}

#[derive(Default)]
struct Inner {
    next: u32,
    fail: Option<String>,
    asked: Vec<(String, String)>,
    answers: Vec<(String, bool)>,
    opened: Vec<String>,
    waiting: Vec<(String, String, String)>,
}

/// The most addresses one app may have waiting for an answer (the core's own limit is the same).
pub const MAX_WAITING_PER_APP: usize = 3;

/// The checks the core makes on an address (http or https, a host, plain ASCII, no user name, no backslash, at most 2048 bytes), in words. The conformance harness found that the fake once
/// made a card for `javascript:` and `file:` addresses, which the core never does; the fake now agrees. The finer checks (port number, host name shape) stay the core's.
pub fn check_address(address: &str) -> Result<(), String> {
    if address.is_empty() {
        return Err("there is no address to open".into());
    }
    if address.len() > 2048 {
        return Err("the address is too long (at most 2048 characters)".into());
    }
    if !address.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err("the address has a space, a control character or a letter outside plain ASCII in it (an international name is written in its xn-- form)".into());
    }
    if address.contains('\\') {
        return Err("the address has a backslash in it".into());
    }
    let lower = address.to_ascii_lowercase();
    let at = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return Err("only http and https addresses are opened".into());
    };
    let authority = address[at..].split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("the address has no host".into());
    }
    if authority.contains('@') {
        return Err("an address with a user name or password in it is not opened".into());
    }
    Ok(())
}

/// The in-memory port: it checks what the core checks first ([`check_address`]) and keeps what was asked, answered and opened. A clone shares it.
#[derive(Clone, Default)]
pub struct MemOpenAddress(Rc<RefCell<Inner>>);

impl MemOpenAddress {
    pub fn new() -> MemOpenAddress {
        MemOpenAddress::default()
    }
    /// The next ask fails with this sentence (once).
    pub fn fail_next(&self, why: &str) {
        self.0.borrow_mut().fail = Some(why.into());
    }
    /// `(app, address)` of every ask.
    pub fn asked(&self) -> Vec<(String, String)> {
        self.0.borrow().asked.clone()
    }
    /// `(card id, allow)` of every answer.
    pub fn answers(&self) -> Vec<(String, bool)> {
        self.0.borrow().answers.clone()
    }
    /// Every address opened.
    pub fn opened(&self) -> Vec<String> {
        self.0.borrow().opened.clone()
    }
}

impl OpenAddressPort for MemOpenAddress {
    fn ask(&mut self, app: &str, address: &str) -> Result<OpenCard, String> {
        let mut i = self.0.borrow_mut();
        if let Some(w) = i.fail.take() {
            return Err(w);
        }
        check_address(address)?;
        if i.waiting.iter().filter(|(_, _, a)| a == app).count() >= MAX_WAITING_PER_APP {
            return Err(format!("{app} already has {MAX_WAITING_PER_APP} questions waiting: answer one first"));
        }
        i.asked.push((app.into(), address.into()));
        i.next += 1;
        let id = format!("m{}", i.next);
        i.waiting.push((id.clone(), address.into(), app.into()));
        Ok(OpenCard { id, words: format!("{app} asks to open this address in your Browser:\n{address}"), address: address.into(), warn: false })
    }
    fn answer(&mut self, id: &str, allow: bool) -> Result<Option<String>, String> {
        let mut i = self.0.borrow_mut();
        i.answers.push((id.into(), allow));
        let at = i.waiting.iter().position(|(k, _, _)| k == id).ok_or("that request is no longer waiting")?;
        let (_, address, _) = i.waiting.remove(at);
        Ok(allow.then_some(address))
    }
    fn open(&mut self, address: &str) -> Result<(), String> {
        self.0.borrow_mut().opened.push(address.into());
        Ok(())
    }
}

#[cfg(test)]
#[path = "openaddress_tests.rs"]
mod tests;
