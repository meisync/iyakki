//! The Bluetooth picker popup (owner 2026-12-12, the same shape as the Wi-Fi picker `wifipick`): one dialog over whatever screen is open, opened from
//! the Devices list's Bluetooth row. Top line "Bluetooth"; first the paired devices (a Forget button on each, which asks once more), then the devices
//! the scan found (tap one to pair it; the number comparison is answered in the popup); a Scan button, one plain line for a failure, and a
//! "Bluetooth settings" button that closes the popup and opens Settings on its Bluetooth page.
//!
//! Pairing uses the very code of Settings -> Bluetooth (`Control::bt_pair`, with its 60 s that restart after each answer), forgetting its
//! `bt_device_forget`; nothing is paired or forgotten except by a tap of the person. A passkey or PIN to type is typed in Settings, never here.
//!
//! Keys: Up and Down choose, Enter pairs the chosen nearby device, `r` scans again, `y` and `n` answer the comparison, Esc closes (or says no).

use std::cell::RefCell;

use crate::fx::CYAN;
use crate::gfx::{Face, Gfx};
use crate::ui::{Event, Key, AMBER, MUTED, R, TEXT};

pub const TAB_ROW: usize = 0x4F80;
pub const TAB_RESCAN: usize = 0x4FA0;
pub const TAB_CLOSE: usize = 0x4FA1;
pub const TAB_PANEL: usize = 0x4FA2;
pub const TAB_SETTINGS: usize = 0x4FA3;
pub const TAB_YES: usize = 0x4FA4;
pub const TAB_NO: usize = 0x4FA5;
pub const TAB_FORGET_YES: usize = 0x4FA6;
pub const TAB_FORGET_NO: usize = 0x4FA7;
/// The Forget button of a paired row (`TAB_FORGET + index of the visible row`).
pub const TAB_FORGET: usize = 0x4FB0;
const MAX_ROWS: usize = 8;

