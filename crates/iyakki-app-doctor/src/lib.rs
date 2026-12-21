//! DOCTOR as an SDK app (migration of the native tiles to the UI SDK, owner decision 2026-11-26): what is wrong with this computer, in plain words,
//! each finding with ONE fix button, and the redacted support bundle. As `UiApp` over a [`DoctorPort`]; it does what the DOCTOR tile
//! (`iyakki-tile-doctor`) does for the Findings tab and the Share diagnostics preview.
//!
//! * The cheap facts are read when the app opens and when the person checks again; the slow ones (a connection to each local model server, the audit
//!   log) are started on the port and asked for on every tick, so the screen never waits: the list is drawn at once and gains those findings when the
//!   port answers.
//! * A fix button asks the shell to open the Settings page where the person does the thing (`take_request`), or (administrators) pushes developer
//!   mode's switch-off time four hours on. It never accepts a permission popup, a licence or a vault password and never restarts anything.
//! * Share diagnostics shows the exact text of the bundle (redacted) in a dialog and saves THAT text in the person's home folder or on a USB stick
//!   opened by DISKS. Nothing is sent anywhere.
//!
//! The "Manual tests" tab (the checklists a person goes through, with their answers kept as evidence, export and import; F-SDK-905) is `manual_tab.rs` over the
//! [`iyakki_ui_sdk::manual::ManualPort`] that `DoctorPort::manual` hands out.
//!
//! The app reads no clock, no fact, no folder: the machine, the bundle, the audit log and the clipboard are the port's. The same source runs in the
//! shell (as the person's choice, `iyakki-apps` `sdk_apps.rs`) and in the browser preview. Every colour is the Look's, every size the skin's.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards;
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::doctor::{severity_word, summary, worst, Dest, DoctorPort, Finding, FixAction, MemDoctor, Severity, CHECKED};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent, DialogSize};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod chat_tools;
mod manual_tab;
pub use chat_tools::tool_specs;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "doctor";

/// The colour of the tile: the Look's error colour (the older tile's red), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.err
}

/// One line of key help for the header (the older tile's words, without the manual tab).
pub const HINT: &str = "↑↓ choose · Enter fix · r check again · s share diagnostics · Esc back";
/// The hint while the Manual tests tab is open.
pub const HINT_MANUAL: &str = "n p next and earlier scenario · 1 Pass 2 Fail 3 Cannot test 4 Skip · Enter next step · t note · f this computer only · o open only · e export · i import · Esc back";
/// The hint while the share dialog is open.
pub const HINT_SHARE: &str = "s save in my home folder · 1-5 save in a place · ↑↓ scroll · c copy the path · Esc close";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 7] = [
    "DOCTOR looks at this computer and lists what is wrong in plain words. It only reads; it never changes anything by itself.",
    "Up / Down · choose a finding      Enter · its fix button      r · check again",
    "A fix button opens the page where you do the thing (the firewall, the vault, Sound, Time, the dev cluster). It never accepts a permission popup, a licence or your vault password for you, and it never restarts anything.",
    "Administrators also see the technical detail (addresses, ports, log lines) under each finding.",
    "m · Manual tests: checklists a person goes through (sound by ear, touch, Bluetooth, camera ...). Left: the scenarios by area with their state; right: the steps with the expected result. n / p next and earlier scenario, 1 Pass, 2 Fail, 3 Cannot test, 4 Skip, Enter next step, t a note, f only this computer, o only what needs a person, k which computer this is, e export all answers as one file, i merge the files of other machines. Each Pass, Fail or Cannot test keeps a small evidence file in your home folder; Skip writes nothing.",
    "s · Share diagnostics: builds a support bundle with secrets, page addresses, cookies and passwords removed and shows you exactly what would be saved. Save it in your home folder or on a USB stick (the drives DISKS opened) and send it yourself. Nothing is uploaded.",
    "In the share dialog: s or Enter saves in the first place, 1 to 5 pick the place, c copies the saved file's path, Esc closes.",
];

