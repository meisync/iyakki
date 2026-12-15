//! The firewall screen's port: what the FIREWALL app may ask the core for. An SDK app never reads the firewall engine itself (the core rule):
//! it is handed a [`FirewallPort`], and the port is the shell's (the engine behind the core). The app only reads; the one thing it can do is
//! ask the shell to open Settings -> Firewall, where the rules change with the 60-second Keep/Undo and their own approvals.
//!
//! The plain facts ([`FwFacts`]) and the words made of them ([`summary`]) are here, pure and tested with made-up facts; they are the same
//! words the older FIREWALL tile (`iyakki-tile-firewall`, deleted) said. The port writes the audit lines itself (`firewall.tile.read` with the headline,
//! `firewall.tile.open_settings`), inside the call, so no app can forget one. [`MemFirewall`] is the in-memory port for tests and the preview.

use std::cell::RefCell;
use std::rc::Rc;

/// What the engine says about itself, in plain words of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FwStatus {
    On,
    Pending { secs_left: i64 },
    Off,
    OffThisBoot,
    NotProtected(String),
    Unavailable(String),
}

impl FwStatus {
    /// `ON`, `OFF` or `NOT PROTECTED` (what the audit line records).
    pub fn headline(&self) -> &'static str {
        match self {
            FwStatus::Off | FwStatus::OffThisBoot => "OFF",
            FwStatus::On | FwStatus::Pending { .. } => "ON",
            FwStatus::NotProtected(_) | FwStatus::Unavailable(_) => "NOT PROTECTED",
        }
    }
}

/// The outgoing part of the configuration, when it is switched on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FwOutgoing {
    pub block_by_default: bool,
    pub rules: usize,
    pub forwards: usize,
    pub port_forwards: usize,
}

/// Everything the screen says, as numbers and short texts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FwFacts {
    pub status: FwStatus,
    /// Enabled incoming rules.
    pub open_rules: usize,
    /// `None` when outgoing connections are not filtered.
    pub outgoing: Option<FwOutgoing>,
    pub last_error: Option<String>,
    pub warnings: Vec<String>,
    pub blocked_recent: usize,
}

impl FwFacts {
    /// A firewall that is on with nothing configured.
    pub fn plain_on() -> FwFacts {
        FwFacts { status: FwStatus::On, open_rules: 0, outgoing: None, last_error: None, warnings: Vec::new(), blocked_recent: 0 }
    }
}

/// Why the port gave no facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FwError {
    /// The core did not answer, or this program is not given the firewall engine (the UI over the core's socket).
    Unavailable,
}

impl FwError {
    /// The sentence to show the person.
    pub fn sentence(self) -> &'static str {
        match self {
            FwError::Unavailable => "The firewall state is not available now.",
        }
    }
}

/// What the app may ask of the shell. The port knows who is signed in and writes the audit lines itself.
pub trait FirewallPort {
    /// The facts now; the port records the read (`firewall.tile.read`, subject the headline).
    fn facts(&mut self) -> Result<FwFacts, FwError>;
    /// Ask the shell to open Settings -> Firewall (`firewall.tile.open_settings`). Nothing changes by this: the rules are changed there.
    fn open_rules(&mut self) -> Result<(), FwError>;
}

/// One line of the screen and whether it is good news, bad news or plain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Bad,
    Plain,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// The lines for the facts.
