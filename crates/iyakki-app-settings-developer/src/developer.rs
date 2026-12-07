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
use iyakki_ui_sdk::toolargs::Args;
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
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control as CControl, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::ports::{Computer, DevAction, DevGlance, DevSnapshot, DeveloperPort, TrustLevel};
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

/// What a button or a line of the page does, kept for the frame that drew it.
#[derive(Clone, Debug)]
enum Act {
    Do(DevAction),
    /// Ask first: the change, the title, the words and the label of the confirming button.
    Ask(DevAction, String, String, String),
    CycleHours,
    Select(usize),
    /// The "More" menu of the card of computer `i`.
    MenuOf(usize),
    OpenUsb,
    PinForm,
    CopyCode,
    Api(String),
    TurnOn,
    /// Read the summary facts again after the core did not serve one (F-SDK-7503, F-SDK-7498). It only reads.
    Retry,
}

/// What the summary says for a fact the core did not serve (F-SDK-7498): never "none".
const NOT_SERVED: &str = "cannot read this from the core";
/// How many computers the summary names before "and N more".
const GLANCE_NAMES: usize = 3;

pub struct DeveloperPanel {
    port: Box<dyn DeveloperPort>,
    snap: DevSnapshot,
    /// The facts of the summary on top, read with the snapshot (F-SDK-7503).
    glance: DevGlance,
    hours: usize,
    sel: usize,
    /// F-SDK-390: which core contract scope `z` switches for the chosen computer (`j` steps it, as on the old page).
    core_at: usize,
    tabs: TabStrip,
    scroll: Option<ScrollArea>,
    flags: FormRows,
    acts: Vec<Act>,
    form: Option<ModalForm>,
    ask: Option<(Dialog, DevAction)>,
    status: Option<(bool, String)>,
    open: Option<Open>,
    last_read: Option<u64>,
    /// The card whose "More" menu is open.
    menu_of: Option<usize>,
}

