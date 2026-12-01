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
//! the accept-work setting, `T` the TLS switch of the channel, `a` where the chosen member is reached, `u` the relay switch, `i` apply the work handed back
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

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{FleetAct, FleetPort, FleetView};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "fleet pair group pair computers join code members heartbeat disk cpu memory worker planner assign work accept work trusted fingerprint leave remove administrator experimental";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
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
    Integrate,
    Finalize,
    Leave,
    Look,
    /// The card was confirmed: run what is waiting.
    Run,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    Create,
    Join,
    /// The address of this member of this fleet.
    Address(String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Member { me: bool, admin: bool, trusted: bool },
    Request,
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
            if let Some(h) = &m.heartbeat {
                sub = format!("{sub} \u{b7} {h}");
            } else if !m.me {
                sub = format!("{sub} \u{b7} no numbers yet");
            }
            let (chip, tone) = match m.state.as_str() {
                "this computer" | "up" => (if m.me { "this computer" } else { "up" }, Tone::Good),
                "lost" => ("lost", Tone::Warn),
                "refused" => ("refused", Tone::Warn),
                _ => ("not heard yet", Tone::Muted),
            };
            rows.push(Row { kind: Kind::Member { me: m.me, admin: m.admin, trusted: m.trusted }, id: m.id.clone(), fleet: f.id.clone(), title: format!("{}{}", m.name, if m.trusted { " (trusted)" } else { "" }), sub, chip, tone });
        }
    }
    for r in &v.requests {
        rows.push(Row { kind: Kind::Request, id: r.id.clone(), fleet: r.fleet.clone(), title: format!("{} asks to join {}", r.name, r.short), sub: format!("fingerprint {}: approve only if the other computer shows the same", r.fingerprint), chip: "asks", tone: Tone::Warn });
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
    Snapshot { head, rows, mode: v.accept.clone(), fleets: v.fleets.len(), tls: v.tls, relay: v.relay.clone() }
}

impl FleetPanel {
    pub fn new(port: Box<dyn FleetPort>) -> FleetPanel {
        FleetPanel { port, fr: Frame::new(), pending: None }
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
            Err(e) => self.fr.fail(e),
        }
    }

    fn act(&mut self, a: Act) {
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
                None => self.fr.fail("This computer is in no fleet yet: press c to create one."),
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
            Act::Address => match cur {
                Some(Row { kind: Kind::Member { me: false, .. }, fleet, id, title, .. }) => {
                    self.fr.open_form(ModalForm::new(A_FORM, &format!("Where is {title}?")).text("Address", "", "host:port, tls://host:port#fingerprint, or relay://mailbox"), FormKind::Address(fleet, id));
                }
                _ => self.fr.fail("Choose another member."),
            },
            Act::Integrate => match fleet_of_row {
                Some(f) => self.ask(FleetAct::Integrate(f, true), "Integrate the handed-back work?", "Apply the work the other members handed back to an integration branch of the open project, run its tests, and send the follow-ups for what did not apply? Your own branch is not touched until you press f.".into(), "Integrate", false),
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
            Act::Row(_) | Act::Run => {}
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
            FormKind::Create => {
                if v(0).is_empty() || v(1).is_empty() {
                    return self.fr.refuse(kind, form, "Give the fleet and this computer a name.");
                }
                let name = v(0);
                self.ask(FleetAct::Create(name.clone(), v(1)), "Create this fleet?", format!("Create the fleet {name}? This computer becomes its administrator and starts listening for other members."), "Create", false);
            }
            FormKind::Join => {
                if v(0).is_empty() || v(1).is_empty() || v(2).is_empty() {
                    return self.fr.refuse(kind, form, "Give the address, the code and a name for this computer.");
                }
                let addr = v(0);
                self.ask(FleetAct::Join(addr.clone(), v(1), v(2)), "Join this fleet?", format!("Ask {addr} to let this computer join its fleet? An administrator there must approve, then you accept."), "Ask", false);
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        y = ink.para(c, 0.0, y, w, "Experimental. A fleet is a pair group of IYAKKI computers: they share their disk, load and memory every few seconds and can send each other work. Every change asks you first, and the other computer's person is asked too. Nothing travels that looks like a secret.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let snap = match self.snap() {
            Ok(s) => s,
            Err(e) => return ink.para(c, 0.0, y, w, &e, TypeRole::Body, Tone::Warn, TextStyle::Regular),
        };
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        for (label, act, primary) in [("Create fleet", Act::Create, true), ("Join code", Act::Offer, true), ("Join", Act::Join, true), ("Yes / accept", Act::Yes, false), ("No / refuse", Act::No, false), ("Remove", Act::Remove, false), ("Trust", Act::Trust, false), ("Administrator", Act::Admin, false), ("Accept work", Act::Mode, false), ("TLS", Act::Tls, false), ("Address", Act::Address, false), ("Relay", Act::Relay, false), ("Integrate", Act::Integrate, false), ("Finalize", Act::Finalize, false), ("Leave", Act::Leave, false), ("Look again", Act::Look, false)] {
            let id = self.fr.reg(act);
            b.push((label.into(), id, primary));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        for l in &snap.head {
            y = ink.para(c, 0.0, y, w, l, TypeRole::Small, Tone::Text, TextStyle::Regular);
        }
        if snap.rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No fleet yet. Press c to create one, or j to join one.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sel = self.fr.sel.min(snap.rows.len().saturating_sub(1));
        for (i, r) in snap.rows.iter().enumerate().take(80) {
            let sub: String = r.sub.chars().take(220).collect();
            let id = self.fr.reg(Act::Row(i));
            y = ink.tap(c, 0.0, y, w, &format!("{} [{}]: {sub}", r.title, r.chip), r.tone, id, Some(i == sel));
        }
        if snap.rows.len() > 80 {
            y = ink.para(c, 0.0, y, w, &format!("{} rows not shown", snap.rows.len() - 80), TypeRole::Small, Tone::Bad, TextStyle::Bold);
        }
        y
    }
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

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return Flow::Back,
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse | Got::Tick | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.snap().map(|s| s.rows.len()).unwrap_or(0);
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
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
