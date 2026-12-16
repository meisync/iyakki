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
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::tokens::Radius;
use iyakki_ui_sdk::widgets;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::formrows::{FormRow, FormRows, Value};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{hours_text, Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control as CControl, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::ports::{Computer, DevAction, DevGlance, DevSnapshot, DeveloperPort, TrustLevel, APP_TRUST_LINE, FULL_TRUST_LINE, FULL_TRUST_OFF, FULL_TRUST_ON, FULL_TRUST_TITLE, FULL_TRUST_WARNING};
use crate::{AREA, GROUP};

/// The automatic switch-off choices, in hours (0: stays on until switched off).
pub const HOURS: [u32; 6] = [4, 1, 8, 24, 72, 0];
/// What "Extend" adds to the switch-off time.
pub const EXTEND_HOURS: u32 = 4;
/// The words the search finds the page by.
pub const KEYWORDS: &str = "developer mode adb dev install sideload pair pairing remote deploy tile app laptop computer key revoke push watch live reload logs screenshot relay core contract ui socket wasm resume";

const A_SCROLL: u32 = 100;
const A_FLAGS: u32 = 1000;
const A_FORM: u32 = 2000;
const A_ASK: u32 = 2100;
const A_DYN: u32 = 3000;
/// How often the page reads the port again by itself (milliseconds).
const REFRESH_MS: u64 = 1000;
/// The page is wide enough for two columns of tiles from this width.
const TWO_COLUMNS_FROM: f32 = 360.0;

/// What a button or a line of the page does, kept for the frame that drew it.
#[derive(Clone, Debug)]
enum Act {
    Do(DevAction),
    /// Ask first: the change, the title, the words and the label of the confirming button.
    Ask(DevAction, String, String, String),
    CycleHours,
    Select(usize),
    /// Open a page (a tile).
    Go(View),
    Back,
    /// A tile of the paired list: the page of that computer.
    OpenComputer(usize),
    /// The ADD button.
    OpenPair,
    /// One of the three boxes of the Pair panel (0 OS DEV, 1 APP DEV, 2 custom approval).
    Preset(u8),
    /// One of the three lifetimes of the OS DEV full trust (index into `ports::LIFETIMES`).
    Lifetime(u8),
    /// The "Trusted dev computer" box under OS DEV (D-DEVPAIR-TRUST-1212).
    TrustedBox,
    /// The "More" menu of the card of computer `i`.
    OpenUsb,
    PinForm,
    CopyCode,
    Api(String),
    TurnOn,
    /// Read the summary facts again after the core did not serve one (F-SDK-7503, F-SDK-7498). It only reads.
    Retry,
}

/// The page the person is on (owner sketch 2026-12-08, D-DEVMODE-UX-1): four big tiles, each opening its own small page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    /// Four tiles: Paired, Activity log, Update, Config.
    Home,
    /// One tile per paired computer and the ADD button.
    Paired,
    /// One paired computer: its scope switches, Disconnect and Remove.
    Computer(String),
    /// The pairing code, the fingerprint, the command and the three presets.
    Pair,
    Log,
    Update,
    Config,
}