/// What the Manual tests button says when the host gave the app no checklists port (the usual screen has the tab).
pub const MANUAL_LATER: &str = "The manual tests are in the usual DOCTOR screen for now (Settings, Appearance, switch DOCTOR to the usual screen).";

// ---- action numbers (a hit region's action)
const A_RECHECK: u32 = 1;
const A_SHARE: u32 = 2;
const A_MANUAL: u32 = 3;
const A_DISMISS: u32 = 4;
const A_SCROLL: u32 = 10;
/// A finding's card is `A_ROW + i`, its fix button `A_FIX + i`.
const A_ROW: u32 = 100;
const A_FIX: u32 = 1000;
/// The share dialog owns the numbers from here (`Dialog::actions`), the place chooser from its own base.
const A_DLG: u32 = 2000;
const A_PICK: u32 = 3000;

// ---- named proportions
/// A line of text is this many text heights high is `Metrics::leading`; a card is cut to this many sentence lines.
const SENTENCE_ROWS: usize = 3;
/// Below this many text sizes of width the fix button goes under the sentence instead of beside it.
const STACK_BELOW_EM: f32 = 40.0;
/// The share of a card's width the fix button may take beside the sentence.
const BUTTON_SHARE: f32 = 0.45;
/// The finding's dot, in gaps.
const DOT_GAPS: f32 = 1.0;
const BOTH_SIDES: f32 = 2.0;
/// The most places a bundle can be saved (the home folder and four sticks), keys 1 to 5.
const MAX_DESTS: usize = 5;
/// The hours a fix of developer mode pushes its switch-off time on.
const DEVMODE_HOURS: u32 = 4;

/// What the share dialog is about.
struct Share {
    /// The exact bytes that get saved.
    text: String,
    lines: Vec<String>,
    dests: Vec<Dest>,
    /// Where it was saved, once it was.
    saved: Option<String>,
    /// Why the last save failed.
    error: Option<String>,
    /// The "another place" chooser is open.
    choosing: bool,
}

pub struct DoctorApp {
    port: Box<dyn DoctorPort>,
    admin: bool,
    found: Vec<Finding>,
    sel: usize,
    scroll: ScrollArea,
    /// Where each card was drawn last frame (top, height) in content coordinates, so a key can keep the chosen one in view.
    tops: Vec<(f32, f32)>,
    /// The answer to the last action: (text, ok).
    status: Option<(String, bool)>,
    /// The slow reads are still going.
    checking: bool,
    request: Option<(String, String)>,
    share: Option<Share>,
    dlg: Option<Dialog>,
    dlg_for: String,
    pick: Option<Dialog>,
    /// The Manual tests tab, once it was opened.
    manual: Option<manual_tab::ManualTab>,
    manual_shown: bool,
    /// Checks made since the app opened (tests).
    rounds: u32,
    ticks: u32,
    /// F-SDK-8906: did the last heartbeat change anything on screen? Only a check that was still going can (its dots move, its answer arrives); a finished one cannot.
    tick_changed: bool,
}

impl DoctorApp {
    /// The app over a port; the machine is read once now and the slow reads are started.
    pub fn new(port: Box<dyn DoctorPort>) -> DoctorApp {
        let mut a = DoctorApp { port, admin: false, found: Vec::new(), sel: 0, scroll: ScrollArea::new(A_SCROLL), tops: Vec::new(), status: None, checking: false, request: None, share: None, dlg: None, dlg_for: String::new(), pick: None, manual: None, manual_shown: false, rounds: 0, ticks: 0, tick_changed: true };
        a.admin = a.port.admin();
        a.check();
        a
    }

    /// An app over a healthy in-memory machine: what a host shows before it has the core.
    pub fn empty() -> DoctorApp {
        DoctorApp::new(Box::new(MemDoctor::healthy()))
    }

