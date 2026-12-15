//! The Wi-Fi picker popup (KI-5974, owner 2026-12-08: "the wifi scanner should be a popup where the user can pick it up"): one dialog over whatever screen
//! is open (the sign-in screen, Home, an app). Top line "Wi-Fi", the networks sorted by signal (strongest first), one row each: the name, a lock when it
//! is secured, "in use" for the joined one, four signal bars; a small Rescan button. Pressing a row joins it: an open network at once, a remembered one
//! without asking, a secured one after a masked password in the same popup (Join and Back). The password goes to the source only and is never logged or
//! kept: it is cleared when the call returns. A failure is one plain line from the core's own reason.
//!
//! Keys: Up and Down choose, Enter joins, `r` looks again, Esc closes (Esc in the password field goes back to the list). Touch and mouse work through the
//! hit regions (`TAB_*`). The model ([`WifiPick`]) is plain data and `key`, `tab`, `paste` and `tick` are plain methods, so every behaviour is tested over
//! [`MemWifiSource`]; [`RealWifiSource`] is the machine's own Wi-Fi manager and saved networks (the same code as Settings -> Network).

use std::cell::RefCell;

use iyakki_core_api::device_types::devctl::wifi as dw;

use crate::devpop::{Level, Snapshot};
use crate::fx::CYAN;
use crate::gfx::{Face, Gfx, Icon};
use crate::ui::{Event, Key, AMBER, DIM, MUTED, R, TEXT};

/// Hit ids: the rows (`TAB_ROW + index of the visible row`) and the buttons.
pub const TAB_ROW: usize = 0x4F00;
pub const TAB_RESCAN: usize = 0x4F20;
pub const TAB_JOIN: usize = 0x4F21;
pub const TAB_BACK: usize = 0x4F22;
pub const TAB_CLOSE: usize = 0x4F23;
pub const TAB_PANEL: usize = 0x4F24;
/// The "Join Wi-Fi" button of the sign-in screen.
pub const TAB_OPEN: usize = 0x4F25;
/// The eye in the password box (F-SDK-7533): shows or hides the typed password.
pub const TAB_EYE: usize = 0x4F26;
/// "Wi-Fi settings": closes the popup and opens Settings on the Network page.
pub const TAB_SETTINGS: usize = 0x4F27;
/// The "Forget" button of a saved network's row (`TAB_FORGET + index of the visible row`).
pub const TAB_FORGET: usize = 0x4F30;
/// Rows the popup shows at once (the rest scroll with the keys).
const MAX_ROWS: usize = 8;

/// Whether `id` is one of the popup's hit ids.
pub fn is_tab(id: usize) -> bool {
    // (the eye, 0x4F26, lies after TAB_OPEN: it was left out and the tap on it never reached the popup)
    (TAB_ROW..=TAB_SETTINGS).contains(&id) || (TAB_FORGET..TAB_FORGET + MAX_ROWS).contains(&id)
}

/// One network the scan saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Net {
    pub ssid: String,
    /// Signal, 0 to 4 bars.
    pub bars: u8,
    pub secured: bool,
    /// This is the network the computer is joined to.
    pub in_use: bool,
    /// The computer remembers it (a join needs no password).
    pub saved: bool,
    /// The security is one this popup can join (an enterprise network or WEP is joined through the assistant).
    pub joinable: bool,
}

/// What the popup asks of the machine. Slow work is started with one call and read back with a polled one.
pub trait WifiSource {
    /// `Err(why)` when there is no Wi-Fi adapter (one plain sentence).
    fn present(&self) -> Result<(), String>;
    fn start_scan(&self) -> Result<(), String>;
    fn take_scan(&self) -> Option<Result<Vec<Net>, String>>;
    /// Remember a network and use it; an empty passphrase is an open network or a remembered one. The passphrase is in memory until the call returns.
    fn join(&self, ssid: &str, passphrase: &str) -> Result<(), String>;
    /// The end of the last join, once: the name joined, or the core's reason.
    fn take_join(&self) -> Option<Result<String, String>>;
    /// Remove a saved network (the machine stops using it).
    fn forget(&self, ssid: &str) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    None,
    Close,
    Joined(String),
    /// A saved network was forgotten (for the audit line).
    Forgot(String),
    /// "Wi-Fi settings": close and open the Network page of Settings.
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Scanning,
    List,
    Password(String),
    Joining(String),
}