pub fn summary(f: &FwFacts) -> Vec<Line> {
    let mut out = Vec::new();
    let mut push = |text: String, tone: Tone| out.push(Line { text, tone });
    match &f.status {
        FwStatus::On => push("The firewall is ON. New incoming connections are blocked unless a rule allows them.".into(), Tone::Good),
        FwStatus::Pending { secs_left } => push(format!("A change is waiting for you: keep it within {secs_left} seconds or it is undone."), Tone::Plain),
        FwStatus::Off => push("The firewall is OFF. Every other computer on the network can reach this one.".into(), Tone::Bad),
        FwStatus::OffThisBoot => push("The firewall is OFF for this start only (boot setting).".into(), Tone::Bad),
        FwStatus::NotProtected(why) => push(format!("NOT PROTECTED: the rules are wanted but not in force ({why})."), Tone::Bad),
        FwStatus::Unavailable(why) => push(format!("NOT PROTECTED: this kernel cannot do it ({why})."), Tone::Bad),
    }
    push(format!("Incoming: {} allowed.", plural(f.open_rules, "rule", "rules")), Tone::Plain);
    match &f.outgoing {
        Some(o) => {
            let how = if o.block_by_default { "blocked unless a rule allows it" } else { "let out unless a rule blocks it" };
            push(format!("Outgoing: connections are {how}; {}, {}, {}.", plural(o.rules, "rule", "rules"), plural(o.forwards, "forwarding rule", "forwarding rules"), plural(o.port_forwards, "port forward", "port forwards")), Tone::Plain);
        }
        None => push("Outgoing: not filtered (everything may leave).".into(), Tone::Plain),
    }
    if let Some(e) = &f.last_error {
        push(format!("Last problem: {e}"), Tone::Bad);
    }
    for w in f.warnings.iter().take(3) {
        push(w.clone(), Tone::Bad);
    }
    if f.blocked_recent > 0 {
        push(format!("{} blocked lately.", plural(f.blocked_recent, "connection", "connections")), Tone::Plain);
    }
    out
}

#[derive(Default)]
struct Mem {
    facts: Option<FwFacts>,
    audit: Vec<(String, String)>,
    reads: usize,
    opened: usize,
    down: bool,
}

/// An in-memory port: facts you set, a switch that makes the core "not answer", and a record of the audit lines, the reads and the opens.
/// Clones share state, so a test keeps a handle while the app owns the other.
#[derive(Clone)]
pub struct MemFirewall(Rc<RefCell<Mem>>);

impl MemFirewall {
    pub fn new(facts: FwFacts) -> MemFirewall {
        MemFirewall(Rc::new(RefCell::new(Mem { facts: Some(facts), ..Mem::default() })))
    }
    /// A port that does not answer (what a host shows before it has the core).
    pub fn down() -> MemFirewall {
        MemFirewall(Rc::new(RefCell::new(Mem { down: true, ..Mem::default() })))
    }
    pub fn set_facts(&self, facts: FwFacts) {
        self.0.borrow_mut().facts = Some(facts);
    }
    pub fn set_down(&self, down: bool) {
        self.0.borrow_mut().down = down;
    }
    /// The audit lines so far: (action, subject).
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    /// How many times the facts were read.
    pub fn reads(&self) -> usize {
        self.0.borrow().reads
    }
    /// How many times the rules page was asked for.
    pub fn opened(&self) -> usize {
        self.0.borrow().opened
    }
}