/// Whether `id` is one of the popup's hit ids.
pub fn is_tab(id: usize) -> bool {
    (TAB_ROW..=TAB_FORGET_NO).contains(&id) || (TAB_FORGET..TAB_FORGET + MAX_ROWS).contains(&id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    pub address: String,
    pub name: String,
    pub kind: String,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Near {
    pub address: String,
    pub name: String,
    pub bars: u8,
    pub pairable: bool,
    /// Why it cannot be paired here (empty when it can).
    pub note: String,
}

/// What the pairing in progress needs, as the popup shows it (a code to type is only named, never carried).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairView {
    Idle,
    Running(String),
    /// Compare the number (None: the device shows none) and answer yes or no.
    Compare(String, Option<u32>),
    /// Type the shown code on the device itself.
    OnDevice(String),
    /// A passkey or PIN to type on this computer: done in Settings.
    Type(String),
    Done(Result<String, String>),
}

pub trait BtSource {
    /// `Err(why)` when there is no usable controller (one plain sentence).
    fn present(&self) -> Result<(), String>;
    fn start_scan(&self) -> Result<(), String>;
    fn take_scan(&self) -> Option<Result<Vec<Near>, String>>;
    fn paired(&self) -> Vec<Paired>;
    fn pair(&self, address: &str) -> Result<(), String>;
    fn pair_view(&self) -> PairView;
    fn pair_answer(&self, yes: bool) -> bool;
    fn forget(&self, address: &str) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    None,
    Close,
    /// A device was paired (the name, for the audit line).
    Paired(String),
    /// A device was forgotten (the name, for the audit line).
    Forgot(String),
    /// "Bluetooth settings": close and open the Bluetooth page of Settings.
    Settings,
}

pub struct BtPick {
    src: Box<dyn BtSource>,
    paired: Vec<Paired>,
    near: Vec<Near>,
    pub sel: usize,
    /// The one plain line under the list.
    pub msg: Option<String>,
    scanning: bool,
    scroll: usize,
    tick: u64,
    manage: bool,
    pair: PairView,
    pairing: bool,
    pair_name: Option<String>,
    forget: Option<(String, String)>,
}

impl BtPick {
    pub fn open(src: Box<dyn BtSource>) -> BtPick {
        let mut p = BtPick { src, paired: Vec::new(), near: Vec::new(), sel: 0, msg: None, scanning: false, scroll: 0, tick: 0, manage: false, pair: PairView::Idle, pairing: false, pair_name: None, forget: None };
        if let Err(why) = p.src.present() {
            p.msg = Some(why);
            return p;
        }
        p.paired = p.src.paired();
        p.rescan();
        p
    }

    /// Offer Forget and Bluetooth settings (an administrator is signed in).
    pub fn set_manage(&mut self, on: bool) {
        self.manage = on;
    }

    /// The names of the rows, in order: paired first, then nearby.
    pub fn rows(&self) -> Vec<String> {
        self.paired.iter().map(|d| d.name.clone()).chain(self.near.iter().map(|d| d.name.clone())).collect()
    }

    /// Is something moving (a scan or a pairing)? Only then does the heartbeat need a new frame.
    pub fn animating(&self) -> bool {
        self.scanning || self.pairing
    }

    fn rescan(&mut self) {
        if self.scanning {
            return;
        }
        match self.src.start_scan() {
            Ok(()) => {
                self.scanning = true;
                self.msg = None;
            }
            Err(why) => self.msg = Some(why),
        }
    }

    fn refresh_paired(&mut self) {
        self.paired = self.src.paired();
        let n = self.paired.len() + self.near.len();
        self.sel = self.sel.min(n.saturating_sub(1));
        self.scroll = self.scroll.min(self.sel);
    }

    pub fn tick(&mut self) -> Out {
        self.tick += 1;
        if self.scanning {
            if let Some(r) = self.src.take_scan() {
                self.scanning = false;
                match r {
                    Ok(v) => {
                        let have: Vec<String> = self.paired.iter().map(|d| d.address.to_ascii_uppercase()).collect();
                        self.near = v.into_iter().filter(|n| !have.contains(&n.address.to_ascii_uppercase())).collect();
                        self.sel = self.sel.min((self.paired.len() + self.near.len()).saturating_sub(1));
                    }
                    Err(why) => self.msg = Some(why),
                }
            }
        }
        if self.pairing {
            let v = self.src.pair_view();
            match &v {
                PairView::Done(Ok(m)) => {
                    self.pairing = false;
                    self.pair = PairView::Idle;
                    let name = self.pair_name.clone().unwrap_or_else(|| m.clone());
                    self.refresh_paired();
                    self.near.retain(|n| n.name != name);
                    return Out::Paired(name);
                }
                PairView::Done(Err(why)) => {
                    self.pairing = false;
                    self.pair = PairView::Idle;
                    self.msg = Some(why.clone());
                }
                PairView::Idle => {}
                _ => self.pair = v,
            }
        }
        Out::None
    }

    fn pick(&mut self, i: usize) {
        self.sel = i;
        self.msg = None;
        if i < self.paired.len() {
            self.msg = Some(format!("{} is paired already.", self.paired[i].name));
            return;
        }
        let Some(n) = self.near.get(i - self.paired.len()).cloned() else { return };
        if !n.pairable {
            self.msg = Some(if n.note.is_empty() { format!("{} cannot be paired here.", n.name) } else { n.note });
        } else if self.pairing {
            self.msg = Some("Pairing is already running.".into());
        } else {
            match self.src.pair(&n.address) {
                Ok(()) => {
                    self.pairing = true;
                    self.pair_name = Some(n.name.clone());
                    self.pair = PairView::Running(n.name);
                }
                Err(why) => self.msg = Some(why),
            }
        }
    }

    fn answer(&mut self, yes: bool) {
        if matches!(self.pair, PairView::Compare(..)) {
            self.src.pair_answer(yes);
            self.pair = PairView::Running(self.pair_name.clone().unwrap_or_default());
        }
    }

    fn ask_forget(&mut self, k: usize) {
        if !self.manage {
            return;
        }
        if let Some(d) = self.paired.get(k) {
            self.forget = Some((d.address.clone(), d.name.clone()));
        }
    }

    fn do_forget(&mut self) -> Out {
        let Some((addr, name)) = self.forget.take() else { return Out::None };
        match self.src.forget(&addr) {
            Ok(()) => {
                self.msg = None;
                self.refresh_paired();
                Out::Forgot(name)
            }
            Err(why) => {
                self.msg = Some(why);
                Out::None
            }
        }
    }

    pub fn key(&mut self, k: &Key) -> Out {
        if self.forget.is_some() {
            match k {
                Key::Enter | Key::Char('y') | Key::Char('Y') => return self.do_forget(),
                _ => self.forget = None,
            }
            return Out::None;
        }
        if matches!(self.pair, PairView::Compare(..)) {
            match k {
                Key::Char('y') | Key::Char('Y') | Key::Enter => self.answer(true),
                Key::Esc | Key::Char('n') | Key::Char('N') => self.answer(false),
                _ => {}
            }
            return Out::None;
        }
        let n = self.paired.len() + self.near.len();
        match k {
            Key::Esc => Out::Close,
            Key::Up => {
                self.sel = self.sel.saturating_sub(1);
                Out::None
            }
            Key::Down => {
                self.sel = (self.sel + 1).min(n.saturating_sub(1));
                Out::None
            }
            Key::Enter => {
                self.pick(self.sel);
                Out::None
            }
            Key::Char('r') | Key::Char('R') => {
                self.rescan();
                Out::None
            }
            _ => Out::None,
        }
    }

    pub fn tab(&mut self, n: usize) -> Out {
        if self.forget.is_some() {
            return match n {
                TAB_FORGET_YES => self.do_forget(),
                TAB_FORGET_NO => {
                    self.forget = None;
                    Out::None
                }
                _ => Out::None,
            };
        }
        match n {
            TAB_CLOSE if self.pairing && !matches!(self.pair, PairView::Compare(..)) => Out::None,
            TAB_CLOSE => Out::Close,
            TAB_YES => {
                self.answer(true);
                Out::None
            }
            TAB_NO => {
                self.answer(false);
                Out::None
            }
            _ if matches!(self.pair, PairView::Compare(..)) => Out::None,
            TAB_RESCAN => {
                self.rescan();
                Out::None
            }
            TAB_SETTINGS if self.manage => Out::Settings,
            i if (TAB_FORGET..TAB_FORGET + MAX_ROWS).contains(&i) => {
                self.ask_forget(self.scroll + (i - TAB_FORGET));
                Out::None
            }
            i if (TAB_ROW..TAB_ROW + MAX_ROWS).contains(&i) => {
                self.pick(self.scroll + (i - TAB_ROW));
                Out::None
            }
            _ => Out::None,
        }
    }

    pub fn draw(&mut self, g: &mut Gfx, w: u32, h: u32, s: f32) {
        g.clear_hits();
        g.rect(0.0, 0.0, w as f32, h as f32, [0, 0, 0, 200]);
        g.hit(R::new(0.0, 0.0, w as f32, h as f32), Event::Tab(TAB_CLOSE), "backdrop");
        let pw = (480.0 * s).min(w as f32 - 16.0);
        let row_h = 46.0 * s;
        let total = self.paired.len() + self.near.len();
        let fit_rows = (((h as f32 - 8.0 - 150.0 * s) / row_h).floor().max(1.0)) as usize;
        let max_rows = total.clamp(1, MAX_ROWS).min(fit_rows);
        let ph = (150.0 * s + max_rows as f32 * row_h).min(h as f32 - 8.0);
        let p = R::new((w as f32 - pw) / 2.0, (h as f32 - ph) / 2.0, pw, ph);
        g.hit(p, Event::Tab(TAB_PANEL), "bluetooth");
        crate::fx::modal_panel(g, p, s, CYAN, false);
        let pad = 22.0 * s;
        g.text(p.x + pad, p.y + 14.0 * s, 19.0 * s, TEXT, "Bluetooth", Face::Bold);
        let close = R::new(p.x + p.w - 44.0 * s, p.y + 8.0 * s, 34.0 * s, 34.0 * s);
        crate::fx::chrome_button(g, close, s, g.hovered(close), CYAN);
        let cw = g.text_width(18.0 * s, "x", Face::Bold);
        g.text(close.x + (close.w - cw) / 2.0, close.y + 6.0 * s, 18.0 * s, MUTED, "x", Face::Bold);
        g.hit(close, Event::Tab(TAB_CLOSE), "close");
        let top = p.y + 54.0 * s;
        let size = 15.0 * s;
        let by = p.y + p.h - 52.0 * s;
        if let Some((_, name)) = self.forget.clone() {
            let t = g.fit(size, &format!("Forget {name}? It must be paired again to be used."), Face::Sans, p.w - 2.0 * pad);
            g.text(p.x + pad, top + 4.0 * s, size, TEXT, &t, Face::Sans);
            g.button(p.x + p.w - pad - 130.0 * s, by, 14.0 * s, "Yes, forget it", CYAN, Event::Tab(TAB_FORGET_YES));
            g.button(p.x + pad, by, 14.0 * s, "Cancel", MUTED, Event::Tab(TAB_FORGET_NO));
            return;
        }
        match self.pair.clone() {
            PairView::Compare(name, num) => {
                let line = match num {
                    Some(_) => format!("Does {name} show this number?"),
                    None => format!("{name} asks to pair. Do you want that?"),
                };
                let t = g.fit(size, &line, Face::Sans, p.w - 2.0 * pad);
                g.text(p.x + pad, top + 4.0 * s, size, TEXT, &t, Face::Sans);
                if let Some(n) = num {
                    g.text(p.x + pad, top + 30.0 * s, 24.0 * s, CYAN, &format!("{n:06}"), Face::Bold);
                }
                g.button(p.x + p.w - pad - 60.0 * s, by, 14.0 * s, "Yes", CYAN, Event::Tab(TAB_YES));
                g.button(p.x + pad, by, 14.0 * s, "No", MUTED, Event::Tab(TAB_NO));
                return;
            }
            PairView::OnDevice(name) => {
                g.text(p.x + pad, top + 4.0 * s, size, TEXT, &format!("Type the code shown on {name} on its own keys."), Face::Sans);
                return;
            }
            PairView::Type(name) => {
                let t = g.fit(size, &format!("{name} shows a code. Type it in Bluetooth settings."), Face::Sans, p.w - 2.0 * pad);
                g.text(p.x + pad, top + 4.0 * s, size, TEXT, &t, Face::Sans);
                g.button(p.x + p.w - pad - 90.0 * s, by, 13.0 * s, "Close", MUTED, Event::Tab(TAB_CLOSE));
                return;
            }
            PairView::Running(name) => {
                crate::fx::spinner(g, p.x + pad + 8.0 * s, top + 20.0 * s, 8.0 * s, self.tick, AMBER);
                g.text(p.x + pad + 28.0 * s, top + 12.0 * s, size, MUTED, &format!("Pairing with {name}..."), Face::Sans);
                return;
            }
            _ => {}
        }
        if total == 0 && !self.scanning && self.msg.is_none() {
            g.text(p.x + pad, top + 12.0 * s, size, MUTED, "No Bluetooth devices found", Face::Sans);
        }
        if self.sel < self.scroll {
            self.scroll = self.sel;
        } else if self.sel >= self.scroll + max_rows {
            self.scroll = self.sel + 1 - max_rows;
        }
        let last = (self.scroll + max_rows).min(total);
        for k in self.scroll..last {
            let r = R::new(p.x + 10.0 * s, top + (k - self.scroll) as f32 * row_h, p.w - 20.0 * s, row_h - 4.0 * s);
            let hot = g.hovered(r);
            crate::fx::row_at(g, r.x, r.y, r.w, r.h, 10.0 * s, k == self.sel, hot || k == self.sel, CYAN);
            let mut right = r.x + r.w - 14.0 * s;
            // (the row's region first: the last region drawn wins a click, so the Forget button, drawn after it, must come later)
            let row_name = if k < self.paired.len() { self.paired[k].name.clone() } else { self.near[k - self.paired.len()].name.clone() };
            g.hit(r, Event::Tab(TAB_ROW + (k - self.scroll)), &row_name);
            let (name, tag) = if k < self.paired.len() {
                let d = &self.paired[k];
                if self.manage {
                    right = crate::pickparts::forget_button(g, r, right, s, Event::Tab(TAB_FORGET + (k - self.scroll)));
                }
                (d.name.clone(), if d.connected { "in use" } else { "paired" })
            } else {
                let d = &self.near[k - self.paired.len()];
                (d.name.clone(), if d.pairable { "" } else { "not supported" })
            };
            if !tag.is_empty() {
                let mw = g.text_width(12.0 * s, tag, Face::Bold);
                g.text(right - mw, r.y + (r.h - 12.0 * s) / 2.0 - s, 12.0 * s, if tag == "in use" { AMBER } else { MUTED }, tag, Face::Bold);
                right -= mw + 10.0 * s;
            }
            let t = g.fit(size, &name, Face::Bold, (right - (r.x + 14.0 * s)).max(20.0 * s));
            g.text(r.x + 14.0 * s, r.y + (r.h - g.line_height(size, Face::Bold)) / 2.0, size, TEXT, &t, Face::Bold);
        }
        g.button(p.x + pad, by, 13.0 * s, "Scan", MUTED, Event::Tab(TAB_RESCAN));
        if self.manage {
            crate::pickparts::settings_link(g, p, pad, by, s, "Bluetooth settings", Event::Tab(TAB_SETTINGS));
        }
        if self.scanning {
            crate::fx::spinner(g, p.x + pad + 80.0 * s, by + 14.0 * s, 7.0 * s, self.tick, AMBER);
        }
        if let Some(m) = &self.msg {
            let t = g.fit(13.0 * s, m, Face::Sans, p.w - 2.0 * pad);
            g.text(p.x + pad, p.y + p.h - 80.0 * s + 6.0 * s, 13.0 * s, AMBER, &t, Face::Sans);
        }
    }
}

// ---- the sources --------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct MemBtSource {
    st: std::sync::Arc<std::sync::Mutex<MemState>>,
}