pub struct WifiPick {
    src: Box<dyn WifiSource>,
    pub stage: Stage,
    pub nets: Vec<Net>,
    pub sel: usize,
    /// The one plain line under the list (a failure, or why nothing happened).
    pub msg: Option<String>,
    scanning: bool,
    pass: String,
    scroll: usize,
    tick: u64,
    /// Whether the password box shows its text (the one toolkit eye: hides by itself after 30 seconds, on lock and when the box is left).
    eye: crate::eye::Eye,
    /// An administrator is signed in: Forget and Wi-Fi settings are offered (not on the sign-in screen).
    manage: bool,
}

impl WifiPick {
    /// Open the popup and start looking.
    pub fn open(src: Box<dyn WifiSource>) -> WifiPick {
        let mut p = WifiPick { src, stage: Stage::Scanning, nets: Vec::new(), sel: 0, msg: None, scanning: false, pass: String::new(), scroll: 0, tick: 0, eye: crate::eye::Eye::new(), manage: false };
        if let Err(why) = p.src.present() {
            p.stage = Stage::List;
            p.msg = Some(why);
            return p;
        }
        p.rescan(true);
        p
    }

    fn rescan(&mut self, first: bool) {
        if self.scanning {
            return;
        }
        match self.src.start_scan() {
            Ok(()) => {
                self.scanning = true;
                self.msg = None;
                if first {
                    self.stage = Stage::Scanning;
                }
            }
            Err(why) => {
                self.msg = Some(why);
                if first {
                    self.stage = Stage::List;
                }
            }
        }
    }

    /// The heartbeat: read the end of a scan or a join.
    pub fn tick(&mut self) -> Out {
        self.tick += 1;
        if self.scanning {
            if let Some(r) = self.src.take_scan() {
                self.scanning = false;
                match r {
                    Ok(mut v) => {
                        v.sort_by(|a, b| b.bars.cmp(&a.bars).then_with(|| a.ssid.cmp(&b.ssid)));
                        self.nets = v;
                        self.sel = self.sel.min(self.nets.len().saturating_sub(1));
                        self.scroll = self.scroll.min(self.sel);
                    }
                    Err(why) => self.msg = Some(why),
                }
                if self.stage == Stage::Scanning {
                    self.stage = Stage::List;
                }
            }
        }
        if let Stage::Joining(name) = self.stage.clone() {
            if let Some(r) = self.src.take_join() {
                match r {
                    Ok(joined) => return Out::Joined(if joined.is_empty() { name } else { joined }),
                    Err(why) => {
                        self.msg = Some(why);
                        let secured = self.nets.iter().any(|n| n.ssid == name && n.secured && !n.saved);
                        self.stage = if secured { Stage::Password(name) } else { Stage::List };
                    }
                }
            }
        }
        Out::None
    }

    /// Offer Forget and Wi-Fi settings (an administrator is signed in).
    pub fn set_manage(&mut self, on: bool) {
        self.manage = on;
    }

    pub fn is_stage_list(&self) -> bool {
        self.stage == Stage::List
    }

    fn forget_row(&mut self, k: usize) -> Out {
        let Some(n) = self.nets.get(k).cloned() else { return Out::None };
        if !self.manage || !n.saved || !matches!(self.stage, Stage::List) {
            return Out::None;
        }
        match self.src.forget(&n.ssid) {
            Ok(()) => {
                self.nets[k].saved = false;
                self.msg = None;
                Out::Forgot(n.ssid)
            }
            Err(why) => {
                self.msg = Some(why);
                Out::None
            }
        }
    }

