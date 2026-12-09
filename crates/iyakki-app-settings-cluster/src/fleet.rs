//! Settings -> Fleet (experimental) as a `SettingsPanel` (deep link `tab:fleet`, aliases `pair` and `pairgroup`; administrators): the pair groups of this
//! computer, their members and the numbers they share, one-time join codes, requests to join, the work sent and received, and the accept-work switch
//! (F-FLEET-09; docs/development/FLEET-AND-MODEL-ROUTER-PLAN.md section 5).
//!
//! The page and the assistant's `fleet_*` tools are one thing: every change here is run by the port after a card that says what will change, answered
//! with its confirming button; the core asks as well (`fleet.join`, `fleet.manage`, `fleet.assign`, `fleet.receive`: hard asks). A join code is shown
//! here, to the person at this screen, and nowhere else (it is never in the audit).
//!
//! Keys: Up and Down choose a row, `c` create a fleet, `o` offer a join code, `j` join with a code, `y` or Enter approve a request, accept an offer or take
//! a task, `n` refuse, drop or decline, `x` remove the chosen member (or leave, on this computer's own row), `l` leave, `t` trust, `A` administrator, `m`
//! the accept-work setting, `T` the TLS switch of the channel, `a` where the chosen member is reached, `u` the relay switch, `h` the quiet hours of fleet work, `i` apply the work handed back
//! to the integration branch, `f` put the integration branch into your own branch, `r` look again, Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use iyakki_ui_sdk::settingrows::{self, Control, Group, Row as SRow};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{FleetAct, FleetPort, FleetView};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "fleet pair group pair computers join code members heartbeat disk cpu memory worker planner assign work accept work trusted fingerprint leave remove administrator experimental";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the card at this index: it acts on THAT card.
    Card(usize, Sub),
    Row(usize),
    Create,
    Offer,
    Join,
    Yes,
    No,
    Remove,
    Trust,
    Admin,
    Mode,
    Tls,
    Address,
    Relay,
    /// The quiet-hours form (F-FLEET-35).
    Quiet,
    /// The card of a work item that waits on this computer, answered yes or no (F-FLEET-18): the index in the page's list.
    WorkCard(usize, bool),
    /// A command on the list other members may ask this computer for, switched (F-FLEET-28): the index in the page's list.
    Command(usize),
    /// Shell lines from the fleet, switched; every line still asks (F-FLEET-28).
    ShellLines,
    /// Share this screen with the approved computers of the pair group, or stop (KI-5973): the core asks with its own hard card.
    Share,
    Integrate,
    Finalize,
    Leave,
    Look,
    /// The card was confirmed: run what is waiting.
    Run,
}

/// What a control of a card does (the old keys, on the card the control belongs to).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sub {
    Body,
    Menu,
    Do(DoAct),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DoAct {
    Yes,
    No,
    Remove,
    Trust,
    Admin,
    Address,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    Create,
    Join,
    /// The address of this member of this fleet.
    Address(String, String),
    /// The quiet windows of fleet work (F-FLEET-35).
    Quiet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Member { me: bool, admin: bool, trusted: bool },
    Request,
    /// A computer asks to see THIS computer's screen (KI-5997): a line to read; the card is answered in Machines, on this computer's own screen.
    ScreenAsk,
    Pending { offered: bool },
    Inbox { waiting: bool },
    Sent,
}

#[derive(Clone, Debug)]
struct Row {
    kind: Kind,
    id: String,
    fleet: String,
    title: String,
    sub: String,
    chip: &'static str,
    tone: Tone,
}

struct Snapshot {
    head: Vec<String>,
    rows: Vec<Row>,
    v: FleetView,
    mode: String,
    fleets: usize,
    tls: bool,
    relay: String,
}

pub struct FleetPanel {
    port: Box<dyn FleetPort>,
    fr: Frame<Act, FormKind>,
    /// What the open card will run when it is confirmed.
    pending: Option<FleetAct>,
    /// The cards whose details are open (by id) and the one whose menu is open.
    expanded: Vec<String>,
    menu: Option<String>,
}

/// The words after a member's name: what its state means and what to check (a lost member keeps its last numbers, labelled as last).
fn member_words(sub: String, state: &str, heartbeat: Option<&str>, me: bool) -> String {
    match (state, heartbeat) {
        ("lost", h) => {
            let mut t = format!("{sub} \u{b7} not answering: check that it is on and on the same network; work sent to it goes back to the queue");
            if let Some(h) = h {
                t.push_str(&format!(" \u{b7} last numbers: {h}"));
            }
            t
        }
        ("refused", _) => format!("{sub} \u{b7} refused: its key does not match the one you approved; remove it and pair again if you trust it"),
        (_, Some(h)) => format!("{sub} \u{b7} {h}"),
        (_, None) if !me => format!("{sub} \u{b7} waiting for its first numbers"),
        _ => sub,
    }
}