    // ---- what a test reads
    pub fn findings(&self) -> &[Finding] {
        &self.found
    }
    pub fn chosen(&self) -> usize {
        self.sel
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn is_checking(&self) -> bool {
        self.checking
    }
    pub fn rounds(&self) -> u32 {
        self.rounds
    }
    pub fn share_open(&self) -> bool {
        self.share.is_some()
    }
    pub fn saved_path(&self) -> Option<&str> {
        self.share.as_ref().and_then(|s| s.saved.as_deref())
    }
    pub fn is_admin(&self) -> bool {
        self.admin
    }

    /// Read the machine again: the cheap facts now, the slow ones started on the port.
    pub fn check(&mut self) {
        self.rounds += 1;
        let found = self.port.gather();
        self.rediagnose(found);
        self.port.slow_start();
        self.checking = true;
    }

    fn rediagnose(&mut self, found: Vec<Finding>) {
        let keep = self.found.get(self.sel).map(|f| f.id);
        self.found = found;
        self.sel = keep.and_then(|id| self.found.iter().position(|f| f.id == id)).unwrap_or(0).min(self.found.len().saturating_sub(1));
    }

    fn poll_slow(&mut self) {
        if !self.checking {
            return;
        }
        if let Some(all) = self.port.slow_answer() {
            self.checking = false;
            self.rediagnose(all);
        }
    }

    fn say(&mut self, text: &str, good: bool) {
        self.status = Some((text.to_string(), good));
    }

    // ---- fixes

    /// The fix of finding `i`: nothing happens for a finding without one.
    pub fn do_fix(&mut self, i: usize) {
        let Some(f) = self.found.get(i).cloned() else { return };
        let Some(fix) = f.fix else { return };
        self.port.audit("doctor.fix", f.id);
        match fix.action {
            FixAction::Settings(item) => self.request = Some(("settings".into(), item.into())),
            // the Store's Setup page at the item: the person reads the licence there and presses Install (nothing is installed from here)
            FixAction::Store(item) => self.request = Some(("store".into(), item.into())),
            FixAction::ExtendDeveloperMode => {
                if !self.admin {
                    // not allowed to change it: the page says who can
                    self.request = Some(("settings".into(), "tab:developer".into()));
                    return;
                }
                match self.port.extend_devmode(DEVMODE_HOURS) {
                    Ok(sentence) => {
                        self.port.audit("devmode.extend", "4 h (from DOCTOR)");
                        self.say(&sentence, true);
                        self.check();
                    }
                    Err(e) => self.say(&e, false),
                }
            }
        }
    }

    // ---- share diagnostics

    /// Build the bundle and show exactly what would be saved.
    pub fn open_share(&mut self) {
        let text = self.port.build_share();
        let lines = text.lines().map(str::to_string).collect();
        let dests = self.port.share_dests();
        self.share = Some(Share { text, lines, dests, saved: None, error: None, choosing: false });
        self.port.audit("doctor.share.preview", "");
        self.status = None;
        self.dlg_for.clear();
    }

    /// Save in place `i` of the open dialog (once).
    pub fn save_to(&mut self, i: usize) {
        let Some(s) = self.share.as_mut() else { return };
        if s.saved.is_some() {
            return;
        }
        let Some(d) = s.dests.get(i).cloned() else { return };
        s.choosing = false;
        match self.port.save_share(i) {
            Ok(path) => {
                let n = s.text.len();
                s.saved = Some(path.clone());
                s.error = None;
                self.port.audit("doctor.share.saved", &format!("{n} bytes to {}", d.label));
                self.say(&format!("Saved on {}: {path}", d.label), true);
            }
            Err(e) => {
                s.error = Some(e.clone());
                self.say(&e, false);
            }
        }
    }

    fn copy_saved_path(&mut self) {
        let Some(path) = self.share.as_ref().and_then(|s| s.saved.clone()) else { return };
        self.port.copy(&path);
        self.say("The file's path is copied.", true);
    }

    /// Open the share dialog when another app asks for it by item name: `open_item("share")`.
    pub fn open_item_named(&mut self, item: &str) {
        match item {
            "share" => self.open_share(),
            "manual" => self.open_manual(),
            _ => {}
        }
    }

    /// Show the Manual tests tab (its checklists are read the first time).
    pub fn open_manual(&mut self) {
        if self.manual.is_none() {
            match manual_tab::ManualTab::open(self.port.as_mut()) {
                Ok(t) => self.manual = Some(t),
                Err(e) => {
                    self.say(&e, false);
                    return;
                }
            }
        }
        self.status = None;
        self.manual_shown = true;
    }

    /// Read the checklists (the tab stays hidden): what a chat tool needs.
    pub(crate) fn ensure_manual(&mut self) -> Result<(), String> {
        if self.manual.is_none() {
            self.manual = Some(manual_tab::ManualTab::open(self.port.as_mut())?);
        }
        Ok(())
    }

    pub fn manual_open(&self) -> bool {
        self.manual_shown
    }

    pub(crate) fn manual_tab_mut(&mut self) -> Option<(&mut manual_tab::ManualTab, &mut dyn DoctorPort)> {
        let t = self.manual.as_mut()?;
        Some((t, self.port.as_mut()))
    }

    fn manual_event(&mut self, ev: &UiEvent, hover: Option<(f32, f32)>) -> Flow {
        let Some(t) = self.manual.as_mut() else {
            self.manual_shown = false;
            return Flow::Stay;
        };
        if t.event(ev, self.port.as_mut(), hover) == manual_tab::Out::Leave {
            self.manual_shown = false;
        }
        Flow::Stay
    }

    /// The dialog of the share preview (made again only when what it shows changes).
    fn sync_dialog(&mut self) {
        let Some(s) = &self.share else {
            self.dlg = None;
            self.pick = None;
            self.dlg_for.clear();
            return;
        };
        let key = format!("{:?}|{:?}|{}", s.saved, s.error, s.dests.len());
        if key != self.dlg_for {
            self.dlg_for = key;
            let mut buttons = vec![FooterButton::new("Close", "close", FooterRole::Secondary).with_key_hint("Esc")];
            if s.saved.is_some() {
                buttons.push(FooterButton::new("Copy the file's path", "copy", FooterRole::Primary).with_key_hint("c"));
            } else {
                if s.dests.len() > 1 {
                    buttons.push(FooterButton::new("Another place", "other", FooterRole::Secondary));
                }
                let first = s.dests.first().map_or("my home folder", |d| d.label.as_str());
                buttons.push(FooterButton::new(&format!("Save in {first}"), "save0", FooterRole::Primary).with_key_hint("s"));
            }
            let sub = match (&s.saved, &s.error) {
                (Some(p), _) => format!("Saved: {p}"),
                (None, Some(e)) => e.clone(),
                _ => "Exactly what will be saved. Nothing is sent anywhere.".to_string(),
            };
            let lines: Vec<&str> = s.lines.iter().map(String::as_str).collect();
            self.dlg = Some(Dialog::with_footer(A_DLG, "Share diagnostics", Footer::Custom(buttons)).subtitle(&sub).list(&lines).size(DialogSize::Large));
        }
        let choosing = s.choosing;
        if choosing && self.pick.is_none() {
            let labels: Vec<String> = s.dests.iter().take(MAX_DESTS).map(|d| d.label.clone()).collect();
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            self.pick = Some(Dialog::choose(A_PICK, "Save in", &refs));
        }
        if !choosing {
            self.pick = None;
        }
    }

    /// One event while the share dialog is open.
    fn share_event(&mut self, ev: &UiEvent) -> Flow {
        self.sync_dialog();
        // the letters of the old preview
        if let UiEvent::Key(UiKey::Char(c)) = ev {
            let choosing = self.share.as_ref().is_some_and(|s| s.choosing);
            match *c {
                'c' if !choosing => {
                    self.copy_saved_path();
                    return Flow::Stay;
                }
                's' if !choosing => {
                    self.save_to(0);
                    return Flow::Stay;
                }
                d if d.is_ascii_digit() && d != '0' => {
                    self.save_to(d as usize - '1' as usize);
                    return Flow::Stay;
                }
                _ => {}
            }
        }
        // the place chooser is on top of the dialog
        if self.pick.is_some() {
            let r = match (ev, self.pick.as_mut()) {
                (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
                (UiEvent::Key(k), Some(d)) => d.key(*k),
                (UiEvent::Wheel(n), Some(d)) => {
                    d.wheel(*n);
                    DialogEvent::None
                }
                _ => DialogEvent::None,
            };
            match r {
                DialogEvent::Answer(id) => {
                    if let Some(n) = Dialog::choice_of(&id) {
                        self.save_to(n);
                    }
                }
                DialogEvent::Cancel => {
                    if let Some(s) = self.share.as_mut() {
                        s.choosing = false;
                    }
                }
                _ => {}
            }
            self.sync_dialog();
            return Flow::Stay;
        }
        let r = match (ev, self.dlg.as_mut()) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Wheel(n), Some(d)) => {
                d.wheel(*n);
                DialogEvent::None
            }
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            (UiEvent::Gesture(g), Some(d)) => {
                d.gesture(g);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) => match id.as_str() {
                "close" => self.share = None,
                "save0" => self.save_to(0),
                "other" => {
                    if let Some(s) = self.share.as_mut() {
                        s.choosing = true;
                    }
                }
                "copy" => self.copy_saved_path(),
                _ => {}
            },
            DialogEvent::Cancel => self.share = None,
            _ => {}
        }
        self.sync_dialog();
        Flow::Stay
    }