    /// Is something moving (a spinner while looking or joining)? Only then does the heartbeat need a new frame.
    pub fn animating(&self) -> bool {
        self.scanning || matches!(self.stage, Stage::Scanning | Stage::Joining(_))
    }

    /// Does the password box show its text now (the eye is open)?
    pub fn eye_shown(&self) -> bool {
        matches!(self.stage, Stage::Password(_)) && self.eye.is_shown()
    }

    /// The typed password as dots (what the field shows).
    pub fn masked(&self) -> String {
        "\u{2022}".repeat(self.pass.chars().count())
    }

    /// The line shown instead of an empty list, once the look has ended.
    pub fn empty_text(&self) -> Option<&'static str> {
        (self.stage == Stage::List && !self.scanning && self.nets.is_empty() && self.msg.is_none()).then_some("No networks found")
    }

    fn pick(&mut self, i: usize) {
        let Some(n) = self.nets.get(i).cloned() else { return };
        self.sel = i;
        self.msg = None;
        if n.in_use {
            self.msg = Some(format!("Already joined to {}.", n.ssid));
        } else if !n.joinable {
            self.msg = Some(format!("{} needs details only the assistant can take: ask it to join {}.", n.ssid, n.ssid));
        } else if n.secured && !n.saved {
            self.pass.clear();
            self.stage = Stage::Password(n.ssid);
        } else {
            self.start_join(&n.ssid, "");
        }
    }

    fn start_join(&mut self, ssid: &str, pass: &str) {
        match self.src.join(ssid, pass) {
            Ok(()) => self.stage = Stage::Joining(ssid.to_string()),
            Err(why) => self.msg = Some(why),
        }
    }

    fn submit(&mut self) {
        let Stage::Password(name) = self.stage.clone() else { return };
        let len = self.pass.chars().count();
        if !(8..=63).contains(&len) {
            self.msg = Some("A Wi-Fi password has 8 to 63 characters.".into());
            return;
        }
        self.eye.hide();
        let pass = std::mem::take(&mut self.pass);
        self.msg = None;
        self.start_join(&name, &pass);
        // the typing is gone whatever the answer: a refused join asks again
        drop(pass);
    }

    fn back(&mut self) {
        self.eye.hide();
        self.pass.clear();
        self.msg = None;
        self.stage = Stage::List;
    }

    /// A key; Esc on the list closes the popup, in the password field it goes back, while joining it waits (the answer must be shown).
    pub fn key(&mut self, k: &Key) -> Out {
        match self.stage.clone() {
            Stage::Joining(_) => Out::None,
            Stage::Scanning => match k {
                Key::Esc => Out::Close,
                _ => Out::None,
            },
            Stage::Password(_) => {
                match k {
                    Key::Esc => self.back(),
                    Key::Ctrl(c) if c.eq_ignore_ascii_case(&crate::eye::SHORTCUT) => {
                        self.eye.toggle();
                    }
                    Key::Enter => self.submit(),
                    Key::Backspace => {
                        self.pass.pop();
                    }
                    Key::Char(c) if !c.is_control() && self.pass.chars().count() < 64 => self.pass.push(*c),
                    _ => {}
                }
                Out::None
            }
            Stage::List => match k {
                Key::Esc => Out::Close,
                Key::Up => {
                    self.sel = self.sel.saturating_sub(1);
                    Out::None
                }
                Key::Down => {
                    self.sel = (self.sel + 1).min(self.nets.len().saturating_sub(1));
                    Out::None
                }
                Key::Enter => {
                    self.pick(self.sel);
                    Out::None
                }
                Key::Char('r') | Key::Char('R') => {
                    self.rescan(false);
                    Out::None
                }
                _ => Out::None,
            },
        }
    }

    /// Pasted text goes into the password field only.
    pub fn paste(&mut self, t: &str) {
        if matches!(self.stage, Stage::Password(_)) {
            for c in t.chars().filter(|c| !c.is_control()) {
                if self.pass.chars().count() < 64 {
                    self.pass.push(c);
                }
            }
        }
    }

    /// A click or a tap on a region drawn by [`WifiPick::draw`].
    pub fn tab(&mut self, n: usize) -> Out {
        let joining = matches!(self.stage, Stage::Joining(_));
        match n {
            TAB_CLOSE if joining => Out::None,
            TAB_CLOSE => Out::Close,
            TAB_RESCAN if matches!(self.stage, Stage::List) => {
                self.rescan(false);
                Out::None
            }
            TAB_EYE if matches!(self.stage, Stage::Password(_)) => {
                self.eye.toggle();
                Out::None
            }
            TAB_SETTINGS if self.manage && matches!(self.stage, Stage::List) => Out::Settings,
            i if (TAB_FORGET..TAB_FORGET + MAX_ROWS).contains(&i) => self.forget_row(self.scroll + (i - TAB_FORGET)),
            TAB_JOIN => {
                self.submit();
                Out::None
            }
            TAB_BACK => {
                if matches!(self.stage, Stage::Password(_)) {
                    self.back();
                }
                Out::None
            }
            i if (TAB_ROW..TAB_ROW + MAX_ROWS).contains(&i) && matches!(self.stage, Stage::List) => {
                self.pick(self.scroll + (i - TAB_ROW));
                Out::None
            }
            _ => Out::None,
        }
    }

    /// Draw the popup over the screen: a scrim, one panel. Registers its own hit regions and clears the others.
    pub fn draw(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        g.clear_hits();
        g.rect(0.0, 0.0, w as f32, h as f32, [0, 0, 0, 200]);
        g.hit(R::new(0.0, 0.0, w as f32, h as f32), Event::Tab(TAB_CLOSE), "backdrop");
        let pw = (480.0 * s).min(w as f32 - 16.0);
        let row_h = 46.0 * s;
        let fit_rows = (((h as f32 - 8.0 - 150.0 * s) / row_h).floor().max(1.0)) as usize;
        let max_rows = match self.stage {
            Stage::List => self.nets.len().clamp(1, MAX_ROWS).min(fit_rows),
            _ => 2,
        };
        let ph = (150.0 * s + max_rows as f32 * row_h).min(h as f32 - 8.0);
        let p = R::new((w as f32 - pw) / 2.0, (h as f32 - ph) / 2.0, pw, ph);
        g.hit(p, Event::Tab(TAB_PANEL), "wifi");
        crate::fx::modal_panel(g, p, s, CYAN, false);
        let pad = 22.0 * s;
        g.text(p.x + pad, p.y + 14.0 * s, 19.0 * s, TEXT, "Wi-Fi", Face::Bold);
        let close = R::new(p.x + p.w - 44.0 * s, p.y + 8.0 * s, 34.0 * s, 34.0 * s);
        if !matches!(self.stage, Stage::Joining(_)) {
            crate::fx::chrome_button(g, close, s, g.hovered(close), CYAN);
            let cw = g.text_width(18.0 * s, "x", Face::Bold);
            g.text(close.x + (close.w - cw) / 2.0, close.y + 6.0 * s, 18.0 * s, MUTED, "x", Face::Bold);
            g.hit(close, Event::Tab(TAB_CLOSE), "close");
        }
        let top = p.y + 54.0 * s;
        let size = 15.0 * s;
        match self.stage.clone() {
            Stage::Scanning => {
                crate::fx::spinner(g, p.x + pad + 8.0 * s, top + 20.0 * s, 8.0 * s, self.tick, AMBER);
                g.text(p.x + pad + 28.0 * s, top + 12.0 * s, size, MUTED, "Looking for networks...", Face::Sans);
            }
            Stage::Joining(name) => {
                crate::fx::spinner(g, p.x + pad + 8.0 * s, top + 20.0 * s, 8.0 * s, self.tick, AMBER);
                let t = g.fit(size, &format!("Joining {name}..."), Face::Sans, p.w - 2.0 * pad - 28.0 * s);
                g.text(p.x + pad + 28.0 * s, top + 12.0 * s, size, MUTED, &t, Face::Sans);
            }
            Stage::Password(name) => {
                let t = g.fit(size, &format!("Password for {name}"), Face::Sans, p.w - 2.0 * pad);
                g.text(p.x + pad, top + 4.0 * s, size, MUTED, &t, Face::Sans);
                let f = R::new(p.x + pad, top + 34.0 * s, p.w - 2.0 * pad, 38.0 * s);
                g.rrect(f.x, f.y, f.w, f.h, 8.0 * s, crate::ui::FIELD);
                g.rrect_outline(f.x, f.y, f.w, f.h, 8.0 * s, 1.5, CYAN);
                let shown = self.eye.is_shown();
                let eb = crate::eye::button_rect(f, s, 4.0 * s);
                crate::eye::draw_icon(g, eb, shown, s, if g.hovered(eb) { TEXT } else { MUTED });
                let ename = if shown { crate::eye::HIDE_NAME } else { crate::eye::SHOW_NAME };
                g.hit(eb, Event::Tab(TAB_EYE), ename);
                let room = f.w - 24.0 * s - eb.w;
                let line = g.fit(size, &if shown { self.pass.clone() } else { self.masked() }, Face::Sans, room);
                let ty = f.y + (f.h - g.line_height(size, Face::Sans)) / 2.0;
                let dw_ = g.text(f.x + 12.0 * s, ty, size, TEXT, &line, Face::Sans);
                if shown && !line.is_empty() {
                    // (after the text, which it takes out of the dev-state list) a picture taken for somebody else draws dots where the password is shown
                    g.note_revealed(R::new(f.x + 12.0 * s, ty, room, g.line_height(size, Face::Sans)), line.chars().count(), size, Face::Sans, TEXT);
                }
                g.rect(f.x + 14.0 * s + dw_, f.y + 8.0 * s, 2.0 * s, f.h - 16.0 * s, CYAN);
                let by = p.y + p.h - 52.0 * s;
                let jw = g.button(p.x + p.w - pad - 90.0 * s, by, 14.0 * s, "Join", CYAN, Event::Tab(TAB_JOIN));
                let _ = jw;
                g.button(p.x + pad, by, 14.0 * s, "Back", MUTED, Event::Tab(TAB_BACK));
            }
            Stage::List => {
                if let Some(t) = self.empty_text() {
                    g.text(p.x + pad, top + 12.0 * s, size, MUTED, t, Face::Sans);
                }
                // keep the chosen row in view
                if self.sel < self.scroll {
                    self.scroll = self.sel;
                } else if self.sel >= self.scroll + max_rows {
                    self.scroll = self.sel + 1 - max_rows;
                }
                let last = (self.scroll + max_rows).min(self.nets.len());
                for (k, n) in self.nets.iter().enumerate().take(last).skip(self.scroll) {
                    let r = R::new(p.x + 10.0 * s, top + (k - self.scroll) as f32 * row_h, p.w - 20.0 * s, row_h - 4.0 * s);
                    let hot = g.hovered(r);
                    crate::fx::row_at(g, r.x, r.y, r.w, r.h, 10.0 * s, k == self.sel, hot || k == self.sel, CYAN);
                    let mut forget_hit = None;
                    let bars_w = 4.0 * 6.0 * s;
                    let mut right = r.x + r.w - 14.0 * s - bars_w;
                    if self.manage && n.saved {
                        let fw = g.text_width(12.0 * s, "Forget", Face::Bold) + 20.0 * s;
                        let fr = R::new(right - fw - 6.0 * s, r.y + (r.h - 26.0 * s) / 2.0, fw, 26.0 * s);
                        crate::fx::chrome_button(g, fr, s, g.hovered(fr), CYAN);
                        g.text(fr.x + 10.0 * s, fr.y + (fr.h - 12.0 * s) / 2.0 - s, 12.0 * s, MUTED, "Forget", Face::Bold);
                        forget_hit = Some((fr, TAB_FORGET + (k - self.scroll)));
                        right = fr.x - 8.0 * s;
                    }
                    for i in 0..4u8 {
                        let bh = (6.0 + 4.0 * f32::from(i)) * s;
                        let c = if i < n.bars { TEXT } else { DIM };
                        g.rrect(right + f32::from(i) * 6.0 * s, r.y + r.h / 2.0 + 10.0 * s - bh, 4.0 * s, bh, 1.5 * s, c);
                    }
                    right -= 10.0 * s;
                    if n.secured {
                        g.icon(Icon::Lock, right - 8.0 * s, r.y + r.h / 2.0, 16.0 * s, MUTED);
                        right -= 26.0 * s;
                    }
                    let mut name_w = right - (r.x + 14.0 * s);
                    if n.in_use {
                        let mw = g.text_width(12.0 * s, "in use", Face::Bold);
                        g.text(right - mw, r.y + (r.h - 12.0 * s) / 2.0 - s, 12.0 * s, AMBER, "in use", Face::Bold);
                        name_w -= mw + 10.0 * s;
                    }
                    let t = g.fit(size, &n.ssid, Face::Bold, name_w.max(20.0 * s));
                    g.text(r.x + 14.0 * s, r.y + (r.h - g.line_height(size, Face::Bold)) / 2.0, size, TEXT, &t, Face::Bold);
                    g.hit(r, Event::Tab(TAB_ROW + (k - self.scroll)), &n.ssid);
                    // (after the row's own region, so a tap on the button is not taken by the row)
                    if let Some((fr, id)) = forget_hit {
                        g.hit(fr, Event::Tab(id), "Forget");
                    }
                }
                let by = p.y + p.h - 52.0 * s;
                g.button(p.x + pad, by, 13.0 * s, "Rescan", MUTED, Event::Tab(TAB_RESCAN));
                if self.manage {
                    let sw = g.text_width(13.0 * s, "Wi-Fi settings", Face::Sans);
                    g.button(p.x + p.w - pad - sw - 16.0 * s, by, 13.0 * s, "Wi-Fi settings", MUTED, Event::Tab(TAB_SETTINGS));
                }
                if self.scanning {
                    crate::fx::spinner(g, p.x + pad + 100.0 * s, by + 14.0 * s, 7.0 * s, self.tick, AMBER);
                }
            }
        }
        if let Some(m) = &self.msg {
            let t = g.fit(13.0 * s, m, Face::Sans, p.w - 2.0 * pad);
            g.text(p.x + pad, p.y + p.h - 80.0 * s + if matches!(self.stage, Stage::Password(_)) { 0.0 } else { 6.0 * s }, 13.0 * s, AMBER, &t, Face::Sans);
        }
    }
}

