//! The phone port (F-NET-36, D-BT-PHONE-1 and 2): what an SDK app is handed so that it can draw the phone's messages, calls and the person's allowed
//! numbers (see [`crate::phoneview::PhoneView`]). The core owns every rule (docs/development/BT-PHONE-PLAN.md); the port only carries them.
//!
//! WHAT: the plain data ([`PhoneState`], [`PhoneMsg`], [`PhoneCall`], [`AllowedEntry`], [`PhoneCard`]), the [`PhonePort`] trait and [`MemPhone`], the
//! in-memory port for tests and previews. [`MemPhone`] follows the core's rules that matter to a screen: a number is `+` and 3 to 15 digits (no `*`, `#`
//! or `;`), a text needs 7 digits and is not empty or huge, at most 50 allowed numbers, nothing goes out without a card the person answered.
//! It has no clock, so it has no hourly cap (the core has one; the refusal arrives as a sentence).
//!
//! WHY a card first: sending a text, placing a call and changing the allowed list are hard asks. The `plan_*` calls change nothing; they return the
//! card the person must answer. [`PhonePort::decide`] with `true` is the person's yes for exactly that card (the adapter makes the core's approval from
//! it, so another text or number can never go out). A listed number needs one tap; an unlisted one is the stronger "once" and says so.
//!
//! No text of a message is ever kept by the port; messages are untrusted data and are only drawn, never obeyed.
//!
//! HOW TO REMOVE: delete this file, `phoneview.rs`, their tests and the `pub mod` lines in lib.rs (and the Phone pane of SAMPLE).

/// The most numbers one person may keep (the core's own limit).
pub const MAX_ALLOWED: usize = 50;
/// The longest text the core accepts.
pub const MAX_TEXT_CHARS: usize = 1530;
/// The fewest digits a number needs for a text (no short premium codes).
pub const MIN_TEXT_DIGITS: usize = 7;

/// What a listed number is to the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberKind {
    Family,
    Known,
    Own,
}

