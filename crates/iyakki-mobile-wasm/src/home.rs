//! The phone's own Home (EXPERIMENTAL, F-MOB-42; D-MOBILE-12): what the app shows while no computer is connected, drawn by the same SDK
//! app that draws a computer's Home for a client (`iyakki-app-launcher`) under the same OS top bar, so the two look alike: tiles, groups as
//! pages, the sweep between them, the page dots, the bar with the title, the clock, the gear, the speaker and Home, and Back.
//!
//! WHAT is on it: the person's saved computers (one tile each), the ways to connect one (scan its code, its address, a look around the network, a VPN
//! profile, a pasted link) and the phone's own tiles (QR, Clipboard, Files, Radio). This file is the ONE list of them.
//!
//! HOW it is shown: the page hands in what it knows as a few lines ([`Spec`]), asks for a frame (display-list text) and draws it with the
//! client engine's renderer; it hands back the finger and the keys as the SDK's input lines and asks which tile was tapped ([`PhoneHome::take`]).
//! A long press on a saved computer opens a sheet over Home (its facts, how it opens, Forget, which asks first): the launcher draws it and hands the
//! choice back as `forget:ID` or `view:ID:mobile|screen`; the page does it (F-MOB-90).
//! Nothing here opens anything: the page (and behind it the shell) does, as before.
//!
//! HOW TO REMOVE: delete this file, its `mod` line and the `im_home_*` functions in lib.rs, the two launcher dependencies in Cargo.toml and
//! in the test `the_mobile_client_crates_stay_small_leaves`; the page falls back to its list of buttons.

use iyakki_app_launcher::chrome::{BarData, BarTap, Chrome};
use iyakki_app_launcher::{HomeData, HomeGroup, HomeTile, LauncherApp, SheetItem, TileMenu, ID};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;

/// The title on the bar of the phone's own Home.
pub const TITLE: &str = "IYAKKI";
/// The ids of the three groups.
pub const G_COMPUTERS: &str = "computers";
pub const G_CONNECT: &str = "connect";
pub const G_PHONE: &str = "phone";
/// The most computers shown and the longest name kept.
const MAX_COMPUTERS: usize = 24;
const MAX_NAME: usize = 40;
/// How much of a fingerprint the sheet shows.
const MAX_FINGERPRINT: usize = 16;
/// The text size the page may ask for (1x to 3x, as the OS offers).
const TEXT_MIN: f32 = 1.0;
const TEXT_MAX: f32 = 3.0;
/// The smallest and largest pane (the SDK's own bounds for a client's pane).
const PANE_MIN: f32 = 100.0;
const PANE_MAX: f32 = 4096.0;

/// A saved computer as the page knows it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Computer {
    pub id: String,
    pub name: String,
    /// How many things wait for the person there, when the phone knows (0: unknown or none; the page fills it from the watcher, F-MOB-28).
    pub waiting: u32,
    /// How the computer is opened: `mobile` (the Mobile view, the default) or `screen` (the Remote screen).
    pub view: String,
    /// What the sheet of a long press shows: the address, the start of the certificate's fingerprint and how it was reached (`directly`, `via the VPN`).
    pub address: String,
    pub fingerprint: String,
    pub via: String,
}

/// What the page knows, handed in as lines: `clock 14:05`, `vpn up`, `computer ID<TAB>NAME<TAB>WAITING<TAB>VIEW<TAB>ADDRESS<TAB>FINGERPRINT<TAB>VIA`
/// (the last four may be missing). Unknown lines are skipped.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Spec {
    pub clock: String,
    pub vpn_up: bool,
    pub computers: Vec<Computer>,
}

impl Spec {
    pub fn parse(text: &str) -> Spec {
        let mut s = Spec::default();
        for line in text.lines() {
            let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
            match word {
                "clock" => s.clock = rest.chars().filter(|c| c.is_ascii_digit() || *c == ':').take(5).collect(),
                "vpn" => s.vpn_up = rest == "up",
                "computer" if s.computers.len() < MAX_COMPUTERS => {
                    let mut f = rest.split('\t');
                    let id: String = f.next().unwrap_or("").chars().filter(|c| !c.is_control()).collect();
                    let name: String = f.next().unwrap_or("").chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
                    let waiting = f.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    let mut word = |max: usize| -> String { f.next().unwrap_or("").chars().filter(|c| !c.is_control()).take(max).collect() };
                    let view = if word(MAX_NAME) == "screen" { "screen".to_string() } else { "mobile".to_string() };
                    let (address, fingerprint, via) = (word(MAX_NAME), word(MAX_FINGERPRINT), word(MAX_NAME));
                    if !id.is_empty() {
                        s.computers.push(Computer { id, name: if name.is_empty() { "Computer".into() } else { name }, waiting, view, address, fingerprint, via });
                    }
                }
                _ => {}
            }
        }
        s
    }
}

