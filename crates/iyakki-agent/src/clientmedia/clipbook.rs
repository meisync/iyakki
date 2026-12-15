//! The computer's clipboard list for clients (`clipboard.sync`, F-MOB-10, EXPERIMENTAL): a small history of the person's most recent text copies,
//! fed by what the person copies on the computer and by what a client offers, read by a client that lists, takes or applies one.
//!
//! Text only, at most [`KEEP`] items a person (the oldest falls out), newest first, the same text once. The rules of what may travel (UTF-8, no NUL,
//! no empty text) are the mobile client's own (`iyakki_mobile_proto::clip::check`), the loop prevention is its [`ClipSync`]: applying an item makes
//! the screen report a copy, and that report is recognised and not listed again. Nothing here prints or logs a text; the callers audit by size.
//! The size limit is the client clipboard's ([`iyakki_core_api::client::media::MAX_CLIPBOARD`]) because a text travels as one JSON message.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use iyakki_core_api::client::media::MAX_CLIPBOARD;
use iyakki_mobile_proto::clip::{check, encode, ClipError, ClipItem, ClipKind, ClipPolicy, ClipSync, Incoming, Outgoing};

/// How many items a person's list keeps.
pub const KEEP: usize = 5;
/// The characters of a preview.
pub const PREVIEW_CHARS: usize = 60;
/// This end's id for the loop rules, and the id every offered item carries (the two must differ).
const COMPUTER: u64 = 1;
const CLIENT: u64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Computer,
    Phone,
}

impl Origin {
    /// The word of the wire.
    pub fn word(self) -> &'static str {
        match self {
            Origin::Computer => "computer",
            Origin::Phone => "phone",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub text: String,
    pub from: Origin,
}

impl std::fmt::Debug for Item {
    // a copied text may be a password
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Item({}, {} bytes, {})", self.id, self.text.len(), self.from.word())
    }
}

/// Why an offer was refused; the code is the wire word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    TooBig,
    NotText,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::Empty => "empty",
            Refusal::TooBig => "too_big",
            Refusal::NotText => "not_text",
        }
    }

    pub fn sentence(self) -> String {
        match self {
            Refusal::Empty => "There is nothing to send: the clipboard is empty.".into(),
            Refusal::TooBig => format!("This text is too big to send (the most is {} KB).", MAX_CLIPBOARD / 1024),
            Refusal::NotText => "This is not plain text, so it is not sent.".into(),
        }
    }
}

/// The text rules: the clip crate's, and the size of one client message.
fn rule(text: &str) -> Result<(), Refusal> {
    if text.len() > MAX_CLIPBOARD {
        return Err(Refusal::TooBig);
    }
    match check(ClipKind::Text, text.as_bytes()) {
        Ok(()) => Ok(()),
        Err(ClipError::Empty) => Err(Refusal::Empty),
        Err(ClipError::TooBig { .. }) => Err(Refusal::TooBig),
        Err(_) => Err(Refusal::NotText),
    }
}

struct Person {
    items: VecDeque<Item>,
    next_id: u32,
    sync: ClipSync,
    seq: u64,
}

impl Person {
    fn new() -> Person {
        Person { items: VecDeque::new(), next_id: 1, sync: ClipSync::new(COMPUTER, ClipPolicy { send: true, receive: true, pictures: false }), seq: 0 }
    }

    /// Put `text` first (an item with that text keeps its number); returns its number.
    fn push(&mut self, text: &str, from: Origin) -> u32 {
        if let Some(at) = self.items.iter().position(|i| i.text == text) {
            let mut item = self.items.remove(at).unwrap_or_else(|| unreachable!());
            item.from = from;
            let id = item.id;
            self.items.push_front(item);
            return id;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.items.push_front(Item { id, text: text.to_string(), from });
        self.items.truncate(KEEP);
        id
    }
}

/// Every person's list.
pub struct ClipBook {
    people: Mutex<HashMap<String, Person>>,
}

impl Default for ClipBook {
    fn default() -> ClipBook {
        ClipBook::new()
    }
}

impl ClipBook {
    pub fn new() -> ClipBook {
        ClipBook { people: Mutex::new(HashMap::new()) }
    }

    fn with<R>(&self, person: &str, f: impl FnOnce(&mut Person) -> R) -> R {
        let mut m = self.people.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 256 && !m.contains_key(person) {
            m.clear();
        }
        f(m.entry(person.to_string()).or_insert_with(Person::new))
    }

    /// The person copied `text` on the computer. `None` when it is not listed: it breaks the rules, or it is the echo of an item just applied.
    pub fn computer_copied(&self, person: &str, text: &str, now_ms: u64) -> Option<u32> {
        if rule(text).is_err() {
            return None;
        }
        self.with(person, |p| match p.sync.local_changed(ClipKind::Text, text.as_bytes(), false, now_ms) {
            Outgoing::Skip(iyakki_mobile_proto::clip::Skip::Echo) => None,
            Outgoing::Skip(iyakki_mobile_proto::clip::Skip::Refused(_)) => None,
            // sent, the same as the last, or too soon after the last: all are real copies of the person and are listed
            _ => Some(p.push(text, Origin::Computer)),
        })
    }

    /// A client offers `text`. Returns its number in the list.
    pub fn offer(&self, person: &str, _device: &str, text: &str, _now_ms: u64) -> Result<u32, Refusal> {
        rule(text)?;
        Ok(self.with(person, |p| p.push(text, Origin::Phone)))
    }

    /// The person's list, newest first.
    pub fn list(&self, person: &str) -> Vec<Item> {
        self.with(person, |p| p.items.iter().cloned().collect())
    }

    pub fn get(&self, person: &str, id: u32) -> Option<String> {
        self.with(person, |p| p.items.iter().find(|i| i.id == id).map(|i| i.text.clone()))
    }

    /// Item `id` becomes the computer's clipboard: the text to put on the screen, and the loop rules learn it so the screen's copy report of it is
    /// not listed again. `None` for a number that is not in the list.
    pub fn apply(&self, person: &str, id: u32, _now_ms: u64) -> Option<String> {
        self.with(person, |p| {
            let text = p.items.iter().find(|i| i.id == id)?.text.clone();
            p.seq += 1;
            let item = ClipItem { kind: ClipKind::Text, origin: CLIENT, seq: p.seq, sensitive: false, data: text.clone().into_bytes() };
            let bytes = encode(&item).ok()?;
            match p.sync.remote_arrived(&bytes) {
                Incoming::Apply(_) => Some(text),
                Incoming::Skip(_) => None,
            }
        })
    }

    /// Drop a person's list (they signed out of every session, or a test).
    pub fn forget(&self, person: &str) {
        self.people.lock().unwrap_or_else(|e| e.into_inner()).remove(person);
    }
}

/// One short line of a text for a list: newlines and runs of blanks become one space, cut at [`PREVIEW_CHARS`] characters.
pub fn preview(text: &str) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= PREVIEW_CHARS {
        return one;
    }
    let mut cut: String = one.chars().take(PREVIEW_CHARS).collect();
    cut.push('…');
    cut
}

/// A text as the HTML item the shell's clipboard history takes from a browser page (`Input::Rich`): markup characters escaped, so the shell reads the
/// same text back.
pub fn html_for_screen(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