#[derive(Default)]
struct MemState {
    paired: Vec<Paired>,
    near: Vec<Near>,
    calls: Vec<String>,
    absent: Option<String>,
    scan: Option<Result<Vec<Near>, String>>,
    script: std::collections::VecDeque<PairView>,
    fail_forget: Option<String>,
}

impl MemBtSource {
    pub fn new() -> MemBtSource {
        MemBtSource::default()
    }
    fn st(&self) -> std::sync::MutexGuard<'_, MemState> {
        self.st.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn set_paired(&self, v: Vec<Paired>) {
        self.st().paired = v;
    }
    pub fn set_near(&self, v: Vec<Near>) {
        self.st().near = v;
    }
    /// What `pair_view` answers, one per call (the last one stays).
    pub fn set_pair_script(&self, v: Vec<PairView>) {
        self.st().script = v.into();
    }
    pub fn fail_next_forget(&self, why: &str) {
        self.st().fail_forget = Some(why.into());
    }
    pub fn set_absent(&self, why: &str) {
        self.st().absent = Some(why.into());
    }
    pub fn calls(&self) -> Vec<String> {
        self.st().calls.clone()
    }
}

impl BtSource for MemBtSource {
    fn present(&self) -> Result<(), String> {
        self.st().absent.clone().map_or(Ok(()), Err)
    }
    fn start_scan(&self) -> Result<(), String> {
        let mut s = self.st();
        s.calls.push("scan".into());
        s.scan = Some(Ok(s.near.clone()));
        Ok(())
    }
    fn take_scan(&self) -> Option<Result<Vec<Near>, String>> {
        self.st().scan.take()
    }
    fn paired(&self) -> Vec<Paired> {
        self.st().paired.clone()
    }
    fn pair(&self, address: &str) -> Result<(), String> {
        self.st().calls.push(format!("pair {address}"));
        Ok(())
    }
    fn pair_view(&self) -> PairView {
        let mut s = self.st();
        if s.script.len() > 1 {
            s.script.pop_front().unwrap_or(PairView::Idle)
        } else {
            s.script.front().cloned().unwrap_or(PairView::Idle)
        }
    }
    fn pair_answer(&self, yes: bool) -> bool {
        self.st().calls.push(format!("answer {}", if yes { "yes" } else { "no" }));
        true
    }
    fn forget(&self, address: &str) -> Result<(), String> {
        let mut s = self.st();
        if let Some(why) = s.fail_forget.take() {
            return Err(why);
        }
        s.calls.push(format!("forget {address}"));
        s.paired.retain(|d| d.address != address);
        Ok(())
    }
}

