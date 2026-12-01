//! The Developer mode page as a `SettingsPanel` (administrators only; deep link `tab:developer`): switch developer mode on or off with an optional
//! automatic switch-off, pair a computer, answer a request to run commands, what each paired computer may do (scopes, web service families, core
//! contract scopes, restarts and patches without asking, trusted dev computer), the five experimental switches, the relay's certificate fingerprint and
//! the activity log. Everything comes through a [`DeveloperPort`]; every change the old page audited is audited here with the same action name, and a
//! person who is not an administrator is refused before the port is asked. Switching OFF a standing grant, removing a computer and switching developer
//! mode off while grants stand each ask first in a dialog (the old page asked for a second press).
//!
//! Keys: `e` on or off, `h` switch-off time, `p` pair, `c` cancel the code, `C` copy it, `t` extend 4 h, `u` USB-C page, `l` activity log, `x` remove the
//! chosen computer, `G` grant the diagnostic scopes, Up and Down choose a computer, Page Up and Page Down scroll, Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::formrows::{FormRow, FormRows, Value};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{hours_text, Ink, Tone};
use crate::ports::{Computer, DevAction, DevSnapshot, DeveloperPort, TrustLevel};
use crate::{AREA, GROUP};

/// The automatic switch-off choices, in hours (0: stays on until switched off).
pub const HOURS: [u32; 6] = [4, 1, 8, 24, 72, 0];
/// What "Extend" adds to the switch-off time.
pub const EXTEND_HOURS: u32 = 4;
/// The words the search finds the page by.
pub const KEYWORDS: &str = "developer mode adb dev install sideload pair pairing remote deploy tile app laptop computer key revoke push watch live reload logs screenshot relay core contract ui socket wasm resume";

const A_SCROLL: u32 = 100;
const A_TABS: u32 = 110;
const A_FLAGS: u32 = 1000;
const A_FORM: u32 = 2000;
const A_ASK: u32 = 2100;
const A_DYN: u32 = 3000;
/// How often the page reads the port again by itself (milliseconds).
const REFRESH_MS: u64 = 1000;
/// A rectangle taller than any page, for the rows that are drawn in a scroll area.
const TALL: f32 = 100_000.0;

/// What a button or a line of the page does, kept for the frame that drew it.
#[derive(Clone, Debug)]
enum Act {
    Do(DevAction),
    /// Ask first: the change, the title, the words and the label of the confirming button.
    Ask(DevAction, String, String, String),
    CycleHours,
    Select(usize),
    OpenUsb,
    PinForm,
    CopyCode,
    Api(String),
    TurnOn,
}

pub struct DeveloperPanel {
    port: Box<dyn DeveloperPort>,
    snap: DevSnapshot,
    hours: usize,
    sel: usize,
    tabs: TabStrip,
    scroll: Option<ScrollArea>,
    flags: FormRows,
    acts: Vec<Act>,
    form: Option<ModalForm>,
    ask: Option<(Dialog, DevAction)>,
    status: Option<(bool, String)>,
    open: Option<Open>,
    last_read: Option<u64>,
}

impl DeveloperPanel {
    pub fn new(port: Box<dyn DeveloperPort>) -> DeveloperPanel {
        let snap = port.snapshot();
        let mut p = DeveloperPanel {
            port,
            snap,
            hours: 0,
            sel: 0,
            tabs: TabStrip::segmented(A_TABS, &["Computers", "Activity log"]),
            scroll: Some(ScrollArea::new(A_SCROLL)),
            flags: FormRows::new(A_FLAGS),
            acts: Vec::new(),
            form: None,
            ask: None,
            status: None,
            open: None,
            last_read: None,
        };
        p.sync_flags();
        p
    }

    /// The answer of the last change, if any: (it worked, the sentence).
    pub fn status(&self) -> Option<&(bool, String)> {
        self.status.as_ref()
    }

    /// The hours the next switch-on will switch off after (0: never).
    pub fn hours(&self) -> u32 {
        HOURS[self.hours]
    }

    /// The computer chosen in the list.
    pub fn selected(&self) -> Option<&Computer> {
        self.snap.computers.get(self.sel.min(self.snap.computers.len().saturating_sub(1)))
    }

    /// Whether a dialog or a form is covering the page.
    pub fn modal_open(&self) -> bool {
        self.ask.is_some() || self.form.is_some()
    }

    /// Read the port again (the page does it by itself every second and after every change).
    pub fn refresh(&mut self) {
        self.snap = self.port.snapshot();
        self.sel = self.sel.min(self.snap.computers.len().saturating_sub(1));
        self.sync_flags();
    }