/// A refusal of the core in plain words, with what the person can do. Other texts are kept as the core said them.
fn plain_error(e: String) -> String {
    if e.starts_with("denied (no_card)") {
        "This change needs your own answer on this computer's screen. Press the button here, at this computer; a key or tap sent from another computer cannot answer it.".into()
    } else if e.starts_with("denied (card_declined)") {
        "You said no. Nothing was changed.".into()
    } else if e.starts_with("denied (not_granted)") || e.starts_with("denied (revoked)") {
        "This page may not change the fleet: allow it in Settings, Apps access, then try again.".into()
    } else {
        e
    }
}

fn snapshot(v: &FleetView) -> Snapshot {
    let mut head = vec![format!("This computer: fingerprint {}; {}.", v.my_fingerprint, v.listening.map(|p| format!("listening on port {p}")).unwrap_or_else(|| "not listening (it starts when a fleet is made or joined)".into()))];
    head.push(format!("Work sent by other members: {}.", v.accept_label));
    head.push(format!(
        "Channel: {} (T changes it). {}",
        if v.tls { "TLS, the certificate pinned by the other computers" } else { "plain, for the local network" },
        if v.relay.is_empty() { "Relay: off (u switches it on, for a member that cannot be reached directly).".to_string() } else { format!("Relay: on, this computer is reached at {} (u switches it off).", v.relay) }
    ));
    for o in &v.offers {
        head.push(format!("Join code {} for {}: tell it to the other computer, with this computer's address and port. {} s left. It works once.", o.code, o.short, o.expires_in));
    }
    let mut rows = vec![];
    for f in &v.fleets {
        for m in &f.members {
            let mut sub = format!("{} \u{b7} {} \u{b7} {}", f.name, m.fingerprint, if m.admin { "administrator" } else { "member" });
            match m.transport.as_str() {
                "tls" => sub.push_str(" \u{b7} over TLS"),
                "relay" => sub.push_str(" \u{b7} through the relay"),
                "tls-left" => sub.push_str(" \u{b7} it left TLS: set its new address (a)"),
                _ => {}
            }
            sub = member_words(sub, &m.state, m.heartbeat.as_deref(), m.me);
            let (chip, tone) = match m.state.as_str() {
                "this computer" | "up" => (if m.me { "this computer" } else { "up" }, Tone::Good),
                "lost" => ("lost", Tone::Warn),
                "refused" => ("refused", Tone::Warn),
                _ => ("not heard yet", Tone::Muted),
            };
            rows.push(Row { kind: Kind::Member { me: m.me, admin: m.admin, trusted: m.trusted }, id: m.id.clone(), fleet: f.id.clone(), title: m.name.clone(), sub, chip, tone });
        }
    }
    for r in &v.requests {
        rows.push(Row { kind: Kind::Request, id: r.id.clone(), fleet: r.fleet.clone(), title: format!("{} asks to join {}", r.name, r.short), sub: format!("fingerprint {}: approve only if the other computer shows the same", r.fingerprint), chip: "asks", tone: Tone::Warn });
    }
    for a in &v.screen_asks {
        rows.push(Row { kind: Kind::ScreenAsk, id: a.id.clone(), fleet: String::new(), title: format!("{} asks to see this computer's screen", a.name), sub: format!("fingerprint {}: answer on this computer's own screen, in Machines (Control + Alt + S); check the fingerprint is the one that computer shows", a.fingerprint), chip: "asks", tone: Tone::Warn });
    }
    for p in &v.pending {
        let offered = p.offer.is_some();
        rows.push(Row { kind: Kind::Pending { offered }, id: p.ticket.clone(), fleet: String::new(), title: format!("Our request to {}", p.addr), sub: p.offer.clone().unwrap_or_else(|| p.state.clone()), chip: if offered { "offer" } else { "waiting" }, tone: if offered { Tone::Warn } else { Tone::Muted } });
    }
    for x in v.inbox.iter().rev().take(20) {
        let waiting = x.state == "waiting";
        rows.push(Row { kind: Kind::Inbox { waiting }, id: x.id.clone(), fleet: x.fleet.clone(), title: format!("Work from {}: {}", x.from_name, x.title), sub: format!("{} \u{b7} no secrets travel; accepting does not start it yet", x.state), chip: if waiting { "waiting" } else { "answered" }, tone: if waiting { Tone::Warn } else { Tone::Good } });
    }
    for x in v.outbox.iter().rev().take(10) {
        rows.push(Row { kind: Kind::Sent, id: x.id.clone(), fleet: x.fleet.clone(), title: format!("Sent to {}: {}", x.to_name, x.title), sub: x.state.clone(), chip: "sent", tone: Tone::Muted });
    }
    Snapshot { head, rows, v: v.clone(), mode: v.accept.clone(), fleets: v.fleets.len(), tls: v.tls, relay: v.relay.clone() }
}