/// The sign-in screen's "Join Wi-Fi" button shows when the computer has a Wi-Fi adapter that is not joined and nothing else is connected.
pub fn join_offer(snap: Option<&Snapshot>) -> bool {
    let Some(snap) = snap else { return false };
    let connected = snap.items.iter().any(|i| matches!(i.title.as_str(), "Ethernet" | "Wi-Fi") && i.level == Level::Ok);
    !connected && snap.items.iter().any(|i| i.title == "Wi-Fi" && i.level == Level::Warn)
}

// ---- the sources --------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct MemWifiSource {
    st: std::sync::Arc<std::sync::Mutex<MemState>>,
}

#[derive(Default)]
struct MemState {
    nets: Vec<Net>,
    calls: Vec<String>,
    passwords: Vec<(String, String)>,
    fail_join: Option<String>,
    fail_scan: Option<String>,
    absent: Option<String>,
    scan: Option<Result<Vec<Net>, String>>,
    join: Option<Result<String, String>>,
    fail_forget: Option<String>,
}

impl MemWifiSource {
    pub fn new() -> MemWifiSource {
        MemWifiSource::default()
    }
    fn st(&self) -> std::sync::MutexGuard<'_, MemState> {
        self.st.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn set_nets(&self, n: Vec<Net>) {
        self.st().nets = n;
    }
    /// The calls made, in order (`scan`, `join NAME`); never a password.
    pub fn calls(&self) -> Vec<String> {
        self.st().calls.clone()
    }
    /// The password the last join of this network carried (`""` for an open or remembered one).
    pub fn password_of(&self, ssid: &str) -> Option<String> {
        self.st().passwords.iter().rev().find(|(s, _)| s == ssid).map(|(_, p)| p.clone())
    }
    pub fn fail_next_join(&self, why: &str) {
        self.st().fail_join = Some(why.into());
    }
    pub fn fail_next_scan(&self, why: &str) {
        self.st().fail_scan = Some(why.into());
    }
    pub fn fail_next_forget(&self, why: &str) {
        self.st().fail_forget = Some(why.into());
    }
    pub fn set_absent(&self, why: &str) {
        self.st().absent = Some(why.into());
    }
}