fn tile(key: &str, label: &str, icon: &str) -> HomeTile {
    HomeTile { key: key.into(), label: label.into(), icon: icon.into(), accent: [0; 4], badge: 0, line: String::new() }
}

/// The phone's own Home as the launcher's data: the saved computers (when there are any), the ways to connect, the phone's own tiles.
pub fn local_home(spec: &Spec) -> HomeData {
    let mut groups = Vec::new();
    if !spec.computers.is_empty() {
        let tiles = spec.computers.iter().map(|c| HomeTile { badge: c.waiting, ..tile(&format!("computer:{}", c.id), &c.name, "system") }).collect();
        groups.push(HomeGroup { id: G_COMPUTERS.into(), label: "My computers".into(), tiles });
    }
    groups.push(HomeGroup {
        id: G_CONNECT.into(),
        label: "Connect to a computer".into(),
        tiles: vec![tile("local:scan", "Scan a code", "scan"), tile("local:address", "By address", "plus"), tile("local:find", "Find computers", "search"), tile("local:vpn", "VPN profile", "lock"), tile("local:paste", "Paste a link", "clipboard")],
    });
    groups.push(HomeGroup { id: G_PHONE.into(), label: "On this phone".into(), tiles: vec![tile("local:qr", "QR", "scan"), tile("local:clipboard", "Clipboard", "clipboard"), tile("local:files", "Files", "data"), tile("local:radio", "Radio", "radio")] });
    HomeData { machine: TITLE.into(), groups }
}

/// The menu a long press on a saved computer opens (F-MOB-90): its facts, how it opens, and Forget, which asks first.
pub fn computer_menu(c: &Computer) -> TileMenu {
    let mut lines = vec![format!("Opens as: {}", if c.view == "screen" { "Remote screen" } else { "Mobile view" })];
    if !c.address.is_empty() {
        lines.push(format!("Address: {}", c.address));
    }
    if !c.fingerprint.is_empty() {
        lines.push(format!("Fingerprint: {}", c.fingerprint));
    }
    if !c.via.is_empty() {
        lines.push(format!("Reached: {}", c.via));
    }
    let question = format!("Forget {}?", c.name);
    TileMenu {
        title: c.name.clone(),
        lines,
        // the other way to open it (one row, so the sheet fits a phone held sideways), then the page's menu for the rest
        items: vec![if c.view == "screen" { SheetItem::new("view:mobile", "Open as Mobile view") } else { SheetItem::new("view:screen", "Open as Remote screen") }, SheetItem::new("more", "More options"), SheetItem::new("forget", "Forget this computer").danger().confirm(&question, "Forget")],
    }
}

/// The sentence under "Connect to a computer".
pub fn connect_note(spec: &Spec) -> String {
    let vpn = if spec.vpn_up { "A VPN is on on this phone. " } else { "" };
    format!("{vpn}Code: Settings, Remote access, Connect a client.")
}

/// The phone's own Home: the launcher under the top bar, for one pane.
pub struct PhoneHome {
    chrome: Chrome,
    host: Host<LauncherApp>,
    spec: Spec,
    /// What the person asked for, oldest first: a tile's key, or a bar control's (`bar:sound`), or `app:leave`.
    asked: Vec<String>,
    /// The clock of the last heartbeat the page sent (`tick N`), for a page turn made by the bar.
    now_ms: u64,
}