impl FleetPanel {
    pub fn new(port: Box<dyn FleetPort>) -> FleetPanel {
        FleetPanel { port, fr: Frame::new(), pending: None, expanded: Vec::new(), menu: None }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn selected(&self) -> usize {
        self.fr.sel
    }

    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }

    pub fn asking(&self) -> bool {
        self.fr.asking()
    }

    /// The title and the words of the open card.
    pub fn question(&self) -> Option<String> {
        self.fr.ask_text()
    }

    /// The open form.
    pub fn form(&self) -> Option<&ModalForm> {
        self.fr.form_ref()
    }

    fn snap(&self) -> Result<Snapshot, String> {
        self.port.view().map(|v| snapshot(&v))
    }

    fn ask(&mut self, a: FleetAct, title: &str, text: String, confirm: &str, danger: bool) {
        self.pending = Some(a);
        self.fr.ask(Act::Run, title, &text, confirm, danger);
    }

    fn run(&mut self) {
        let Some(a) = self.pending.take() else { return };
        if !self.port.is_admin() {
            return self.fr.fail("Only an administrator can change the fleet.");
        }
        match self.port.act(a) {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.fail(plain_error(e)),
        }
    }

    /// A control of card `i`: the focus moves to that card first, then the old key runs on it.
    fn at(&mut self, i: usize, sub: Sub) {
        let Ok(snap) = self.snap() else { return };
        let Some(r) = snap.rows.get(i) else { return };
        let id = r.id.clone();
        self.fr.sel = i;
        let was_menu = self.menu.take();
        match sub {
            Sub::Body => match self.expanded.iter().position(|e| *e == id) {
                Some(p) => {
                    self.expanded.remove(p);
                }
                None => self.expanded.push(id),
            },
            Sub::Menu => self.menu = if was_menu.as_deref() == Some(id.as_str()) { None } else { Some(id) },
            Sub::Do(d) => self.act(match d {
                DoAct::Yes => Act::Yes,
                DoAct::No => Act::No,
                DoAct::Remove => Act::Remove,
                DoAct::Trust => Act::Trust,
                DoAct::Admin => Act::Admin,
                DoAct::Address => Act::Address,
            }),
        }
    }