impl WifiSource for MemWifiSource {
    fn present(&self) -> Result<(), String> {
        self.st().absent.clone().map_or(Ok(()), Err)
    }
    fn start_scan(&self) -> Result<(), String> {
        let mut s = self.st();
        s.calls.push("scan".into());
        s.scan = Some(match s.fail_scan.take() {
            Some(why) => Err(why),
            None => Ok(s.nets.clone()),
        });
        Ok(())
    }
    fn take_scan(&self) -> Option<Result<Vec<Net>, String>> {
        self.st().scan.take()
    }
    fn join(&self, ssid: &str, passphrase: &str) -> Result<(), String> {
        let mut s = self.st();
        s.calls.push(format!("join {ssid}"));
        s.passwords.push((ssid.to_string(), passphrase.to_string()));
        s.join = Some(match s.fail_join.take() {
            Some(why) => Err(why),
            None => Ok(ssid.to_string()),
        });
        Ok(())
    }
    fn take_join(&self) -> Option<Result<String, String>> {
        self.st().join.take()
    }
    fn forget(&self, ssid: &str) -> Result<(), String> {
        let mut s = self.st();
        if let Some(why) = s.fail_forget.take() {
            return Err(why);
        }
        s.calls.push(format!("forget {ssid}"));
        for n in s.nets.iter_mut().filter(|n| n.ssid == ssid) {
            n.saved = false;
        }
        Ok(())
    }
}