impl DeveloperPanel {
    pub fn new(port: Box<dyn DeveloperPort>) -> DeveloperPanel {
        let snap = port.snapshot();
        let glance = port.glance();
        let mut p = DeveloperPanel {
            port,
            snap,
            glance,
            hours: 0,
            sel: 0,
            core_at: 0,
            tabs: TabStrip::segmented(A_TABS, &["Computers", "Activity log"]),
            scroll: Some(ScrollArea::new(A_SCROLL)),
            flags: FormRows::new(A_FLAGS),
            acts: Vec::new(),
            form: None,
            ask: None,
            status: None,
            open: None,
            last_read: None,
            menu_of: None,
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
        self.glance = self.port.glance();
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
            Act::MenuOf(i) => self.menu_of = if self.menu_of == Some(i) { None } else { Some(i) },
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
                None => self.say(false, "No pairing code is showing. Choose Pair a computer first."),
            },
            Act::Api(f) => self.api_step(&f),
            Act::TurnOn => self.toggle_on(),
            // F-SDK-7503: read again now (the page also does every second); no change, no audit line
            Act::Retry => {
                self.refresh();
                if Self::glance_complete(&self.glance) {
                    self.say(true, "The core answered: the summary is read again.");
                } else {
                    self.say(false, "The core still did not answer every part of the summary. Try Retry again in a moment.");
                }
            }
        }
    }

    /// Every fact of the summary was served by the core.
    fn glance_complete(g: &DevGlance) -> bool {
        g.update.is_some() && g.previous.is_some() && g.last_restart.is_some()
    }

    /// The lines of the summary on top (F-SDK-7503): the paired computers (from the snapshot), the update state, the version kept
    /// before this one and the last restart. A fact the core did not serve says so (F-SDK-7498).
    fn glance_lines(&self) -> Vec<String> {
        let names: Vec<&str> = self.snap.computers.iter().map(|c| c.name.as_str()).collect();
        let paired = match names.len() {
            0 => "Paired computers: none".to_string(),
            n if n <= GLANCE_NAMES => format!("Paired computers: {n} ({})", names.join(", ")),
            n => format!("Paired computers: {n} ({} and {} more)", names[..GLANCE_NAMES].join(", "), n - GLANCE_NAMES),
        };
        let g = &self.glance;
        let update = format!("Update: {}", g.update.as_deref().unwrap_or(NOT_SERVED));
        let previous = match &g.previous {
            Some(Some(v)) => format!("Previous version kept: IYAKKI {v}"),
            Some(None) => "Previous version kept: none".to_string(),
            None => format!("Previous version kept: {NOT_SERVED}"),
        };
        let restart = format!("Last restart: {}", g.last_restart.as_deref().unwrap_or(NOT_SERVED));
        vec![paired, update, previous, restart]
    }

    fn key(&mut self, k: UiKey) -> Flow {
        let sel = self.selected().map(|c| c.name.clone());
        match k {
            UiKey::Esc => return if self.menu_of.take().is_some() { Flow::Stay } else { Flow::Back },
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
            // F-SDK-390 (lane U2): the rest of the old page's letters. f and n, which the old page offered only while developer mode was on, say so when it is off;
            // w needs a computer that runs commands unasked; K, Y, U and R are the four switches (as their rows are), F opens the relay certificate form.
            UiKey::Char('f' | 'n') if !self.snap.on => self.say(false, "Switch developer mode on first (key e)."),
            UiKey::Char('f') => self.run(DevAction::AllowPairingThroughFirewall),
            UiKey::Char('n') => self.run(DevAction::NetworkWide(!self.snap.network_wide)),
            UiKey::Char('w') if self.snap.auto_shell.is_empty() => self.say(false, "No computer is set to run commands without asking."),
            UiKey::Char('w') => self.run(DevAction::ShellAutoOff),
            UiKey::Char('K') => self.run(DevAction::SetCoreContract(!self.snap.core_contract)),
            UiKey::Char('Y') => self.run(DevAction::SetRelay(!self.snap.relay)),
            UiKey::Char('U') => self.run(DevAction::SetUiSocket(!self.snap.ui_socket)),
            UiKey::Char('R') => self.run(DevAction::SetResume(!self.snap.resume)),
            UiKey::Char('F') => self.act(Act::PinForm),
            UiKey::Char('l') => {
                let to = 1 - self.tabs.selected().min(1);
                self.tabs.set_selected(to);
            }
            UiKey::Char('j') => {
                let n = self.snap.core_scopes.len().max(1);
                self.core_at = (self.core_at + 1) % n;
                // the scope `z` switches now is said (the lines of the page keep their names: a tap on a line still works)
                if let Some(sc) = self.snap.core_scopes.get(self.core_at) {
                    self.say(true, &format!("z switches the core contract scope {sc}."));
                }
            }
            UiKey::Char('z') => match (sel, self.snap.core_scopes.get(self.core_at % self.snap.core_scopes.len().max(1)).cloned()) {
                (Some(n), Some(scope)) => {
                    let held = self.snap.computers.iter().find(|c| c.name == n).is_some_and(|c| c.core.iter().any(|x| x == &scope));
                    self.run(DevAction::SetCoreScope { computer: n, scope, on: !held });
                }
                (None, _) => self.say(false, "No computer is paired yet."),
                (_, None) => self.say(false, "This computer offers no core contract scope."),
            },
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

    /// One short line under a row: the first sentence of a longer explanation (the rest is in the audit-friendly tools and the docs).
    fn first(t: &str) -> String {
        let end = t.char_indices().find(|(i, ch)| *ch == '.' && t[*i + 1..].starts_with(' ')).map(|(i, _)| i + 1).unwrap_or(t.len());
        let s = &t[..end];
        if s.chars().count() > 110 {
            format!("{}\u{2026}", s.chars().take(107).collect::<String>().trim_end())
        } else {
            s.to_string()
        }
    }

    fn scope_rows(&mut self, held_of: &dyn Fn(&str) -> bool, make: &dyn Fn(String, bool) -> DevAction) -> Vec<SRow> {
        let scopes = self.snap.scopes.clone();
        scopes
            .iter()
            .map(|sc| {
                let held = held_of(&sc.id);
                let id = self.reg(Act::Do(make(sc.id.clone(), !held)));
                let r = SRow::new(&sentence_case(&sc.describe), if sc.dangerous { "Dangerous: use with care." } else { "" }, CControl::Switch(held), id);
                if sc.dangerous {
                    r.tone(CTone::Bad)
                } else {
                    r
                }
            })
            .collect()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let (th, m) = (ink.th, ink.m);
        let ci = CInk { th, m };
        let admin = self.port.is_admin();
        let s = self.snap.clone();
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        y = ink.status(c, 0.0, y, w, &self.status.clone());
        if !admin {
            y = ink.para(c, 0.0, y, w, "Only an administrator can change developer mode. Everything here is shown, nothing can be changed.", TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        y = ink.para(c, 0.0, y, w, "Lets a paired computer install, test and watch apps on this device, like adb. Off by default; every action is logged.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        // F-SDK-7503: the short summary; a fact the core did not serve is marked and offers Retry
        let mut rs: Vec<SRow> = Vec::new();
        for l in self.glance_lines() {
            let (k, v) = l.split_once(": ").map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((l.clone(), String::new()));
            let r = SRow::new(&k, "", CControl::Value(v.clone()), 0);
            rs.push(if v == NOT_SERVED { r.tone(CTone::Bad) } else { r.tone(CTone::Text) });
        }
        if !Self::glance_complete(&self.glance) {
            let id = self.reg(Act::Retry);
            rs.push(SRow::new("Retry", "Read the summary again.", CControl::Chevron, id));
        }
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("At a glance", rs));
        // the group of developer mode: the switch sits on the heading itself
        let mut rs: Vec<SRow> = Vec::new();
        rs.push(SRow::new("Status", &format!("Port {} (secure).", s.port), CControl::Value(if s.on { s.status_text.clone() } else { "off: nothing listens".into() }), 0).tone(if s.on { CTone::Warn } else { CTone::Good }));
        let id = self.reg(Act::CycleHours);
        rs.push(SRow::new("Switch off automatically", "Applies at the next switch-on.", CControl::Choice(hours_text(HOURS[self.hours])), id));
        if s.on {
            let id = self.reg(Act::Do(DevAction::StartPairing));
            rs.push(SRow::new("Pair a computer", "Shows a code to type on the other computer.", CControl::Chevron, id));
            let id = self.reg(Act::Do(DevAction::Extend { hours: EXTEND_HOURS }));
            rs.push(SRow::new("Extend by 4 hours", "", CControl::Chevron, id));
            let id = self.reg(Act::Do(DevAction::NetworkWide(!s.network_wide)));
            let sub = if s.network_wide { "Any computer on this network can reach the port; only paired keys can act." } else { "Only each paired computer's own address gets in." };
            rs.push(SRow::new("Allow the whole network of paired computers", sub, CControl::Switch(s.network_wide), id));
        }
        let id = self.reg(Act::OpenUsb);
        rs.push(SRow::new("Connect over USB-C", "Opens the USB-C page.", CControl::Chevron, id));
        let id = self.reg(Act::TurnOn);
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Developer mode", rs).with_switch(s.on, id));
        // the pairing card
        if let Some(p) = s.pairing.as_ref().filter(|_| s.on) {
            let copy = self.reg(Act::CopyCode);
            let cancel = self.reg(Act::Do(DevAction::CancelPairing));
            let spec = CardSpec {
                name: p.code.clone(),
                badges: vec![("pairing code".into(), BadgeTone::Accent)],
                state: p.fingerprint.clone(),
                tone: CTone::Muted,
                switch: None,
                body: copy,
                buttons: vec![("Copy code".into(), copy, true), ("Cancel code".into(), cancel, false)],
                menu: 0,
                menu_items: Vec::new(),
                menu_open: false,
                expanded: true,
                focused: false,
                details: vec![(p.instructions.clone(), CTone::Muted)],
                progress: None,
            };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
            let held_of = |id: &str| p.scopes.iter().any(|x| x == id);
            let rs = self.scope_rows(&held_of, &|scope, on| DevAction::SetPairingScope { scope, on });
            y = rows::draw(ci, c, 0.0, y, w, &Group::new("What the new computer will be allowed", rs));
        }
        if s.on {
            let mut rs: Vec<SRow> = Vec::new();
            if let Some(h) = &s.fw_hint {
                let act = match (&s.pairing, h.split(" from ").nth(1)) {
                    (Some(_), _) => Some(Act::Do(DevAction::AllowPairingThroughFirewall)),
                    (None, Some(src)) => Some(Act::Do(DevAction::AllowPeer(src.trim_end_matches(": Allow").to_string()))),
                    (None, None) => None,
                };
                match act {
                    Some(a) => {
                        let id = self.reg(a);
                        rs.push(SRow::new("Allow through the firewall", h, CControl::Chevron, id).tone(CTone::Warn));
                    }
                    None => rs.push(SRow::new("The firewall blocks the developer port", h, CControl::Value(String::new()), 0).tone(CTone::Warn)),
                }
            }
            if let Some(t) = &s.fw_pair_text {
                rs.push(SRow::new("The local network may reach the port for now", t, CControl::Value(String::new()), 0));
            }
            for l in &s.auto_shell {
                let id = self.reg(Act::Do(DevAction::ShellAutoOff));
                rs.push(SRow::new(l, "Ask each time again.", CControl::Chevron, id));
            }
            if !rs.is_empty() {
                y = rows::draw(ci, c, 0.0, y, w, &Group::new("Network and commands", rs));
            }
            for (n, r) in s.pending.iter().enumerate() {
                let waits = if n == 0 { "" } else { " (waits its turn)" };
                let mut buttons: Vec<(String, u32, bool)> = Vec::new();
                if n == 0 {
                    if r.is_kube() {
                        let a = self.reg(Act::Do(DevAction::ShellApprove { computer: r.computer.clone(), minutes: 0 }));
                        buttons.push(("Approve once".into(), a, true));
                    } else {
                        for (label, minutes) in [("10 minutes", 10u32), ("4 hours", 240), ("8 hours", 480), ("12 hours", 720), ("One session", 0)] {
                            let id = self.reg(Act::Do(DevAction::ShellApprove { computer: r.computer.clone(), minutes }));
                            buttons.push((label.into(), id, false));
                        }
                        if !r.as_root {
                            let id = self.reg(Act::Do(DevAction::ShellApproveAndAuto { computer: r.computer.clone() }));
                            buttons.push(("Yes, and stop asking for 8 h".into(), id, false));
                        }
                    }
                    let d = self.reg(Act::Do(DevAction::ShellDeny(r.computer.clone())));
                    buttons.push(("Refuse".into(), d, false));
                }
                let state = if r.is_kube() {
                    format!("{}{waits}", r.words())
                } else {
                    format!("{} asks to RUN COMMANDS on this device as {}{}{}.{waits}", r.computer, r.account, if r.as_root { " (as root)" } else { "" }, if r.why.is_empty() { String::new() } else { format!(" - {}", r.why) })
                };
                let body = self.reg(Act::Select(0));
                let spec = CardSpec { name: format!("Request from {}", r.computer), badges: vec![("needs you".into(), BadgeTone::Err)], state, tone: CTone::Bad, switch: None, body, buttons, menu: 0, menu_items: Vec::new(), menu_open: false, expanded: false, focused: false, details: Vec::new(), progress: None };
                y = cards::draw(ci, c, 0.0, y, w, &spec);
            }
            if !s.sessions.is_empty() {
                let rs: Vec<SRow> = s.sessions.iter().take(8).map(|l| SRow::new(l, "", CControl::Value(String::new()), 0)).collect();
                y = rows::draw(ci, c, 0.0, y, w, &Group::new("Open sessions", rs));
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
        let mut rs: Vec<SRow> = Vec::new();
        for (label, on, help, mk) in [
            ("WASM tiles (experimental)", s.wasm_tiles, "Tile apps with a .wasm module run in the sandboxed tile host.", 0),
            ("Core contract channel", s.core_contract, "A computer holds no contract scope until you grant one.", 1),
            ("Relay", s.relay, s.relay_summary.as_str(), 2),
            ("UI socket (a UI program on this machine)", s.ui_socket, "A unix socket, no network port.", 3),
            ("Resume after a restart (developer machines)", s.resume, "A restarted desktop puts the person back without the password; the vault stays locked.", 4),
        ] {
            let a = match mk {
                0 => DevAction::SetWasmTiles(!on),
                1 => DevAction::SetCoreContract(!on),
                2 => DevAction::SetRelay(!on),
                3 => DevAction::SetUiSocket(!on),
                _ => DevAction::SetResume(!on),
            };
            let id = self.reg(Act::Do(a));
            rs.push(SRow::new(label, &Self::first(help), CControl::Switch(on), id));
        }
        let pin = if s.relay_pin.is_empty() { "none".to_string() } else { s.relay_pin.clone() };
        let id = self.reg(Act::PinForm);
        rs.push(SRow::new("Relay certificate fingerprint", "The relay is used only with this certificate.", CControl::Choice(pin), id));
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Switches (all off by default)", rs));
        // the paired computers: one card each
        if s.computers.is_empty() {
            let (t, a) = if s.on { ("None yet. Show a pairing code.", Act::Do(DevAction::StartPairing)) } else { ("None. Switch developer mode on, then pair a computer.", Act::TurnOn) };
            let id = self.reg(a);
            return rows::draw(ci, c, 0.0, y, w, &Group::new("Paired computers", vec![SRow::new(t, "", CControl::Chevron, id)]));
        }
        y = ink.para(c, 0.0, y, w, "Paired computers", TypeRole::Large, Tone::Text, TextStyle::Bold);
        let sel = self.sel.min(s.computers.len() - 1);
        for (i, k) in s.computers.iter().enumerate() {
            let body = self.reg(Act::Select(i));
            let disc = self.reg(Act::Do(DevAction::Disconnect(k.name.clone())));
            let menu = self.reg(Act::MenuOf(i));
            let grant = self.reg(Act::Do(DevAction::GrantDiagnostic(k.name.clone())));
            let rem = self.reg(Act::Ask(DevAction::RemovePairing(k.name.clone()), "Remove this computer?".into(), k.removal_text.clone(), "Remove".into()));
            let mut badges = Vec::new();
            if k.trust.is_some() {
                badges.push(("trusted".to_string(), BadgeTone::Warn));
            }
            let spec = CardSpec {
                name: k.name.clone(),
                badges,
                state: k.detail.clone(),
                tone: CTone::Muted,
                switch: None,
                body,
                buttons: vec![("Disconnect".into(), disc, false)],
                menu,
                menu_items: vec![("Grant all diagnostic scopes".into(), grant, false), ("Remove this computer".into(), rem, true)],
                menu_open: self.menu_of == Some(i),
                expanded: false,
                focused: i == sel,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
        }
        let k = s.computers[sel].clone();
        // what the chosen computer may do
        let held_of = |id: &str| k.scopes.iter().any(|x| x == id);
        let name = k.name.clone();
        let rs = self.scope_rows(&held_of, &|scope, on| DevAction::SetScope { computer: name.clone(), scope, on });
        y = rows::draw(ci, c, 0.0, y, w, &Group::new(&format!("What {} may do", k.name), rs));
        let mut rs: Vec<SRow> = Vec::new();
        for (fam, what) in &s.api_families {
            let v = if k.api.iter().any(|x| x == fam) {
                "all"
            } else if k.api.iter().any(|x| x.strip_suffix(":read") == Some(fam.as_str())) {
                "reading only"
            } else {
                "none"
            };
            let id = self.reg(Act::Api(fam.clone()));
            rs.push(SRow::new(fam, &Self::first(what), CControl::Choice(v.into()), id));
        }
        y = rows::draw(ci, c, 0.0, y, w, &Group::new(&format!("What programs of {} may call in the web service", k.name), rs));
        let mut rs: Vec<SRow> = Vec::new();
        for sc in &s.core_scopes {
            let held = k.core.iter().any(|x| x == sc);
            let id = self.reg(Act::Do(DevAction::SetCoreScope { computer: k.name.clone(), scope: sc.clone(), on: !held }));
            rs.push(SRow::new(sc, "", CControl::Switch(held), id));
        }
        y = rows::draw(ci, c, 0.0, y, w, &Group::new(&format!("What {} may do in the core contract", k.name), rs));
        let mut rs: Vec<SRow> = Vec::new();
        if s.on && k.may_restart {
            let (sub, kept) = match &k.restart {
                Some(g) => (format!("On ({}). Restart and switch-off only; every use is logged.", g.text), g.persist),
                None => ("Off. Lasts as long as this developer connection; every use is logged.".to_string(), false),
            };
            let act = if k.restart.is_some() {
                Act::Ask(DevAction::RestartGrant { computer: k.name.clone(), on: false }, "Stop allowing restarts?".into(), format!("{} may restart this device without asking. Stop that?", k.name), "Stop".into())
            } else {
                Act::Do(DevAction::RestartGrant { computer: k.name.clone(), on: true })
            };
            let id = self.reg(act);
            rs.push(SRow::new("Allow restarts from this computer without asking", &sub, CControl::Switch(k.restart.is_some()), id).tone(if k.restart.is_some() { CTone::Warn } else { CTone::Muted }));
            let id = self.reg(Act::Do(DevAction::RestartKeep { computer: k.name.clone(), on: !kept }));
            rs.push(SRow::new("Keep until I switch it off", if kept { "Developer mode stays on until you switch it off." } else { "Also keeps developer mode on: its automatic switch-off no longer applies." }, CControl::Switch(kept), id));
        }
        if s.on {
            let held = k.trust.clone();
            let patch_on = held.as_ref().is_some_and(|t| t.patches);
            let all_on = held.as_ref().is_some_and(|t| !t.patches);
            let act = if patch_on { Act::Ask(DevAction::TrustOff(k.name.clone()), "Ask for patches again?".into(), format!("{} must ask for approval again.", k.name), "Stop".into()) } else { Act::Do(DevAction::Trust { computer: k.name.clone(), level: TrustLevel::Patches, hours: None }) };
            let id = self.reg(act);
            rs.push(SRow::new("Patches without asking", "May patch the apps program, tile apps and layers; the kernel and firmware keep their own approval.", CControl::Switch(patch_on), id).tone(if patch_on { CTone::Warn } else { CTone::Muted }));
            if all_on {
                let id = self.reg(Act::Ask(DevAction::TrustOff(k.name.clone()), "Switch the trusted dev computer off?".into(), format!("{} must ask for approval again.", k.name), "Switch off".into()));
                rs.push(SRow::new("Trusted dev computer", "For dev and test machines only. Every approval is answered yes and logged; passwords, the vault and root are never covered.", CControl::Switch(true), id).tone(CTone::Bad));
            } else {
                for (label, hours) in [("Trusted until I switch it off", None), ("Trusted 4 h", Some(4)), ("Trusted 12 h", Some(12))] {
                    let id = self.reg(Act::Do(DevAction::Trust { computer: k.name.clone(), level: TrustLevel::Everything, hours }));
                    rs.push(SRow::new(label, "Trusted dev computer: every approval is answered yes. For dev and test machines only.", CControl::Chevron, id));
                }
            }
        }
        if !rs.is_empty() {
            y = rows::draw(ci, c, 0.0, y, w, &Group::new(&format!("Restarts and patches for {}", k.name), rs));
        }
        y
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
            ToolSpec::new("devmode_summary", "Say the short summary on top of the Developer page: the paired computers, the update state, the version kept before this one and the last restart. A part the core did not answer is said so. Changes nothing.", none, false),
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

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the five switches and the two lists of scopes as the page shows them, and each switch or scope set to a named value through the page's own
    /// `run` (same administrator check, same port call, same audit line; a state that is already so changes and audits nothing). The port's refusal comes back
    /// as the error, as on the page. The UI socket's scopes and account and the relay's address are the page's own forms: the tool only switches.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        self.refresh();
        let snap = self.snap.clone();
        let onoff = |b: bool| if b { "on" } else { "off" };
        let outcome = |p: &Self| match p.status.clone() {
            Some((true, t)) => Ok(t),
            Some((false, t)) => Err(t),
            None => Err("Nothing was changed.".to_string()),
        };
        let switch = |me: &mut Self, now: bool, make: fn(bool) -> DevAction, what: &str| -> Result<String, String> {
            let on = Args::parse(args_json)?.bool("on").ok_or("Say on: true or false.")?;
            if now == on {
                return Ok(format!("{what} is already {}.", onoff(on)));
            }
            me.status = None;
            me.run(make(on));
            outcome(me)
        };
        let scope = |me: &mut Self, held: &dyn Fn(&Computer) -> Vec<String>, known: Vec<String>, make: fn(String, String, bool) -> DevAction| -> Result<String, String> {
            let a = Args::parse(args_json)?;
            let (Some(computer), Some(scope), Some(on)) = (a.str("computer"), a.str("scope"), a.bool("on")) else { return Err("Say the computer, the scope and on (true or false).".into()) };
            let Some(c) = snap.computers.iter().find(|c| c.name.eq_ignore_ascii_case(computer.trim())) else {
                return Err(format!("There is no paired computer called {computer}. The paired computers are {}.", snap.computers.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")));
            };
            if !known.iter().any(|k| k == scope.trim()) {
                return Err(format!("There is no scope called {scope}. The scopes are {}.", known.join(", ")));
            }
            if held(c).iter().any(|h| h == scope.trim()) == on {
                return Ok(format!("{} already {} {}.", c.name, if on { "holds" } else { "does not hold" }, scope.trim()));
            }
            me.status = None;
            me.run(make(c.name.clone(), scope.trim().to_string(), on));
            outcome(me)
        };
        match tool {
            // F-SDK-7503: the lines of the summary on top, read again first (`refresh` above); a fact the core did not serve says so and names the Retry
            "devmode_summary" => {
                let mut said = self.glance_lines().join(". ");
                if !Self::glance_complete(&self.glance) {
                    said.push_str(". The page has a Retry button for the parts the core did not answer.");
                }
                Ok(said)
            }
            "wasm_tiles_status" => Ok(format!("Experimental WASM tiles are {}.", onoff(snap.wasm_tiles))),
            "session_resume_status" => Ok(format!("Resume after a restart is {}.", onoff(snap.resume))),
            "relay_status" => Ok(format!("Connections through the relay are {}. {}", onoff(snap.relay), if snap.relay_summary.is_empty() { "No relay address is set." } else { &snap.relay_summary })),
            "ui_socket_status" => Ok(format!("The UI socket is {}.", onoff(snap.ui_socket))),
            "core_contract_status" => Ok(format!(
                "The core contract channel is {}. Scopes that can be granted: {}. {}",
                onoff(snap.core_contract),
                snap.core_scopes.join(", "),
                if snap.computers.is_empty() { "No computer is paired.".to_string() } else { snap.computers.iter().map(|c| format!("{} holds: {}", c.name, if c.core.is_empty() { "none".to_string() } else { c.core.join(", ") })).collect::<Vec<_>>().join("; ") }
            )),
            "devmode_api_scopes" => Ok(format!(
                "Families of the web service: {}. {}",
                snap.api_families.iter().map(|(f, d)| format!("{f} ({d})")).collect::<Vec<_>>().join(", "),
                if snap.computers.is_empty() { "No computer is paired.".to_string() } else { snap.computers.iter().map(|c| format!("{} may call: {}", c.name, if c.api.is_empty() { "nothing".to_string() } else { c.api.join(", ") })).collect::<Vec<_>>().join("; ") }
            )),
            "wasm_tiles_set" => switch(self, snap.wasm_tiles, DevAction::SetWasmTiles, "Experimental WASM tiles are"),
            "session_resume_set" => switch(self, snap.resume, DevAction::SetResume, "Resume after a restart is"),
            "ui_socket_set" => switch(self, snap.ui_socket, DevAction::SetUiSocket, "The UI socket is"),
            "core_contract_switch" => switch(self, snap.core_contract, DevAction::SetCoreContract, "The core contract channel is"),
            "relay_switch" => switch(self, snap.relay, DevAction::SetRelay, "Connections through the relay are"),
            "devmode_api_scope_set" => {
                let known: Vec<String> = snap.api_families.iter().flat_map(|(f, _)| [f.clone(), format!("{f}:read")]).collect();
                scope(self, &|c: &Computer| c.api.clone(), known, |computer, scope, on| DevAction::SetApiScope { computer, scope, on })
            }
            "core_contract_scope_set" => scope(self, &|c: &Computer| c.core.clone(), snap.core_scopes.clone(), |computer, scope, on| DevAction::SetCoreScope { computer, scope, on }),
            other => Err(format!("this page has no tool {other}")),
        }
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

/// The first letter in capitals, for a switch label that starts a sentence (scope descriptions are written in lower case).
fn sentence_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