    fn set_expanded(&mut self, open: bool) {
        let Ok(snap) = self.snap() else { return };
        let Some(id) = snap.rows.get(self.fr.sel).map(|r| r.id.clone()) else { return };
        self.expanded.retain(|e| *e != id);
        if open {
            self.expanded.push(id);
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::Card(i, sub) = a {
            return self.at(i, sub);
        }
        self.menu = None;
        if let Act::Row(i) = a {
            self.fr.sel = i;
            return;
        }
        if a == Act::Run {
            return self.run();
        }
        if !self.port.is_admin() {
            return self.fr.fail("Only an administrator can change the fleet.");
        }
        let snap = match self.snap() {
            Ok(s) => s,
            Err(e) => return self.fr.fail(e),
        };
        let sel = self.fr.sel.min(snap.rows.len().saturating_sub(1));
        let cur = snap.rows.get(sel).cloned();
        let sole = if snap.fleets == 1 { snap.rows.iter().find(|r| matches!(r.kind, Kind::Member { .. })).map(|r| r.fleet.clone()) } else { None };
        let fleet_of_row = cur.as_ref().map(|r| r.fleet.clone()).filter(|f| !f.is_empty()).or(sole);
        const NO_FLEET: &str = "This computer is in no fleet.";
        match a {
            Act::Look => self.fr.ok("Looked again."),
            Act::Create => self.fr.open_form(ModalForm::new(A_FORM, "Create a fleet").text("Fleet name", "", "for example: workshop").text("Name of this computer", "", "how the other members see it"), FormKind::Create),
            Act::Join => self.fr.open_form(ModalForm::new(A_FORM, "Join a fleet").text("Address and port", "", "like 192.168.1.20:7671, from the computer that offers the code").text("Join code", "", "nine digits, works once").text("Name of this computer", "", "how the other members see it"), FormKind::Join),
            Act::Offer => match fleet_of_row {
                Some(f) => self.ask(FleetAct::Offer(f), "Make a join code?", "Make a one-time join code (ten minutes) for this fleet? Another computer that knows the code can ask to join; you still approve it.".into(), "Make the code", false),
                None => self.fr.fail("This computer is in no fleet yet. Create one first."),
            },
            Act::Mode => {
                let next = match snap.mode.as_str() {
                    "ask" => "never",
                    "never" => "members",
                    _ => "ask",
                };
                let label = self.port.accept_label(next);
                self.ask(FleetAct::Mode(next.into()), "Work from other members", format!("Work sent by other members: change to \"{label}\"?"), "Change", false);
            }
            Act::Tls => {
                let text = if snap.tls { "Make the fleet channel plain again (local network only)? Members that pinned its certificate must be given a plain address.".to_string() } else { "Make the fleet channel use TLS with this computer's certificate? Another computer far away reaches it at tls://ADDRESS:PORT#FINGERPRINT after its person compared the fingerprint.".to_string() };
                self.ask(FleetAct::Tls(!snap.tls), "The fleet channel", text, "Change", false);
            }
            Act::Relay => {
                let off = snap.relay.is_empty();
                let text = if off { "Switch the relay on? A member that cannot be reached directly can then be reached through a mailbox. Messages stay signed and sealed with the group key; the relay sees only who writes to which mailbox and when.".to_string() } else { "Switch the relay off? Members given a relay address are not reached until a direct address is set.".to_string() };
                self.ask(FleetAct::Relay(off), "The relay", text, "Change", false);
            }
            Act::Quiet => self.fr.open_form(
                ModalForm::new(A_FORM, "Quiet hours of fleet work")
                    .text("Master's quiet window", "", "like mon-fri 22:00-06:30, off to remove, empty to leave as it is")
                    .text("Rule inside it", "", "finish (running work ends) or pause (it is held); empty is finish")
                    .text("This computer's own window", "", "it takes no work and drains inside it; off to remove, empty to leave"),
                FormKind::Quiet,
            ),
            Act::WorkCard(i, yes) => match snap.v.work.cards.get(i) {
                Some(c) => {
                    let (id, summary) = (c.id.clone(), c.summary.clone());
                    if yes {
                        self.ask(FleetAct::WorkCard(id, true), "Let this run here?", format!("{summary}. Another member asked this computer to run it. Let it run?"), "Let it run", false);
                    } else {
                        self.ask(FleetAct::WorkCard(id, false), "Refuse this work?", format!("{summary}. The master is told."), "Refuse", true);
                    }
                }
                None => self.fr.fail("That card is gone."),
            },
            Act::Command(i) => match snap.v.work.commands.get(i) {
                Some(c) => {
                    let (name, on) = (c.name.clone(), !c.on);
                    let text = if on { format!("Let other members ask this computer to run {name}? It then runs without asking you each time; a shell line is never part of this list.") } else { format!("Take {name} off the list? Other members can no longer ask this computer to run it.") };
                    self.ask(FleetAct::Command(name, on), "Commands other members may run here", text, "Change", false);
                }
                None => self.fr.fail("That command is gone."),
            },
            Act::ShellLines => {
                let on = !snap.v.work.shell_lines;
                let text = if on { "Let other members send this computer shell lines? Each line still asks you every time, with the line on the card.".to_string() } else { "Stop accepting shell lines from other members?".to_string() };
                self.ask(FleetAct::ShellLines(on), "Shell lines from other members", text, "Change", false);
            }
            Act::Share => match self.port.sharing() {
                Some(on) => match self.port.share_screen(!on) {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.fail(plain_error(e)),
                },
                None => self.fr.fail("This computer cannot say whether it shares its screen now."),
            },
            Act::Address => match cur {
                Some(Row { kind: Kind::Member { me: false, .. }, fleet, id, title, .. }) => {
                    self.fr.open_form(ModalForm::new(A_FORM, &format!("Where is {title}?")).text("Address", "", "host:port, tls://host:port#fingerprint, or relay://mailbox"), FormKind::Address(fleet, id));
                }
                _ => self.fr.fail("Choose another member."),
            },
            Act::Integrate => match fleet_of_row {
                Some(f) => self.ask(FleetAct::Integrate(f, true), "Integrate the handed-back work?", "Apply the work the other members handed back to an integration branch of the open project, run its tests, and send the follow-ups for what did not apply? Your own branch is not touched until you integrate it.".into(), "Integrate", false),
                None => self.fr.fail(NO_FLEET),
            },
            Act::Finalize => match fleet_of_row {
                Some(f) => self.ask(FleetAct::Finalize(f), "Finalize the integration branch?", "Put the integration branch into your own branch of the open project?".into(), "Finalize", false),
                None => self.fr.fail(NO_FLEET),
            },
            Act::Leave => match fleet_of_row {
                Some(f) => self.ask(FleetAct::Leave(f), "Leave this fleet?", "Leave this fleet? The other members are told and this computer forgets the fleet.".into(), "Leave", true),
                None => self.fr.fail(NO_FLEET),
            },
            Act::Yes => match cur {
                Some(Row { kind: Kind::Request, id, title, sub, .. }) => self.ask(FleetAct::Approve(id), "Approve this request?", format!("{title}. {sub}. Approve?"), "Approve", false),
                Some(Row { kind: Kind::Pending { offered: true }, id, sub, .. }) => self.ask(FleetAct::Accept(id), "Join this fleet?", format!("{sub} Join?"), "Join", false),
                Some(Row { kind: Kind::Inbox { waiting: true }, id, title, .. }) => self.ask(FleetAct::Decide(id, true), "Accept this work?", format!("{title}. Accept it? Running it as a task on this computer is not built yet; it stays in the list as accepted."), "Accept", false),
                _ => {}
            },
            Act::No => match cur {
                Some(Row { kind: Kind::Request, id, title, .. }) => self.ask(FleetAct::Refuse(id), "Refuse this request?", format!("{title}. Refuse?"), "Refuse", true),
                Some(Row { kind: Kind::Pending { .. }, id, .. }) => self.ask(FleetAct::Drop(id), "Drop this request?", "Drop this request to join?".into(), "Drop", true),
                Some(Row { kind: Kind::Inbox { waiting: true }, id, title, .. }) => self.ask(FleetAct::Decide(id, false), "Decline this work?", format!("{title}. Decline it?"), "Decline", true),
                _ => {}
            },
            Act::Remove => match cur {
                Some(Row { kind: Kind::Member { me: true, .. }, fleet, .. }) => self.ask(FleetAct::Leave(fleet), "Leave this fleet?", "Leave this fleet? The other members are told and this computer forgets the fleet.".into(), "Leave", true),
                Some(Row { kind: Kind::Member { .. }, fleet, id, title, .. }) => self.ask(FleetAct::Remove(fleet, id), "Remove this member?", format!("Remove {title}? The group key changes, so it can no longer read or send fleet messages."), "Remove", true),
                _ => self.fr.fail("Choose a member to remove."),
            },
            Act::Trust => match cur {
                Some(Row { kind: Kind::Member { me: false, trusted, .. }, fleet, id, title, .. }) => {
                    self.ask(FleetAct::Trust(fleet, id, !trusted), "Trust this member?", format!("{} work from {title} without asking (when the setting is \"members\")?", if trusted { "Stop accepting" } else { "Accept" }), "Change", false);
                }
                _ => self.fr.fail("Choose another member to trust."),
            },
            Act::Admin => match cur {
                Some(Row { kind: Kind::Member { admin, .. }, fleet, id, title, .. }) => {
                    self.ask(FleetAct::Admin(fleet, id, !admin), "Administrator?", format!("Make {title} {} an administrator?", if admin { "no longer" } else { "" }), "Change", false);
                }
                _ => self.fr.fail("Choose a member."),
            },
            Act::Card(..) | Act::Row(_) | Act::Run => {}
        }
    }

    /// A saved form is not yet a change: it shows the card that says what will happen, and only its answer runs it.
    fn submit(&mut self, kind: FormKind, form: ModalForm) {
        let v = |i: usize| form.value(i);
        match kind.clone() {
            FormKind::Address(fleet, member) => {
                if v(0).is_empty() {
                    return self.fr.refuse(kind, form, "Give the address.");
                }
                let shown = v(0).split('#').next().unwrap_or("").to_string();
                self.ask(FleetAct::Address(fleet, member, v(0)), "Where is this member?", format!("Reach that member at {shown}? The address is kept as given; a pinned tls:// address needs the fingerprint the member shows."), "Set", false);
            }
            FormKind::Quiet => {
                let (master, rule, host) = (v(0).trim().to_string(), v(1).trim().to_string(), v(2).trim().to_string());
                if master.is_empty() && host.is_empty() {
                    return self.fr.refuse(kind, form, "Give a window for the master, for this computer, or both.");
                }
                if !matches!(rule.as_str(), "" | "finish" | "pause") {
                    return self.fr.refuse(kind, form, "The rule is finish or pause.");
                }
                let mut say = Vec::new();
                if !master.is_empty() {
                    say.push(if master == "off" { "The master's quiet hours by the clock stop.".to_string() } else { format!("The master's quiet hours follow the clock: {master}, and what runs is {}.", if rule == "pause" { "paused" } else { "finished" }) });
                }
                if !host.is_empty() {
                    say.push(if host == "off" { "This computer's own quiet hours stop.".to_string() } else { format!("This computer takes no work and drains during {host}.") });
                }
                self.ask(FleetAct::Schedule(master, rule, host), "Quiet hours of fleet work?", say.join(" "), "Set", false);
            }
            FormKind::Create => {
                if v(0).is_empty() || v(1).is_empty() {
                    return self.fr.refuse(kind, form, "Give the fleet and this computer a name.");
                }
                let name = v(0);
                self.ask(FleetAct::Create(name.clone(), v(1)), "Create this fleet?", format!("Create the fleet {name}? This computer becomes its administrator and starts listening for other members. While this computer is in a fleet the firewall opens the fleet port for the local network (shown in Settings, Firewall); leaving or closing the fleet removes it."), "Create", false);
            }
            FormKind::Join => {
                if v(0).is_empty() || v(1).is_empty() || v(2).is_empty() {
                    return self.fr.refuse(kind, form, "Give the address, the code and a name for this computer.");
                }
                let addr = v(0);
                self.ask(FleetAct::Join(addr.clone(), v(1), v(2)), "Join this fleet?", format!("Ask {addr} to let this computer join its fleet? An administrator there must approve, then you accept. While this computer is in a fleet the firewall opens the fleet port for the local network (shown in Settings, Firewall); leaving or closing the fleet removes it."), "Ask", false);
            }
        }
    }

    /// One card for one row: the main button follows what the row is, the rest is in its menu.
    fn card_spec(&mut self, i: usize, r: &Row) -> CardSpec {
        let (body, menu) = (self.fr.reg(Act::Card(i, Sub::Body)), self.fr.reg(Act::Card(i, Sub::Menu)));
        let mut reg = |s: &mut Self, d: DoAct| s.fr.reg(Act::Card(i, Sub::Do(d)));
        let mut badges = vec![(r.chip.to_string(), if r.tone == Tone::Good { BadgeTone::Ok } else if r.tone == Tone::Warn { BadgeTone::Warn } else { BadgeTone::Neutral })];
        let (mut switch, mut buttons, mut menu_items) = (None, Vec::new(), Vec::new());
        match &r.kind {
            Kind::Member { me, admin, trusted } => {
                if *admin {
                    badges.push(("administrator".into(), BadgeTone::Accent));
                }
                if *me {
                    menu_items.push(("Leave this fleet".to_string(), reg(self, DoAct::Remove), true));
                } else {
                    switch = Some((*trusted, reg(self, DoAct::Trust)));
                    menu_items.push((if *admin { "Not an administrator" } else { "Make administrator" }.to_string(), reg(self, DoAct::Admin), false));
                    menu_items.push(("Set address".to_string(), reg(self, DoAct::Address), false));
                    menu_items.push(("Remove".to_string(), reg(self, DoAct::Remove), true));
                }
            }
            Kind::Request => {
                buttons.push(("Approve".to_string(), reg(self, DoAct::Yes), true));
                menu_items.push(("Refuse".to_string(), reg(self, DoAct::No), true));
            }
            Kind::Pending { offered } => {
                if *offered {
                    buttons.push(("Join".to_string(), reg(self, DoAct::Yes), true));
                }
                menu_items.push(("Drop".to_string(), reg(self, DoAct::No), true));
            }
            Kind::Inbox { waiting } => {
                if *waiting {
                    buttons.push(("Accept".to_string(), reg(self, DoAct::Yes), true));
                    menu_items.push(("Decline".to_string(), reg(self, DoAct::No), true));
                }
            }
            Kind::Sent | Kind::ScreenAsk => {}
        }
        let has_menu = !menu_items.is_empty();
        CardSpec {
            name: r.title.clone(),
            badges,
            state: r.sub.chars().take(220).collect(),
            tone: r.tone,
            switch,
            body,
            buttons,
            menu: if has_menu { menu } else { 0 },
            menu_items,
            menu_open: has_menu && self.menu.as_deref() == Some(r.id.as_str()),
            expanded: self.expanded.contains(&r.id),
            focused: i == self.fr.sel,
            details: vec![(r.sub.clone(), Tone::Muted)],
            progress: None,
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        y = ink.para(c, 0.0, y, w, "Experimental. Pair IYAKKI computers into a fleet to share load and send each other work. Every change asks you first.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        let snap = match self.snap() {
            Ok(s) => s,
            Err(e) => return ink.para(c, 0.0, y, w, &e, TypeRole::Body, Tone::Warn, TextStyle::Regular),
        };
        let b: Vec<(String, u32, bool)> = [("Create fleet", Act::Create), ("Join a fleet", Act::Join), ("Look again", Act::Look)].into_iter().map(|(l, a)| (l.to_string(), self.fr.reg(a), primary_of(a))).collect();
        y = ink.buttons(c, 0.0, y, w, &b);
        // this computer: one group of rows
        let v = &snap.v;
        let listening = v.listening.map(|p| format!("listening on port {p}")).unwrap_or_else(|| "not listening (it starts when a fleet is made or joined)".into());
        let (mode, tls, relay, quiet) = (self.fr.reg(Act::Mode), self.fr.reg(Act::Tls), self.fr.reg(Act::Relay), self.fr.reg(Act::Quiet));
        let mut rows = vec![
            SRow::new("This computer", Some(&format!("fingerprint {}; {listening}.", v.my_fingerprint)), Control::None, 0),
            SRow::new("Work from other members", Some("Who may send this computer work."), Control::Value(v.accept_label.clone()), mode),
            SRow::new("Channel", Some(if v.tls { "TLS, the certificate pinned by the other computers." } else { "Plain, for the local network." }), Control::Value(if v.tls { "TLS" } else { "Plain" }.into()), tls),
            SRow::new("Relay", Some(&if v.relay.is_empty() { "Off. A member that cannot be reached directly needs it.".to_string() } else { format!("On, this computer is reached at {}.", v.relay) }), Control::Switch(!v.relay.is_empty()), relay),
        ];
        if let Some(on) = self.port.sharing() {
            rows.push(SRow::new(if on { "Stop sharing this screen" } else { "Share this screen" }, Some(if on { "Approved computers of the pair group may look at this screen." } else { "Lets a computer of the pair group ask to look at this screen. Each one still needs your approval." }), Control::Switch(on), self.fr.reg(Act::Share)));
        }
        rows.push(SRow::new("Quiet hours", Some(if v.quiet.is_empty() { "No quiet hours are set for fleet work." } else { &v.quiet }), Control::Chevron, quiet));
        for o in &v.offers {
            rows.push(SRow::new(&format!("Join code {}", o.code), Some(&format!("for {}: tell it to the other computer with this computer's address and port. {} s left. It works once.", o.short, o.expires_in)), Control::None, 0));
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("This computer", rows));
        // fleet work (F-FLEET-18, 40): what waits for this person, the master's items with their state in words, what each member can take
        if !v.work.cards.is_empty() {
            let mut rows = Vec::new();
            for (i, k) in v.work.cards.iter().enumerate() {
                let (yes, no) = (self.fr.reg(Act::WorkCard(i, true)), self.fr.reg(Act::WorkCard(i, false)));
                rows.push(SRow::new(&format!("Let it run: {}", clip(&k.summary, 70)), Some("Another member asked this computer to run it. It runs only after your yes."), Control::Chevron, yes));
                rows.push(SRow::new(&format!("Refuse: {}", clip(&k.summary, 70)), Some("The master is told."), Control::Chevron, no));
            }
            y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Waiting for you", rows));
        }
        if !v.work.items.is_empty() {
            let rows: Vec<SRow> = v.work.items.iter().map(|k| SRow::new(&format!("{} ({})", k.title, k.kind), Some(&k.words), Control::Value(k.state.clone()), 0)).collect();
            y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Fleet work", rows));
        }
        if !v.work.commands.is_empty() {
            let mut rows: Vec<SRow> = v.work.commands.iter().enumerate().map(|(i, k)| SRow::new(&k.name, Some("Other members may ask this computer to run it without asking you each time."), Control::Switch(k.on), self.fr.reg(Act::Command(i)))).collect();
            rows.push(SRow::new("Shell lines from other members", Some("Off unless you switch it on; each line still asks you, with the line on the card."), Control::Switch(v.work.shell_lines), self.fr.reg(Act::ShellLines)));
            y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Commands other members may run here", rows));
        }
        if !v.work.advice.is_empty() {
            let rows: Vec<SRow> = v.work.advice.iter().map(|k| SRow::new(&format!("About {}", clip(&k.work, 40)), Some(&k.text), Control::None, 0)).collect();
            y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Advice from the master", rows));
        }
        if !v.work.hosts.is_empty() {
            let rows: Vec<SRow> = v.work.hosts.iter().map(|k| SRow::new(&k.name, Some(&k.words), Control::Value(k.state.clone()), 0)).collect();
            y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("What each member can take", rows));
        }
        if snap.fleets > 0 {
            let (offer, integ, fin, leave) = (self.fr.reg(Act::Offer), self.fr.reg(Act::Integrate), self.fr.reg(Act::Finalize), self.fr.reg(Act::Leave));
            let rows = vec![
                SRow::new("Make a join code", Some("One-time, ten minutes."), Control::Chevron, offer),
                SRow::new("Integrate handed-back work", Some("Apply it to an integration branch and run its tests."), Control::Chevron, integ),
                SRow::new("Finalize the integration branch", Some("Put it into your own branch."), Control::Chevron, fin),
                SRow::new("Leave this fleet", Some("The other members are told."), Control::Chevron, leave),
            ];
            y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("The fleet", rows));
        }
        if snap.rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No fleet yet. Create one here, or join one.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, r) in snap.rows.iter().enumerate().take(80) {
            let spec = self.card_spec(i, r);
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        }
        if snap.rows.len() > 80 {
            y = ink.para(c, 0.0, y, w, &format!("{} rows not shown", snap.rows.len() - 80), TypeRole::Small, Tone::Bad, TextStyle::Bold);
        }
        y
    }
}

