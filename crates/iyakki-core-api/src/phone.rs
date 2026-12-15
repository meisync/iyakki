//! The phone the person chose, as the core serves it (D-BT-PHONE-1 and D-BT-PHONE-2, docs/development/BT-PHONE-PLAN.md): text messages, calls and
//! names over Bluetooth (MAP, HFP, PBAP), for the chat and for approved flows, with every safety rule in ONE place.
//!
//! * [`PhoneLink`] is the wire (the real one speaks the profiles; [`iyakki-core-fake`'s `FakePhone`] is memory). It holds NO policy.
//! * [`GuardedPhone`] is the policy around any link: numbers are checked, sends and calls need an [`Approval`] that names exactly what the card
//!   showed, a number not in the person's allowed list needs the stronger "send once" answer, at most [`SENDS_PER_HOUR`] messages and
//!   [`CALLS_PER_HOUR`] calls an hour, every action is audited WITHOUT the text (its length only), and a flow may send or call only after its own
//!   approval (flow name, exact numbers, send or call or both, a digest of its phone steps).
//! * Incoming text is untrusted DATA: nothing in this module reads an instruction out of a message. A list change, a flow approval, a send and a
//!   call each need an [`Approval`] that only the card's answer can make.
//!
//! This crate does no IO: the allowed list lives behind [`AllowedStore`], the clock behind [`PhoneClock`], the log behind [`PhoneAudit`].
//! NOT run against a real phone. To remove: delete this module, its line in `lib.rs`, `Core::phone` and the lines in `core-surface.txt`.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

pub const SENDS_PER_HOUR: usize = 10;
pub const CALLS_PER_HOUR: usize = 6;
pub const MAX_ALLOWED: usize = 50;
pub const MAX_SMS_CHARS: usize = 1530;
/// Fewest digits of a number a message may go to (a call may go to an emergency number of 3).
pub const MIN_SMS_DIGITS: usize = 7;

/// A number as it is dialled: an optional `+` and 3 to 15 digits. Spaces, dashes, dots and brackets are dropped; anything else (letters, `*`, `#`,
/// `;`, a line break) refuses the whole number.
pub fn normalize_number(raw: &str) -> Result<String, String> {
    let mut o = String::new();
    for (i, c) in raw.trim().chars().enumerate() {
        match c {
            ' ' | '-' | '.' | '(' | ')' => {}
            '+' if o.is_empty() && i == 0 => o.push('+'),
            d if d.is_ascii_digit() => o.push(d),
            _ => return Err("that is not a plain phone number (digits and a leading +)".into()),
        }
    }
    let digits = o.trim_start_matches('+').len();
    if !(3..=15).contains(&digits) {
        return Err("that is not a plain phone number (3 to 15 digits)".into());
    }
    Ok(o)
}

fn tail(n: &str) -> String {
    let d: String = n.chars().filter(char::is_ascii_digit).collect();
    d[d.len().saturating_sub(9)..].to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberKind {
    Family,
    Known,
    /// The person's own number (for alerts).
    Own,
}

impl NumberKind {
    pub fn word(self) -> &'static str {
        match self {
            NumberKind::Family => "family",
            NumberKind::Known => "well-known person",
            NumberKind::Own => "my own number",
        }
    }
    pub fn parse(s: &str) -> Option<NumberKind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "family" => Some(NumberKind::Family),
            "known" | "known person" | "well-known person" => Some(NumberKind::Known),
            "own" | "my own number" | "me" => Some(NumberKind::Own),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedNumber {
    pub name: String,
    pub number: String,
    pub kind: NumberKind,
}

/// What one flow may do with the phone, as the person approved it once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowPhoneApproval {
    pub flow: String,
    pub numbers: Vec<String>,
    pub send: bool,
    pub call: bool,
    /// Of the flow's phone steps (their kind, number and text template); another digest means the steps were edited.
    pub digest: String,
}