/// The machine's own Bluetooth: the very calls Settings -> Bluetooth makes (`Control`), with the scan on a worker. It works only for the
/// first set-up controller; the shell writes the audit lines.
pub struct RealBtSource {
    ctl: std::sync::Arc<dyn iyakki_core_api::device_types::devctl::Control>,
    scan: crate::apps::settings_adapters::jobs::Worker<Result<Vec<(Near, iyakki_core_api::device_types::devctl::btmgmt::Found)>, String>>,
    seen: RefCell<Vec<iyakki_core_api::device_types::devctl::btmgmt::Found>>,
}

impl RealBtSource {
    pub fn new() -> RealBtSource {
        RealBtSource { ctl: crate::apps::devices::DeviceEnv::real().ctl, scan: Default::default(), seen: RefCell::new(Vec::new()) }
    }

    fn controller(&self) -> Result<iyakki_core_api::device_types::devctl::btview::Controller, String> {
        let list = self.ctl.bt_controllers().map_err(|_| "This computer has no Bluetooth.".to_string())?;
        let c = list.into_iter().find(|c| c.configured).ok_or_else(|| "This computer has no Bluetooth.".to_string())?;
        if !c.powered() {
            return Err("Bluetooth is switched off. Open Bluetooth settings to switch it on.".into());
        }
        Ok(c)
    }
}