    // ---- keys and actions of the findings

    fn choose(&mut self, i: usize) {
        self.sel = i.min(self.found.len().saturating_sub(1));
        if let Some(&(top, h)) = self.tops.get(self.sel) {
            self.scroll.ensure_visible(top, h);
        }
    }

    fn findings_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('r')) | UiEvent::Action(A_RECHECK) => {
                self.status = None;
                self.check();
            }
            UiEvent::Key(UiKey::Char('s')) | UiEvent::Action(A_SHARE) => self.open_share(),
            UiEvent::Key(UiKey::Char('m')) | UiEvent::Action(A_MANUAL) => self.open_manual(),
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(a) if (A_FIX..A_FIX + 900).contains(a) => {
                let i = (*a - A_FIX) as usize;
                self.choose(i);
                self.do_fix(i);
            }
            UiEvent::Action(a) if (A_ROW..A_ROW + 900).contains(a) => self.choose((*a - A_ROW) as usize),
            UiEvent::Key(UiKey::Up) => self.choose(self.sel.saturating_sub(1)),
            UiEvent::Key(UiKey::Down) => self.choose(self.sel + 1),
            UiEvent::Key(UiKey::Enter) => self.do_fix(self.sel),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }
}

fn sev_color(th: &Theme, s: Severity) -> [u8; 4] {
    match s {
        Severity::Problem => th.err,
        Severity::Warning => th.amber,
        Severity::Note => th.cyan,
    }
}