/// The pairing-time presets (what the three boxes of the Pair panel grant).
pub use crate::presets::{group_of, scopes_for, Presets};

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
    view: View,
    presets: Presets,
    /// The lifetime picked for the OS DEV pairing; forever unless the person picks another (D-OSDEV-TRUST-FOREVER-1211).
    lifetime: String,
    /// The "Trusted dev computer" box of an OS DEV pairing: ticked by default; unticked sends lifetime `none` (D-DEVPAIR-TRUST-1212).
    trusted: bool,
    /// A tap on a tile or a back button asks the next frame to scroll to the top.
    to_top: bool,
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
        let presets = if snap.dev_image { Presets { os_dev: true, app_dev: false, custom: false } } else { Presets::default() };
        let mut p = DeveloperPanel {
            port,
            snap,
            glance,
            hours: 0,
            sel: 0,
            core_at: 0,
            view: View::Home,
            presets,
            lifetime: "forever".into(),
            trusted: true,
            to_top: false,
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

    /// Open this page now (a deep link or a test): the same step a tap on its tile takes.
    pub fn open(&mut self, v: View) {
        self.set_view(v);
    }

    /// The page that is open.
    pub fn view_open(&self) -> &View {
        &self.view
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
        let had_code = self.snap.pairing.is_some();
        let had = self.snap.computers.len();
        self.snap = self.port.snapshot();
        // the code is gone (the computer paired, or the code was cancelled or ran out): back to the list; a computer that went leaves its page
        if self.view == View::Pair && had_code && self.snap.pairing.is_none() {
            if self.snap.computers.len() > had {
                self.say(true, "Paired.");
            }
            self.set_view(View::Paired);
        }
        if let View::Computer(n) = &self.view {
            if !self.snap.computers.iter().any(|c| &c.name == n) {
                self.set_view(View::Paired);
            }
        }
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

    /// The audit words for the OS DEV preset ("preset OS DEV, dangerous scopes included, "), empty when the box is not ticked. Names no secret.
    fn os_dev_note(&self) -> &'static str {
        if self.presets.os_dev { "preset OS DEV, dangerous scopes included, " } else { "" }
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
            DevAction::SetSecretClass(b) => line(if *b { "devmode.secret_class.on" } else { "devmode.secret_class.off" }, "vault, secrets, passwords, accounts, licences, disks, namespace delete and update-key cards".into()),
            DevAction::SetCoreContract(b) => line("settings.developer", format!("core contract {}", on_off(b))),
            DevAction::SetRelay(b) => line("settings.developer", format!("relay {}", on_off(b))),
            DevAction::SetRelayPin(p) => line("settings.developer", if p.trim().is_empty() { "relay certificate fingerprint removed".into() } else { "relay certificate fingerprint set".into() }),
            DevAction::SetUiSocket(b) => line("settings.developer", format!("ui socket {}", on_off(b))),
            DevAction::SetResume(b) => line("settings.developer", format!("resume after restart {}", on_off(b))),
            DevAction::SetPairingOsDev { on } => line("devmode.pair.os_dev", if *on { "OS DEV preset on: full trust and ssh for the computer that pairs".into() } else { "OS DEV preset off".into() }),
            DevAction::SetPairingLifetime { lifetime } => line("devmode.pair.lifetime", format!("OS DEV lifetime {lifetime}: full trust {}", crate::ports::lifetime_words(lifetime))),
            DevAction::StartPairingWith { scopes } => line("devmode.pair.open", format!("pairing code shown, {}scopes: {}", self.os_dev_note(), scopes.join(", "))),
            // the boxes changed the open code's scopes: only an OS DEV ticked is worth a line (it adds the dangerous ones)
            DevAction::SetPairingScopes { scopes } if self.presets.os_dev => line("devmode.pair.scopes", format!("{}scopes: {}", self.os_dev_note(), scopes.join(", "))),
            DevAction::CancelPairing | DevAction::NetworkWide(_) | DevAction::SetPairingScope { .. } | DevAction::SetPairingScopes { .. } => None,
        }
    }

    fn ask(&mut self, a: DevAction, title: &str, msg: &str, confirm: &str) {
        // full trust has its own words on the left button: "Keep it off" (the keyboard starts there)
        let cancel = if matches!(a, DevAction::Trust { level: TrustLevel::Everything, .. }) { FULL_TRUST_OFF } else { "Cancel" };
        self.ask = Some((Dialog::ask_labeled(A_ASK, title, msg, cancel, confirm, true), a));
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
            Act::Go(v) => self.set_view(v),
            Act::Back => {
                self.back();
            }
            Act::OpenComputer(i) => {
                self.sel = i.min(self.snap.computers.len().saturating_sub(1));
                if let Some(n) = self.snap.computers.get(i).map(|c| c.name.clone()) {
                    self.set_view(View::Computer(n));
                }
            }
            Act::OpenPair => self.open_pair(),
            Act::Preset(w) => self.toggle_preset(w),
            Act::Lifetime(i) => {
                if let Some(l) = crate::ports::LIFETIMES.get(i as usize) {
                    self.lifetime = (*l).into();
                    self.sync_os_dev();
                }
            }
            Act::TrustedBox => {
                self.trusted = !self.trusted;
                self.sync_os_dev();
            }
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
        let mut v = vec![paired, update, previous, restart];
        if self.snap.dev_image {
            v.push(format!("Trust: {}", crate::ports::DEV_IMAGE_NOTE));
        }
        v
    }

    fn key(&mut self, k: UiKey) -> Flow {
        let sel = self.selected().map(|c| c.name.clone());
        match k {
            UiKey::Esc => return if self.menu_of.take().is_some() { Flow::Stay } else { self.back() },
            UiKey::Up | UiKey::Down if !self.snap.computers.is_empty() && matches!(self.view, View::Paired | View::Computer(_)) => {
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
            UiKey::Char('p') => self.open_pair(),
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
                let v = if self.view == View::Log { View::Home } else { View::Log };
                self.set_view(v);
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

    /// The permission checkboxes under the three headings Look, Change and Danger (D-DEVMODE-UX-1): `held_of` says which are ticked, `make` the change one tap asks for
    /// (the same core call as the old switch, audited by name). A dangerous one keeps its mark under the Danger heading.
    fn scope_checks(&mut self, c: &mut dyn Canvas, ink: Ink, y: f32, w: f32, held_of: &dyn Fn(&str) -> bool, make: &dyn Fn(String, bool) -> DevAction) -> f32 {
        let (th, m) = (ink.th, ink.m);
        let mut y = y;
        let scopes = self.snap.scopes.clone();
        for head in ["Look", "Change", "Danger"] {
            let of: Vec<&crate::ports::ScopeInfo> = scopes.iter().filter(|sc| group_of(sc) == head).collect();
            if of.is_empty() {
                continue;
            }
            y = ink.section(c, 0.0, y, w, if head == "Danger" { "Danger: use with care" } else { head });
            for sc in of {
                let held = held_of(&sc.id);
                let id = self.reg(Act::Do(make(sc.id.clone(), !held)));
                let r = Rect::new(0.0, y, w, m.min_target());
                widgets::check(c, th, m, r, &sentence_case(&sc.describe), id, held);
                y += r.h + m.gap(Space::Xxs);
            }
        }
        y
    }

    /// One big tile: a title and a short line under it; the whole tile is one button named by its title.
    fn tile(&mut self, c: &mut dyn Canvas, ink: Ink, r: Rect, title: &str, sub: &str, act: Act) {
        let (th, m) = (ink.th, ink.m);
        let id = self.reg(act);
        widgets::surface(c, th, m, r, th.panel, Radius::Lg, true);
        widgets::state_layer(c, th, m, r, m.tokens.radius_for(Radius::Lg, r.h.min(r.w)), id, th.text, false);
        let pad = m.gap(Space::Md);
        let (big, small) = (m.size(TypeRole::Large), m.size(TypeRole::Small));
        let tt = fit(c, big, title, TextStyle::Bold, r.w - 2.0 * pad);
        c.text(r.x + pad, r.y + pad, big, th.text, &tt, TextStyle::Bold);
        if !sub.is_empty() {
            let st = fit(c, small, sub, TextStyle::Regular, r.w - 2.0 * pad);
            c.text(r.x + pad, r.y + pad + m.leading(big) + m.gap(Space::Xxs), small, th.muted, &st, TextStyle::Regular);
        }
        c.hit(r, Hit::new(id, title.to_string(), Role::Button));
    }

    /// The tile height: two lines of words and the padding, never under a finger.
    fn tile_h(m: &iyakki_ui_sdk::size::Metrics) -> f32 {
        (m.leading(m.size(TypeRole::Large)) + m.leading(m.size(TypeRole::Small)) + 2.0 * m.gap(Space::Md) + m.gap(Space::Xxs)).max(m.min_target() * 1.5)
    }

    /// The red row at the top when the firewall blocks the developer port: one sentence and one button, the same core call as before.
    fn firewall_row(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32) -> f32 {
        let s = self.snap.clone();
        let (true, Some(h)) = (s.on, s.fw_hint.clone()) else { return y };
        // KI-19606: never a red sentence without a way out. No address in the hint: the button opens the pairing page, whose Allow asks the core
        // (administrators only, audited); the person still decides, nothing is opened by drawing the page.
        let (act, label) = match (&s.pairing, h.split(" from ").nth(1)) {
            (Some(_), _) => (Act::Do(DevAction::AllowPairingThroughFirewall), "Allow"),
            (None, Some(src)) => (Act::Do(DevAction::AllowPeer(src.trim_end_matches(": Allow").to_string())), "Allow"),
            (None, None) => (Act::OpenPair, "Allow a computer to pair"),
        };
        let y = ink.para(c, 0.0, y, w, &format!("Port {} is blocked", s.port), TypeRole::Body, Tone::Bad, TextStyle::Bold);
        let id = self.reg(act);
        ink.buttons(c, 0.0, y, w, &[(label.to_string(), id, true)])
    }

    fn set_view(&mut self, v: View) {
        self.view = v;
        self.menu_of = None;
        self.to_top = true;
    }

    /// One step back: a computer to the list, a panel to where it came from, the first page leaves.
    fn back(&mut self) -> Flow {
        match self.view.clone() {
            View::Home => return Flow::Back,
            View::Computer(_) | View::Pair => self.set_view(View::Paired),
            _ => self.set_view(View::Home),
        }
        Flow::Stay
    }

    /// The scopes the three boxes give, over the scopes this device knows.
    fn preset_scopes(&self) -> Vec<String> {
        scopes_for(&self.presets, &self.snap.scopes)
    }

    /// ADD: show a pairing code whose computer gets what the boxes say (one port call), then the Pair panel.
    fn open_pair(&mut self) {
        if !self.port.is_admin() {
            self.say(false, "Only an administrator can change developer mode.");
            return;
        }
        if !self.snap.on {
            self.say(false, "Switch developer mode on first (Config).");
            return;
        }
        if self.snap.pairing.is_none() {
            let scopes = self.preset_scopes();
            self.run(DevAction::StartPairingWith { scopes });
            if self.snap.pairing.is_none() {
                return;
            }
            self.sync_os_dev();
        }
        self.set_view(View::Pair);
    }

    /// Tick or untick one of the three boxes; with a code open the new scopes go to the pairing at once.
    fn toggle_preset(&mut self, which: u8) {
        match which {
            0 => self.presets.os_dev = !self.presets.os_dev,
            1 => self.presets.app_dev = !self.presets.app_dev,
            _ => self.presets.custom = !self.presets.custom,
        }
        if self.snap.pairing.is_some() {
            let scopes = self.preset_scopes();
            self.run(DevAction::SetPairingScopes { scopes });
            self.sync_os_dev();
        }
    }

    /// The lifetime the core gets: the pick, or `none` while the Trusted dev computer box is unticked.
    fn effective_lifetime(&self) -> String {
        if self.trusted { self.lifetime.clone() } else { "none".into() }
    }

    /// Make the open code's OS DEV flag match the box (D-OSDEV-NO-CARDS-1211): the computer that pairs holds full trust and gets ssh only when the box is ticked.
    fn sync_os_dev(&mut self) {
        if self.snap.pairing.as_ref().is_some_and(|p| p.os_dev != self.presets.os_dev) {
            self.run(DevAction::SetPairingOsDev { on: self.presets.os_dev });
        }
        let want = self.effective_lifetime();
        if self.presets.os_dev && self.snap.pairing.as_ref().is_some_and(|p| p.lifetime != want) {
            self.run(DevAction::SetPairingLifetime { lifetime: want });
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let admin = self.port.is_admin();
        let mut y = 0.0;
        if self.view != View::Home {
            let id = self.reg(Act::Back);
            y = ink.buttons(c, 0.0, y, w, &[("Back".to_string(), id, false)]);
        }
        y = ink.status(c, 0.0, y, w, &self.status.clone());
        if !admin {
            y = ink.para(c, 0.0, y, w, "Only an administrator can change developer mode. Everything here is shown, nothing can be changed.", TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        y = self.firewall_row(c, ink, w, y);
        match self.view.clone() {
            View::Home => self.draw_home(c, ink, w, y),
            View::Paired => self.draw_paired(c, ink, w, y),
            View::Computer(name) => self.draw_computer(c, ink, w, y, &name),
            View::Pair => self.draw_pair(c, ink, w, y),
            View::Log => self.draw_log(c, ink, w, y),
            View::Update => self.draw_update(c, ink, w, y),
            View::Config => self.draw_config(c, ink, w, y),
        }
    }

    fn draw_home(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32) -> f32 {
        let (th, m) = (ink.th, ink.m);
        let ci = CInk { th, m };
        let s = self.snap.clone();
        let mut y = y;
        if s.on {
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
        }
        let gap = m.gap(Space::Md);
        let cols: usize = if w >= TWO_COLUMNS_FROM { 2 } else { 1 };
        let colsf = cols as f32;
        let tw = (w - gap * (colsf - 1.0)) / colsf;
        let th_ = Self::tile_h(m);
        let n = s.computers.len();
        let update = self.glance.update.as_deref().map(|u| Self::first(u)).unwrap_or_else(|| NOT_SERVED.to_string());
        let tiles: [(&str, String, View); 4] = [
            ("Paired", if n == 1 { "1 computer".to_string() } else { format!("{n} computers") }, View::Paired),
            ("Activity log", if s.activity.is_empty() { "Nothing yet".to_string() } else { format!("{} entries", s.activity.len()) }, View::Log),
            ("Update", update, View::Update),
            ("Config", if s.on { "Developer mode is on".to_string() } else { "Developer mode is off".to_string() }, View::Config),
        ];
        for (i, (title, sub, v)) in tiles.into_iter().enumerate() {
            let (col, row) = ((i % cols) as f32, (i / cols) as f32);
            let r = Rect::new(col * (tw + gap), y + row * (th_ + gap), tw, th_);
            self.tile(c, ink, r, title, &sub, Act::Go(v));
        }
        y += (4_usize.div_ceil(cols)) as f32 * (th_ + gap);
        let _ = ci;
        y
    }

    fn draw_paired(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32) -> f32 {
        let (th, m) = (ink.th, ink.m);
        let s = self.snap.clone();
        let gap = m.gap(Space::Md);
        // the title at the left and ADD at the top right
        let id = self.reg(Act::OpenPair);
        let bw = widgets::button_width(c, m, "ADD");
        let bh = m.min_target();
        let title_w = (w - bw - gap).max(0.0);
        ink.para(c, 0.0, y + (bh - m.leading(m.size(TypeRole::Large))).max(0.0) / 2.0, title_w, "Paired computers", TypeRole::Large, Tone::Text, TextStyle::Bold);
        widgets::button(c, th, m, Rect::new(w - bw, y, bw, bh), "ADD", id, true);
        let mut y = y + bh + m.gap(Space::Sm);
        if s.on && s.fw_hint.is_some() {
            y = ink.para(c, 0.0, y, w, "Blocked by firewall: tap Allow", TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        if !s.on {
            let id = self.reg(Act::TurnOn);
            y = ink.para(c, 0.0, y, w, "Developer mode is off.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
            y = ink.buttons(c, 0.0, y, w, &[("Switch on".to_string(), id, true)]);
        }
        if s.computers.is_empty() {
            return ink.para(c, 0.0, y, w, "None yet. Tap ADD.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sel = self.sel.min(s.computers.len() - 1);
        let th_ = Self::tile_h(m);
        for (i, k) in s.computers.iter().enumerate() {
            let sub = format!("{} permissions{}", k.scopes.len(), if k.trust.is_some() { ", trusted" } else { "" });
            self.tile(c, ink, Rect::new(0.0, y, w, th_), &k.name, &sub, Act::OpenComputer(i));
            let _ = sel;
            y += th_ + gap;
        }
        y
    }

    fn draw_computer(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32, name: &str) -> f32 {
        let (th, m) = (ink.th, ink.m);
        let ci = CInk { th, m };
        let s = self.snap.clone();
        let Some(k) = s.computers.iter().find(|k| k.name == name).cloned() else {
            return ink.para(c, 0.0, y, w, "This computer is not paired any more.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        };
        let mut y = ink.para(c, 0.0, y, w, &k.name, TypeRole::Large, Tone::Text, TextStyle::Bold);
        y = ink.para(c, 0.0, y, w, &k.detail, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let rev = self.reg(Act::Ask(DevAction::RemovePairing(k.name.clone()), "Revoke this computer?".into(), k.removal_text.clone(), "Revoke".into()));
        let disc = self.reg(Act::Do(DevAction::Disconnect(k.name.clone())));
        let grant = self.reg(Act::Do(DevAction::GrantDiagnostic(k.name.clone())));
        y = ink.buttons(c, 0.0, y, w, &[("Revoke".to_string(), rev, true), ("Disconnect".to_string(), disc, false), ("Grant all diagnostic scopes".to_string(), grant, false)]);
        let held_of = |id: &str| k.scopes.iter().any(|x| x == id);
        let nm = k.name.clone();
        y = self.scope_checks(c, ink, y, w, &held_of, &|scope, on| DevAction::SetScope { computer: nm.clone(), scope, on });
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
            let app_on = held.as_ref().is_some_and(|t| t.app);
            let all_on = held.as_ref().is_some_and(|t| !t.patches && !t.app);
            if s.dev_image && !all_on {
                // F-DEV-34: a computer paired before this image trusted new pairings gets the same full trust with one tap (the existing Trust action; no second mechanism)
                let id = self.reg(Act::Do(DevAction::Trust { computer: k.name.clone(), level: TrustLevel::Everything, hours: None }));
                rs.push(SRow::new("Trust this computer", "Dev image: every approval it would raise is answered yes and logged; passwords, the vault and root are never covered.", CControl::Chevron, id).tone(CTone::Warn));
            }
            let act = if patch_on { Act::Ask(DevAction::TrustOff(k.name.clone()), "Ask for patches again?".into(), format!("{} must ask for approval again.", k.name), "Stop".into()) } else { Act::Do(DevAction::Trust { computer: k.name.clone(), level: TrustLevel::Patches, hours: None }) };
            let id = self.reg(act);
            rs.push(SRow::new("Patches without asking", "May patch the apps program, tile apps and layers; the kernel and firmware keep their own approval.", CControl::Switch(patch_on), id).tone(if patch_on { CTone::Warn } else { CTone::Muted }));
            // App development trusted: a one-line note, no warning card
            if app_on {
                let id = self.reg(Act::Ask(DevAction::TrustOff(k.name.clone()), "Switch app trust off?".into(), format!("{} must ask for approval again.", k.name), "Switch off".into()));
                rs.push(SRow::new("App development trusted", APP_TRUST_LINE, CControl::Switch(true), id).tone(CTone::Warn));
            } else if !all_on {
                let id = self.reg(Act::Do(DevAction::Trust { computer: k.name.clone(), level: TrustLevel::App, hours: None }));
                rs.push(SRow::new("App development trusted", APP_TRUST_LINE, CControl::Switch(false), id).tone(CTone::Muted));
            }
            if all_on {
                let id = self.reg(Act::Ask(DevAction::TrustOff(k.name.clone()), "Switch the trusted dev computer off?".into(), format!("{} must ask for approval again.", k.name), "Switch off".into()));
                rs.push(SRow::new("Trusted dev computer", "For dev and test machines only. Every approval is answered yes and logged; passwords, the vault and root are never covered.", CControl::Switch(true), id).tone(CTone::Bad));
                // the one-line reminder stays under the switch while full trust is on
                rs.push(SRow::new(FULL_TRUST_LINE, "", CControl::Value(String::new()), 0).tone(CTone::Muted));
            } else {
                for (label, hours) in [("Trusted until I switch it off", None), ("Trusted 4 h", Some(4)), ("Trusted 12 h", Some(12))] {
                    // the warning card comes first: nothing is switched on until a person presses "Turn on full trust"
                    let id = self.reg(Act::Ask(DevAction::Trust { computer: k.name.clone(), level: TrustLevel::Everything, hours }, FULL_TRUST_TITLE.into(), FULL_TRUST_WARNING.into(), FULL_TRUST_ON.into()));
                    rs.push(SRow::new(label, "Trusted dev computer: every approval is answered yes. For dev and test machines only.", CControl::Chevron, id));
                }
            }
        }
        if !rs.is_empty() {
            y = rows::draw(ci, c, 0.0, y, w, &Group::new(&format!("Restarts and patches for {}", k.name), rs));
        }
        y
    }

    fn draw_pair(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32) -> f32 {
        let (th, m) = (ink.th, ink.m);
        let s = self.snap.clone();
        let mut y = ink.para(c, 0.0, y, w, "Pair a computer", TypeRole::Large, Tone::Text, TextStyle::Bold);
        if s.dev_image {
            y = ink.para(c, 0.0, y, w, &format!("Dev image: {}.", crate::ports::DEV_IMAGE_NOTE), TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        let Some(p) = s.pairing.clone().filter(|_| s.on) else {
            let id = self.reg(Act::OpenPair);
            y = ink.para(c, 0.0, y, w, "No code is showing.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
            return ink.buttons(c, 0.0, y, w, &[("Show code".to_string(), id, true)]);
        };
        y = ink.para(c, 0.0, y, w, &p.code, TypeRole::Title, Tone::Text, TextStyle::Bold);
        y = ink.para(c, 0.0, y, w, &format!("Fingerprint {}", p.fingerprint), TypeRole::Small, Tone::Muted, TextStyle::Mono);
        y = ink.para(c, 0.0, y, w, &p.instructions, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let copy = self.reg(Act::CopyCode);
        let cancel = self.reg(Act::Do(DevAction::CancelPairing));
        y = ink.buttons(c, 0.0, y, w, &[("Copy code".to_string(), copy, true), ("Cancel code".to_string(), cancel, false)]);
        y = ink.section(c, 0.0, y, w, "What it may do");
        let boxes = [("OS DEV", self.presets.os_dev, 0u8), ("APP DEV", self.presets.app_dev, 1), ("custom approval", self.presets.custom, 2)];
        for (label, on, which) in boxes {
            let id = self.reg(Act::Preset(which));
            let r = Rect::new(0.0, y, w, m.min_target());
            widgets::check(c, th, m, r, label, id, on);
            y += r.h + m.gap(Space::Xxs);
        }
        let os_note = crate::ports::os_dev_pair_note();
        let note: &str = if self.presets.os_dev { &os_note } else { "Boxes tick the list below. Danger stays off." };
        y = ink.para(c, 0.0, y, w, note, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if self.presets.os_dev {
            // D-OSDEV-TRUST-FOREVER-1211: how long the full trust lasts; forever is preselected
            let id = self.reg(Act::TrustedBox);
            let r = Rect::new(0.0, y, w, m.min_target());
            widgets::check(c, th, m, r, crate::ports::TRUSTED_BOX_LABEL, id, self.trusted);
            y += r.h + m.gap(Space::Xxs);
            if self.trusted {
                y = ink.section(c, 0.0, y, w, "Full trust lasts");
                for (i, l) in crate::ports::LIFETIMES.iter().enumerate() {
                    let id = self.reg(Act::Lifetime(i as u8));
                    let r = Rect::new(0.0, y, w, m.min_target());
                    widgets::check(c, th, m, r, crate::ports::lifetime_words(l), id, self.lifetime == *l);
                    y += r.h + m.gap(Space::Xxs);
                }
            }
        }
        let held = p.scopes.clone();
        self.scope_checks(c, ink, y, w, &|id: &str| held.iter().any(|x| x == id), &|scope, on| DevAction::SetPairingScope { scope, on })
    }

    fn draw_log(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32) -> f32 {
        let mut y = ink.section(c, 0.0, y, w, "Activity log (newest first)");
        if self.snap.activity.is_empty() {
            y = ink.para(c, 0.0, y, w, "Nothing yet.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (ok, l) in self.snap.activity.clone() {
            y = ink.line(c, 0.0, y, w, &l, if ok { Tone::Text } else { Tone::Bad }, TextStyle::Mono);
        }
        y
    }

    fn draw_update(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32) -> f32 {
        let ci = CInk { th: ink.th, m: ink.m };
        // the update rows of the old summary (F-SDK-7503): a fact the core did not serve is marked and offers Retry
        let mut rs: Vec<SRow> = Vec::new();
        for l in self.glance_lines().into_iter().skip(1) {
            let (k, v) = l.split_once(": ").map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((l.clone(), String::new()));
            let r = SRow::new(&k, "", CControl::Value(v.clone()), 0);
            rs.push(if v == NOT_SERVED { r.tone(CTone::Bad) } else { r.tone(CTone::Text) });
        }
        if !Self::glance_complete(&self.glance) {
            let id = self.reg(Act::Retry);
            rs.push(SRow::new("Retry", "Read again.", CControl::Chevron, id));
        }
        rows::draw(ci, c, 0.0, y, w, &Group::new("Update", rs))
    }

    fn draw_config(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32) -> f32 {
        let ci = CInk { th: ink.th, m: ink.m };
        let s = self.snap.clone();
        let mut y = y;
        let mut rs: Vec<SRow> = Vec::new();
        rs.push(SRow::new("Status", &format!("Port {} (secure).", s.port), CControl::Value(if s.on { s.status_text.clone() } else { "off: nothing listens".into() }), 0).tone(if s.on { CTone::Warn } else { CTone::Good }));
        let id = self.reg(Act::CycleHours);
        rs.push(SRow::new("Switch off automatically", "Applies at the next switch-on.", CControl::Choice(hours_text(HOURS[self.hours])), id));
        if s.on {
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
        if s.on {
            let mut rs: Vec<SRow> = Vec::new();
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
            if !s.sessions.is_empty() {
                let rs: Vec<SRow> = s.sessions.iter().take(8).map(|l| SRow::new(l, "", CControl::Value(String::new()), 0)).collect();
                y = rows::draw(ci, c, 0.0, y, w, &Group::new("Open sessions", rs));
            }
        }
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
        if s.dev_image {
            let id = self.reg(Act::Do(DevAction::SetSecretClass(!s.secret_class)));
            rs.push(SRow::new(crate::ports::SECRET_CLASS_LABEL, "Off by default. On: a full-trust computer answers the cards of the vault, secrets, passwords, accounts, licences, disks, namespace delete and update keys; every answer is audited with the action name. The trust switches stay yours.", CControl::Switch(s.secret_class), id).tone(if s.secret_class { CTone::Bad } else { CTone::Muted }));
        }
        let pin = if s.relay_pin.is_empty() { "none".to_string() } else { s.relay_pin.clone() };
        let id = self.reg(Act::PinForm);
        rs.push(SRow::new("Relay certificate fingerprint", "The relay is used only with this certificate.", CControl::Choice(pin), id));
        rows::draw(ci, c, 0.0, y, w, &Group::new("Switches (all off by default)", rs))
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
        Some(format!("Developer mode is {}; {} computer(s) paired{}", if s.on { "on" } else { "off" }, s.computers.len(), if s.dev_image { format!("; {}", crate::ports::DEV_IMAGE_NOTE) } else { String::new() }))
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
            ToolSpec::new("devmode_pairing_offer", "Show a pairing code for a new computer with the permissions chosen before it pairs: os_dev, app_dev, custom_approval (all optional true or false). os_dev grants every permission, the dangerous ones too (shell, power, update, system files, forwarding, password input, cluster changes, work), for the person's own test machines; app_dev never grants the dangerous ones; custom approval grants only install, and the person picks the rest on the computer's page. The code is shown on the screen, never said. The person approves a card first.", r#"{"type":"object","properties":{"os_dev":{"type":"boolean"},"app_dev":{"type":"boolean"},"custom_approval":{"type":"boolean"},"trusted":{"type":"boolean","description":"with os_dev: the Trusted dev computer box (default true); false still gives every scope and ssh but every approval keeps asking"},"lifetime":{"type":"string","enum":["session","4h","forever"],"description":"with os_dev: how long its full trust lasts: session (until developer mode is off or sign-out), 4h, or forever (the default: survives sign-out, restart and the automatic switch-off until a person revokes it)"}}}"#, true),
            ToolSpec::new("devmode_api_scopes", "List what each paired computer may call in the web service (api:* scopes), and the families that exist.", none, false),
            ToolSpec::new("devmode_api_scope_set", "Grant or take back one web-service scope for a paired computer. The person approves a card first.", scope, true),
            ToolSpec::new("core_contract_status", "Say whether the typed core contract channel of developer mode is on, which contract scopes can be granted and which each paired computer holds.", none, false),
            ToolSpec::new("core_contract_switch", "Turn the typed core contract channel of developer mode on or off. The person approves a card first.", on, true),
            ToolSpec::new("core_contract_scope_set", "Grant or take back one core contract scope for a paired computer. The person approves a card first.", scope, true),
            ToolSpec::new("relay_status", "Say whether connections to this machine through an owner-run relay are allowed and which paired computers were approved for it.", none, false),
            ToolSpec::new("relay_switch", "Allow or stop connections to this machine through the relay (off by default). The person approves a card first.", r#"{"type":"object","properties":{"on":{"type":"boolean"},"address":{"type":"string"},"certificate_fingerprint":{"type":"string"}},"required":["on"]}"#, true),
            ToolSpec::new("ui_socket_status", "Say whether the core serves the typed contract to a UI program on this machine over a unix socket, with which scopes and account.", none, false),
            ToolSpec::new("ui_socket_set", "Switch the UI socket on or off and set the scopes and account of the UI program that connects to it. The person approves a card first.", on, true),
            ToolSpec::new("devmode_secret_class_status", "Say whether the dev-image switch 'no cards for secret-class actions' is on. It exists on developer images only; a release image says so. Changes nothing.", none, false),
            ToolSpec::new("devmode_secret_class_set", "Ask to switch the dev-image 'no cards for secret-class actions' switch (developer images only, off by default). The person approves the card on the device (a trusted computer can never answer it).", on, true),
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
            "devmode_pairing_offer" => {
                let a = Args::parse(args_json)?;
                let lifetime = a.str("lifetime").unwrap_or("forever").to_string();
                if !crate::ports::LIFETIMES.contains(&lifetime.as_str()) {
                    return Err("lifetime is session, 4h or forever".into());
                }
                self.lifetime = lifetime;
                self.trusted = a.bool("trusted").unwrap_or(true);
                self.presets = Presets { os_dev: a.bool("os_dev").unwrap_or(self.snap.dev_image), app_dev: a.bool("app_dev").unwrap_or(false), custom: a.bool("custom_approval").unwrap_or(false) };
                self.status = None;
                let scopes = self.preset_scopes();
                self.run(if self.snap.pairing.is_some() { DevAction::SetPairingScopes { scopes } } else { DevAction::StartPairingWith { scopes } });
                self.sync_os_dev();
                let said = outcome(self)?;
                let life = if self.presets.os_dev && self.trusted { format!(" Its full trust lasts {} ({}).", crate::ports::lifetime_words(&self.lifetime), self.lifetime) } else if self.presets.os_dev { " It is not a Trusted dev computer: every approval still asks.".to_string() } else { String::new() };
                Ok(format!("{said} It will get: {}.{life} The code is on the screen.", self.snap.pairing.as_ref().map(|p| p.scopes.join(", ")).unwrap_or_default()))
            }
            "devmode_secret_class_status" => Ok(if snap.dev_image { format!("The dev image's 'no cards for secret-class actions' switch is {}. Default off; the trust switches themselves always ask a person.", onoff(snap.secret_class)) } else { "This is a release image: there is no secret-class switch and every such card asks a person.".to_string() }),
            "devmode_secret_class_set" => {
                if !snap.dev_image {
                    return Err("This is a release image: there is no secret-class switch.".into());
                }
                switch(self, snap.secret_class, DevAction::SetSecretClass, "The secret-class switch is")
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
                if self.flags.owns(a) {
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
        if std::mem::take(&mut self.to_top) {
            sc.to_top();
        }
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
