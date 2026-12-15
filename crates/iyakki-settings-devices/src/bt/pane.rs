//! Settings -> Bluetooth: the page logic (state machine, rows to choose, keys, popups), over a [`BtPort`]. The drawing stays with the
//! toolkit in `iyakki-apps` (`apps/bluetooth_page.rs`); it reads the public state of [`BluetoothPane`] and registers the clicks as the
//! [`Event`]s this pane handles.
//!
//! One switch with its state in words, the paired devices first (each row with its own buttons), a Scan row that opens a popup (like
//! the Wi-Fi scan: the same modal frame) with the short list of nearby devices, a popup for pairing, and an Advanced part with the
//! separate radio and controller switches. The pairing popup follows the pairing state of the machine, so a pairing the other device
//! starts opens it too.
//!
//! Keys: Up and Down choose a row, Enter does its main action, `s` opens the scan popup, `e` the Bluetooth switch, `u` forgets the
//! chosen paired device, `t` the first phone's tethering, `a` Advanced, `r` looks again.
//!
//! The scan popup: Up and Down choose a device (the last stop is the Scan again button), Enter pairs the device (or scans again),
//! `s` scans again once the scan has finished, `m` shows more devices, `/` searches, Esc or Close stops the scan and closes it.

use std::sync::Arc;

use iyakki_uikit::access::announce;
use iyakki_uikit::safeclamp::SafeClamp;
use iyakki_uikit::ui::{Event, Key, TextField};

use super::model::{BtModel, Fix, RowAct, ScanView, Switch, TICKS_PER_SEC};
use super::port::BtPort;
use super::types::PairState;

pub const SEARCH_ID: usize = 901;
/// Sub codes of the page's own buttons (the paired and nearby rows use their position in the focus list).
pub const SUB_SWITCH: u8 = 250;
pub const SUB_SCAN: u8 = 251;
pub const SUB_ADVANCED: u8 = 252;
pub const SUB_MORE: u8 = 253;
pub const SUB_FIRMWARE: u8 = 254;
pub const SUB_DRIVER: u8 = 255;
pub const SUB_ADV: u8 = 249;
pub const SUB_AGAIN: u8 = 247;
pub const SUB_AUDIO: u8 = 248;
pub const MAX_ROW_CODE: usize = 240;
/// A status line stays this many ticks.
pub const STATUS_TICKS: u64 = 8 * TICKS_PER_SEC;

/// What a row of the page stands for (what Up and Down choose).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Focus {
    Switch,
    Paired(String),
    Scan,
    Advanced,
}

/// The scan popup. The list itself is the model's nearby list; this holds what the person did with it.
pub struct Popup {
    /// The chosen stop: a device row, or (one past the last row) the Scan again button.
    pub sel: usize,
    /// The first device row drawn, and how many rows fit (set when drawn).
    pub first: usize,
    pub fit: usize,
    /// A plain message under the list (a device that cannot be paired here, a scan that could not start).
    pub msg: String,
    /// The last thing announced to the screen reader.
    pub said: String,
}

/// The pairing popup.
pub struct Dialog {
    pub name: String,
    /// The person started it (an incoming request defaults to No).
    pub ours: bool,
    /// The last thing announced to the screen reader.
    pub said: String,
    /// What the person typed for a passkey or PIN the other device shows. Wiped when sent, cancelled or closed (also when dropped), never logged.
    pub entry: String,
    /// A plain message under the entry (a wrong length), spoken when it appears.
    pub msg: String,
}

impl Dialog {
    pub fn new(name: String, ours: bool) -> Dialog {
        Dialog { name, ours, said: String::new(), entry: String::new(), msg: String::new() }
    }