/// Where the person's list and flow approvals are kept (the real one: the core's own data folder, outside every file scope of an app or the agent, mode 0600).
pub trait AllowedStore: Send + Sync {
    fn load(&self, user: &str) -> Vec<AllowedNumber>;
    /// The list, or why it cannot be read (a damaged file, a bad name). A missing list is an empty one. Every decision and every change goes through this one, so an unreadable list is reported and never taken for an empty or a broader one (H4).
    fn load_checked(&self, user: &str) -> Result<Vec<AllowedNumber>, String> {
        Ok(self.load(user))
    }
    fn save(&self, user: &str, list: &[AllowedNumber]) -> Result<(), String>;
    fn load_flows(&self, user: &str) -> Vec<FlowPhoneApproval>;
    /// [`AllowedStore::load_checked`] for the flow approvals.
    fn load_flows_checked(&self, user: &str) -> Result<Vec<FlowPhoneApproval>, String> {
        Ok(self.load_flows(user))
    }
    fn save_flows(&self, user: &str, list: &[FlowPhoneApproval]) -> Result<(), String>;
}

pub trait PhoneClock: Send + Sync {
    fn now_secs(&self) -> u64;
}

pub trait PhoneAudit: Send + Sync {
    /// One line; never a message text.
    fn line(&self, text: &str);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub number: String,
    pub name: String,
    /// UNTRUSTED data from outside.
    pub text: String,
    pub when: String,
    pub incoming: bool,
    pub mms: bool,
    pub read: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallInfo {
    pub number: String,
    pub name: String,
    pub incoming: bool,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneContact {
    pub name: String,
    pub numbers: Vec<String>,
}

/// The wire to the chosen phone. No policy here.
pub trait PhoneLink: Send + Sync {
    fn phones(&self) -> Vec<String>;
    fn chosen(&self) -> Option<String>;
    fn choose(&self, name: &str) -> Result<String, String>;
    fn connected(&self) -> bool;
    fn messages_supported(&self) -> bool;
    fn messages(&self, max: usize) -> Result<Vec<Message>, String>;
    fn send_sms(&self, to: &str, text: &str) -> Result<(), String>;
    fn dial(&self, to: &str) -> Result<(), String>;
    fn answer(&self) -> Result<(), String>;
    fn hangup(&self) -> Result<(), String>;
    fn calls(&self) -> Result<Vec<CallInfo>, String>;
    fn contacts(&self) -> Result<Vec<PhoneContact>, String>;
}

impl<T: PhoneLink + ?Sized> PhoneLink for Arc<T> {
    fn phones(&self) -> Vec<String> {
        (**self).phones()
    }
    fn chosen(&self) -> Option<String> {
        (**self).chosen()
    }
    fn choose(&self, name: &str) -> Result<String, String> {
        (**self).choose(name)
    }
    fn connected(&self) -> bool {
        (**self).connected()
    }
    fn messages_supported(&self) -> bool {
        (**self).messages_supported()
    }
    fn messages(&self, max: usize) -> Result<Vec<Message>, String> {
        (**self).messages(max)
    }
    fn send_sms(&self, to: &str, text: &str) -> Result<(), String> {
        (**self).send_sms(to, text)
    }
    fn dial(&self, to: &str) -> Result<(), String> {
        (**self).dial(to)
    }
    fn answer(&self) -> Result<(), String> {
        (**self).answer()
    }
    fn hangup(&self) -> Result<(), String> {
        (**self).hangup()
    }
    fn calls(&self) -> Result<Vec<CallInfo>, String> {
        (**self).calls()
    }
    fn contacts(&self) -> Result<Vec<PhoneContact>, String> {
        (**self).contacts()
    }
}

/// What the person's yes was given to. Made only from the answered card ([`Approval::answered_yes`]); the facet compares it with what is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Send { to: String, text: String },
    Call { to: String },
    AllowAdd { name: String, number: String, kind: NumberKind },
    AllowEdit { old_number: String, name: String, number: String, kind: NumberKind },
    AllowRemove { number: String },
    FlowApprove { flow: String, numbers: Vec<String>, send: bool, call: bool, digest: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    action: Action,
    once: bool,
}

impl Approval {
    /// Only the layer that put a card in front of the person and got a yes calls this. `once` is the stronger answer for a number not in the list
    /// ("Send once").
    pub fn answered_yes(action: Action, once: bool) -> Approval {
        Approval { action, once }
    }
}

/// What a send or a call would be, for the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub number: String,
    pub name: Option<String>,
    pub kind: Option<NumberKind>,
    pub on_list: bool,
    pub card: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneStatus {
    pub phone: Option<String>,
    pub connected: bool,
    pub messages_supported: bool,
    pub call: Option<CallInfo>,
    pub unread: usize,
}

/// What an app, the chat or a flow may ask of the phone, for the person it was made for.
pub trait Phone: Send + Sync {
    fn status(&self) -> PhoneStatus;
    fn phones(&self) -> Vec<String>;
    fn choose_phone(&self, name: &str) -> Result<String, String>;
    /// Reading (the caller's scope ask is the tool layer's session grant): the text is untrusted data.
    fn messages(&self, max: usize) -> Result<Vec<Message>, String>;
    fn calls(&self) -> Result<Vec<CallInfo>, String>;
    fn contacts(&self) -> Result<Vec<PhoneContact>, String>;
    fn plan_send(&self, to: &str, text: &str) -> Result<Plan, String>;
    fn plan_call(&self, to: &str) -> Result<Plan, String>;
    fn send(&self, to: &str, text: &str, approval: &Approval) -> Result<(), String>;
    fn call(&self, to: &str, approval: &Approval) -> Result<(), String>;
    fn answer(&self) -> Result<(), String>;
    fn hangup(&self) -> Result<(), String>;
    fn allowed(&self) -> Vec<AllowedNumber>;
    fn allow_add(&self, name: &str, number: &str, kind: NumberKind, approval: &Approval) -> Result<(), String>;
    fn allow_edit(&self, old_number: &str, name: &str, number: &str, kind: NumberKind, approval: &Approval) -> Result<(), String>;
    fn allow_remove(&self, number: &str, approval: &Approval) -> Result<(), String>;
    fn approve_flow(&self, flow: &str, numbers: &[String], send: bool, call: bool, digest: &str, approval: &Approval) -> Result<(), String>;
    fn flow_approvals(&self) -> Vec<FlowPhoneApproval>;
    fn revoke_flow(&self, flow: &str) -> Result<(), String>;
    /// An unattended or attended run of an approved flow (the run id is for the audit line). An `Err` is the reason the run stops; the caller tells the person.
    fn flow_send(&self, flow: &str, run: &str, to: &str, text: &str, digest: &str) -> Result<(), String>;
    fn flow_call(&self, flow: &str, run: &str, to: &str, digest: &str) -> Result<(), String>;
}

/// A core that has no phone.
pub struct NoPhone;

fn none<T>() -> Result<T, String> {
    Err("this core has no phone link".into())
}

impl Phone for NoPhone {
    fn status(&self) -> PhoneStatus {
        PhoneStatus { phone: None, connected: false, messages_supported: false, call: None, unread: 0 }
    }
    fn phones(&self) -> Vec<String> {
        Vec::new()
    }
    fn choose_phone(&self, _: &str) -> Result<String, String> {
        none()
    }
    fn messages(&self, _: usize) -> Result<Vec<Message>, String> {
        none()
    }
    fn calls(&self) -> Result<Vec<CallInfo>, String> {
        none()
    }
    fn contacts(&self) -> Result<Vec<PhoneContact>, String> {
        none()
    }
    fn plan_send(&self, _: &str, _: &str) -> Result<Plan, String> {
        none()
    }
    fn plan_call(&self, _: &str) -> Result<Plan, String> {
        none()
    }
    fn send(&self, _: &str, _: &str, _: &Approval) -> Result<(), String> {
        none()
    }
    fn call(&self, _: &str, _: &Approval) -> Result<(), String> {
        none()
    }
    fn answer(&self) -> Result<(), String> {
        none()
    }
    fn hangup(&self) -> Result<(), String> {
        none()
    }
    fn allowed(&self) -> Vec<AllowedNumber> {
        Vec::new()
    }
    fn allow_add(&self, _: &str, _: &str, _: NumberKind, _: &Approval) -> Result<(), String> {
        none()
    }
    fn allow_edit(&self, _: &str, _: &str, _: &str, _: NumberKind, _: &Approval) -> Result<(), String> {
        none()
    }
    fn allow_remove(&self, _: &str, _: &Approval) -> Result<(), String> {
        none()
    }
    fn approve_flow(&self, _: &str, _: &[String], _: bool, _: bool, _: &str, _: &Approval) -> Result<(), String> {
        none()
    }
    fn flow_approvals(&self) -> Vec<FlowPhoneApproval> {
        Vec::new()
    }
    fn revoke_flow(&self, _: &str) -> Result<(), String> {
        none()
    }
    fn flow_send(&self, _: &str, _: &str, _: &str, _: &str, _: &str) -> Result<(), String> {
        none()
    }
    fn flow_call(&self, _: &str, _: &str, _: &str, _: &str) -> Result<(), String> {
        none()
    }
}

/// A short, change-detecting digest of a flow's phone steps (two FNV-1a runs, 32 hex digits). It notices EDITS by the person or the assistant; it is
/// not a signature against someone who can rewrite the approval store itself.
pub fn step_digest(steps: &str) -> String {
    let run = |seed: u64| steps.bytes().fold(seed, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{:016x}{:016x}", run(0xcbf29ce484222325), run(0x84222325cbf29ce4))
}

pub struct GuardedPhone<L: PhoneLink> {
    user: String,
    link: L,
    store: Arc<dyn AllowedStore>,
    clock: Arc<dyn PhoneClock>,
    audit: Arc<dyn PhoneAudit>,
    sends: Mutex<Vec<u64>>,
    calls: Mutex<Vec<u64>>,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 60 || n.chars().any(char::is_control) {
        return Err("give a name of 1 to 60 characters".into());
    }
    Ok(n.to_string())
}

impl<L: PhoneLink> GuardedPhone<L> {
    pub fn new<S: AllowedStore + 'static, C: PhoneClock + 'static, A: PhoneAudit + 'static>(user: &str, link: L, store: Arc<S>, clock: Arc<C>, audit: Arc<A>) -> GuardedPhone<L> {
        GuardedPhone { user: user.to_string(), link, store, clock, audit, sends: Mutex::new(Vec::new()), calls: Mutex::new(Vec::new()) }
    }

    fn log(&self, what: &str, rest: &str) {
        self.audit.line(&format!("{what} user={} {rest}", self.user));
    }

    fn entry(&self, number: &str) -> Option<AllowedNumber> {
        // an unreadable list allows nothing (the callers that decide or change something have refused already, in words)
        self.store.load_checked(&self.user).unwrap_or_default().into_iter().find(|a| a.number == number)
    }

    /// The list, or the plain reason it cannot be read.
    fn list(&self) -> Result<Vec<AllowedNumber>, String> {
        self.store.load_checked(&self.user)
    }

    fn flow_list(&self) -> Result<Vec<FlowPhoneApproval>, String> {
        self.store.load_flows_checked(&self.user)
    }

    fn name_for(&self, number: &str) -> Option<String> {
        if let Some(a) = self.entry(number) {
            return Some(a.name);
        }
        let t = tail(number);
        if t.len() < 5 {
            return None;
        }
        self.link.contacts().ok()?.into_iter().find(|c| c.numbers.iter().any(|n| tail(n) == t)).map(|c| c.name)
    }

    fn plan(&self, number: String, what: &str, text: Option<&str>) -> Plan {
        let entry = self.entry(&number);
        let name = self.name_for(&number);
        let who = match &name {
            Some(n) => format!("{n} ({number})"),
            None => number.clone(),
        };
        let shown = text.map(|t| format!("\n\"{t}\"")).unwrap_or_default();
        let card = match &entry {
            Some(e) => format!("{what} {} ({}, {number})?{shown}", e.name, e.kind.word()),
            None => format!("{what} {who}? This number is not in your list.{shown}\nAnswer Send once to do it this one time, or add the number to your list first (phone_allowed_add)."),
        };
        Plan { number, name, kind: entry.as_ref().map(|e| e.kind), on_list: entry.is_some(), card }
    }

    /// The link is there and chosen.
    fn ready(&self) -> Result<(), String> {
        self.list()?;
        if self.link.chosen().is_none() {
            return Err("no phone is chosen: pair a phone in Settings -> Bluetooth, then choose it as my phone".into());
        }
        if !self.link.connected() {
            return Err("the phone is not connected".into());
        }
        Ok(())
    }

    fn limit(&self, which: &Mutex<Vec<u64>>, cap: usize, what: &str) -> Result<(), String> {
        let now = self.clock.now_secs();
        let mut v = lk(which);
        v.retain(|t| *t + 3600 > now);
        if v.len() >= cap {
            let wait = ((v[0] + 3600).saturating_sub(now)).div_ceil(60).max(1);
            return Err(format!("at most {cap} {what} an hour: the next one can go in {wait} minutes"));
        }
        Ok(())
    }

    fn note(&self, which: &Mutex<Vec<u64>>) {
        lk(which).push(self.clock.now_secs());
    }

    fn check_text(text: &str) -> Result<(), String> {
        if text.trim().is_empty() {
            return Err("the message is empty".into());
        }
        if text.chars().count() > MAX_SMS_CHARS {
            return Err(format!("the message is longer than {MAX_SMS_CHARS} characters"));
        }
        Ok(())
    }

    fn sms_number(to: &str) -> Result<String, String> {
        let n = normalize_number(to)?;
        if n.trim_start_matches('+').len() < MIN_SMS_DIGITS {
            return Err("a text message does not go to a short number".into());
        }
        Ok(n)
    }

    fn do_send(&self, number: &str, text: &str, via: &str) -> Result<(), String> {
        let go = || -> Result<(), String> {
            self.ready()?;
            self.limit(&self.sends, SENDS_PER_HOUR, "messages")?;
            self.link.send_sms(number, text)?;
            self.note(&self.sends);
            Ok(())
        };
        let r = go();
        let result = match &r {
            Ok(()) => "ok".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        self.log("phone.send", &format!("to={number} len={} via={via} result={result}", text.chars().count()));
        r
    }

    fn do_call(&self, number: &str, via: &str) -> Result<(), String> {
        let go = || -> Result<(), String> {
            self.ready()?;
            self.limit(&self.calls, CALLS_PER_HOUR, "calls")?;
            self.link.dial(number)?;
            self.note(&self.calls);
            Ok(())
        };
        let r = go();
        let result = match &r {
            Ok(()) => "ok".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        self.log("phone.call", &format!("to={number} via={via} result={result}"));
        r
    }

    fn flow_check(&self, flow: &str, to: &str, digest: &str) -> Result<(FlowPhoneApproval, String), String> {
        self.list()?;
        let ap = self.flow_list()?.into_iter().find(|a| a.flow == flow).ok_or_else(|| format!("the flow {flow} is not approved to use the phone"))?;
        if ap.digest != digest {
            return Err(format!("the phone steps of the flow {flow} changed since you approved them: approve it again"));
        }
        let n = normalize_number(to)?;
        if !ap.numbers.contains(&n) {
            return Err(format!("{n} is not one of the numbers you approved for the flow {flow}"));
        }
        if self.entry(&n).is_none() {
            return Err(format!("{n} was removed from your list since you approved the flow {flow}"));
        }
        Ok((ap, n))
    }

    fn need(&self, got: &Approval, want: Action, normalised: impl Fn(&Action) -> Action) -> Result<(), String> {
        if normalised(&got.action) == want { Ok(()) } else { Err("the answer you gave was for something else than this: it is asked again".into()) }
    }
}

fn norm_action(a: &Action) -> Action {
    let n = |x: &str| normalize_number(x).unwrap_or_else(|_| x.to_string());
    match a {
        Action::Send { to, text } => Action::Send { to: n(to), text: text.clone() },
        Action::Call { to } => Action::Call { to: n(to) },
        Action::AllowAdd { name, number, kind } => Action::AllowAdd { name: name.trim().to_string(), number: n(number), kind: *kind },
        Action::AllowEdit { old_number, name, number, kind } => Action::AllowEdit { old_number: n(old_number), name: name.trim().to_string(), number: n(number), kind: *kind },
        Action::AllowRemove { number } => Action::AllowRemove { number: n(number) },
        Action::FlowApprove { flow, numbers, send, call, digest } => Action::FlowApprove { flow: flow.clone(), numbers: numbers.iter().map(|x| n(x)).collect(), send: *send, call: *call, digest: digest.clone() },
    }
}

impl<L: PhoneLink> Phone for GuardedPhone<L> {
    fn status(&self) -> PhoneStatus {
        let supported = self.link.messages_supported();
        PhoneStatus {
            phone: self.link.chosen(),
            connected: self.link.connected(),
            messages_supported: supported,
            call: self.link.calls().ok().and_then(|c| c.into_iter().next()),
            unread: if supported { self.link.messages(50).map(|m| m.iter().filter(|x| x.incoming && !x.read).count()).unwrap_or(0) } else { 0 },
        }
    }

    fn phones(&self) -> Vec<String> {
        self.link.phones()
    }

    fn choose_phone(&self, name: &str) -> Result<String, String> {
        let r = self.link.choose(name);
        self.log("phone.choose", &format!("phone={} result={}", name.trim(), if r.is_ok() { "ok" } else { "refused" }));
        r
    }

    fn messages(&self, max: usize) -> Result<Vec<Message>, String> {
        self.ready()?;
        if !self.link.messages_supported() {
            return Err("this phone does not share messages with a computer (an iPhone shares calls and names only)".into());
        }
        let mut m = self.link.messages(max.clamp(1, 50))?;
        for x in &mut m {
            if let Some(n) = self.name_for(&x.number) {
                x.name = n;
            }
        }
        self.log("phone.read_messages", &format!("count={}", m.len()));
        Ok(m)
    }

    fn calls(&self) -> Result<Vec<CallInfo>, String> {
        self.ready()?;
        let mut c = self.link.calls()?;
        for x in &mut c {
            if let Some(n) = self.name_for(&x.number) {
                x.name = n;
            }
        }
        Ok(c)
    }

    fn contacts(&self) -> Result<Vec<PhoneContact>, String> {
        self.ready()?;
        let c = self.link.contacts()?;
        self.log("phone.read_contacts", &format!("count={}", c.len()));
        Ok(c)
    }

    fn plan_send(&self, to: &str, text: &str) -> Result<Plan, String> {
        let n = Self::sms_number(to)?;
        Self::check_text(text)?;
        self.list()?;
        Ok(self.plan(n, "Send this text message to", Some(text)))
    }

    fn plan_call(&self, to: &str) -> Result<Plan, String> {
        self.list()?;
        Ok(self.plan(normalize_number(to)?, "Call", None))
    }

    fn send(&self, to: &str, text: &str, approval: &Approval) -> Result<(), String> {
        let n = Self::sms_number(to)?;
        Self::check_text(text)?;
        self.need(approval, Action::Send { to: n.clone(), text: text.to_string() }, norm_action)?;
        self.list()?;
        let via = if self.entry(&n).is_some() {
            "list"
        } else if approval.once {
            "once"
        } else {
            let e = format!("{n} is not in your list: it needs the Send once answer");
            self.log("phone.send", &format!("to={n} len={} via=none result=refused: {e}", text.chars().count()));
            return Err(e);
        };
        self.do_send(&n, text, via)
    }

    fn call(&self, to: &str, approval: &Approval) -> Result<(), String> {
        let n = normalize_number(to)?;
        self.need(approval, Action::Call { to: n.clone() }, norm_action)?;
        self.list()?;
        let via = if self.entry(&n).is_some() {
            "list"
        } else if approval.once {
            "once"
        } else {
            let e = format!("{n} is not in your list: it needs the Send once answer");
            self.log("phone.call", &format!("to={n} via=none result=refused: {e}"));
            return Err(e);
        };
        self.do_call(&n, via)
    }

    fn answer(&self) -> Result<(), String> {
        self.ready()?;
        if !self.link.calls()?.iter().any(|c| c.incoming && c.state == "incoming") {
            return Err("no call is ringing".into());
        }
        let r = self.link.answer();
        self.log("phone.answer", &format!("result={}", if r.is_ok() { "ok" } else { "refused" }));
        r
    }

    fn hangup(&self) -> Result<(), String> {
        self.ready()?;
        let r = self.link.hangup();
        self.log("phone.hangup", &format!("result={}", if r.is_ok() { "ok" } else { "refused" }));
        r
    }

    fn allowed(&self) -> Vec<AllowedNumber> {
        self.store.load(&self.user)
    }

    fn allow_add(&self, name: &str, number: &str, kind: NumberKind, approval: &Approval) -> Result<(), String> {
        let n = normalize_number(number)?;
        let name = clean_name(name)?;
        self.need(approval, Action::AllowAdd { name: name.clone(), number: n.clone(), kind }, norm_action)?;
        let mut l = self.list()?;
        if l.iter().any(|a| a.number == n) {
            return Err(format!("{n} is already in your list"));
        }
        if l.len() >= MAX_ALLOWED {
            return Err(format!("the list holds at most {MAX_ALLOWED} numbers"));
        }
        l.push(AllowedNumber { name: name.clone(), number: n.clone(), kind });
        self.store.save(&self.user, &l)?;
        self.log("phone.allow_add", &format!("name={name} number={n} kind={}", kind.word()));
        Ok(())
    }

    fn allow_edit(&self, old_number: &str, name: &str, number: &str, kind: NumberKind, approval: &Approval) -> Result<(), String> {
        let old = normalize_number(old_number)?;
        let n = normalize_number(number)?;
        let name = clean_name(name)?;
        self.need(approval, Action::AllowEdit { old_number: old.clone(), name: name.clone(), number: n.clone(), kind }, norm_action)?;
        let mut l = self.list()?;
        let i = l.iter().position(|a| a.number == old).ok_or_else(|| format!("{old} is not in your list"))?;
        if n != old && l.iter().any(|a| a.number == n) {
            return Err(format!("{n} is already in your list"));
        }
        l[i] = AllowedNumber { name: name.clone(), number: n.clone(), kind };
        self.store.save(&self.user, &l)?;
        self.log("phone.allow_edit", &format!("name={name} old={old} number={n} kind={}", kind.word()));
        Ok(())
    }

    fn allow_remove(&self, number: &str, approval: &Approval) -> Result<(), String> {
        let n = normalize_number(number)?;
        self.need(approval, Action::AllowRemove { number: n.clone() }, norm_action)?;
        let mut l = self.list()?;
        let before = l.len();
        l.retain(|a| a.number != n);
        if l.len() == before {
            return Err(format!("{n} is not in your list"));
        }
        self.store.save(&self.user, &l)?;
        self.log("phone.allow_remove", &format!("number={n}"));
        Ok(())
    }

    fn approve_flow(&self, flow: &str, numbers: &[String], send: bool, call: bool, digest: &str, approval: &Approval) -> Result<(), String> {
        if flow.trim().is_empty() || !(send || call) || numbers.is_empty() {
            return Err("an approval names a flow, at least one number and send, call or both".into());
        }
        let ns: Vec<String> = numbers.iter().map(|x| normalize_number(x)).collect::<Result<_, _>>()?;
        self.need(approval, Action::FlowApprove { flow: flow.to_string(), numbers: ns.clone(), send, call, digest: digest.to_string() }, norm_action)?;
        for n in &ns {
            if self.entry(n).is_none() {
                return Err(format!("{n} is not in your list: a flow may use only numbers in the list"));
            }
        }
        self.list()?;
        let mut l: Vec<FlowPhoneApproval> = self.flow_list()?.into_iter().filter(|a| a.flow != flow).collect();
        l.push(FlowPhoneApproval { flow: flow.to_string(), numbers: ns.clone(), send, call, digest: digest.to_string() });
        self.store.save_flows(&self.user, &l)?;
        self.log("phone.flow_approve", &format!("flow={flow} numbers={} send={send} call={call}", ns.join(",")));
        Ok(())
    }

    fn flow_approvals(&self) -> Vec<FlowPhoneApproval> {
        let list = self.store.load(&self.user);
        self.store
            .load_flows(&self.user)
            .into_iter()
            .map(|mut a| {
                a.numbers.retain(|n| list.iter().any(|e| &e.number == n));
                a
            })
            .filter(|a| !a.numbers.is_empty())
            .collect()
    }

    fn revoke_flow(&self, flow: &str) -> Result<(), String> {
        let mut l = self.flow_list()?;
        let before = l.len();
        l.retain(|a| a.flow != flow);
        if l.len() == before {
            return Err(format!("the flow {flow} has no phone approval"));
        }
        self.store.save_flows(&self.user, &l)?;
        self.log("phone.flow_revoke", &format!("flow={flow}"));
        Ok(())
    }

    fn flow_send(&self, flow: &str, run: &str, to: &str, text: &str, digest: &str) -> Result<(), String> {
        let via = format!("flow:{flow} run={run}");
        let checked = self.flow_check(flow, to, digest).and_then(|(ap, n)| {
            Self::check_text(text)?;
            if ap.send { Ok(n) } else { Err(format!("the flow {flow} is not approved to send messages")) }
        });
        match checked {
            Ok(n) => self.do_send(&n, text, &via),
            Err(e) => {
                self.log("phone.send", &format!("to={to} len={} via={via} result=refused: {e}", text.chars().count()));
                Err(e)
            }
        }
    }

    fn flow_call(&self, flow: &str, run: &str, to: &str, digest: &str) -> Result<(), String> {
        let via = format!("flow:{flow} run={run}");
        let checked = self.flow_check(flow, to, digest).and_then(|(ap, n)| if ap.call { Ok(n) } else { Err(format!("the flow {flow} is not approved to call")) });
        match checked {
            Ok(n) => self.do_call(&n, &via),
            Err(e) => {
                self.log("phone.call", &format!("to={to} via={via} result=refused: {e}"));
                Err(e)
            }
        }
    }
}