impl FirewallPort for MemFirewall {
    fn facts(&mut self) -> Result<FwFacts, FwError> {
        let mut m = self.0.borrow_mut();
        if m.down {
            return Err(FwError::Unavailable);
        }
        let f = m.facts.clone().ok_or(FwError::Unavailable)?;
        m.reads += 1;
        m.audit.push(("firewall.tile.read".into(), f.status.headline().into()));
        Ok(f)
    }
    fn open_rules(&mut self) -> Result<(), FwError> {
        let mut m = self.0.borrow_mut();
        if m.down {
            return Err(FwError::Unavailable);
        }
        m.opened += 1;
        m.audit.push(("firewall.tile.open_settings".into(), String::new()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts_with(f: impl FnOnce(&mut FwFacts)) -> FwFacts {
        let mut v = FwFacts::plain_on();
        f(&mut v);
        v
    }

    // the four pure tests of the older tile, ported one by one

    #[test]
    fn the_words_follow_the_state_and_say_bad_news_plainly() {
        let on = summary(&facts_with(|_| {}));
        assert_eq!(on[0].tone, Tone::Good);
        assert!(on[0].text.starts_with("The firewall is ON"));
        assert!(on.iter().any(|l| l.text == "Outgoing: not filtered (everything may leave)."));
        let off = summary(&facts_with(|v| v.status = FwStatus::Off));
        assert_eq!(off[0].tone, Tone::Bad);
        let boot = summary(&facts_with(|v| v.status = FwStatus::OffThisBoot));
        assert!(boot[0].text.contains("for this start only"));
        let np = summary(&facts_with(|v| v.status = FwStatus::NotProtected("no kernel table".into())));
        assert!(np[0].text.contains("NOT PROTECTED") && np[0].text.contains("no kernel table"));
        let un = summary(&facts_with(|v| v.status = FwStatus::Unavailable("old kernel".into())));
        assert!(un[0].text.contains("this kernel cannot do it") && un[0].tone == Tone::Bad);
        let pend = summary(&facts_with(|v| v.status = FwStatus::Pending { secs_left: 42 }));
        assert!(pend[0].text.contains("42 seconds"));
    }

    #[test]
    fn the_outgoing_part_and_the_blocked_count_are_counted_in_words() {
        let v = facts_with(|v| v.outgoing = Some(FwOutgoing { block_by_default: true, ..FwOutgoing::default() }));
        let mut one = v.clone();
        one.blocked_recent = 1;
        let l = summary(&one);
        assert!(l.iter().any(|x| x.text.contains("blocked unless a rule allows it") && x.text.contains("0 rules")));
        assert!(l.iter().any(|x| x.text == "1 connection blocked lately."));
        let mut three = v;
        three.blocked_recent = 3;
        assert!(summary(&three).iter().any(|x| x.text == "3 connections blocked lately."));
        let open = facts_with(|v| v.outgoing = Some(FwOutgoing { block_by_default: false, rules: 1, forwards: 2, port_forwards: 1 }));
        assert!(summary(&open).iter().any(|x| x.text.contains("let out unless a rule blocks it; 1 rule, 2 forwarding rules, 1 port forward")));
    }

    #[test]
    fn problems_are_listed_and_warnings_stop_at_three() {
        let f = facts_with(|v| {
            v.last_error = Some("table busy".into());
            v.warnings = (1..=5).map(|i| format!("warn {i}")).collect();
            v.open_rules = 1;
        });
        let l = summary(&f);
        assert!(l.iter().any(|x| x.text == "Last problem: table busy" && x.tone == Tone::Bad));
        assert!(l.iter().any(|x| x.text == "Incoming: 1 rule allowed."));
        assert_eq!(l.iter().filter(|x| x.text.starts_with("warn ")).count(), 3);
    }

    #[test]
    fn the_headline_is_what_the_audit_records() {
        assert_eq!(FwStatus::On.headline(), "ON");
        assert_eq!(FwStatus::Pending { secs_left: 1 }.headline(), "ON");
        assert_eq!(FwStatus::OffThisBoot.headline(), "OFF");
        assert_eq!(FwStatus::Unavailable("x".into()).headline(), "NOT PROTECTED");
    }

    #[test]
    fn the_memory_port_records_reads_and_opens_in_the_audit_and_can_stop_answering() {
        let mut p = MemFirewall::new(FwFacts::plain_on());
        let h = p.clone();
        assert!(p.facts().is_ok() && p.open_rules().is_ok());
        assert_eq!(h.audit(), vec![("firewall.tile.read".to_string(), "ON".to_string()), ("firewall.tile.open_settings".to_string(), String::new())]);
        assert_eq!((h.reads(), h.opened()), (1, 1));
        h.set_down(true);
        assert_eq!(p.facts(), Err(FwError::Unavailable));
        assert_eq!(p.open_rules(), Err(FwError::Unavailable));
        assert_eq!((h.reads(), h.opened(), h.audit().len()), (1, 1, 2), "a refused call leaves no audit line");
        assert!(MemFirewall::down().facts().is_err());
    }
}