impl Default for RealBtSource {
    fn default() -> Self {
        RealBtSource::new()
    }
}

fn bars_of(rssi: i8) -> u8 {
    match rssi {
        r if r >= -55 => 4,
        r if r >= -65 => 3,
        r if r >= -75 => 2,
        _ => 1,
    }
}

impl BtSource for RealBtSource {
    fn present(&self) -> Result<(), String> {
        self.controller().map(|_| ())
    }
    fn start_scan(&self) -> Result<(), String> {
        let c = self.controller()?;
        let ctl = self.ctl.clone();
        self.scan.start("looking for Bluetooth devices", move || {
            ctl.bt_scan(c.index, 8).map(|v| {
                v.into_iter()
                    .map(|f| {
                        let l = crate::apps::settings_adapters::bluetooth::found_in(f.clone());
                        let ok = iyakki_settings_devices::bt::pairable(&l);
                        let note = iyakki_settings_devices::bt::not_pairable_note(&l);
                        (Near { address: f.address.clone(), name: if f.name.is_empty() { f.address.clone() } else { f.name.clone() }, bars: bars_of(f.rssi), pairable: ok, note }, f)
                    })
                    .collect()
            })
        })
    }
    fn take_scan(&self) -> Option<Result<Vec<Near>, String>> {
        let r = self.scan.take()?.and_then(|x| x);
        Some(r.map(|v| {
            *self.seen.borrow_mut() = v.iter().map(|(_, f)| f.clone()).collect();
            let mut near: Vec<Near> = v.into_iter().map(|(n, _)| n).collect();
            // pairable and named first, then by signal
            near.sort_by(|a, b| b.pairable.cmp(&a.pairable).then(b.bars.cmp(&a.bars)).then(a.name.cmp(&b.name)));
            near
        }))
    }
    fn paired(&self) -> Vec<Paired> {
        use iyakki_core_api::device_types::devctl::bthid::LinkState;
        self.ctl.bt_devices().into_iter().map(|d| Paired { name: if d.name.is_empty() { d.address.clone() } else { d.name }, address: d.address, kind: d.kind, connected: d.state == LinkState::Connected }).collect()
    }
    fn pair(&self, address: &str) -> Result<(), String> {
        let f = self.seen.borrow().iter().find(|f| f.address.eq_ignore_ascii_case(address)).cloned().ok_or("Scan again: that device is not in the list any more.")?;
        self.ctl.bt_pair(&f)
    }
    fn pair_view(&self) -> PairView {
        use iyakki_core_api::device_types::devctl::bthid::PairState as P;
        match self.ctl.bt_pair_state() {
            P::Idle => PairView::Idle,
            P::Running(n) => PairView::Running(n),
            P::Confirm(n, v) => PairView::Compare(n, Some(v)),
            P::ConfirmNoNumber(n) => PairView::Compare(n, None),
            P::ShowPasskey(n, _) | P::ShowPin(n, _) => PairView::OnDevice(n),
            P::TypePasskey(n) | P::TypePin(n, _) => PairView::Type(n),
            P::Done(r) => PairView::Done(r),
        }
    }
    fn pair_answer(&self, yes: bool) -> bool {
        self.ctl.bt_pair_answer(yes)
    }
    fn forget(&self, address: &str) -> Result<(), String> {
        self.ctl.bt_device_forget(address)
    }
}

#[cfg(test)]
#[path = "btpick_tests.rs"]
mod tests;