    /// Overwrites and empties the typed number.
    pub fn wipe(&mut self) {
        let mut b = std::mem::take(&mut self.entry).into_bytes();
        b.fill(0);
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// Digits of a passkey, characters of a PIN.
pub const PASSKEY_LEN: usize = 6;
pub const PIN_MAX: usize = 16;


pub struct BluetoothPane {
    pub model: BtModel,
    pub sel: usize,
    pub first: usize,
    pub advanced: bool,
    pub all: bool,
    pub search: TextField,
    pub search_focus: bool,
    pub popup: Option<Popup>,
    /// The scan was closed by the person: its end is not announced on the page.
    pub quiet_end: bool,
    pub dialog: Option<Dialog>,
    pub forget: Option<(String, String)>,
    /// A cancelled pairing: a question that arrives later is answered No by itself.
    pub suppress: bool,
    pub status: Option<(String, bool, u64)>,
    pub ticks: u64,
    pub request: Option<(String, String)>,
    pub opened: bool,
    pub was_scanning: bool,
}

impl BluetoothPane {
    pub fn new(port: Arc<dyn BtPort>) -> BluetoothPane {
        BluetoothPane {
            model: BtModel::new(port),
            sel: 0,
            first: 0,
            advanced: false,
            all: false,
            search: TextField::new("Search nearby devices", false),
            search_focus: false,
            popup: None,
            quiet_end: false,
            dialog: None,
            forget: None,
            suppress: false,
            status: None,
            ticks: 0,
            request: None,
            opened: false,
            was_scanning: false,
        }
    }

    /// Start over on another machine (the old page state goes).
    pub fn replace_machine(&mut self, port: Arc<dyn BtPort>) {
        *self = BluetoothPane::new(port);
    }

    pub fn status(&self) -> Option<(&str, bool)> {
        self.status.as_ref().map(|s| (s.0.as_str(), s.1))
    }

    pub fn has_dialog(&self) -> bool {
        self.dialog.is_some() || self.forget.is_some() || self.popup.is_some()
    }

    pub fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    pub fn search_text(&self) -> &str {
        &self.search.value
    }

    /// The plain message under the scan list (empty when there is none).
    pub fn popup_message(&self) -> &str {
        self.popup.as_ref().map(|p| p.msg.as_str()).unwrap_or("")
    }

    /// The Scan row of the page is the chosen one.
    pub fn scan_row_chosen(&self) -> bool {
        self.focus_list().get(self.sel) == Some(&Focus::Scan)
    }

    pub fn scan_popup_open(&self) -> bool {
        self.popup.is_some()
    }

    pub fn pairing_name(&self) -> Option<&str> {
        self.dialog.as_ref().map(|d| d.name.as_str())
    }

    /// The page is shown (the tab was chosen): the controller state goes to the log.
    pub fn open(&mut self) {
        if !self.opened {
            self.opened = true;
            self.model.opened();
        }
    }

    pub fn closed(&mut self) {
        self.opened = false;
    }

    fn ok(&mut self, m: impl Into<String>) {
        let m = m.into();
        announce(&m);
        self.status = Some((m, true, self.ticks + STATUS_TICKS));
    }

    fn fail(&mut self, m: impl Into<String>) {
        let m = m.into();
        announce(&m);
        self.status = Some((m, false, self.ticks + STATUS_TICKS));
    }

    fn run(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.ok(m),
            Err(e) => self.fail(e),
        }
        self.model.poll(self.ticks);
    }

    // ---------------------------------------------------------------------------------------------- heartbeat

    /// One tick: the model reads the machine; the popup follows the pairing; the log lines come back for the system log.
    pub fn tick(&mut self, ticks: u64) -> Vec<String> {
        self.ticks = ticks;
        self.open();
        self.model.poll(ticks);
        if self.status.as_ref().is_some_and(|s| s.2 <= ticks) {
            self.status = None;
        }
        let scanning = matches!(self.model.scanning(), ScanView::Running(_));
        if self.was_scanning && !scanning {
            let n = self.model.nearby("", true).total;
            let (words, good) = match self.model.scan_error() {
                Some(e) => (e.to_string(), false),
                None => (
                    match n {
                        0 => "The scan found no other device.".to_string(),
                        1 => "The scan found 1 device.".to_string(),
                        n => format!("The scan found {n} devices."),
                    },
                    true,
                ),
            };
            if std::mem::take(&mut self.quiet_end) {
                // closed by the person: nothing to say
            } else if self.popup.is_some() {
                // the popup shows it (and says it to the screen reader)
            } else if good {
                self.ok(words)
            } else {
                self.fail(words)
            }
        }
        self.was_scanning = scanning;
        self.follow_pairing();
        self.follow_popup();
        self.model.take_log()
    }

    fn follow_pairing(&mut self) {
        let state = self.model.pair.clone();
        let active = matches!(state, PairState::Running(_) | PairState::Confirm(..) | PairState::ConfirmNoNumber(_) | PairState::ShowPasskey(..) | PairState::ShowPin(..) | PairState::TypePasskey(_) | PairState::TypePin(..));
        if !active && !matches!(state, PairState::Done(_)) {
            self.suppress = false;
        }
        if self.suppress {
            if matches!(state, PairState::Confirm(..) | PairState::ConfirmNoNumber(_)) {
                let _ = self.model.pair_answer(false);
            }
            if !active {
                self.suppress = false;
            }
            return;
        }
        if self.dialog.is_none() && active {
            let name = match &state {
                PairState::Running(n) | PairState::Confirm(n, _) | PairState::ConfirmNoNumber(n) | PairState::ShowPasskey(n, _) | PairState::ShowPin(n, _) | PairState::TypePasskey(n) | PairState::TypePin(n, _) => n.clone(),
                _ => String::new(),
            };
            self.model.stop_scan();
            self.close_popup();
            self.dialog = Some(Dialog::new(name, self.model.pair_target.is_some() && matches!(state, PairState::Running(_))));
        }
        if let Some(d) = &self.dialog {
            let said = dialog_words(state_name(&state).unwrap_or(&d.name), &state);
            if said != d.said {
                announce(&said);
                if let Some(d) = self.dialog.as_mut() {
                    d.said = said;
                }
            }
        }
    }

    // ---------------------------------------------------------------------------------------------- rows to choose

    pub fn focus_list(&self) -> Vec<Focus> {
        let mut v = vec![Focus::Switch];
        v.extend(self.model.paired_rows().into_iter().map(|r| Focus::Paired(r.address)));
        if self.model.view.switch == Switch::On || matches!(self.model.scanning(), ScanView::Running(_)) {
            v.push(Focus::Scan);
        }
        v.push(Focus::Advanced);
        v
    }

    pub fn clamp_sel(&mut self) -> Vec<Focus> {
        let l = self.focus_list();
        self.sel = self.sel.min(l.len() - 1);
        l
    }

    fn act(&mut self, a: RowAct, address: &str) {
        match a {
            RowAct::Connect => {
                let r = self.model.connect_toggle(address);
                self.run(r)
            }
            RowAct::Tether => {
                let r = self.model.tether_toggle(address);
                self.run(r)
            }
            RowAct::Audio => {
                let r = self.model.audio_toggle(address);
                self.run(r)
            }
            RowAct::Forget => {
                let name = self.model.paired_name(address).unwrap_or_else(|| address.to_string());
                self.forget = Some((address.to_string(), name));
            }
        }
    }

    fn main_action(&mut self, f: &Focus) {
        match f {
            Focus::Switch => self.toggle_switch(),
            Focus::Paired(a) => {
                if let Some(row) = self.model.paired_rows().into_iter().find(|r| r.address == *a) {
                    if let Some((act, _)) = row.buttons.first() {
                        self.act(*act, a);
                    }
                }
            }
            Focus::Scan => self.open_scan(),
            Focus::Advanced => self.advanced = !self.advanced,
        }
    }

    fn pair(&mut self, address: &str) {
        if let Err(e) = self.try_pair(address) {
            self.fail(e);
        }
    }

    /// Asks the device to pair and opens the pairing popup (the scan popup, if it is open, goes away); the reason when it cannot.
    fn try_pair(&mut self, address: &str) -> Result<(), String> {
        let Some(row) = self.model.nearby("", true).rows.into_iter().find(|r| r.address.eq_ignore_ascii_case(address)) else { return Err("Scan again: that device is no longer in the list.".into()) };
        if !row.pairable {
            return Err(row.note);
        }
        self.model.start_pair(address)?;
        self.model.poll(self.ticks);
        self.suppress = false;
        self.close_popup();
        self.dialog = Some(Dialog::new(row.name, true));
        self.follow_pairing();
        Ok(())
    }

    fn toggle_switch(&mut self) {
        let sw = self.model.view.switch;
        if !sw.can_toggle() {
            let why = self.model.view.why_text();
            return self.fail(format!("{}. {why}", sw.words().trim_end_matches(": Install")));
        }
        let r = self.model.set_switch(sw != Switch::On);
        self.run(r);
    }

    /// Scan: the popup opens at once and the scan starts (a scan that is still running is shown, not started twice).
    fn open_scan(&mut self) {
        if !matches!(self.model.scanning(), ScanView::Running(_)) {
            if let Err(e) = self.model.start_scan() {
                return self.fail(e);
            }
            self.model.clear_nearby();
        }
        self.search.clear();
        self.search_focus = false;
        self.all = false;
        self.quiet_end = false;
        self.popup = Some(Popup { sel: 0, first: 0, fit: 1, msg: String::new(), said: String::new() });
        self.follow_popup();
    }

    /// Closes the scan popup and stops its scan.
    fn close_popup(&mut self) {
        if self.popup.take().is_some() {
            if matches!(self.model.scanning(), ScanView::Running(_)) {
                self.model.stop_scan();
                self.quiet_end = true;
            }
            self.search.clear();
            self.search_focus = false;
            self.all = false;
        }
    }

    /// Scan again in the same popup: the old list and the old message go, a new scan starts.
    fn scan_again(&mut self) {
        if matches!(self.model.scanning(), ScanView::Running(_)) {
            return;
        }
        match self.model.start_scan() {
            Ok(_) => {
                self.model.clear_nearby();
                self.search.clear();
                self.search_focus = false;
                self.all = false;
                if let Some(p) = self.popup.as_mut() {
                    p.sel = 0;
                    p.first = 0;
                    p.msg.clear();
                }
            }
            Err(e) => self.popup_msg(e),
        }
    }

    fn popup_msg(&mut self, m: String) {
        announce(&m);
        if let Some(p) = self.popup.as_mut() {
            p.msg = m;
        }
    }

    /// What the screen reader hears when the scan popup changes: scanning, finished with a count, or the problem.
    fn follow_popup(&mut self) {
        if self.popup.is_none() {
            return;
        }
        let words = match (self.model.scanning(), self.model.scan_error()) {
            (ScanView::Running(_), _) => "Scan for devices. Scanning.".to_string(),
            (_, Some(e)) => format!("Scan for devices. {e} Try again is the first button."),
            _ => match self.model.nearby("", true).total {
                0 => "Scan for devices. The scan found no other device. Scan again, or Close.".to_string(),
                1 => "Scan for devices. The scan found 1 device. Up and Down choose, Enter pairs.".to_string(),
                n => format!("Scan for devices. The scan found {n} devices. Up and Down choose, Enter pairs."),
            },
        };
        let stops = self.popup_stops();
        if let Some(p) = self.popup.as_mut() {
            p.sel = p.sel.min(stops.saturating_sub(1));
            if p.said != words {
                announce(&words);
                p.said = words;
            }
        }
    }

    /// How many stops Up and Down have in the popup: the device rows, and the Scan again button once the scan has finished.
    pub fn popup_stops(&self) -> usize {
        let rows = self.model.nearby(&self.search.value, self.all).rows.len();
        if matches!(self.model.scanning(), ScanView::Running(_)) {
            rows.max(1)
        } else {
            rows + 1
        }
    }

    fn firmware(&mut self) {
        self.request = Some(("quickinstall".into(), iyakki_shared::quickinstall::Item::MacFirmware.id().into()));
        self.ok("Opening Store, Setup, Hardware: Mac Wi-Fi and Bluetooth firmware.");
    }

    fn driver(&mut self) {
        let r = self.model.load_driver();
        self.run(r);
    }

    // ---------------------------------------------------------------------------------------------- events

    /// A key or click. `true`: the page took it.
    pub fn handle(&mut self, ev: &Event) -> bool {
        if let Event::MouseMove(..) = ev {
            return false;
        }
        if self.forget.is_some() {
            return self.forget_event(ev);
        }
        if self.dialog.is_some() {
            return self.dialog_event(ev);
        }
        if self.popup.is_some() {
            return self.popup_event(ev);
        }
        match ev {
            Event::Sub(i, k) => {
                self.sub(*i, k);
                true
            }
            Event::Scroll(n) => {
                let max = 60usize;
                self.first = (self.first as i32 - n.signum()).clamp_safe(0, max as i32) as usize;
                true
            }
            Event::Key(k) => self.key(k),
            _ => false,
        }
    }

    fn after_search(&mut self) {
        if let Some(p) = self.popup.as_mut() {
            p.first = 0;
            p.sel = 0;
        }
    }

    /// A key or click while the scan popup is open: it takes everything (the page behind is out of reach).
    fn popup_event(&mut self, ev: &Event) -> bool {
        match ev {
            Event::Sub(SUB_SCAN, _) => {
                self.model.stop_scan();
                announce("Stopping the scan.");
            }
            Event::Sub(SUB_AGAIN, _) => self.scan_again(),
            Event::Sub(SUB_MORE, _) => self.popup_more(),
            Event::Sub(i, _) if (*i as usize) < MAX_ROW_CODE => {
                if let Some(row) = self.model.nearby(&self.search.value, self.all).rows.get(*i as usize) {
                    let a = row.address.clone();
                    self.popup_pair(&a);
                }
            }
            Event::FocusAt(SEARCH_ID, x) => {
                self.search_focus = true;
                self.search.click(*x);
            }
            Event::Paste(t) if self.search_focus => {
                self.search.paste(t);
                self.after_search();
            }
            Event::Scroll(n) => {
                let max = self.model.nearby(&self.search.value, self.all).rows.len().saturating_sub(1);
                if let Some(p) = self.popup.as_mut() {
                    p.first = (p.first as i32 - n.signum()).clamp_safe(0, max as i32) as usize;
                    // the chosen row follows the window (it would pull the list back otherwise)
                    if p.sel <= max {
                        p.sel = p.sel.clamp_safe(p.first, p.first + p.fit.max(1) - 1).min(max);
                    }
                }
            }
            Event::Key(k) => self.popup_key(k),
            _ => {}
        }
        true
    }

    fn popup_more(&mut self) {
        self.all = !self.all;
        if let Some(p) = self.popup.as_mut() {
            p.first = 0;
            p.sel = 0;
        }
    }

    fn popup_pair(&mut self, address: &str) {
        if let Err(e) = self.try_pair(address) {
            self.popup_msg(e);
        }
    }

    fn popup_key(&mut self, k: &Key) {
        if self.search_focus {
            match k {
                Key::Esc => {
                    self.search.clear();
                    self.search_focus = false;
                    self.after_search();
                }
                Key::Enter | Key::Down => self.search_focus = false,
                other => {
                    self.search.handle(other);
                    self.after_search();
                }
            }
            return;
        }
        let rows = self.model.nearby(&self.search.value, self.all).rows;
        let stops = self.popup_stops();
        let Some(sel) = self.popup.as_ref().map(|p| p.sel.min(stops - 1)) else { return };
        let set = |s: &mut Self, v: usize| {
            if let Some(p) = s.popup.as_mut() {
                p.sel = v;
                p.msg.clear();
            }
        };
        match k {
            Key::Esc => self.close_popup(),
            Key::Up => set(self, sel.saturating_sub(1)),
            Key::Down => set(self, (sel + 1).min(stops - 1)),
            Key::Enter | Key::Char(' ') => match rows.get(sel) {
                Some(r) => self.popup_pair(&r.address),
                None => self.scan_again(),
            },
            Key::Char('s') | Key::Char('r') => self.scan_again(),
            Key::Char('m') => self.popup_more(),
            Key::Char('/') => {
                self.search_focus = true;
                self.all = true;
            }
            _ => {}
        }
    }

    fn key(&mut self, k: &Key) -> bool {
        let list = self.clamp_sel();
        match k {
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down => self.sel = (self.sel + 1).min(list.len() - 1),
            Key::Enter | Key::Char(' ') => {
                let f = list[self.sel].clone();
                self.main_action(&f);
            }
            Key::Char('e') | Key::Char('p') => self.toggle_switch(),
            Key::Char('s') => self.open_scan(),
            Key::Char('a') => self.advanced = !self.advanced,
            Key::Char('f') if self.model.view.fixes().contains(&Fix::Firmware) => self.firmware(),
            Key::Char('f') => self.fail("Bluetooth does not need firmware on this machine."),
            Key::Char('l') if self.model.view.state.held => self.driver(),
            Key::Char('l') => self.fail("No Bluetooth driver is set aside on this machine: nothing to load."),
            Key::Char('r') => {
                self.model.invalidate();
                self.model.poll(self.ticks);
                self.ok("Looked at the Bluetooth hardware again.");
            }
            Key::Char('t') => match self.model.paired_rows().into_iter().find(|r| r.buttons.iter().any(|b| b.0 == RowAct::Tether)) {
                Some(r) => self.act(RowAct::Tether, &r.address),
                None => self.fail("No phone is paired yet. Scan, then choose Pair next to your phone in the scan list (Bluetooth must be on in the phone); then Tether connects its internet."),
            },
            Key::Char('u') => match &list[self.sel] {
                Focus::Paired(a) => {
                    let a = a.clone();
                    self.act(RowAct::Forget, &a)
                }
                _ => self.fail("Choose a paired device first (Up and Down), then u forgets it."),
            },
            _ => return false,
        }
        true
    }

    fn sub(&mut self, i: u8, k: &Key) {
        match (i, k) {
            (SUB_SWITCH, _) => self.toggle_switch(),
            (SUB_SCAN, _) => self.open_scan(),
            (SUB_ADVANCED, _) => self.advanced = !self.advanced,
            (SUB_FIRMWARE, _) => self.firmware(),
            (SUB_DRIVER, _) => self.driver(),
            (SUB_AUDIO, _) => {
                let r = self.model.audio_pairing_toggle();
                self.run(r)
            }
            (SUB_ADV, Key::Char('r')) => {
                let on = !self.model.view.radio_on;
                let r = self.model.set_radio(on);
                self.run(r)
            }
            (SUB_ADV, Key::Char('c')) => {
                let on = !self.model.view.powered;
                let r = self.model.set_controller(on);
                self.run(r)
            }
            (SUB_ADV, _) => {
                self.model.invalidate();
                self.model.poll(self.ticks);
                self.ok("Looked at the Bluetooth hardware again.");
            }
            (i, k) => {
                let list = self.focus_list();
                let Some(f) = list.get(i as usize).cloned() else { return };
                self.sel = i as usize;
                match (k, &f) {
                    (Key::Char(c), Focus::Paired(a)) => {
                        let act = match c {
                            'c' => Some(RowAct::Connect),
                            't' => Some(RowAct::Tether),
                            'a' => Some(RowAct::Audio),
                            'f' => Some(RowAct::Forget),
                            _ => None,
                        };
                        if let Some(act) = act {
                            self.act(act, a);
                        }
                    }
                    _ => self.main_action(&f),
                }
            }
        }
    }

    fn forget_event(&mut self, ev: &Event) -> bool {
        match ev {
            Event::Key(Key::Char('y')) => {
                if let Some((a, _)) = self.forget.take() {
                    let r = self.model.forget(&a);
                    self.run(r);
                }
            }
            Event::Key(Key::Esc) | Event::Key(Key::Char('n')) | Event::Key(Key::Char(_)) => self.forget = None,
            _ => {}
        }
        true
    }

    fn dialog_event(&mut self, ev: &Event) -> bool {
        let state = self.model.pair.clone();
        if matches!(state, PairState::TypePasskey(_) | PairState::TypePin(..)) {
            return self.typing_event(ev, matches!(state, PairState::TypePasskey(_)));
        }
        let Event::Key(k) = ev else { return true };
        let ours = self.dialog.as_ref().is_some_and(|d| d.ours);
        // the answer for Enter: Yes when the person started this pairing, No for a request the other device made
        let enter_yes = ours;
        let yes = matches!(k, Key::Char('y')) || (matches!(k, Key::Enter) && enter_yes);
        let no = matches!(k, Key::Char('n') | Key::Esc) || (matches!(k, Key::Enter) && !enter_yes);
        match state {
            PairState::Confirm(..) | PairState::ConfirmNoNumber(_) => {
                if yes || no {
                    let r = self.model.pair_answer(yes);
                    if let Err(e) = r {
                        self.fail(e);
                    }
                    if no {
                        self.dialog = None;
                        self.suppress = true;
                        self.ok("Pairing cancelled.");
                    }
                }
            }
            PairState::Done(Ok(_)) => {
                if matches!(k, Key::Enter | Key::Char('y')) {
                    self.connect_after_pairing();
                    self.dialog = None;
                } else if matches!(k, Key::Esc | Key::Char('n')) {
                    self.dialog = None;
                }
            }
            PairState::Done(Err(_)) => {
                if matches!(k, Key::Enter | Key::Char('y')) {
                    match self.model.pair_target.clone() {
                        Some(f) => {
                            self.dialog = None;
                            self.pair(&f.address);
                        }
                        None => self.dialog = None,
                    }
                } else if matches!(k, Key::Esc | Key::Char('n')) {
                    self.dialog = None;
                }
            }
            PairState::Idle => self.dialog = None,
            // connecting, or the person must type something on the other device: Esc cancels
            _ => {
                if matches!(k, Key::Esc | Key::Char('n')) {
                    self.dialog = None;
                    self.suppress = true;
                    self.ok("Pairing cancelled.");
                }
            }
        }
        true
    }

    /// The popup asks for the passkey or PIN the other device shows: digits (or characters) go into the entry, Enter sends it, Esc gives up.
    fn typing_event(&mut self, ev: &Event, passkey: bool) -> bool {
        let max = if passkey { PASSKEY_LEN } else { PIN_MAX };
        let ok_char = |c: char| if passkey { c.is_ascii_digit() } else { !c.is_control() && c.is_ascii() };
        let Some(d) = self.dialog.as_mut() else { return true };
        match ev {
            Event::Key(Key::Esc) => {
                d.wipe();
                let r = self.model.pair_type(None);
                self.dialog = None;
                self.suppress = true;
                match r {
                    Ok(_) => self.ok("Pairing cancelled."),
                    Err(e) => self.fail(e),
                }
            }
            Event::Key(Key::Enter) => {
                let text = std::mem::take(&mut d.entry);
                match self.model.pair_type(Some(text.clone())) {
                    Ok(_) => {
                        let mut t = text.into_bytes();
                        t.fill(0);
                        if let Some(d) = self.dialog.as_mut() {
                            d.msg.clear();
                        }
                    }
                    Err(e) => {
                        // refused: the typing stays, the reason is said in the popup
                        if let Some(d) = self.dialog.as_mut() {
                            d.entry = text;
                            announce(&e);
                            d.msg = e;
                        }
                    }
                }
            }
            Event::Key(Key::Backspace) => {
                d.entry.pop();
                d.msg.clear();
            }
            Event::Key(Key::Char(c)) => {
                if ok_char(*c) && d.entry.chars().count() < max {
                    d.entry.push(*c);
                    d.msg.clear();
                } else if passkey && !c.is_ascii_digit() {
                    d.msg = "A passkey has digits only.".into();
                }
            }
            Event::Paste(t) => {
                // digits only for a passkey (spaces and dashes in the pasted number are dropped); the rest is cut at the limit
                let room = max.saturating_sub(d.entry.chars().count());
                let add: String = t.chars().filter(|c| ok_char(*c)).take(room).collect();
                if add.is_empty() && !t.is_empty() && passkey {
                    d.msg = "A passkey has digits only.".into();
                } else {
                    d.entry.push_str(&add);
                    d.msg.clear();
                }
            }
            _ => {}
        }
        true
    }

    /// "Paired. Connect now?" Yes: a keyboard, mouse or game pad connects, a phone starts tethering.
    fn connect_after_pairing(&mut self) {
        self.model.poll(self.ticks);
        let name = self.dialog.as_ref().map(|d| d.name.clone()).unwrap_or_default();
        let addr = self.model.pair_target.as_ref().map(|f| f.address.clone()).or_else(|| self.model.paired_by_name(&name).map(|d| d.address.clone()));
        let Some(addr) = addr else { return self.ok("Paired.") };
        let phone = self.model.paired_rows().iter().any(|r| r.address.eq_ignore_ascii_case(&addr) && r.buttons.iter().any(|b| b.0 == RowAct::Tether));
        let r = if phone { self.model.tether_toggle(&addr) } else { self.model.connect_toggle(&addr) };
        self.run(r);
    }
}

pub fn state_name(state: &PairState) -> Option<&str> {
    match state {
        PairState::Running(n) | PairState::Confirm(n, _) | PairState::ConfirmNoNumber(n) | PairState::ShowPasskey(n, _) | PairState::ShowPin(n, _) | PairState::TypePasskey(n) | PairState::TypePin(n, _) if !n.is_empty() => Some(n),
        _ => None,
    }
}

/// The words the screen reader gets when the popup changes (the PIN and the passkey are spoken, never logged).
pub fn dialog_words(name: &str, state: &PairState) -> String {
    let spaced = |v: String| v.chars().map(|c| c.to_string()).collect::<Vec<_>>().join(" ");
    match state {
        PairState::Idle | PairState::Running(_) => format!("Pair with {name}. Connecting."),
        PairState::Confirm(_, v) => format!("Pair with {name}. Confirm this number on both devices: {}. Yes or No.", spaced(format!("{v:06}"))),
        PairState::ConfirmNoNumber(_) => format!("Pair with {name}. Accept pairing with {name}? It will not send audio or files. Yes or No."),
        PairState::ShowPasskey(_, k) => format!("Pair with {name}. Type this passkey on {name}: {}.", spaced(format!("{k:06}"))),
        PairState::ShowPin(_, p) => format!("Pair with {name}. Type this PIN on {name}: {}.", spaced(p.clone())),
        PairState::TypePasskey(_) => format!("Pair with {name}. Type the passkey shown on {name}. Passkey, edit text, 6 digits. Enter to send, Escape to cancel."),
        PairState::TypePin(_, hint) => format!(
            "Pair with {name}. Type the PIN shown on {name}. PIN, edit text, 1 to 16 characters.{} Enter to send, Escape to cancel.",
            if *hint { " If it shows none, many use 0000 or 1234." } else { "" }
        ),
        PairState::Done(Ok(_)) => format!("Pair with {name}. Paired. Connect now?"),
        PairState::Done(Err(e)) => format!("Pair with {name}. Pairing did not work. {e}"),
    }
}