impl PhoneHome {
    /// The Home for a pane of `w` by `h` units at the person's text size.
    pub fn new(spec: &str, w: f32, h: f32, text_scale: f32) -> PhoneHome {
        let spec = Spec::parse(spec);
        let (w, h) = (if w.is_finite() { w.clamp(PANE_MIN, PANE_MAX) } else { PANE_MIN }, if h.is_finite() { h.clamp(PANE_MIN, PANE_MAX) } else { PANE_MIN });
        let text = if text_scale.is_finite() { text_scale.clamp(TEXT_MIN, TEXT_MAX) } else { TEXT_MIN };
        let chrome = Chrome::new(BarData { clock: spec.clock.clone(), gear: false, ..BarData::os(TITLE) }, Look::default(), text, w, h);
        let (iw, ih) = chrome.inner_size();
        let mut host = Host::new(LauncherApp::new(local_home(&spec)).under_bar(), Look::default(), Arrangement::single(iw as u32, ih as u32), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        host.touch = true;
        host.text_scale = text;
        host.resize(iw, ih);
        host.app.set_group_note(G_CONNECT, &connect_note(&spec));
        for c in &spec.computers {
            host.app.set_tile_menu(&format!("computer:{}", c.id), computer_menu(c));
        }
        PhoneHome { chrome, host, spec, asked: Vec::new(), now_ms: 0 }
    }

    /// What the page knows changed (a computer was added, the minute turned): the same page stays on show.
    pub fn set(&mut self, spec: &str) {
        let spec = Spec::parse(spec);
        if spec != self.spec {
            self.host.app.set_data(local_home(&spec));
            self.host.app.set_group_note(G_CONNECT, &connect_note(&spec));
            for old in &self.spec.computers {
                if !spec.computers.iter().any(|c| c.id == old.id) {
                    self.host.app.set_tile_menu(&format!("computer:{}", old.id), TileMenu::default());
                }
            }
            for c in &spec.computers {
                self.host.app.set_tile_menu(&format!("computer:{}", c.id), computer_menu(c));
            }
            self.spec = spec;
        }
    }

    /// The bar follows the page: Back is there from the second page on (it goes one page back).
    fn fresh_bar(&mut self) {
        self.chrome.set(BarData { clock: self.spec.clock.clone(), back: self.host.app.page() > 0, gear: false, ..BarData::os(TITLE) });
    }

    /// The frame as display-list text.
    pub fn frame(&mut self) -> String {
        // the launcher clamps its page while it draws, so the bar is made after it
        let inner = self.host.record().to_text();
        self.fresh_bar();
        self.chrome.compose(&inner).unwrap_or(inner)
    }

    /// Apply a batch of the SDK's input lines (a finger, a key, the heartbeat, a new size) and give the next frame. A batch that cannot be
    /// read applies nothing and says why.
    pub fn input(&mut self, batch: &str) -> Result<String, String> {
        if let Some(t) = batch.lines().rev().find_map(|l| l.strip_prefix("tick ")).and_then(|t| t.parse::<u64>().ok()) {
            self.now_ms = t;
        }
        let (lines, taps) = self.chrome.route(batch);
        let (_, left) = iyakki_ui_sdk::wire::apply_batch(&mut self.host, &lines)?;
        for t in taps {
            match t {
                BarTap::Home => self.host.app.go_first(self.now_ms),
                BarTap::Back => self.back(),
                other => self.asked.push(other.key().to_string()),
            }
        }
        if left {
            self.back();
        }
        if self.host.app.take_sheet_opened() {
            self.asked.push("haptic".to_string());
        }
        if let Some((tile, step)) = self.host.app.take_picked() {
            if let Some(id) = tile.strip_prefix("computer:") {
                self.asked.push(match step.strip_prefix("view:") {
                    Some(view) => format!("view:{id}:{view}"),
                    None => format!("{step}:{id}"),
                });
            }
        }
        if let Some(key) = self.host.app.take_open() {
            self.asked.push(key);
        }
        Ok(self.frame())
    }

    /// One page back; on the first page the person leaves the app (`app:leave`: the shell decides what that means).
    fn back(&mut self) {
        if self.host.app.page() > 0 {
            let lines = "key left";
            let _ = iyakki_ui_sdk::wire::apply_batch(&mut self.host, lines);
        } else {
            self.asked.push("app:leave".to_string());
        }
    }

    /// What the person asked for since the last call, oldest first, one key a line (`local:scan`, `computer:ID`, `bar:sound`,
    /// `app:leave`); empty when nothing.
    pub fn take(&mut self) -> String {
        std::mem::take(&mut self.asked).join("\n")
    }

    /// True while the page slides in: the page asks for frames (a heartbeat each) until this is false.
    pub fn moving(&self) -> bool {
        self.host.app.sliding(self.now_ms) && self.host.app.wants_frames_now()
    }

    /// The page on show (0 is the first) and how many there are.
    pub fn page(&mut self) -> (usize, usize) {
        (self.host.app.page(), self.host.app.pages())
    }
}