/// What a finding's card is made of at a width: its sentence rows, its detail and where the button goes.
struct CardPlan {
    lines: Vec<String>,
    detail: String,
    stacked: bool,
    btn_w: f32,
    h: f32,
}

impl DoctorApp {
    fn plan(&self, c: &mut dyn Canvas, m: &Metrics, f: &Finding, w: f32) -> CardPlan {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        let stacked = w < m.em(STACK_BELOW_EM);
        let btn_w = f.fix.as_ref().map_or(0.0, |x| widgets::button_width(c, m, x.label).min(w * BUTTON_SHARE));
        let text_w = (w - BOTH_SIDES * pad - m.gap(Space::Xl) - if stacked { 0.0 } else { btn_w + pad }).max(m.em(1.0));
        let mut lines = wrap(c, body, TextStyle::Regular, &f.text, text_w);
        if lines.len() > SENTENCE_ROWS {
            lines.truncate(SENTENCE_ROWS);
            if let Some(last) = lines.last_mut() {
                *last = fit(c, body, &format!("{last}…"), TextStyle::Regular, text_w);
            }
        }
        let detail = if self.admin { f.detail.clone() } else { String::new() };
        let mut h = BOTH_SIDES * pad + m.leading(small) + lines.len() as f32 * m.leading(body) + if detail.is_empty() { 0.0 } else { m.leading(small) };
        if f.fix.is_some() {
            h = if stacked { h + m.control_h() + pad } else { h.max(m.control_h() + BOTH_SIDES * pad) };
        }
        CardPlan { lines, detail, stacked, btn_w, h: h.max(m.min_target()) }
    }