/// A line cut to `n` characters, with an ellipsis, for a row's title.
fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}\u{2026}", s.chars().take(n).collect::<String>()) }
}

fn primary_of(a: Act) -> bool {
    a == Act::Create
}

impl SettingsPanel for FleetPanel {
    fn id(&self) -> &'static str {
        "fleet"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["pair", "pairgroup"]
    }
    fn title(&self) -> String {
        "Fleet (experimental)".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "FleetPort"
    }
    fn summary(&self) -> Option<String> {
        let v = self.port.view().ok()?;
        let members: usize = v.fleets.iter().map(|f| f.members.len()).sum();
        Some(format!("{} fleet{}, {members} member{}", v.fleets.len(), if v.fleets.len() == 1 { "" } else { "s" }, if members == 1 { "" } else { "s" }))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("fleet_status", "The fleets of this computer: members with their disk, load and memory, join requests and offers, and the work sent and received. Changes nothing. (No join code is shown to the assistant.)", none, false),
            ToolSpec::new("fleet_work", "List the work sent to this computer and the work it sent. Changes nothing.", none, false),
            ToolSpec::new("fleet_pair", "Create a fleet, ask to join one, or answer a request to join (the person is asked, and so is the other computer's person).", r#"{"type":"object","properties":{"action":{"type":"string"},"name":{"type":"string"},"address":{"type":"string"}},"required":["action"]}"#, true),
            ToolSpec::new("fleet_assign", "Send a piece of work to another member of the fleet (no secret travels with it).", r#"{"type":"object","properties":{"member":{"type":"string"},"title":{"type":"string"}},"required":["member","title"]}"#, true),
            ToolSpec::new("fleet_receive", "Accept or decline work another member sent to this computer.", r#"{"type":"object","properties":{"id":{"type":"string"},"accept":{"type":"boolean"}},"required":["id","accept"]}"#, true),
            ToolSpec::new("fleet_leave", "Leave a fleet: the other members are told and this computer forgets it.", r#"{"type":"object","properties":{"fleet":{"type":"string"}},"required":["fleet"]}"#, true),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }

    /// F-SDK-2900: reads answer from the view (no join code is ever said). A change is the same `FleetAct` the page asks for, after the page's
    /// administrator check (the same words). Sending work and making a fleet stay on the page. To remove: delete with `runs_tools`.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let a = iyakki_ui_sdk::toolargs::Args::parse(args_json)?;
        let act = match tool {
            "fleet_status" => {
                let v = self.port.view()?;
                let fleets: Vec<String> = v.fleets.iter().map(|f| format!("{} ({} members)", f.name, f.members.len())).collect();
                let waiting = v.inbox.iter().filter(|i| i.state == "waiting").count();
                return Ok(format!(
                    "This computer: {}. Work from other members: {}. Fleets: {}. Join requests waiting: {}. Work waiting for you: {}.",
                    v.my_fingerprint,
                    v.accept_label,
                    if fleets.is_empty() { "none".to_string() } else { fleets.join(", ") },
                    v.requests.len(),
                    waiting
                ));
            }
            "fleet_work" => {
                let v = self.port.view()?;
                let mut lines: Vec<String> = v.inbox.iter().map(|i| format!("from {}: {} ({})", i.from_name, i.title, i.state)).collect();
                lines.extend(v.outbox.iter().map(|o| format!("to {}: {} ({})", o.to_name, o.title, o.state)));
                return Ok(if lines.is_empty() { "No work sent or received.".to_string() } else { lines.join("; ") });
            }
            "fleet_pair" => match a.str("action").unwrap_or("") {
                "approve" => FleetAct::Approve(a.str("id").ok_or("Say the request id.")?.to_string()),
                "refuse" => FleetAct::Refuse(a.str("id").ok_or("Say the request id.")?.to_string()),
                _ => return Err("Say action: approve or refuse (a request to join). Making a fleet or asking to join is done on the page, where the join code is typed.".into()),
            },
            "fleet_receive" => {
                let id = a.str("id").ok_or("Say the work id.")?.to_string();
                let accept = a.bool("accept").ok_or("Say accept: true or false.")?;
                FleetAct::Decide(id, accept)
            }
            "fleet_leave" => FleetAct::Leave(a.str("fleet").ok_or("Say the fleet id.")?.to_string()),
            "fleet_assign" => return Err("Work is sent to a member from the page (its row): nothing is sent from here.".into()),
            other => return Err(format!("this page has no tool {other}")),
        };
        if !self.port.is_admin() {
            return Err("Only an administrator can change the fleet.".into());
        }
        self.port.act(act)
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return if self.menu.take().is_some() { Flow::Stay } else { Flow::Back },
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse | Got::Tick | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.snap().map(|s| s.rows.len()).unwrap_or(0);
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Right => self.set_expanded(true),
                    UiKey::Left => self.set_expanded(false),
                    UiKey::Enter => self.act(Act::Yes),
                    UiKey::Char(c) => {
                        let a = match c {
                            'r' => Act::Look,
                            'c' => Act::Create,
                            'j' => Act::Join,
                            'o' => Act::Offer,
                            'm' => Act::Mode,
                            'T' => Act::Tls,
                            'u' => Act::Relay,
                            'h' => Act::Quiet,
                            'a' => Act::Address,
                            'i' => Act::Integrate,
                            'f' => Act::Finalize,
                            'l' => Act::Leave,
                            'y' => Act::Yes,
                            'n' => Act::No,
                            'x' => Act::Remove,
                            't' => Act::Trust,
                            'A' => Act::Admin,
                            _ => return Flow::Stay,
                        };
                        self.act(a);
                    }
                    other => self.fr.scroll_key(other),
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        let len = self.snap().map(|s| s.rows.len()).unwrap_or(0);
        self.fr.clamp_sel(len);
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