/// The machine's own Wi-Fi: the manager and the saved networks Settings -> Network uses, with the scan and the join on a worker each. It works with
/// nobody signed in (the sign-in screen's button); the caller writes the audit line.
pub struct RealWifiSource {
    wifi: crate::apps::settings::WifiEnv,
    mac: iyakki_core_api::device_types::devctl::mac::MacEnv,
    scan: crate::apps::settings_adapters::jobs::Worker<Result<Vec<dw::Ap>, String>>,
    jobs: crate::apps::settings_adapters::jobs::Worker<Result<String, String>>,
    seen: RefCell<Vec<dw::Ap>>,
}

impl RealWifiSource {
    pub fn new() -> RealWifiSource {
        let de = crate::apps::devices::DeviceEnv::real();
        let wifi = crate::apps::settings::WifiEnv::real();
        #[cfg(any(test, feature = "testing"))]
        let mac = iyakki_core_api::device_types::devctl::mac::MacEnv { roots: de.roots.clone(), ..iyakki_core_api::device_types::devctl::mac::MacEnv::nowhere(de.ctl.clone()) };
        #[cfg(not(any(test, feature = "testing")))]
        let mac = iyakki_core_api::device_types::devctl::mac::MacEnv { ctl: de.ctl.clone(), roots: de.roots.clone(), ..iyakki_core_api::device_types::devctl::mac::MacEnv::real() };
        RealWifiSource { wifi, mac, scan: Default::default(), jobs: Default::default(), seen: RefCell::new(Vec::new()) }
    }
}