    fn sync_flags(&mut self) {
        let s = &self.snap;
        let admin = self.port.is_admin();
        let row = |id: &str, label: &str, on: bool, help: &str| {
            let r = FormRow::switch(id, label, on).with_help(help);
            if admin {
                r
            } else {
                r.disabled()
            }
        };
        let rows = vec![
            row("wasm", "WASM tiles (experimental)", s.wasm_tiles, "Tile apps with a .wasm module run in the sandboxed tile host. Off by default."),
            row("core", "Core contract channel", s.core_contract, "A computer holds no contract scope until you grant one below. Off by default."),
            row("relay", "Relay", s.relay, &s.relay_summary),
            row("ui", "UI socket (a UI program on this machine)", s.ui_socket, "A unix socket, no network port. Off by default."),
            row("resume", "Resume after a restart (developer machines)", s.resume, "While developer mode is on, a restarted desktop puts the person back without the password; the vault stays locked."),
        ];
        self.flags.set_rows(rows);
    }

    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    /// Make one change: refused for anyone but an administrator, audited like the old page, the port's sentence (or its reason) shown.
    pub fn run(&mut self, a: DevAction) {
        if !self.port.is_admin() {
            self.say(false, "Only an administrator can change developer mode.");
            self.refresh();
            return;
        }
        match self.port.apply(&a) {
            Ok(m) => {
                if let Some((act, det)) = self.audit_of(&a) {
                    self.port.audit(&act, &det);
                }
                self.say(true, m);
            }
            Err(e) => self.say(false, e),
        }
        self.refresh();
    }

    /// The audit line the old page wrote for a change (the same action names), or none where it wrote none.
    fn audit_of(&self, a: &DevAction) -> Option<(String, String)> {
        let on_off = |b: &bool| if *b { "on" } else { "off" };
        let line = |x: &str, d: String| Some((x.to_string(), d));
        match a {
            DevAction::Enable { hours } => line("devmode.on", hours_text(*hours)),
            DevAction::Disable => line("devmode.off", "switched off in Settings".into()),
            DevAction::Extend { hours } => line("devmode.extend", format!("{hours} h")),
            DevAction::StartPairing => line("devmode.pair.open", "pairing code shown".into()),
            DevAction::AllowPairingThroughFirewall => line("devmode.firewall.request", "pairing (one time)".into()),
            DevAction::AllowPeer(src) => line("devmode.firewall.request", format!("{src} while developer mode is on")),
            DevAction::SetScope { computer, scope, on } => line(if *on { "devmode.scope.grant" } else { "devmode.scope.revoke" }, format!("{computer} {scope}")),
            DevAction::GrantDiagnostic(c) => line("devmode.scope.grant", format!("{c} diagnostic scopes")),
            DevAction::SetApiScope { computer, scope, .. } => line("devmode.api.set", format!("{computer} {scope}")),
            DevAction::SetCoreScope { computer, scope, on } => line("settings.developer", format!("core scope {scope} {} for {computer}", if *on { "granted" } else { "taken back" })),
            DevAction::ShellApprove { computer, minutes } => line("devmode.shell", format!("{computer} may run commands for {minutes} minutes")),
            DevAction::ShellApproveAndAuto { computer } => line("devmode.shell", format!("{computer} approved, next requests approved by themselves")),
            DevAction::ShellDeny(c) => line("devmode.shell", format!("{c} was refused")),
            DevAction::ShellAutoOff => line("devmode.shell.auto_off", "every computer must ask again".into()),
            DevAction::Disconnect(c) => line("devmode.disconnect", c.clone()),
            DevAction::RestartGrant { computer, on } => line(if *on { "devmode.restart.grant_on" } else { "devmode.restart.grant_off" }, computer.clone()),
            DevAction::RestartKeep { computer, on } => line(if *on { "devmode.restart.grant_persist" } else { "devmode.restart.grant_on" }, computer.clone()),
            DevAction::Trust { computer, .. } => line("devmode.trusted.on", computer.clone()),
            DevAction::TrustOff(c) => line("devmode.trusted.off", c.clone()),
            DevAction::RemovePairing(c) => line("devmode.revoke", c.clone()),
            DevAction::SetWasmTiles(b) => line("settings.wasm_tiles", on_off(b).into()),
            DevAction::SetCoreContract(b) => line("settings.developer", format!("core contract {}", on_off(b))),
            DevAction::SetRelay(b) => line("settings.developer", format!("relay {}", on_off(b))),
            DevAction::SetRelayPin(p) => line("settings.developer", if p.trim().is_empty() { "relay certificate fingerprint removed".into() } else { "relay certificate fingerprint set".into() }),
            DevAction::SetUiSocket(b) => line("settings.developer", format!("ui socket {}", on_off(b))),
            DevAction::SetResume(b) => line("settings.developer", format!("resume after restart {}", on_off(b))),
            DevAction::CancelPairing | DevAction::NetworkWide(_) | DevAction::SetPairingScope { .. } => None,
        }
    }