    /// One card. Returns its height.
    #[allow(clippy::too_many_arguments)]
    fn draw_card(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, i: usize, f: &Finding, p: &CardPlan, at: (f32, f32), w: f32, window: (f32, f32)) {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        let r = Rect::new(at.0, at.1, w, p.h);
        let on = i == self.sel;
        widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Md, false);
        if on {
            c.outline(r, m.radius(Radius::Md), m.tokens.focus_width(), th.accent);
        }
        // a control is only there where the window shows enough of it to press (a card or button mostly out of the window is reached by scrolling)
        let shown = |r: Rect| {
            let (top, bottom) = (r.y.max(window.0), r.bottom().min(window.1));
            (bottom - top >= m.min_target().min(r.h)).then(|| Rect::new(r.x, top, r.w, bottom - top))
        };
        if let Some(v) = shown(r) {
            c.hit(v, Hit::new(A_ROW + i as u32, f.text.clone(), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(severity_word(f.severity)));
        }
        let col = sev_color(th, f.severity);
        let dot = m.gap(Space::Md) * DOT_GAPS;
        let tx = r.x + pad + dot + m.gap(Space::Md);
        let mut y = r.y + pad;
        c.rrect(Rect::new(r.x + pad, y + (m.leading(small) - dot) / 2.0, dot, dot), dot / 2.0, col);
        c.text(tx, y, small, col, severity_word(f.severity), TextStyle::Bold);
        y += m.leading(small);
        for l in &p.lines {
            c.text(tx, y, body, th.text, l, TextStyle::Regular);
            y += m.leading(body);
        }
        if !p.detail.is_empty() {
            let avail = (r.right() - pad - tx - if p.stacked { 0.0 } else { p.btn_w + pad }).max(0.0);
            let t = fit(c, small, &p.detail, TextStyle::Mono, avail);
            c.text(tx, y, small, th.dim, &t, TextStyle::Mono);
            y += m.leading(small);
        }
        if let Some(fix) = &f.fix {
            let bh = m.control_h();
            let (bx, by) = if p.stacked { (tx, y + m.gap(Space::Xs)) } else { (r.right() - pad - p.btn_w, r.y + (r.h - bh) / 2.0) };
            let bw = if p.stacked { widgets::button_width(c, m, fix.label).min(r.right() - pad - tx) } else { p.btn_w };
            let b = Rect::new(bx, by, bw, bh);
            widgets::button_with(c, th, m, b, &ButtonSpec { hit: false, ..ButtonSpec::new(fix.label, A_FIX + i as u32, false) });
            if let Some(v) = shown(b) {
                c.hit(v, Hit::new(A_FIX + i as u32, fix.label, Role::Button));
            }
        }
    }

    fn draw_findings(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let gap = m.gap(Space::Md);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let mut tops = Vec::new();
        scroll.draw(c, th, m, area, &mut |cc, view| {
            let mut y = 0.0;
            for (i, f) in self.found.iter().enumerate() {
                let plan = self.plan(cc, m, f, view.w);
                tops.push((y, plan.h));
                if y + plan.h >= view.top && y <= view.top + view.h {
                    self.draw_card(cc, th, m, i, f, &plan, (0.0, y), view.w, (view.top, view.top + view.h));
                }
                y += plan.h + gap;
            }
            y
        });
        self.scroll = scroll;
        self.tops = tops;
    }
}

impl UiApp for DoctorApp {
    /// F-SDK-9967: a finger drags the findings, the sessions and the lesson page, and the bundle text in its dialog (the shell gives it the finger's drags).
    fn wants_touch(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        DoctorApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Doctor".into()
    }

