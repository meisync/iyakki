//! Settings -> Bluetooth as a `SettingsPanel` (deep link `tab:bluetooth`, everyone, not in cloud mode), drawn with the SDK's widgets over the library's
//! `BtModel` (the view model of F-SDK-641: the one switch with its reason, the paired devices with their chips and buttons, the nearby list, one attempt at
//! a time, the last outcome of each device) and its `BtPort`. This replaces the page the older pixel toolkit drew (`bluetooth_page.rs`).
//!
//! What it shows: the controller and the one switch (with the firmware and driver fixes), the paired devices with Connect, Tether, Audio and Forget, the
//! scan and the nearby devices to pair, the pairing question (compare a number, type the passkey or PIN the other device shows, or just agree) and the audio
//! card (let a phone pair for two minutes).
//!
//! D-NETWORK-01: when a phone's tethering is the connection in use, stopping the tether, switching Bluetooth off and forgetting that phone first say which
//! connection they cut and ask; the first two offer Revert for 30 seconds (the tether is started again). Forgetting removes the pairing, which Revert cannot
//! bring back: the question says so. A passkey or PIN is typed into a secret field and never shown, logged or kept.
//!
//! Keys: Up and Down choose a paired device, Enter does its first button, `b` the switch, `s` scan, `f` forget, `t` tether, `r` revert, Esc leaves.

use std::sync::Arc;

use iyakki_settings_devices::bt::{BtModel, Fix, Icon, LinkState, PairState, RowAct, ScanView, Switch, TetherState, Tone as BtTone};
use iyakki_settings_devices::BtPort;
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
use iyakki_ui_sdk::settingrows::{self, Control, Group, Row};
use crate::guard::{cut_words, Guard};
use crate::kit::{Frame, Got, A_FORM};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "bluetooth wireless pairing headphones keyboard mouse adapter tether phone audio speaker scan pair firmware";

/// The heartbeat the model counts in: about 30 a second.
const TICKS_PER_SEC: u64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the paired card at this index: it acts on THAT device.
    Card(usize, Sub),
    Row(usize),
    Button(RowAct),
    Switch,
    Scan,
    StopScan,
    Nearby(usize),
    More,
    Fix(Fix),
    Yes,
    No,
    AudioPairing,
    Revert,
}

/// What a control of a paired device's card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sub {
    Body,
    Menu,
    Btn(RowAct),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    Passkey,
    Pin,
}