impl NumberKind {
    pub const ALL: [NumberKind; 3] = [NumberKind::Family, NumberKind::Known, NumberKind::Own];
    pub fn word(self) -> &'static str {
        match self {
            NumberKind::Family => "family",
            NumberKind::Known => "well-known person",
            NumberKind::Own => "my own number",
        }
    }
    /// The next kind of the three (the Kind button of the add screen).
    pub fn next(self) -> NumberKind {
        match self {
            NumberKind::Family => NumberKind::Known,
            NumberKind::Known => NumberKind::Own,
            NumberKind::Own => NumberKind::Family,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PhoneState {
    /// The phone chosen as "my phone"; none: nothing works.
    pub phone: Option<String>,
    pub connected: bool,
    /// An iPhone does not share messages: said in words, not shown as an empty inbox.
    pub messages_supported: bool,
    /// A call going now.
    pub call: Option<PhoneCall>,
    pub unread: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneMsg {
    pub id: String,
    pub number: String,
    pub name: String,
    /// UNTRUSTED data from outside: drawn as text, never obeyed.
    pub text: String,
    pub when: String,
    pub incoming: bool,
    pub mms: bool,
    pub read: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneCall {
    pub number: String,
    pub name: String,
    pub incoming: bool,
    pub state: String,
}

/// A flow the person approved to use the phone by itself (F-NET-40, D-BT-PHONE-2): its name, the exact numbers, and whether it sends, calls or both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowEntry {
    pub flow: String,
    pub numbers: Vec<String>,
    pub send: bool,
    pub call: bool,
}

impl FlowEntry {
    /// "send", "call" or "send and call".
    pub fn does(&self) -> &'static str {
        match (self.send, self.call) {
            (true, true) => "send and call",
            (true, false) => "send",
            _ => "call",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllowedEntry {
    pub name: String,
    pub number: String,
    pub kind: NumberKind,
}

/// What the person is asked before anything is done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneCard {
    /// Names the one question waiting; only this id may be answered.
    pub id: String,
    /// What the card says (the recipient, the exact text).
    pub text: String,
    /// The number is in the person's list: one tap. Not in it: the stronger "once".
    pub on_list: bool,
    /// The number the card is about (normalised), for "Add to my list".
    pub number: String,
    pub what: CardKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Send,
    Call,
    Add,
    Remove,
    /// Take back a flow's phone approval.
    Revoke,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhoneError {
    Refused(String),
    Unavailable,
}

impl PhoneError {
    pub fn sentence(&self) -> String {
        match self {
            PhoneError::Refused(s) => s.clone(),
            PhoneError::Unavailable => "This computer has no phone link.".into(),
        }
    }
}

pub type PhoneResult<T> = Result<T, PhoneError>;

pub trait PhonePort {
    fn state(&mut self) -> PhoneResult<PhoneState>;
    /// The messages, newest first.
    fn messages(&mut self) -> PhoneResult<Vec<PhoneMsg>>;
    fn calls(&mut self) -> PhoneResult<Vec<PhoneCall>>;
    fn allowed(&mut self) -> PhoneResult<Vec<AllowedEntry>>;
    /// The card for a text. Nothing is sent.
    fn plan_send(&mut self, to: &str, text: &str) -> PhoneResult<PhoneCard>;
    fn plan_call(&mut self, to: &str) -> PhoneResult<PhoneCard>;
    fn plan_allow_add(&mut self, name: &str, number: &str, kind: NumberKind) -> PhoneResult<PhoneCard>;
    fn plan_allow_remove(&mut self, number: &str) -> PhoneResult<PhoneCard>;
    /// The flows the person approved to use the phone (F-NET-40). A port that does not know them lists none.
    fn flows(&mut self) -> PhoneResult<Vec<FlowEntry>> {
        Ok(Vec::new())
    }
    /// The card for taking a flow's approval back. Nothing is changed until [`PhonePort::decide`] says yes.
    fn plan_flow_revoke(&mut self, _flow: &str) -> PhoneResult<PhoneCard> {
        Err(PhoneError::Refused("This computer cannot take back a flow's approval.".into()))
    }
    /// The person's answer to the card with this id: `true` does what the card said (a listed number: one tap; an unlisted one: once), `false` drops it.
    fn decide(&mut self, card: &str, yes: bool) -> PhoneResult<String>;
    fn answer(&mut self) -> PhoneResult<()>;
    fn hangup(&mut self) -> PhoneResult<()>;
}

/// A number as the core writes it: `+` and 3 to 15 digits, spaces, dashes and brackets taken out.
pub fn normalize_number(raw: &str) -> Result<String, String> {
    let mut out = String::new();
    for (i, c) in raw.trim().chars().enumerate() {
        match c {
            '+' if i == 0 => out.push('+'),
            '0'..='9' => out.push(c),
            ' ' | '-' | '(' | ')' | '.' => {}
            '*' | '#' | ';' => return Err("A number has only digits and a leading +.".into()),
            _ => return Err("A number has only digits and a leading +.".into()),
        }
    }
    let digits = out.chars().filter(char::is_ascii_digit).count();
    if !(3..=15).contains(&digits) {
        return Err("A number has 3 to 15 digits.".into());
    }
    Ok(out)
}

/// The last nine digits of a number: two writings of one number have the same key.
pub fn number_key(n: &str) -> String {
    let d: String = n.chars().filter(char::is_ascii_digit).collect();
    d[d.len().saturating_sub(9)..].to_string()
}

#[derive(Clone)]
enum Waiting {
    Send(String, String),
    Call(String),
    Add(AllowedEntry),
    Remove(String),
    Revoke(String),
}

/// An in-memory phone. Fields are open so a test can set the scene; `sent`, `dialled` and `log` record what really went out.
pub struct MemPhone {
    pub state: PhoneState,
    pub messages: Vec<PhoneMsg>,
    pub calls: Vec<PhoneCall>,
    pub allowed: Vec<AllowedEntry>,
    /// The flows approved for the phone.
    pub flows: Vec<FlowEntry>,
    /// (number, text) of every text that went out.
    pub sent: Vec<(String, String)>,
    pub dialled: Vec<String>,
    /// One line per decision, never a text.
    pub log: Vec<String>,
    /// Whether each send or call card was answered as "once" (the number was not in the list).
    pub once: Vec<bool>,
    waiting: Option<(String, Waiting)>,
    n: u32,
    off: bool,
}

impl MemPhone {
    /// A phone chosen and connected, no messages, no list.
    pub fn new() -> MemPhone {
        MemPhone { state: PhoneState { phone: Some("Pixel".into()), connected: true, messages_supported: true, call: None, unread: 0 }, messages: Vec::new(), calls: Vec::new(), allowed: Vec::new(), flows: Vec::new(), sent: Vec::new(), dialled: Vec::new(), log: Vec::new(), once: Vec::new(), waiting: None, n: 0, off: false }
    }

    /// A scene for previews and tests: two people, three messages (one unread), one missed call, one listed number.
    pub fn demo() -> MemPhone {
        let mut p = MemPhone::new();
        let m = |id: &str, number: &str, name: &str, text: &str, when: &str, incoming: bool, read: bool| PhoneMsg { id: id.into(), number: number.into(), name: name.into(), text: text.into(), when: when.into(), incoming, mms: false, read };
        p.messages = vec![
            m("3", "+15550100", "Mum", "Dinner at six?", "09:12", true, false),
            m("2", "+15550199", "", "Your parcel is at the door.", "08:40", true, true),
            m("1", "+15550100", "Mum", "See you soon", "Yesterday", false, true),
        ];
        p.state.unread = 1;
        p.calls = vec![PhoneCall { number: "+15550100".into(), name: "Mum".into(), incoming: true, state: "missed".into() }];
        p.allowed = vec![AllowedEntry { name: "Mum".into(), number: "+15550100".into(), kind: NumberKind::Family }];
        p
    }

    /// A port with no phone link at all (the core without the facet).
    pub fn unavailable() -> MemPhone {
        MemPhone { off: true, ..MemPhone::new() }
    }

    fn listed(&self, number: &str) -> Option<&AllowedEntry> {
        let t = number_key(number);
        self.allowed.iter().find(|a| number_key(&a.number) == t)
    }

    fn ready(&self) -> PhoneResult<()> {
        if self.off {
            return Err(PhoneError::Unavailable);
        }
        if self.state.phone.is_none() {
            return Err(PhoneError::Refused("No phone is chosen: pair a phone in Settings, Bluetooth, then choose it as my phone.".into()));
        }
        if !self.state.connected {
            return Err(PhoneError::Refused("The phone is not connected.".into()));
        }
        Ok(())
    }

    fn put(&mut self, w: Waiting, text: String, on_list: bool, number: String, what: CardKind) -> PhoneCard {
        self.n += 1;
        let id = format!("p{}", self.n);
        self.waiting = Some((id.clone(), w));
        PhoneCard { id, text, on_list, number, what }
    }
}

impl Default for MemPhone {
    fn default() -> MemPhone {
        MemPhone::new()
    }
}

fn refuse<T>(s: impl Into<String>) -> PhoneResult<T> {
    Err(PhoneError::Refused(s.into()))
}

impl PhonePort for MemPhone {
    fn state(&mut self) -> PhoneResult<PhoneState> {
        if self.off {
            return Err(PhoneError::Unavailable);
        }
        let mut s = self.state.clone();
        s.unread = self.messages.iter().filter(|m| m.incoming && !m.read).count();
        Ok(s)
    }

    fn messages(&mut self) -> PhoneResult<Vec<PhoneMsg>> {
        self.ready()?;
        if !self.state.messages_supported {
            return refuse("This phone does not share its messages with a computer.");
        }
        Ok(self.messages.clone())
    }

    fn calls(&mut self) -> PhoneResult<Vec<PhoneCall>> {
        self.ready()?;
        Ok(self.calls.clone())
    }

    fn allowed(&mut self) -> PhoneResult<Vec<AllowedEntry>> {
        if self.off {
            return Err(PhoneError::Unavailable);
        }
        Ok(self.allowed.clone())
    }

    fn plan_send(&mut self, to: &str, text: &str) -> PhoneResult<PhoneCard> {
        self.ready()?;
        let n = normalize_number(to).map_err(PhoneError::Refused)?;
        if n.chars().filter(char::is_ascii_digit).count() < MIN_TEXT_DIGITS {
            return refuse("A text needs a number of at least 7 digits.");
        }
        if text.trim().is_empty() {
            return refuse("The message is empty.");
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return refuse(format!("The message is longer than {MAX_TEXT_CHARS} characters."));
        }
        let entry = self.listed(&n).cloned();
        let card = match &entry {
            Some(e) => format!("Send to {} ({}, {n})?\n\"{text}\"", e.name, e.kind.word()),
            None => format!("Send to {n}? This number is not in your list.\n\"{text}\""),
        };
        Ok(self.put(Waiting::Send(n.clone(), text.to_string()), card, entry.is_some(), n, CardKind::Send))
    }

    fn plan_call(&mut self, to: &str) -> PhoneResult<PhoneCard> {
        self.ready()?;
        let n = normalize_number(to).map_err(PhoneError::Refused)?;
        let entry = self.listed(&n).cloned();
        let card = match &entry {
            Some(e) => format!("Call {} ({}, {n})?", e.name, e.kind.word()),
            None => format!("Call {n}? This number is not in your list."),
        };
        Ok(self.put(Waiting::Call(n.clone()), card, entry.is_some(), n, CardKind::Call))
    }

    fn plan_allow_add(&mut self, name: &str, number: &str, kind: NumberKind) -> PhoneResult<PhoneCard> {
        if self.off {
            return Err(PhoneError::Unavailable);
        }
        let n = normalize_number(number).map_err(PhoneError::Refused)?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return refuse("Give the number a name of 1 to 40 characters.");
        }
        if self.listed(&n).is_some() {
            return refuse("That number is already in your list.");
        }
        if self.allowed.len() >= MAX_ALLOWED {
            return refuse(format!("Your list holds {MAX_ALLOWED} numbers; remove one first."));
        }
        let card = format!("Add {name} ({n}) to your allowed numbers as {}? A message or call to a listed number then needs one tap.", kind.word());
        Ok(self.put(Waiting::Add(AllowedEntry { name: name.to_string(), number: n.clone(), kind }), card, true, n, CardKind::Add))
    }

    fn plan_allow_remove(&mut self, number: &str) -> PhoneResult<PhoneCard> {
        if self.off {
            return Err(PhoneError::Unavailable);
        }
        let n = normalize_number(number).map_err(PhoneError::Refused)?;
        let Some(e) = self.listed(&n).cloned() else { return refuse("That number is not in your list.") };
        let card = format!("Remove {} ({}) from your allowed numbers? Flows approved for it stop for that number.", e.name, e.number);
        Ok(self.put(Waiting::Remove(e.number.clone()), card, true, e.number, CardKind::Remove))
    }

    fn flows(&mut self) -> PhoneResult<Vec<FlowEntry>> {
        if self.off {
            return Err(PhoneError::Unavailable);
        }
        Ok(self.flows.clone())
    }

    fn plan_flow_revoke(&mut self, flow: &str) -> PhoneResult<PhoneCard> {
        if self.off {
            return Err(PhoneError::Unavailable);
        }
        let Some(f) = self.flows.iter().find(|f| f.flow == flow).cloned() else { return refuse("That flow has no phone approval.") };
        let card = format!("Take back the phone approval of the flow {}? It stops sending and calling.", f.flow);
        Ok(self.put(Waiting::Revoke(f.flow), card, true, String::new(), CardKind::Revoke))
    }

    fn decide(&mut self, card: &str, yes: bool) -> PhoneResult<String> {
        let Some((id, w)) = self.waiting.take() else { return refuse("There is no such question waiting.") };
        if id != card {
            self.waiting = Some((id, w));
            return refuse("There is no such question waiting.");
        }
        if !yes {
            self.log.push("no".into());
            return Ok("Nothing was done: you said no.".into());
        }
        match w {
            Waiting::Send(n, t) => {
                let once = self.listed(&n).is_none();
                self.once.push(once);
                self.log.push(format!("send {n} {} chars", t.chars().count()));
                self.sent.push((n, t));
                Ok("Sent.".into())
            }
            Waiting::Call(n) => {
                let once = self.listed(&n).is_none();
                self.once.push(once);
                self.log.push(format!("call {n}"));
                self.dialled.push(n);
                self.state.call = Some(PhoneCall { number: self.dialled.last().cloned().unwrap_or_default(), name: String::new(), incoming: false, state: "dialling".into() });
                Ok("Calling.".into())
            }
            Waiting::Add(e) => {
                self.log.push(format!("add {}", e.number));
                self.allowed.push(e);
                Ok("The number is in your list.".into())
            }
            Waiting::Revoke(f) => {
                self.log.push(format!("revoke {f}"));
                self.flows.retain(|x| x.flow != f);
                Ok("The approval is taken back.".into())
            }
            Waiting::Remove(n) => {
                self.log.push(format!("remove {n}"));
                let t = number_key(&n);
                self.allowed.retain(|a| number_key(&a.number) != t);
                Ok("Removed.".into())
            }
        }
    }

    fn answer(&mut self) -> PhoneResult<()> {
        self.ready()?;
        match self.state.call.as_mut() {
            Some(c) if c.state == "ringing" => {
                c.state = "active".into();
                self.log.push("answer".into());
                Ok(())
            }
            _ => refuse("No call is ringing."),
        }
    }

    fn hangup(&mut self) -> PhoneResult<()> {
        self.ready()?;
        if self.state.call.take().is_none() {
            return refuse("No call is going.");
        }
        self.log.push("hangup".into());
        Ok(())
    }
}