    fn hint(&self) -> String {
        if self.share.is_some() {
            HINT_SHARE.into()
        } else if self.manual_shown {
            HINT_MANUAL.into()
        } else {
            HINT.into()
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn open_item(&mut self, item: &str) {
        self.open_item_named(item);
    }

    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    fn wants_hover(&self) -> bool {
        self.manual_shown
    }

    /// F-SDK-8906: the first screen that tells the shell its beat changed nothing: an idle findings list (no check going, no share dialog, not the Manual tests tab, which
    /// keeps its own timers) is drawn at the slow net of one second. To remove: this method and the field `tick_changed`.
    fn changed_by_tick(&self) -> bool {
        self.tick_changed || self.manual_shown || self.share.is_some()
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of DOCTOR, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.ticks = self.ticks.wrapping_add(1);
        if matches!(ev, UiEvent::Tick) {
            let was_checking = self.checking;
            self.poll_slow();
            // a check that was going: the dots move or the answer arrived; with none going the beat changed nothing
            self.tick_changed = was_checking || self.checking;
            return Flow::Stay;
        }
        if self.share.is_some() {
            return self.share_event(ev);
        }
        if self.manual_shown {
            return self.manual_event(ev, cx.hover.at);
        }
        self.findings_event(ev)
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        self.poll_slow();
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = gap;

        if self.manual_shown {
            let heading = m.size(TypeRole::Large);
            c.text(x, y, heading, th.text, "Manual tests", TextStyle::Bold);
            c.hit(Rect::new(x, y, width, m.leading(heading)), Hit::new(0, "Manual tests", Role::Text));
            y += m.leading(heading) + gap;
            let room = Rect::new(x, y, width, (h - y - g).max(0.0));
            if let Some(t) = self.manual.as_mut() {
                t.draw(c, &th, &m, room);
            }
            return;
        }

        // the summary
        let head = if self.found.is_empty() && self.checking { "Looking...".to_string() } else { summary(&self.found) };
        let col = match worst(&self.found) {
            Some(s) => sev_color(&th, s),
            None if self.checking => th.muted,
            None => th.ok,
        };
        let big = m.size(TypeRole::Large);
        let head = fit(c, big, &head, TextStyle::Bold, width);
        c.text(x, y, big, col, &head, TextStyle::Bold);
        c.hit(Rect::new(x, y, width, m.leading(big)), Hit::new(0, head.clone(), Role::Text));
        if self.checking && !self.found.is_empty() {
            let hw = c.measure(big, &head, TextStyle::Bold);
            let cap = m.size(TypeRole::Caption);
            let dots = ".".repeat(1 + (self.ticks / 10 % 3) as usize);
            let t = fit(c, cap, &format!("still checking{dots}"), TextStyle::Regular, (width - hw - gap).max(0.0));
            c.text(x + hw + gap, y + (m.leading(big) - cap).max(0.0), cap, th.dim, &t, TextStyle::Regular);
        }
        y += m.leading(big) + gap;

        // the buttons: Check again, Share diagnostics, Manual tests
        let specs = [
            ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Check again", A_RECHECK, false) },
            ButtonSpec { key_hint: Some("s"), ..ButtonSpec::new("Share diagnostics", A_SHARE, true) },
            ButtonSpec { key_hint: Some("m"), ..ButtonSpec::new("Manual tests", A_MANUAL, false) },
        ];
        let end = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + gap;

        // the answer to the last action
        if let Some((text, good)) = self.status.clone() {
            let cap = m.size(TypeRole::Small);
            let rows = wrap(c, cap, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(SENTENCE_ROWS) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        let room = Rect::new(x, y, width, (h - y - g).max(0.0));
        if self.found.is_empty() {
            self.tops.clear();
            if !self.checking {
                cards::empty_state(c, &th, &m, room, "Everything checked is fine.", CHECKED, None);
            }
        } else {
            self.draw_findings(c, &th, &m, room);
        }

        self.sync_dialog();
        let area = Rect::new(0.0, 0.0, w, h);
        if let Some(d) = &self.dlg {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, area);
        }
        if let Some(d) = &self.pick {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, area);
        }
    }
}

#[cfg(test)]
mod tests;