/// A change waiting for the answer to the question about the connection in use.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    StopTether(String),
    SwitchOff { tether: Option<String> },
    Forget(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Undo {
    /// Start the phone's tether again.
    Tether(String),
    /// Switch Bluetooth on again, then the tether when there was one.
    SwitchOn { tether: Option<String> },
}

pub struct BluetoothPanel {
    model: BtModel,
    /// The port, for the system log lines of the page's outcomes (F-SDK-2474).
    port: Arc<dyn BtPort>,
    fr: Frame<Act, FormKind>,
    started: bool,
    sel: usize,
    all: bool,
    asked: Option<Change>,
    guard: Guard<Undo>,
    tick: u64,
    now: u64,
    /// The phone whose tether went away with a switch-off, to start it again after Revert switches Bluetooth on.
    resume: Option<String>,
    /// The cards whose details are open (by address) and the one whose menu is open.
    expanded: Vec<String>,
    menu: Option<String>,
}

impl BluetoothPanel {
    pub fn new(port: Arc<dyn BtPort>) -> BluetoothPanel {
        BluetoothPanel { model: BtModel::new(port.clone()), port, fr: Frame::new(), started: false, sel: 0, all: false, asked: None, guard: Guard::new(), tick: 0, now: 0, resume: None, expanded: Vec::new(), menu: None }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn asking(&self) -> bool {
        self.fr.asking()
    }

    /// The title and the words of the open question.
    pub fn question(&self) -> Option<String> {
        self.fr.ask_text()
    }

    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }

    pub fn form(&self) -> Option<&ModalForm> {
        self.fr.form_ref()
    }

    pub fn selected(&self) -> usize {
        self.sel
    }

    /// The model (tests read what the page shows through it).
    pub fn model(&self) -> &BtModel {
        &self.model
    }

    /// Whole seconds left to press Revert, and what was changed.
    pub fn revert_left(&self) -> Option<(u64, String)> {
        self.guard.left(self.now).map(|(s, w)| (s, w.to_string()))
    }

    fn poll(&mut self, now_ms: u64) {
        self.now = now_ms;
        self.tick = now_ms * TICKS_PER_SEC / 1000;
        if !self.started {
            self.started = true;
            self.model.opened();
        }
        self.model.poll(self.tick);
        // the pairing may ask the person to type what the other device shows
        if !self.fr.form_open() {
            match &self.model.pair {
                PairState::TypePasskey(n) => {
                    let f = ModalForm::new(A_FORM, &format!("Pair with {n}")).secret("Passkey", "the 6 digits shown on the other device");
                    self.fr.open_form(f, FormKind::Passkey);
                }
                PairState::TypePin(n, _) => {
                    let f = ModalForm::new(A_FORM, &format!("Pair with {n}")).secret("PIN", "the PIN shown on the other device (1 to 16 characters)");
                    self.fr.open_form(f, FormKind::Pin);
                }
                _ => {}
            }
        }
        // the model's log lines (outcomes, never a PIN or passkey) go to the system log through the port (F-SDK-2474)
        for l in self.model.take_log() {
            self.port.system_log(&l);
        }
        let rows = self.model.paired_rows().len();
        self.sel = self.sel.min(rows.saturating_sub(1));
        if self.guard.expire(now_ms) {
            self.fr.ok("The 30 seconds to revert are over; the change stays.");
        }
    }

    fn say(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.fail(e),
        }
    }

    /// The phone whose tether is the connection in use now.
    fn tether_in_use(&self) -> Option<(String, String, Option<String>)> {
        let t = &self.model.tether;
        (t.state == TetherState::Connected).then(|| (t.address.clone(), if t.name.is_empty() { t.address.clone() } else { t.name.clone() }, self.model.tether_ip.clone()))
    }

    fn tether_words(name: &str, ip: &Option<String>) -> String {
        match ip {
            Some(i) => format!("Bluetooth tether through {name} ({i})"),
            None => format!("Bluetooth tether through {name}"),
        }
    }

    fn ask_cut(&mut self, c: Change, title: &str, what: &str, tail: &str, confirm: &str) {
        let words = if matches!(c, Change::Forget(_)) {
            let mut t = format!("This will cut the connection you are using now: {what}. {tail}");
            t.push_str(" Forgetting removes the pairing, which Revert cannot bring back: you would pair the phone again.");
            t
        } else {
            cut_words(what, false, tail)
        };
        self.asked = Some(c);
        self.fr.ask(Act::Revert, title, &words, confirm, true);
    }

    /// A control of paired card `i`: the focus moves to that card first, and the old action runs on that device.
    fn at(&mut self, i: usize, sub: Sub) {
        let rows = self.model.paired_rows();
        let Some(r) = rows.get(i) else { return };
        self.sel = i;
        let was_menu = self.menu.take();
        let addr = r.address.clone();
        match sub {
            Sub::Body => match self.expanded.iter().position(|e| *e == addr) {
                Some(p) => {
                    self.expanded.remove(p);
                }
                None => self.expanded.push(addr),
            },
            Sub::Menu => self.menu = if was_menu.as_deref() == Some(addr.as_str()) { None } else { Some(addr) },
            Sub::Btn(b) => self.act(Act::Button(b)),
        }
    }

    fn set_expanded(&mut self, open: bool) {
        let rows = self.model.paired_rows();
        let Some(a) = rows.get(self.sel).map(|r| r.address.clone()) else { return };
        self.expanded.retain(|e| *e != a);
        if open {
            self.expanded.push(a);
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::Card(i, sub) = a {
            return self.at(i, sub);
        }
        self.menu = None;
        match a {
            Act::Row(i) => {
                self.sel = i;
                return;
            }
            Act::Revert => return self.revert(),
            Act::Yes => {
                let r = self.model.pair_answer(true);
                return self.say(r);
            }
            Act::No => {
                let r = match self.model.pair {
                    PairState::TypePasskey(_) | PairState::TypePin(..) => self.model.pair_type(None),
                    _ => self.model.pair_answer(false),
                };
                return self.say(r);
            }
            _ => {}
        }
        match a {
            Act::Switch => self.switch(),
            Act::Scan => {
                let r = self.model.start_scan();
                self.say(r);
            }
            Act::StopScan => {
                self.model.stop_scan();
                self.fr.ok("Scan stopped.");
            }
            Act::Nearby(i) => {
                let n = self.model.nearby("", self.all);
                match n.rows.get(i) {
                    Some(r) if r.pairable => {
                        let r = self.model.start_pair(&r.address.clone());
                        self.say(r);
                    }
                    Some(r) => self.fr.fail(if r.note.is_empty() { "That device cannot be paired here.".to_string() } else { r.note.clone() }),
                    None => {}
                }
            }
            Act::More => self.all = !self.all,
            Act::Fix(Fix::Firmware) => self.fr.ok("Get the firmware from the Store: Setup. The file is fetched for your own Mac at your click and never shipped."),
            Act::Fix(Fix::LoadDriver) => {
                let r = self.model.load_driver();
                self.say(r);
            }
            Act::AudioPairing => {
                let r = self.model.audio_pairing_toggle();
                self.say(r);
            }
            Act::Button(b) => self.button(b),
            Act::Card(..) | Act::Row(_) | Act::Revert | Act::Yes | Act::No => {}
        }
    }

    fn switch(&mut self) {
        if !self.model.view.switch.can_toggle() {
            return self.fr.fail(self.model.view.switch.why());
        }
        let on = self.model.view.switch == Switch::On;
        if on {
            if let Some((addr, name, ip)) = self.tether_in_use() {
                let what = Self::tether_words(&name, &ip);
                return self.ask_cut(Change::SwitchOff { tether: Some(addr) }, "Switch Bluetooth off?", &what, "Bluetooth is switched off, so the phone's internet goes with it.", "Switch off");
            }
        }
        let r = self.model.set_switch(!on);
        self.say(r);
    }

    fn button(&mut self, b: RowAct) {
        let Some(row) = self.model.paired_rows().get(self.sel).cloned() else { return self.fr.fail("Choose a device first.") };
        let addr = row.address.clone();
        match b {
            RowAct::Connect => {
                let r = self.model.connect_toggle(&addr);
                self.say(r);
            }
            RowAct::Audio => {
                let r = self.model.audio_toggle(&addr);
                self.say(r);
            }
            RowAct::Tether => {
                if let Some((a, name, ip)) = self.tether_in_use().filter(|(a, ..)| a.eq_ignore_ascii_case(&addr)) {
                    let what = Self::tether_words(&name, &ip);
                    return self.ask_cut(Change::StopTether(a), &format!("Stop the tether through {name}?"), &what, "The phone's internet is disconnected.", "Stop tether");
                }
                let r = self.model.tether_toggle(&addr);
                self.say(r);
            }
            RowAct::Forget => {
                if let Some((a, name, ip)) = self.tether_in_use().filter(|(a, ..)| a.eq_ignore_ascii_case(&addr)) {
                    let what = Self::tether_words(&name, &ip);
                    return self.ask_cut(Change::Forget(a), &format!("Forget {name}?"), &what, "The phone is disconnected and forgotten.", "Forget");
                }
                self.asked = Some(Change::Forget(addr));
                self.fr.ask(Act::Revert, &format!("Forget {}?", row.name), "The pairing is removed; pair it again to use it.", "Forget", true);
            }
        }
    }

    fn confirmed(&mut self) {
        let Some(c) = self.asked.take() else { return };
        match c {
            Change::StopTether(addr) => {
                let name = self.model.paired_name(&addr).unwrap_or_else(|| addr.clone());
                match self.model.tether_toggle(&addr) {
                    Ok(m) => {
                        self.guard.begin(format!("stopped the tether through {name}"), Undo::Tether(addr));
                        self.guard.finished(true, self.now);
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Change::SwitchOff { tether } => match self.model.set_switch(false) {
                Ok(m) => {
                    self.guard.begin("switched Bluetooth off", Undo::SwitchOn { tether });
                    self.guard.finished(true, self.now);
                    self.fr.ok(m);
                }
                Err(e) => self.fr.fail(e),
            },
            Change::Forget(addr) => {
                let r = self.model.forget(&addr);
                self.guard.clear();
                self.say(r);
            }
        }
    }

    fn revert(&mut self) {
        let Some((what, undo)) = self.guard.take(self.now) else { return self.fr.fail("There is nothing to revert any more.") };
        let r = match undo {
            Undo::Tether(addr) => self.model.tether_toggle(&addr),
            Undo::SwitchOn { tether } => {
                self.resume = tether;
                self.model.set_switch(true)
            }
        };
        match r {
            Ok(m) => self.fr.ok(format!("Putting back: {what}. {m}")),
            Err(e) => self.fr.fail(format!("It could not be put back: {e}")),
        }
    }

    fn submit(&mut self, kind: FormKind, mut form: ModalForm) {
        let typed = form.raw(0);
        form.clear_secrets();
        match self.model.pair_type(Some(typed)) {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.refuse(kind, form, &e),
        }
    }

    fn pair_card(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let words = match &self.model.pair {
            PairState::Idle => return y,
            PairState::Running(n) => format!("Pairing with {n}\u{2026}"),
            PairState::Confirm(n, num) => format!("Does {n} show {num:06}? If the numbers are the same, choose Yes."),
            PairState::ConfirmNoNumber(n) => format!("{n} asks to pair. Do you want to pair it?"),
            PairState::ShowPasskey(n, num) => format!("On {n}, type {num:06}."),
            PairState::ShowPin(n, pin) => format!("On {n}, type the PIN {pin}."),
            PairState::TypePasskey(n) => format!("Type the 6 digits {n} shows."),
            PairState::TypePin(n, _) => format!("Type the PIN {n} shows."),
            PairState::Done(Ok(m)) => m.clone(),
            PairState::Done(Err(e)) => format!("Pairing failed: {e}"),
        };
        let bad = matches!(self.model.pair, PairState::Done(Err(_)));
        y = ink.para(c, 0.0, y, w, &words, TypeRole::Body, if bad { Tone::Bad } else { Tone::Warn }, TextStyle::Bold);
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        match &self.model.pair {
            PairState::Confirm(..) | PairState::ConfirmNoNumber(_) => {
                let (yes, no) = (self.fr.reg(Act::Yes), self.fr.reg(Act::No));
                b.push(("Yes".into(), yes, true));
                b.push(("No".into(), no, false));
            }
            PairState::Running(_) | PairState::ShowPasskey(..) | PairState::ShowPin(..) | PairState::TypePasskey(_) | PairState::TypePin(..) => {
                let no = self.fr.reg(Act::No);
                b.push(("Cancel pairing".into(), no, false));
            }
            _ => {}
        }
        if b.is_empty() {
            y
        } else {
            ink.buttons(c, 0.0, y, w, &b)
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some((secs, what)) = self.revert_left() {
            y = ink.para(c, 0.0, y, w, &format!("You {what}. You can put it back for {secs} more seconds."), TypeRole::Body, Tone::Warn, TextStyle::Bold);
            let id = self.fr.reg(Act::Revert);
            y = ink.buttons(c, 0.0, y, w, &[("Revert".to_string(), id, true)]);
        }
        let v = self.model.view.clone();
        // the controller: one group, the switch on its heading
        let mut rows: Vec<Row> = vec![Row::new("Status", Some(v.switch.words()), Control::None, 0)];
        if let Some(h) = &v.headline {
            rows.push(Row::new(h, None, Control::None, 0));
        }
        if let Some(d) = &v.detail {
            rows.push(Row::new(d, None, Control::None, 0));
        }
        if !v.switch.can_toggle() {
            rows.push(Row::new(v.switch.why(), None, Control::None, 0));
        }
        for f in v.fixes() {
            let id = self.fr.reg(Act::Fix(f));
            let (t, sub) = match f {
                Fix::Firmware => ("Get firmware", "The firmware file is fetched for your own Mac at your click."),
                Fix::LoadDriver => ("Load the driver anyway", "Try the driver without the firmware."),
            };
            rows.push(Row::new(t, Some(sub), Control::Chevron, id));
        }
        let mut g = Group::new("Bluetooth", rows);
        if v.switch.can_toggle() {
            g = g.with_toggle(v.switch == Switch::On, self.fr.reg(Act::Switch));
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &g);
        y = self.pair_card(c, ink, w, y);

        // the audio card: let a phone pair for two minutes
        let a = self.model.audio.clone();
        let id = self.fr.reg(Act::AudioPairing);
        let label = if a.device.is_some() { "Disconnect the phone's audio" } else if a.pairing_open { "Close pairing for phones" } else { "Let a phone pair" };
        let g = Group::new("Sound from a phone", vec![Row::new(label, Some(&a.line()), Control::Chevron, id)]);
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &g);

        // paired devices, one card each
        y = ink.section(c, 0.0, y, w, "Paired devices");
        let prow = self.model.paired_rows();
        if prow.is_empty() {
            y = ink.para(c, 0.0, y, w, "No device is paired yet. Scan, then choose one to pair.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, r) in prow.iter().enumerate() {
            let spec = self.paired_spec(i, r);
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        }
        if let Some(ip) = &self.model.tether_ip {
            y = ink.para(c, 0.0, y, w, &format!("The phone's internet is connected: address {ip}."), TypeRole::Small, Tone::Good, TextStyle::Regular);
        }

        // scan and nearby: the scan is one row, each device found a card
        let scanning = self.model.scanning();
        let (sid, label, sub) = match scanning {
            ScanView::Running(s) => (self.fr.reg(Act::StopScan), format!("Stop scanning ({s} s)"), "Looking for devices near this computer.".to_string()),
            ScanView::Idle => (self.fr.reg(Act::Scan), "Scan".to_string(), "Look for devices to pair.".to_string()),
        };
        let mut srows = vec![Row::new(&label, Some(&sub), Control::Chevron, sid)];
        if let Some(e) = self.model.scan_error() {
            srows.push(Row::new(&format!("The scan failed: {e}"), None, Control::None, 0));
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Nearby devices", srows));
        let n = self.model.nearby("", self.all);
        for (i, r) in n.rows.iter().enumerate() {
            let body = 0;
            let mut buttons = Vec::new();
            if r.pairable {
                buttons.push(("Pair".to_string(), self.fr.reg(Act::Nearby(i)), true));
            }
            let spec = CardSpec {
                name: r.name.clone(),
                badges: vec![(icon_word(r.icon).to_string(), BadgeTone::Neutral), (r.signal.to_string(), BadgeTone::Neutral)],
                state: if r.pairable { "Ready to pair".to_string() } else { r.note.clone() },
                tone: if r.pairable { Tone::Text } else { Tone::Muted },
                switch: None,
                body,
                buttons,
                menu: 0,
                menu_items: Vec::new(),
                menu_open: false,
                expanded: false,
                focused: false,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        }
        if n.more > 0 || self.all {
            let id = self.fr.reg(Act::More);
            y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("", vec![Row::new(&(if self.all { "Show fewer devices".to_string() } else { format!("Show {} more devices", n.more) }), None, Control::Chevron, id)]));
        } else if self.model.has_scanned() && n.rows.is_empty() {
            y = ink.para(c, 0.0, y, w, "No new device was found.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        y
    }

    fn paired_spec(&mut self, i: usize, r: &iyakki_settings_devices::bt::PairedRow) -> CardSpec {
        let tone = match r.tone {
            BtTone::Good => Tone::Good,
            BtTone::Warn => Tone::Warn,
            BtTone::Quiet => Tone::Text,
        };
        let sign = match r.tone {
            BtTone::Good => "\u{25cf}",
            BtTone::Warn => "!",
            BtTone::Quiet => "\u{25cb}",
        };
        let state = if r.detail.is_empty() { format!("{sign} {}", r.chip) } else { format!("{sign} {} \u{b7} {}", r.chip, r.detail) };
        let (body, menu) = (self.fr.reg(Act::Card(i, Sub::Body)), self.fr.reg(Act::Card(i, Sub::Menu)));
        let mut buttons = Vec::new();
        let mut menu_items = Vec::new();
        for (n, (act, label)) in r.buttons.iter().enumerate() {
            let id = self.fr.reg(Act::Card(i, Sub::Btn(*act)));
            if n == 0 {
                buttons.push((label.clone(), id, true));
            } else {
                menu_items.push((label.clone(), id, *act == RowAct::Forget));
            }
        }
        CardSpec {
            name: r.name.clone(),
            badges: vec![(icon_word(r.icon).to_string(), BadgeTone::Neutral)],
            state,
            tone,
            switch: None,
            body,
            buttons,
            menu,
            menu_items,
            menu_open: self.menu.as_deref() == Some(r.address.as_str()),
            expanded: self.expanded.contains(&r.address),
            focused: i == self.sel,
            details: vec![(format!("Address {}.", r.address), Tone::Muted), (format!("Kind: {}.", icon_word(r.icon)), Tone::Muted)],
            progress: None,
        }
    }
}

/// F-SDK-2900: a paired device's link in words, as the page's own row says it (`run_tool` readings only).
fn link_words(s: &LinkState) -> String {
    match s {
        LinkState::Disconnected => "not connected".into(),
        LinkState::Connecting => "connecting".into(),
        LinkState::Connected => "connected".into(),
        LinkState::Failed(why) => format!("failed: {why}"),
    }
}

fn icon_word(i: Icon) -> &'static str {
    i.word()
}

impl SettingsPanel for BluetoothPanel {
    fn id(&self) -> &'static str {
        "bluetooth"
    }
    fn title(&self) -> String {
        "Bluetooth".into()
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
        Gate::HARDWARE
    }
    fn port(&self) -> &'static str {
        "BtPort"
    }
    fn summary(&self) -> Option<String> {
        let n = self.model.devices.len();
        Some(format!("{}; {n} paired", self.model.view.switch.words()))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        let addr = r#"{"type":"object","properties":{"address":{"type":"string"}},"required":["address"]}"#;
        vec![
            ToolSpec::new("bluetooth_list", "List the paired Bluetooth devices and their state. Changes nothing.", none, false),
            ToolSpec::new("bluetooth_tether_status", "Whether a phone's internet is connected over Bluetooth. Changes nothing.", none, false),
            ToolSpec::new("bluetooth_audio_status", "Whether sound goes to a Bluetooth device. Changes nothing.", none, false),
            ToolSpec::new("bluetooth_pair_status", "What pairing is doing now (never a number). Changes nothing.", none, false),
            ToolSpec::new("bluetooth_scan", "Scan for Bluetooth devices nearby.", none, true),
            ToolSpec::new("bluetooth_pair", "Pair with a device found by the scan. The digits a device shows for typing are typed in Settings, never through the chat.", addr, true),
            ToolSpec::new("bluetooth_pair_answer", "Answer the yes or no of the number comparison.", r#"{"type":"object","properties":{"yes":{"type":"boolean"}},"required":["yes"]}"#, true),
        ]
    }
    /// F-SDK-2900: this page answers its tools (the host offers them only then).
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the four readings, from the model the page draws, and nothing else. The scan, the pairing and its answer ask the person on the page,
    /// so the chat gets a refusal in words (never a number, never a passkey). To remove: delete this method with `runs_tools`.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "bluetooth_list" => {
                if self.model.devices.is_empty() {
                    return Ok("No paired Bluetooth devices.".into());
                }
                let rows: Vec<String> = self.model.devices.iter().map(|d| format!("{} ({}, {}): {}", d.title(), d.address, d.kind, link_words(&d.state))).collect();
                Ok(format!("Paired devices: {}.", rows.join("; ")))
            }
            "bluetooth_tether_status" => Ok(match &self.model.tether.state {
                TetherState::Idle => "No phone's internet is connected over Bluetooth.".into(),
                TetherState::Connecting => format!("A phone's internet is connecting over Bluetooth ({}).", self.model.tether.name),
                TetherState::Connected => format!("A phone's internet is connected over Bluetooth ({}).", self.model.tether.name),
                TetherState::Failed(why) => format!("The last try to connect a phone's internet failed: {why}"),
            }),
            "bluetooth_audio_status" => Ok(self.model.audio.line()),
            "bluetooth_pair_status" => Ok(match &self.model.pair {
                PairState::Idle => "Nothing is pairing now.".into(),
                PairState::Done(Ok(m)) => m.clone(),
                PairState::Done(Err(e)) => e.clone(),
                PairState::Running(name) => format!("Pairing with {name} is running."),
                _ => "A pairing code is never said in the chat: answer it on the Bluetooth page.".into(),
            }),
            "bluetooth_scan" | "bluetooth_pair" | "bluetooth_pair_answer" => Err("Scanning and pairing are done on the Bluetooth page, never in the chat.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        match self.fr.route(ev) {
            Got::Leave => {
                if self.menu.take().is_some() {
                    return Flow::Stay;
                }
                self.guard.clear();
                self.model.stop_scan();
                return Flow::Back;
            }
            Got::Act(a) => self.act(a),
            Got::Confirmed(_) => self.confirmed(),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse => self.fr.fail("There is no file picker on this page."),
            Got::Tick => {
                self.poll(cx.now_ms);
                if let Some(a) = self.resume.take() {
                    if self.model.view.switch == Switch::On {
                        let r = self.model.tether_toggle(&a);
                        self.say(r);
                    } else {
                        self.resume = Some(a);
                    }
                }
            }
            Got::Key(k) => {
                let len = self.model.paired_rows().len();
                match k {
                    UiKey::Up => self.sel = self.sel.saturating_sub(1),
                    UiKey::Down => self.sel = (self.sel + 1).min(len.saturating_sub(1)),
                    UiKey::Right => self.set_expanded(true),
                    UiKey::Left => self.set_expanded(false),
                    UiKey::Enter => {
                        let first = self.model.paired_rows().get(self.sel).and_then(|r| r.buttons.first().map(|(a, _)| *a));
                        if let Some(b) = first {
                            self.act(Act::Button(b));
                        }
                    }
                    UiKey::Char(c) => match c {
                        'b' => self.act(Act::Switch),
                        's' => self.act(if matches!(self.model.scanning(), ScanView::Idle) { Act::Scan } else { Act::StopScan }),
                        'f' => self.act(Act::Button(RowAct::Forget)),
                        't' => self.act(Act::Button(RowAct::Tether)),
                        'r' => self.act(Act::Revert),
                        _ => {}
                    },
                    other => self.fr.scroll_key(other),
                }
            }
            Got::Nothing => {}
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        if !self.started {
            self.poll(cx.now_ms);
        }
        self.now = cx.now_ms;
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