impl Default for RealWifiSource {
    fn default() -> Self {
        RealWifiSource::new()
    }
}

impl WifiSource for RealWifiSource {
    fn present(&self) -> Result<(), String> {
        if self.wifi.iface().is_some() {
            return Ok(());
        }
        Err(if iyakki_core_api::device_types::devctl::broadcom_wifi_without_driver(&self.wifi.roots) { iyakki_core_api::hardware::BROADCOM_NO_DRIVER_TEXT.to_string() } else { "This computer has no Wi-Fi adapter.".to_string() })
    }
    fn start_scan(&self) -> Result<(), String> {
        self.present()?;
        let Some(iface) = self.wifi.iface() else { return Err("This computer has no Wi-Fi adapter.".into()) };
        let w = self.wifi.wifi.clone();
        self.scan.start("looking for Wi-Fi networks", move || w.scan(&iface))
    }
    fn take_scan(&self) -> Option<Result<Vec<Net>, String>> {
        let r = self.scan.take()?.and_then(|x| x);
        let saved: Vec<String> = self.wifi.known.list().into_iter().map(|k| k.ssid).collect();
        let joined = self.wifi.iface().and_then(|i| self.wifi.wifi.current_ssid(&i));
        Some(r.map(|aps| {
            *self.seen.borrow_mut() = aps.clone();
            aps.into_iter()
                .map(|a| Net { bars: a.bars() as u8, secured: a.security != dw::Security::Open, in_use: a.connected || joined.as_deref() == Some(a.ssid.as_str()), saved: saved.contains(&a.ssid), joinable: a.security.joinable(), ssid: a.ssid })
                .collect()
        }))
    }
    fn join(&self, ssid: &str, passphrase: &str) -> Result<(), String> {
        let Some(iface) = self.wifi.iface() else { return Err("This computer has no Wi-Fi adapter.".into()) };
        let saved = self.wifi.known.list().into_iter().find(|k| k.ssid == ssid).filter(|_| passphrase.is_empty());
        let k = match saved {
            Some(k) => k,
            None => {
                let sec = self.seen.borrow().iter().find(|a| a.ssid == ssid).map(|a| a.security).unwrap_or(if passphrase.is_empty() { dw::Security::Open } else { dw::Security::Wpa2 });
                dw::Known::new(ssid, passphrase, sec, false, iyakki_clock::now_unix())?
            }
        };
        let (w, store) = (self.wifi.wifi.clone(), self.wifi.known.clone());
        let mac = iyakki_core_api::device_types::devctl::mac::MacEnv { roots: self.wifi.roots.clone(), ..self.mac.clone() };
        self.jobs.start(&format!("joining {ssid}"), move || dw::join_now(&w, &store, &mac, &iface, k))
    }
    fn take_join(&self) -> Option<Result<String, String>> {
        self.jobs.take().map(|r| r.and_then(|x| x))
    }
    fn forget(&self, ssid: &str) -> Result<(), String> {
        // the same removal as Settings -> Network: the entry goes, and the supplicant reads the shorter list
        match self.wifi.known.forget(ssid)? {
            true => {
                if let Some(iface) = self.wifi.iface() {
                    let _ = self.wifi.wifi.apply(&iface, &self.wifi.known.list());
                }
                Ok(())
            }
            false => Err(format!("{ssid} was not saved.")),
        }
    }
}

#[cfg(test)]
#[path = "wifipick_tests.rs"]
mod tests;