    fn ask(&mut self, a: DevAction, title: &str, msg: &str, confirm: &str) {
        self.ask = Some((Dialog::ask(A_ASK, title, msg, confirm, true), a));
    }

    /// Switch developer mode on (with the chosen time) or off (asking first when grants would end with it).
    fn toggle_on(&mut self) {
        if !self.snap.on {
            self.run(DevAction::Enable { hours: HOURS[self.hours] });
            return;
        }
        let grants = self.snap.computers.iter().any(|c| c.restart.is_some() || c.trust.is_some());
        if grants {
            self.ask(DevAction::Disable, "Switch developer mode off?", "Switching developer mode off ends the restart grants and trusted-computer switches too.", "Switch off");
        } else {
            self.run(DevAction::Disable);
        }
    }

    fn cycle_hours(&mut self) {
        self.hours = (self.hours + 1) % HOURS.len();
        let h = HOURS[self.hours];
        if self.snap.on {
            self.run(DevAction::Enable { hours: h });
        } else {
            self.say(true, format!("When switched on it will switch off {}.", hours_text(h)));
        }
    }

    fn api_step(&mut self, fam: &str) {
        let Some(c) = self.selected().cloned() else {
            self.say(false, "Pair a computer first.");
            return;
        };
        let state = if c.api.iter().any(|s| s == fam) {
            2
        } else if c.api.iter().any(|s| s.strip_suffix(":read") == Some(fam)) {
            1
        } else {
            0
        };
        let (scope, on) = match state {
            0 => (format!("{fam}:read"), true),
            1 => (fam.to_string(), true),
            _ => (fam.to_string(), false),
        };
        self.run(DevAction::SetApiScope { computer: c.name, scope, on });
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Do(d) => self.run(d),
            Act::Ask(d, t, m, l) => self.ask(d, &t, &m, &l),
            Act::CycleHours => self.cycle_hours(),
            Act::Select(i) => self.sel = i.min(self.snap.computers.len().saturating_sub(1)),
            Act::OpenUsb => self.open = Some(Open::Tab("usbc".into())),
            Act::PinForm => {
                let init = self.snap.relay_pin.clone();
                self.form = Some(ModalForm::new(A_FORM, "Relay certificate fingerprint").with_note("The SHA-256 fingerprint of the relay's certificate (64 hex digits). An empty box takes it away: an https relay is then not used.").text("Fingerprint", &init, "64 hex digits"));
            }
            Act::CopyCode => match self.snap.pairing.as_ref().filter(|_| self.snap.on) {
                Some(p) => {
                    let code = p.code.clone();
                    self.port.copy(&code);
                    self.say(true, "The pairing code is copied.");
                }
                None => self.say(false, "No pairing code is showing: press p first."),
            },
            Act::Api(f) => self.api_step(&f),
            Act::TurnOn => self.toggle_on(),
        }
    }

    fn key(&mut self, k: UiKey) -> Flow {
        let sel = self.selected().map(|c| c.name.clone());
        match k {
            UiKey::Esc => return Flow::Back,
            UiKey::Up | UiKey::Down if !self.snap.computers.is_empty() && self.tabs.selected() == 0 => {
                let n = self.snap.computers.len();
                self.sel = if k == UiKey::Down { (self.sel + 1).min(n - 1) } else { self.sel.saturating_sub(1) };
            }
            UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown => {
                if let Some(s) = self.scroll.as_mut() {
                    s.key(k);
                }
            }
            UiKey::Char('e') => self.toggle_on(),
            UiKey::Char('h') => self.cycle_hours(),
            UiKey::Char('p') => self.run(DevAction::StartPairing),
            UiKey::Char('c') => self.run(DevAction::CancelPairing),
            UiKey::Char('C') => self.act(Act::CopyCode),
            UiKey::Char('t') => self.run(DevAction::Extend { hours: EXTEND_HOURS }),
            UiKey::Char('u') => self.act(Act::OpenUsb),
            UiKey::Char('l') => {
                let to = 1 - self.tabs.selected().min(1);
                self.tabs.set_selected(to);
            }
            UiKey::Char('G') => match sel {
                Some(n) => self.run(DevAction::GrantDiagnostic(n)),
                None => self.say(false, "No computer is paired yet."),
            },
            UiKey::Char('x') | UiKey::Delete => match sel {
                Some(n) => self.remove_ask(&n),
                None => self.say(false, "No computer is paired yet."),
            },
            _ => {}
        }
        Flow::Stay
    }

    fn remove_ask(&mut self, name: &str) {
        let what = self.snap.computers.iter().find(|c| c.name == name).map(|c| c.removal_text.clone()).unwrap_or_default();
        self.ask(DevAction::RemovePairing(name.to_string()), "Remove this computer?", &what, "Remove");
    }

    fn modal_event(&mut self, ev: &UiEvent) -> bool {
        if let Some((mut d, a)) = self.ask.take() {
            let r = match ev {
                UiEvent::Key(k) => d.key(*k),
                UiEvent::Action(x) if d.owns(*x) => d.action(*x),
                // a long message scrolls like any body: the wheel, a trackpad, a finger and the bar
                UiEvent::Wheel(n) => {
                    d.wheel(*n);
                    DialogEvent::None
                }
                UiEvent::Gesture(g) => {
                    d.gesture(g);
                    DialogEvent::None
                }
                UiEvent::Pointer(p) => {
                    d.pointer(p);
                    DialogEvent::None
                }
                _ => DialogEvent::None,
            };
            match r {
                // the buttons are Cancel (0) and the confirming one (1)
                DialogEvent::Answer(ans) if ans == "confirm" => self.run(a),
                DialogEvent::Answer(_) | DialogEvent::Cancel => {}
                DialogEvent::None | DialogEvent::Button(_) => self.ask = Some((d, a)),
            }
            return true;
        }
        if let Some(mut f) = self.form.take() {
            let r = match ev {
                UiEvent::Key(k) => f.key(*k),
                UiEvent::Text(t) => f.text_in(t),
                UiEvent::Wheel(n) => {
                    f.wheel(*n);
                    iyakki_ui_sdk::modalform::FormEvent::None
                }
                UiEvent::Action(x) if f.owns(*x) => f.action(*x),
                _ => FormEvent::None,
            };
            match r {
                FormEvent::Submit => {
                    let text = f.value(0);
                    self.run(DevAction::SetRelayPin(text));
                }
                FormEvent::Cancel => {}
                _ => self.form = Some(f),
            }
            return true;
        }
        false
    }

    fn flag_changes(&mut self) {
        for (id, v) in self.flags.take_changes() {
            let Value::Bool(on) = v else { continue };
            let a = match id.as_str() {
                "wasm" => DevAction::SetWasmTiles(on),
                "core" => DevAction::SetCoreContract(on),
                "relay" => DevAction::SetRelay(on),
                "ui" => DevAction::SetUiSocket(on),
                _ => DevAction::SetResume(on),
            };
            self.run(a);
        }
    }

    fn reg(&mut self, a: Act) -> u32 {
        self.acts.push(a);
        A_DYN + (self.acts.len() as u32 - 1)
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let (th, m) = (ink.th, ink.m);
        let admin = self.port.is_admin();
        let s = self.snap.clone();
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        y = ink.status(c, 0.0, y, w, &self.status.clone());
        if !admin {
            y = ink.para(c, 0.0, y, w, "Only an administrator can change developer mode. Everything here is shown, nothing can be changed.", TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        y = ink.section(c, 0.0, y, w, "Install and run apps from your own computer");
        y = ink.para(c, 0.0, y, w, "Like adb for IYAKKI: a paired computer can install, upgrade and remove tile apps, skills, MCP servers and extensions, read their logs, open them on this screen and take a screenshot (iyakki dev ...).", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        y = ink.para(c, 0.0, y, w, "What it installs is labelled Developer (local), goes through the STORE's checks and is never updated from a store. Driver packs and kernel modules cannot be installed this way. Off by default; every action is logged.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let head = if s.on { format!("Developer mode: {}", s.status_text) } else { "Developer mode: Off: nothing listens, every request is refused".to_string() };
        y = ink.para(c, 0.0, y, w, &head, TypeRole::Large, if s.on { Tone::Warn } else { Tone::Good }, TextStyle::Bold);
        let a = self.reg(Act::CycleHours);
        y = ink.tap(c, 0.0, y, w, &format!("Port {} (TLS) . next switch-on switches off {} . tap to change (h)", s.port, hours_text(HOURS[self.hours])), Tone::Muted, a, None);
        // the main buttons
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        let id = self.reg(Act::TurnOn);
        b.push((if s.on { "Switch off".into() } else { "Switch on".into() }, id, !s.on));
        let id = self.reg(Act::CycleHours);
        b.push(("Switch-off time".into(), id, false));
        if s.on {
            let id = self.reg(Act::Do(DevAction::StartPairing));
            b.push(("Pair a computer".into(), id, true));
            if s.pairing.is_some() {
                let id = self.reg(Act::Do(DevAction::CancelPairing));
                b.push(("Cancel code".into(), id, false));
                let id = self.reg(Act::CopyCode);
                b.push(("Copy code".into(), id, true));
            }
            let id = self.reg(Act::Do(DevAction::Extend { hours: EXTEND_HOURS }));
            b.push(("Extend 4 h".into(), id, false));
            let id = self.reg(Act::Do(DevAction::NetworkWide(!s.network_wide)));
            b.push(("Whole network on/off".into(), id, false));
        }
        let id = self.reg(Act::OpenUsb);
        b.push(("Connect over USB-C".into(), id, false));
        y = ink.buttons(c, 0.0, y, w, &b) + gap;
        // the pairing card
        if let Some(p) = s.pairing.as_ref().filter(|_| s.on) {
            y = ink.section(c, 0.0, y, w, "Pair a computer (tap the code to copy it)");
            let id = self.reg(Act::CopyCode);
            y = ink.tap(c, 0.0, y, w, &p.code, Tone::Warn, id, None);
            y = ink.para(c, 0.0, y, w, &p.fingerprint, TypeRole::Small, Tone::Text, TextStyle::Mono);
            y = ink.para(c, 0.0, y, w, &p.instructions, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            y = ink.para(c, 0.0, y, w, "What the new computer will be allowed (tap a line):", TypeRole::Small, Tone::Warn, TextStyle::Regular);
            for sc in &s.scopes {
                let held = p.scopes.iter().any(|x| x == &sc.id);
                let id = self.reg(Act::Do(DevAction::SetPairingScope { scope: sc.id.clone(), on: !held }));
                let tone = if held && sc.dangerous { Tone::Bad } else if held { Tone::Warn } else { Tone::Muted };
                y = ink.tap(c, 0.0, y, w, &format!("[{}] {}  {}", if held { "x" } else { " " }, sc.id, sc.describe), tone, id, Some(held));
            }
        }
        if s.on {
            if let Some(h) = &s.fw_hint {
                let act = match (&s.pairing, h.split(" from ").nth(1)) {
                    (Some(_), _) => Some(Act::Do(DevAction::AllowPairingThroughFirewall)),
                    (None, Some(src)) => Some(Act::Do(DevAction::AllowPeer(src.trim_end_matches(": Allow").to_string()))),
                    (None, None) => None,
                };
                match act {
                    Some(a) => {
                        let id = self.reg(a);
                        y = ink.tap(c, 0.0, y, w, &format!("{h} (tap to allow)"), Tone::Warn, id, None);
                    }
                    None => y = ink.para(c, 0.0, y, w, h, TypeRole::Small, Tone::Warn, TextStyle::Regular),
                }
            }
            if let Some(t) = &s.fw_pair_text {
                y = ink.para(c, 0.0, y, w, t, TypeRole::Small, Tone::Text, TextStyle::Regular);
            }
            let wide = if s.network_wide {
                "Firewall: paired computers are allowed from their whole network (/24). Trade-off: any computer on this network can reach the developer port, though only paired keys can act. Tap to turn it off."
            } else {
                "Firewall: only the address of each paired computer is let in (default). Tap to allow the whole network of each paired computer (any computer there could then reach the port; only paired keys can act)."
            };
            let id = self.reg(Act::Do(DevAction::NetworkWide(!s.network_wide)));
            y = ink.tap(c, 0.0, y, w, wide, Tone::Muted, id, Some(s.network_wide));
            for l in &s.auto_shell {
                let id = self.reg(Act::Do(DevAction::ShellAutoOff));
                y = ink.tap(c, 0.0, y, w, &format!("{l} Tap to ask each time again."), Tone::Muted, id, None);
            }
            for (n, r) in s.pending.iter().enumerate() {
                let line = format!("{} asks to RUN COMMANDS on this device as {}{}{}.{}", r.computer, r.account, if r.as_root { " (as root)" } else { "" }, if r.why.is_empty() { String::new() } else { format!(" - {}", r.why) }, if n == 0 { "" } else { " (waits its turn)" });
                y = ink.para(c, 0.0, y, w, &line, TypeRole::Body, Tone::Bad, TextStyle::Bold);
                if n == 0 {
                    let mut ch: Vec<(String, u32, bool)> = Vec::new();
                    for (label, minutes) in [("10 minutes", 10u32), ("4 hours", 240), ("8 hours", 480), ("12 hours", 720), ("One session", 0)] {
                        let id = self.reg(Act::Do(DevAction::ShellApprove { computer: r.computer.clone(), minutes }));
                        ch.push((label.into(), id, false));
                    }
                    if !r.as_root {
                        let id = self.reg(Act::Do(DevAction::ShellApproveAndAuto { computer: r.computer.clone() }));
                        ch.push(("Yes, and stop asking for 8 h".into(), id, false));
                    }
                    let id = self.reg(Act::Do(DevAction::ShellDeny(r.computer.clone())));
                    ch.push(("Refuse".into(), id, false));
                    y = ink.buttons(c, 0.0, y, w, &ch);
                }
            }
            if !s.sessions.is_empty() {
                y = ink.section(c, 0.0, y, w, "Open sessions (Disconnect ends the chosen computer's)");
                for l in s.sessions.iter().take(8) {
                    y = ink.line(c, 0.0, y, w, l, Tone::Text, TextStyle::Mono);
                }
            }
        }
        // the two tabs
        y += self.tabs.draw(c, th, m, Rect::new(0.0, y, w, 0.0)) + gap;
        if self.tabs.selected() == 1 {
            y = ink.section(c, 0.0, y, w, "Activity log (newest first)");
            if s.activity.is_empty() {
                y = ink.para(c, 0.0, y, w, "Nothing yet.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
            }
            for (ok, l) in &s.activity {
                y = ink.line(c, 0.0, y, w, l, if *ok { Tone::Text } else { Tone::Bad }, TextStyle::Mono);
            }
            return y;
        }
        // the switches
        y += self.flags.draw(c, th, m, Rect::new(0.0, y, w, TALL)) + gap;
        let pin = if s.relay_pin.is_empty() { "none (an https relay is not used)".to_string() } else { s.relay_pin.clone() };
        let id = self.reg(Act::PinForm);
        y = ink.tap(c, 0.0, y, w, &format!("Relay certificate fingerprint: {pin} . tap to type it. An https relay is only used for the certificate you name here."), Tone::Muted, id, None);
        // the paired computers
        y = ink.section(c, 0.0, y, w, "Paired computers (tap one to choose it)");
        if s.computers.is_empty() {
            let (t, a) = if s.on { ("None yet. Tap here to show a pairing code.", Act::Do(DevAction::StartPairing)) } else { ("None. Tap here to switch developer mode on, then pair a computer.", Act::TurnOn) };
            let id = self.reg(a);
            return ink.tap(c, 0.0, y, w, t, Tone::Muted, id, None);
        }
        let sel = self.sel.min(s.computers.len() - 1);
        for (i, k) in s.computers.iter().enumerate() {
            let id = self.reg(Act::Select(i));
            y = ink.pick(c, 0.0, y, w, &k.name, i == sel, id);
            if i == sel {
                y = ink.para(c, 0.0, y, w, &k.detail, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            }
        }
        let k = s.computers[sel].clone();
        y = ink.section(c, 0.0, y, w, &format!("What {} may do (tap a line to turn it on or off)", k.name));
        y = ink.para(c, 0.0, y, w, "Grant all diagnostic scopes gives: debug, files, input, kube and shell (a shell still needs your approval each time). It never gives updates, restart/power, port forwarding, system files, password fields or settings.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let id = self.reg(Act::Do(DevAction::GrantDiagnostic(k.name.clone())));
        y = ink.buttons(c, 0.0, y, w, &[("Grant all diagnostic scopes".to_string(), id, true)]);
        for sc in &s.scopes {
            let held = k.scopes.iter().any(|x| x == &sc.id);
            let id = self.reg(Act::Do(DevAction::SetScope { computer: k.name.clone(), scope: sc.id.clone(), on: !held }));
            let tone = if held && sc.dangerous { Tone::Bad } else if held { Tone::Warn } else { Tone::Muted };
            y = ink.tap(c, 0.0, y, w, &format!("[{}] {}  {}", if held { "x" } else { " " }, sc.id, sc.describe), tone, id, Some(held));
        }
        y = ink.section(c, 0.0, y, w, &format!("What programs of {} may call in the web service (tap: none, reading only, all)", k.name));
        for (fam, what) in &s.api_families {
            let mark = if k.api.iter().any(|x| x == fam) {
                "x "
            } else if k.api.iter().any(|x| x.strip_suffix(":read") == Some(fam.as_str())) {
                "r "
            } else {
                "  "
            };
            let id = self.reg(Act::Api(fam.clone()));
            y = ink.tap(c, 0.0, y, w, &format!("[{mark}] {fam}  {what}"), Tone::Muted, id, Some(mark != "  "));
        }
        y = ink.section(c, 0.0, y, w, &format!("What {} may do in the core contract (tap a line)", k.name));
        for sc in &s.core_scopes {
            let held = k.core.iter().any(|x| x == sc);
            let id = self.reg(Act::Do(DevAction::SetCoreScope { computer: k.name.clone(), scope: sc.clone(), on: !held }));
            y = ink.tap(c, 0.0, y, w, &format!("[{}] {sc}", if held { "x" } else { " " }), if held { Tone::Warn } else { Tone::Muted }, id, Some(held));
        }
        if s.on && k.may_restart {
            let (line, kept) = match &k.restart {
                Some(g) => (format!("[x] Allow restarts from this computer without asking ({}; restart and switch-off only, every use is logged). Tap to stop.", g.text), g.persist),
                None => ("[ ] Allow restarts from this computer without asking (lasts as long as this developer connection; restart and switch-off only, every use is logged). Tap to allow.".to_string(), false),
            };
            let act = if k.restart.is_some() {
                Act::Ask(DevAction::RestartGrant { computer: k.name.clone(), on: false }, "Stop allowing restarts?".into(), format!("{} may restart this device without asking. Stop that?", k.name), "Stop".into())
            } else {
                Act::Do(DevAction::RestartGrant { computer: k.name.clone(), on: true })
            };
            let id = self.reg(act);
            y = ink.tap(c, 0.0, y, w, &line, if k.restart.is_some() { Tone::Warn } else { Tone::Muted }, id, Some(k.restart.is_some()));
            let keep = if kept {
                "[x] Keep until I switch it off: developer mode stays on until you switch it off. Tap to go back to the normal time limit."
            } else {
                "[ ] Keep until I switch it off (also keeps developer mode on: its automatic switch-off no longer applies). Tap to keep."
            };
            let id = self.reg(Act::Do(DevAction::RestartKeep { computer: k.name.clone(), on: !kept }));
            y = ink.tap(c, 0.0, y, w, keep, if kept { Tone::Warn } else { Tone::Muted }, id, Some(kept));
        }
        if s.on {
            let held = k.trust.clone();
            let patch_on = held.as_ref().is_some_and(|t| t.patches);
            let all_on = held.as_ref().is_some_and(|t| !t.patches);
            let l1 = if patch_on { format!("[x] Patches without asking ({}): this computer may patch the apps program, tile apps and layers with no card; the kernel, boot menu and firmware keep their own approval. Tap to stop.", held.as_ref().map_or("", |t| t.text.as_str())) } else { "[ ] Patches without asking: this computer may patch the apps program, tile apps and layers with no card; kept until you switch it off. Tap to allow.".to_string() };
            let act = if patch_on { Act::Ask(DevAction::TrustOff(k.name.clone()), "Ask for patches again?".into(), format!("{} must ask for approval again.", k.name), "Stop".into()) } else { Act::Do(DevAction::Trust { computer: k.name.clone(), level: TrustLevel::Patches, hours: None }) };
            let id = self.reg(act);
            y = ink.tap(c, 0.0, y, w, &l1, if patch_on { Tone::Warn } else { Tone::Muted }, id, Some(patch_on));
            let l2 = if all_on { format!("[x] TRUSTED DEV COMPUTER ({}): for dev and test machines only. Every approval this computer would raise is answered yes by itself and logged; passwords, the vault and root are never covered. Tap to switch off.", held.as_ref().map_or("", |t| t.text.as_str())) } else { "[ ] Trusted dev computer: for dev and test machines only. Every approval this computer would raise (commands, patching, restart) is answered yes by itself and logged; passwords, the vault and root are never covered. Kept until you switch it off (developer mode stays on).".to_string() };
            let mut ch: Vec<(String, u32, bool)> = Vec::new();
            if all_on {
                let id = self.reg(Act::Ask(DevAction::TrustOff(k.name.clone()), "Switch the trusted dev computer off?".into(), format!("{} must ask for approval again.", k.name), "Switch off".into()));
                y = ink.tap(c, 0.0, y, w, &l2, Tone::Bad, id, Some(true));
            } else {
                y = ink.para(c, 0.0, y, w, &l2, TypeRole::Small, Tone::Muted, TextStyle::Regular);
                for (label, hours) in [("Trusted until I switch it off", None), ("Trusted 4 h", Some(4)), ("Trusted 12 h", Some(12))] {
                    let id = self.reg(Act::Do(DevAction::Trust { computer: k.name.clone(), level: TrustLevel::Everything, hours }));
                    ch.push((label.into(), id, false));
                }
                y = ink.buttons(c, 0.0, y, w, &ch);
            }
        }
        // disconnect and remove
        let mut ch: Vec<(String, u32, bool)> = Vec::new();
        let id = self.reg(Act::Do(DevAction::Disconnect(k.name.clone())));
        ch.push(("Disconnect".into(), id, false));
        let id = self.reg(Act::Ask(DevAction::RemovePairing(k.name.clone()), "Remove this computer?".into(), k.removal_text.clone(), "Remove".into()));
        ch.push(("Remove this computer".into(), id, false));
        ink.buttons(c, 0.0, y, w, &ch)
    }
}

impl SettingsPanel for DeveloperPanel {
    fn id(&self) -> &'static str {
        "developer"
    }
    fn title(&self) -> String {
        "Developer mode".into()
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
        "DeveloperPort"
    }
    fn summary(&self) -> Option<String> {
        let s = self.port.snapshot();
        Some(format!("Developer mode is {}; {} computer(s) paired", if s.on { "on" } else { "off" }, s.computers.len()))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let on = r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#;
        let scope = r#"{"type":"object","properties":{"computer":{"type":"string"},"scope":{"type":"string"},"on":{"type":"boolean"}},"required":["computer","scope","on"]}"#;
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("devmode_api_scopes", "List what each paired computer may call in the web service (api:* scopes), and the families that exist.", none, false),
            ToolSpec::new("devmode_api_scope_set", "Grant or take back one web-service scope for a paired computer. The person approves a card first.", scope, true),
            ToolSpec::new("core_contract_status", "Say whether the typed core contract channel of developer mode is on, which contract scopes can be granted and which each paired computer holds.", none, false),
            ToolSpec::new("core_contract_switch", "Turn the typed core contract channel of developer mode on or off. The person approves a card first.", on, true),
            ToolSpec::new("core_contract_scope_set", "Grant or take back one core contract scope for a paired computer. The person approves a card first.", scope, true),
            ToolSpec::new("relay_status", "Say whether connections to this machine through an owner-run relay are allowed and which paired computers were approved for it.", none, false),
            ToolSpec::new("relay_switch", "Allow or stop connections to this machine through the relay (off by default). The person approves a card first.", r#"{"type":"object","properties":{"on":{"type":"boolean"},"address":{"type":"string"},"certificate_fingerprint":{"type":"string"}},"required":["on"]}"#, true),
            ToolSpec::new("ui_socket_status", "Say whether the core serves the typed contract to a UI program on this machine over a unix socket, with which scopes and account.", none, false),
            ToolSpec::new("ui_socket_set", "Switch the UI socket on or off and set the scopes and account of the UI program that connects to it. The person approves a card first.", on, true),
            ToolSpec::new("wasm_tiles_status", "Say whether experimental WASM tiles are on.", none, false),
            ToolSpec::new("wasm_tiles_set", "Turn the experimental WASM tiles on or off. The person approves a card first.", on, true),
            ToolSpec::new("session_resume_status", "Say whether resume after a restart is on.", none, false),
            ToolSpec::new("session_resume_set", "Turn resume after a restart on or off (developer machines). The person approves a card first.", on, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            let now = cx.now_ms;
            if self.last_read.is_none_or(|t| now.saturating_sub(t) >= REFRESH_MS) {
                self.last_read = Some(now);
                self.refresh();
            }
            return Flow::Stay;
        }
        if self.modal_event(ev) {
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(k) => return self.key(*k),
            UiEvent::Action(a) => {
                let a = *a;
                if self.tabs.owns(a) {
                    self.tabs.action(a);
                } else if self.flags.owns(a) {
                    self.flags.action(a);
                    self.flag_changes();
                } else if self.scroll.as_ref().is_some_and(|s| s.owns(a)) {
                    if let Some(s) = self.scroll.as_mut() {
                        s.action(a);
                    }
                } else if a >= A_DYN {
                    if let Some(act) = self.acts.get((a - A_DYN) as usize).cloned() {
                        self.act(act);
                    }
                }
            }
            other => {
                if let Some(s) = self.scroll.as_mut() {
                    s.event(other);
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
        self.acts.clear();
        if self.last_read.is_none() {
            self.last_read = Some(cx.now_ms);
        }
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.scroll.take().unwrap_or_else(|| ScrollArea::new(A_SCROLL));
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.scroll = Some(sc);
        let full = Rect::new(0.0, 0.0, w, h);
        if let Some((d, _)) = &self.ask {
            d.draw(canvas, &th, &m, full);
        }
        if let Some(f) = &self.form {
            f.draw(canvas, &th, &m, full);
        }
    }
}
