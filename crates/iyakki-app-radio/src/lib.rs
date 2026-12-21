//! RADIO as an SDK app (migration of the native tiles to the UI SDK, owner decision 2026-11-26): internet radio in a player of its own, as `UiApp`
//! over the [`RadioPort`]. It does what the RADIO tile (`iyakki-tile-radio`) does. Stations come from the person's own list, from the language
//! lists (one per tab, or the list down the left side on a wide pane) or from a directory search; the stations of the tab are a
//! [`ListView`] with a search filter (type to narrow the list, `L` or a tap on the field puts the keys there); one key or tap starts a station and the
//! music goes on in the background while other apps are used. The speaker question (another player holds the sound card), the certificate question
//! and the audio add-on button are here as in the tile, each as calls of the port.
//!
//! The app reads no clock and opens no stream, folder or socket: the player, the person's stations, the directory, the add-on test and the
//! audit log are the port's. The same source runs in the shell (as the person's choice, `iyakki-apps` `sdk_apps.rs`) and in the browser preview.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::effects;
use iyakki_ui_sdk::event::{Gesture, UiEvent, UiKey};
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::listview::{Item, ListStyle, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::path::Seg;
use iyakki_ui_sdk::radio::{fingerprint_groups, host_of, short_fingerprint, CertProblem, Holder, Lang, MediaKey, RadioPort, RadioState, Station, BANDS};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::treeview::TreeView;
use iyakki_ui_sdk::widgets;

pub mod form;
/// The languages and stations as the nodes of a `TreeView` (F-SDK-5702, slice 1).
mod tree;
#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-radio --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the RADIO tile (F-SDK-232). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `radio` domain (`tileradio.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["radio", "dock"];
use form::{Form, FormOut};

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "radio";
/// The two accents of the player, from the skin's accent pair (the theme's cyan and magenta unless the skin names others).
fn pair(m: &Metrics, th: &Theme) -> (Color, Color) {
    effects::accent_pair(m, th)
}

/// The accent the old tile had (its cyan); the Look may move it a little for contrast (`UiCx::accent`).
pub const ACCENT: Color = iyakki_ui_sdk::themecolours::RADIO;

/// One line of key help for the header.
pub const HINT: &str = "← → language · ↑↓ station · Enter play · P pause · Space stop · [ ] prev/next · + − volume · L filter stations · G filter languages";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 15] = [
    "Left / Right · My stations, then the languages (Tamil, Telugu, Malayalam, English, Hindi and more)",
    "Up / Down · choose a station      Enter or a tap · play it",
    "L or a tap on the Search field · filter this list by typing; Esc clears the filter",
    "G or a tap on the Search languages field · filter the language list at the left by name; Enter opens the first match, Esc clears the filter",
    "Space or s · stop (Space starts the chosen station when nothing plays)",
    "p · pause and carry on",
    "[ and ] · the previous and next station, played at once",
    "+ and − (or = and -) · volume; tap the bars on the player too",
    "a · keep the chosen station in My stations (in My stations: add your own)",
    "n · add your own station: a name and an MP3 stream address",
    "/ · search for a station by name, language or kind of music (the same search the chat's radio_search runs); the results are the last entry of the list",
    "t · when a station fails on its server's certificate: review it and decide whether to trust it (asks first)",
    "f · forget the certificate you trusted for the chosen station",
    "d · delete the chosen station from My stations (asks first)",
    "Esc · back to the apps; the music keeps playing in the background",
];

// ---- action numbers (a hit region's action; the two lists own 72 each from their base)
const A_PREV: u32 = 10;
const A_PLAY_STOP: u32 = 11;
const A_NEXT: u32 = 12;
const A_SEARCH: u32 = 13;
const A_ADD: u32 = 14;
const A_KEEP: u32 = 15;
const A_REMOVE: u32 = 16;
const A_FORGET: u32 = 17;
const A_REVIEW: u32 = 18;
const A_INSTALL: u32 = 19;
const A_BROWSE: u32 = 20;
const A_TAB_PREV: u32 = 21;
const A_TAB_NEXT: u32 = 22;
const A_SUBMIT: u32 = 30;
const A_CANCEL: u32 = 31;
const A_TRUST_CANCEL: u32 = 34;
const A_TRUST_OK: u32 = 35;
const A_SCRIM: u32 = 36;
/// The SDK dialog of the removal and speaker questions owns the numbers from here (`Dialog::actions`).
const A_DLG: u32 = 300;
const A_FIELD: u32 = 40;
const A_VOL: u32 = 200;
const A_TAB: u32 = 1000;
const LIST_BASE: u32 = 3000;
/// The actions of the languages-and-stations tree (F-SDK-5702); it takes `ACTIONS` ids from here.
const TREE_BASE: u32 = 4000;

// ---- named proportions (a number in text sizes or in base units that grows with the person's text size)
const PAD_TOP: f32 = 10.0;
const NAV_MIN_W: f32 = 760.0;
const NAV_W: f32 = 230.0;
const NAV_SHARE: f32 = 0.26;
const TAB_H: f32 = 32.0;
const TAB_PAD: f32 = 14.0;
const SHORT_H: f32 = 600.0;
const DIAL_D: f32 = 120.0;
const DIAL_SHORT_D: f32 = 76.0;
const NARROW_CARD_W: f32 = 420.0;
const TRANSPORT: f32 = 46.0;
const VOL_EM: f32 = 10.0;
const VOL_MIN: f32 = 10.0;
const VOL_STEP: f32 = 1.1;
const VOL_BARS: usize = 20;
// The proportions of the first Radio page (the old tile): a level display about a hundred points tall, a volume of twenty bars that is
// 80 to 260 points wide beside the transport (never a strip across the card), gaps between bars, a halo behind each level bar and a cap on top.
const LEVEL_H: f32 = 100.0;
const VOL_MIN_W: f32 = 80.0;
const VOL_MAX_W: f32 = 260.0;
const VOL_GAP: f32 = 3.0;
const LEVEL_GAP: f32 = 4.0;
const HALO_ALPHA: u8 = 40;
const CAP_ALPHA: u8 = 170;
const CAP_H: f32 = 2.0;
const CAP_LIFT: f32 = 5.0;
const HALO_RADIUS_LINES: f32 = 3.0;
const BAR_RADIUS_LINES: f32 = 2.0;
const BOTH_SIDES: f32 = 2.0;
const TUNER_H: f32 = 22.0;
const MAX_MINOR_TICKS: usize = 400;
const SPIN: f32 = 0.0008;
const MARQUEE: f32 = 0.03;
const TRANSPORT_N: f32 = 3.0;
const TICKS: usize = 36;
const HALO_BASE: f32 = 20.0;
const HALO_GAIN: f32 = 30.0;
const FORM_W: f32 = 640.0;
const FIELD_H: f32 = 38.0;
const TRUST_W: f32 = 680.0;
const SCRIM: u8 = 170;
const WARN_LINES: usize = 8;
const DECAY: f32 = 0.035;
/// A station's list row is its index in the tab's stations; the nav list's row is the tab number.
const FOOT_ROWS: f32 = 3.0;
/// How much the player card glows while nothing plays, and the least while it plays (more with the sound level).
const GLOW_IDLE: f32 = 0.15;
const GLOW_PLAYING: f32 = 0.35;

/// The part of the player the screen reads, asked of the port after every event (never in `view`).
#[derive(Clone)]
struct Snap {
    state: RadioState,
    active: bool,
    paused: bool,
    volume: u8,
    levels: [f32; BANDS],
    notice: Option<String>,
    problem: Option<CertProblem>,
    addon: bool,
    failure_needs_addon: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FormKind {
    Add,
    Find,
}

enum Mode {
    Browse,
    Form(FormKind, Form),
    ConfirmDelete(String),
    /// A station waits for the answer to "Browser is playing. Stop it so the radio can play?".
    Hold { station: Station, holder: Holder, stopping: bool },
    /// The person is asked whether to trust a station's server certificate. `focus` 0 is Cancel (where the dialog starts), 1 is Trust.
    /// Nothing is stored unless the person chooses Trust.
    Trust { problem: CertProblem, focus: usize },
    /// A search is running (the internet directory can be slow); Esc gives it up.
    Searching { words: String },
}

pub struct RadioApp {
    port: Box<dyn RadioPort>,
    /// The background reader of the player's state (never block the UI thread); asked for at the first heartbeat.
    bg: Option<iyakki_ui_sdk::bgradio::BgRadio>,
    bg_asked: bool,
    langs: Vec<Lang>,
    mine: Vec<Station>,
    /// What the last search found; the entry after the languages while there is one.
    found: Option<Vec<Station>>,
    /// Tab 0 is the person's own stations; tabs 1 to n are the languages; the search results come last.
    tab: usize,
    mode: Mode,
    /// The SDK dialog of the open question (removal or speaker) and what it was made for, so it is made again only when the question changes.
    dlg: Option<Dialog>,
    dlg_for: String,
    status: Option<(String, bool)>,
    /// What the level display shows: the real levels with a slower fall.
    peaks: [f32; BANDS],
    /// The station that could not start for lack of the audio add-on; it is tried again once the add-on is installed.
    retry: Option<Station>,
    /// The person pressed "Install audio add-on": the shell opens the installer (`take_request`).
    install: bool,
    /// The languages and their stations as a tree with a search over their names (F-SDK-5702, drawn by F-SDK-8701): My stations and the search results are
    /// pinned roots, a language is a branch with its stations below it, a count on each. It is the languages' pane of a wide window and the search of a narrow one.
    /// To remove: this field, `tree.rs` and the `tree_*` methods (the old languages' list was a `ListView` called `nav`).
    tree: TreeView,
    list: ListView,
    /// The stations of the tab; a list row's id is its index here.
    stations: Vec<Station>,
    filter_focus: bool,
    /// The keys are in the languages' search field (`g` or a tap on it).
    lang_focus: bool,
    snap: Snap,
    /// What the list rows were built from (the station on air, the add-on), so they are built again when it changes.
    sig: (Option<String>, bool),
    /// Where the languages list ends on the right (0 when it is not drawn): a finger drag that begins left of it moves that list, else the stations.
    nav_right: f32,
    /// The finger drag in progress began over the languages list.
    drag_nav: bool,
    /// Where the pointer was last: the wheel scrolls the list under it, the languages on the left or the stations.
    pointer_x: f32,
    /// A deferred app has not asked the port for its starting point yet (the first heartbeat does).
    lazy: bool,
}

fn with_alpha(c: Color, a: u8) -> Color {
    [c[0], c[1], c[2], a]
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2]), f(a[3], b[3])]
}

fn circle(c: &mut dyn Canvas, x: f32, y: f32, r: f32, col: Color) {
    c.rrect(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, col);
}

fn ring(c: &mut dyn Canvas, x: f32, y: f32, r: f32, width: f32, col: Color) {
    c.outline(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, width, col);
}

/// The lines of `text` that fit `max_w`, broken at spaces (a word wider than the line is broken where it must be).
fn wrap(c: &mut dyn Canvas, size: f32, text: &str, style: TextStyle, max_w: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let mut word = word.to_string();
        loop {
            let t = if cur.is_empty() { word.clone() } else { format!("{cur} {word}") };
            if c.measure(size, &t, style) <= max_w {
                cur = t;
                break;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                continue;
            }
            // one word wider than the line: cut it
            let mut cut = 1;
            let chars: Vec<char> = word.chars().collect();
            while cut < chars.len() && c.measure(size, &chars[..cut + 1].iter().collect::<String>(), style) <= max_w {
                cut += 1;
            }
            lines.push(chars[..cut].iter().collect());
            word = chars[cut..].iter().collect();
            if word.is_empty() {
                break;
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn hold_audit(p: &mut dyn RadioPort, action: &str, found: &Holder, outcome: &str) {
    p.audit(action, &format!("{} {outcome}", found.audit_kind()));
}

impl RadioApp {
    pub fn new(port: Box<dyn RadioPort>) -> RadioApp {
        let mut a = RadioApp::deferred(port);
        a.lazy = false;
        a.load();
        a
    }

    /// The app over a port that is not asked yet: the first heartbeat asks for the person's stations, the languages and the player. A WASM tile starts like
    /// this, because its door to the core opens with the first event, not while the module is being made.
    pub fn deferred(port: Box<dyn RadioPort>) -> RadioApp {
        let (mine, langs): (Vec<Station>, Vec<Lang>) = (Vec::new(), Vec::new());
        let tab = 0;
        let snap = Snap { state: RadioState::Idle, active: false, paused: false, volume: 0, levels: [0.0; BANDS], notice: None, problem: None, addon: true, failure_needs_addon: false };
        let mut list = ListView::new(LIST_BASE, Select::Single);
        list.style = ListStyle::Cards;
        // the tree's search reads the names of languages and stations only (never the counts); My stations and the search results stay under any filter
        let mut tree = TreeView::new(TREE_BASE, Select::Single);
        tree.name_only = true;
        tree.pick.searchable = true;
        tree.pick.filter_ring = false;
        tree.search_label = "Search languages".into();
        tree.heading = "LANGUAGES".into();
        tree.chosen_detail_muted = true;
        tree.foot_button = Some(("+ Add station (n)".into(), A_ADD));
        RadioApp { port, bg: None, bg_asked: false, langs, mine, found: None, tab, mode: Mode::Browse, dlg: None, dlg_for: String::new(), status: None, peaks: [0.0; BANDS], retry: None, install: false, tree, list, stations: Vec::new(), filter_focus: false, lang_focus: false, snap, sig: (None, true), nav_right: 0.0, drag_nav: false, pointer_x: f32::INFINITY, lazy: true }
    }

    /// Ask the port for what the screen starts from (the person's stations, the languages, the player).
    fn load(&mut self) {
        self.mine = self.port.mine();
        self.langs = self.port.languages();
        self.tab = if self.mine.is_empty() { 1.min(self.langs.len()) } else { 0 };
        self.refresh_snap();
        self.refresh_nav();
        self.rebuild_list();
        self.sync_nav();
    }

    /// What the app shows before the shell has given it the core's port: nothing of the person's own, two empty languages.
    pub fn empty() -> RadioApp {
        RadioApp::new(Box::new(iyakki_ui_sdk::radio::MemRadio::with_languages(Vec::new())))
    }

    // ---- what a test or a host may ask
    pub fn tab(&self) -> usize {
        self.tab
    }
    /// The entries after My stations: the languages, then the search results while there are some.
    pub fn tabs(&self) -> usize {
        self.base_tabs() + usize::from(self.found.is_some())
    }
    /// My stations and the languages (the search results come after them).
    pub fn base_tabs(&self) -> usize {
        1 + self.langs.len()
    }
    pub fn tab_name(&self) -> String {
        self.name_of(self.tab)
    }
    fn name_of(&self, t: usize) -> String {
        if t == 0 {
            "My stations".into()
        } else if t >= self.base_tabs() {
            "Search results".into()
        } else {
            self.langs[t - 1].name.clone()
        }
    }
    /// The names of the stations on this tab, in order (all of them, whatever the filter shows).
    pub fn station_names(&self) -> Vec<String> {
        self.stations.iter().map(|s| s.name.clone()).collect()
    }
    /// The names of the stations the filter keeps.
    pub fn shown_names(&self) -> Vec<String> {
        self.list.shown()
    }
    pub fn filter_text(&self) -> &str {
        self.list.pick.filter()
    }
    pub fn filter_has_keys(&self) -> bool {
        self.filter_focus
    }
    pub fn status_text(&self) -> Option<&str> {
        self.status.as_ref().map(|s| s.0.as_str())
    }
    /// The name of what is open over the player: `browse`, `add`, `find`, `confirm`, `hold`, `trust` or `search`.
    pub fn mode_name(&self) -> &'static str {
        match &self.mode {
            Mode::Browse => "browse",
            Mode::Form(FormKind::Add, _) => "add",
            Mode::Form(FormKind::Find, _) => "find",
            Mode::ConfirmDelete(_) => "confirm",
            Mode::Hold { .. } => "hold",
            Mode::Trust { .. } => "trust",
            Mode::Searching { .. } => "search",
        }
    }
    /// The question the speaker dialog asks, while it is open.
    pub fn hold_question(&self) -> Option<String> {
        match &self.mode {
            Mode::Hold { holder, .. } => Some(holder.question("the radio")),
            _ => None,
        }
    }
    /// The focus of the certificate question (0 Cancel, 1 Trust), while it is open.
    pub fn trust_focus(&self) -> Option<usize> {
        match &self.mode {
            Mode::Trust { focus, .. } => Some(*focus),
            _ => None,
        }
    }
    /// The reason a form still open gives for not saving.
    pub fn form_error(&self) -> Option<&str> {
        match &self.mode {
            Mode::Form(_, f) => f.error.as_deref(),
            _ => None,
        }
    }
    /// The station under the cursor of the list (the one `Enter`, `a`, `d` and `f` act on).
    pub fn cursor_station(&self) -> Option<Station> {
        let id = self.list.cursor_id()?;
        self.stations.get(id.parse::<usize>().ok()?).cloned()
    }
    /// The peaks of the level display (for a test).
    pub fn peaks(&self) -> [f32; BANDS] {
        self.peaks
    }

    // ---- the languages and stations as a tree (F-SDK-5702, slice 1; drawn by F-SDK-8701)
    /// The rows the tree shows now: My stations, the languages (a count on each) and, below an open branch, its stations; with a filter, what matches.
    pub fn tree_rows(&self) -> Vec<iyakki_ui_sdk::treeview::Row> {
        self.tree.rows()
    }
    /// Put text in the tree's search (the names of languages and stations only; the counts are not searched). Empty clears it.
    pub fn tree_filter(&mut self, text: &str) {
        self.tree.set_filter(text);
    }
    /// Open a branch of the tree by its id (`my`, `lang/<i>`, `found`).
    pub fn tree_open(&mut self, id: &str) {
        self.tree.expand(id);
    }
    pub fn tree_is_open(&self, id: &str) -> bool {
        self.tree.is_open(id)
    }
    /// What a row of the tree stands for: the tab and, for a station, its index in that tab's list. `None` for an id that is not of this tree.
    pub fn tree_target(&self, id: &str) -> Option<(usize, Option<usize>)> {
        tree::target(id, self.base_tabs())
    }
    /// The id of the row the tree's cursor is on (`my`, `lang/<i>`, `found` or a station below one: `lang/<i>/<j>`).
    pub fn tree_cursor(&self) -> Option<String> {
        self.tree.cursor_id()
    }
    /// Build the tree again from the lists (the open branches are kept for the ids that are still there).
    fn refresh_tree(&mut self) {
        let on = self.on_air();
        self.tree.set_roots(tree::nodes(&self.langs, &self.mine, self.found.as_deref(), on.as_deref()));
    }

    // ---- the lists
    fn tab_stations(&self) -> Vec<Station> {
        if self.tab == 0 {
            self.mine.clone()
        } else if self.tab >= self.base_tabs() {
            self.found.clone().unwrap_or_default()
        } else {
            self.langs[self.tab - 1].stations.iter().map(|(n, u)| Station::new(n, u)).collect()
        }
    }

    /// The station as it is kept in My stations: with the certificate its owner approved, when there is one.
    fn with_pin(&self, st: &Station) -> Station {
        match self.mine.iter().find(|m| m.name == st.name && m.url == st.url) {
            Some(m) => Station { cert_pin: m.cert_pin.clone(), ..st.clone() },
            None => st.clone(),
        }
    }

    /// The station a certificate question is about (kept ones first, then the presets).
    fn station_named(&self, name: &str) -> Option<Station> {
        self.mine.iter().cloned().chain(self.langs.iter().flat_map(|l| l.stations.iter().map(|(n, u)| Station::new(n, u)))).find(|s| s.name == name)
    }

    fn on_air(&self) -> Option<String> {
        match &self.snap.state {
            RadioState::Playing { station, .. } | RadioState::Connecting(station) => Some(station.clone()),
            _ => None,
        }
    }

    /// Build the rows of the list from the stations of the tab: the name, and as the dimmed detail what the person should know about it.
    fn rebuild_list(&mut self) {
        self.stations = self.tab_stations();
        let on = self.on_air();
        let addon_missing = !self.snap.addon;
        let kept: Vec<String> = self.mine.iter().map(|m| m.url.clone()).collect();
        let mut items = Vec::with_capacity(self.stations.len());
        for i in 0..self.stations.len() {
            let st = self.stations[i].clone();
            let mut parts: Vec<&str> = Vec::new();
            if on.as_deref() == Some(st.name.as_str()) {
                parts.push("on air");
            }
            if self.with_pin(&st).cert_pin.is_some() {
                parts.push("trusted certificate");
            } else if self.tab > 0 && kept.contains(&st.url) {
                parts.push("in My stations");
            }
            if addon_missing && self.port.url_needs_addon(&st.url) {
                parts.push("needs audio add-on");
            }
            let detail = parts.join(" · ");
            let active = on.as_deref() == Some(st.name.as_str());
            items.push(Item::new(&i.to_string(), &st.name).with_detail(&detail).with_sub(&st.url).with_number(&format!("{:02}", i + 1)).with_active(active));
        }
        self.list.set_items(items);
        self.sig = (on, self.snap.addon);
    }

    /// Build the tree again from the lists (the name `refresh_nav` is kept for its callers: it was the languages' list before the tree was drawn).
    fn refresh_nav(&mut self) {
        self.refresh_tree();
        self.update_nav_foot();
    }

    /// The foot of the languages' panel says how many languages the filter keeps ("2 of 5") while there is a filter.
    fn update_nav_foot(&mut self) {
        self.tree.foot_text = Some(format!("{} of {} languages", self.kept_languages().len(), self.langs.len()));
    }

    /// The tabs of the languages the filter keeps (a language is kept when its name or the name of one of its stations has the text), in order.
    fn kept_languages(&self) -> Vec<usize> {
        self.tree.rows().iter().filter(|r| r.depth == 0).filter_map(|r| tree::target(&r.id, self.base_tabs()).map(|(t, _)| t)).filter(|t| (1..self.base_tabs()).contains(t)).collect()
    }

    /// The languages' search as the chat tool runs it: set the filter, say which languages are kept ("n of total"), and with `open` open the first. The
    /// keys stay where they were (the tool is not the person typing).
    fn language_search(&mut self, words: &str, open: bool) -> String {
        self.tree.set_filter(words);
        self.update_nav_foot();
        self.sync_nav();
        let shown = self.shown_languages();
        let total = self.langs.len();
        if shown.is_empty() && !words.trim().is_empty() {
            return format!("0 of {total} languages: no language holds that text.");
        }
        let mut out = format!("{} of {total} languages: {}.", shown.len(), shown.join(", "));
        if open && !words.trim().is_empty() {
            if let Some(t) = self.kept_languages().first().copied() {
                self.set_tab(t);
                out.push_str(&format!(" Opened {}.", self.name_of(t)));
            }
        }
        out
    }

    /// The languages the filter keeps, by name.
    pub fn shown_languages(&self) -> Vec<String> {
        self.kept_languages().into_iter().map(|t| self.name_of(t)).collect()
    }
    /// What is typed in the languages' search field.
    pub fn language_filter(&self) -> &str {
        self.tree.pick.filter()
    }
    /// Whether the keys are in the languages' search field.
    pub fn language_filter_has_keys(&self) -> bool {
        self.lang_focus
    }
    /// The language (or My stations, or the search results) the languages' cursor is on; on a station it is the one the station is under.
    pub fn language_cursor(&self) -> Option<String> {
        let id = self.tree.cursor_id()?;
        tree::target(&id, self.base_tabs()).map(|(t, _)| self.name_of(t))
    }

    /// The id of the tree's branch of a tab.
    fn branch_id(&self, t: usize) -> String {
        if t == 0 {
            "my".into()
        } else if t >= self.base_tabs() {
            "found".into()
        } else {
            format!("lang/{}", t - 1)
        }
    }

    /// With a filter the cursor goes to the first language it keeps (not to My stations, which stays at the top), so Enter opens the first match.
    fn cursor_to_first_match(&mut self) {
        if self.tree.pick.filter().is_empty() {
            return;
        }
        let rows = self.tree.rows();
        if let Some(p) = rows.iter().position(|r| r.depth == 0 && tree::target(&r.id, self.base_tabs()).is_some_and(|(t, _)| (1..self.base_tabs()).contains(&t))) {
            self.tree_cursor_to(p);
        }
    }

    fn tree_cursor_to(&mut self, row: usize) {
        self.tree.cursor_to_row(row);
    }

    /// Put the tree's choice and cursor on the tab's branch and keep it in view.
    fn sync_nav(&mut self) {
        let id = self.branch_id(self.tab);
        self.tree.select(&id);
        // the row of the tab among the rows the filter keeps (it may be hidden by the filter: the cursor stays then)
        let rows = self.tree.rows();
        if let Some(p) = rows.iter().position(|r| r.id == id) {
            self.tree_cursor_to(p);
        }
        let _ = self.tree.take_changed();
    }

    fn cursor_to(&mut self, row: usize) {
        if row > 0 {
            self.list.pick.cursor = row - 1;
            self.list.key(UiKey::Down);
        } else {
            self.list.pick.cursor = 0;
            self.list.key(UiKey::Up);
        }
    }

    fn set_tab(&mut self, t: usize) {
        self.tab = t.min(self.tabs() - 1);
        self.filter_focus = false;
        self.lang_focus = false;
        self.list.set_filter("");
        self.rebuild_list();
        self.cursor_to(0);
        self.sync_nav();
    }

    fn reload(&mut self) {
        self.mine = self.port.mine();
        self.refresh_nav();
        self.rebuild_list();
    }

    fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some((text.into(), ok));
    }

    // ---- the player
    /// What the screen shows of the player now (the last snapshot it took).
    pub fn shown_state(&self) -> &RadioState {
        &self.snap.state
    }

    /// The exact state now, in one call of the port (after a press, a key or an action). Answers the background reader took before this are dropped.
    fn refresh_snap(&mut self) {
        let s = self.port.snapshot();
        if let Some(bg) = &self.bg {
            bg.invalidate();
        }
        self.take_snap(s);
    }

    fn take_snap(&mut self, s: iyakki_ui_sdk::bgradio::RadioSnapshot) {
        self.snap = Snap { active: s.active, paused: s.paused, volume: s.volume, levels: s.levels, notice: s.notice, addon: s.addon_installed, state: s.state, problem: s.cert_problem, failure_needs_addon: s.failure_needs_addon };
    }

    /// The heartbeat's read: the newest answer of the background reader, taken without waiting (the screen keeps what it has when there is none
    /// yet). A port that cannot be read from another thread (a fake, a WASM tile) is asked directly, once.
    fn refresh_snap_heartbeat(&mut self) {
        if !self.bg_asked {
            self.bg_asked = true;
            self.bg = self.port.snapshot_reader().and_then(iyakki_ui_sdk::bgradio::BgRadio::start);
        }
        match &self.bg {
            Some(bg) => {
                if let Some(s) = bg.latest().filter(|s| s.served) {
                    self.take_snap(s);
                }
            }
            None => self.refresh_snap(),
        }
    }

    /// Ask the port again and follow it: a search that finished, a stop that ended, the add-on that arrived, the row of the station on air.
    fn refresh(&mut self) {
        self.refresh_from(false)
    }

    /// `heartbeat`: the periodic look (the player is read through the background reader); otherwise something was pressed and the read is exact.
    fn refresh_from(&mut self, heartbeat: bool) {
        self.poll_search();
        self.poll_hold();
        if heartbeat {
            self.refresh_snap_heartbeat();
        } else {
            self.refresh_snap();
        }
        // back from the installer with the add-on in place: the station that waited is tried again
        if self.retry.is_some() && self.snap.addon {
            if let Some(st) = self.retry.take() {
                self.play_station(&st);
                self.refresh_snap();
            }
        }
        if self.sig != (self.on_air(), self.snap.addon) {
            let on = self.on_air();
            let station_changed = self.sig.0 != on;
            self.rebuild_list();
            self.refresh_tree();
            // the language of the station that came on air is opened (once, so a person may fold it afterwards)
            if let (true, Some(name)) = (station_changed, on) {
                if let Some(branch) = tree::branch_of_on_air(&self.langs, &self.mine, &name) {
                    self.tree.expand(&branch);
                }
            }
        }
    }

    fn play_station(&mut self, st: &Station) {
        let host = host_of(&st.url);
        if !self.port.allows_host(&host) {
            self.say(format!("Your account may not reach {host}."), false);
            return;
        }
        // another player of IYAKKI holds the speaker and would lock this one out (or the browser's page plays): ask first
        if let Some(found) = self.port.holder() {
            hold_audit(&mut *self.port, "radio.sound.ask", &found, "asked");
            self.mode = Mode::Hold { station: st.clone(), holder: found, stopping: false };
            return;
        }
        self.start_station(st);
    }

    fn start_station(&mut self, st: &Station) {
        let st = self.with_pin(st);
        let host = host_of(&st.url);
        self.retry = None;
        self.port.audit("radio.play", &host);
        self.port.play(&st);
        self.status = None;
    }

    fn play_selected(&mut self) {
        if let Some(st) = self.cursor_station() {
            self.play_station(&st);
        }
    }

    fn toggle_play(&mut self) {
        if self.port.is_active() {
            self.port.stop();
        } else {
            self.play_selected();
        }
    }

    /// Move to the previous (-1) or next (1) station among the rows shown and play it.
    fn step(&mut self, d: i32) {
        let n = self.list.rows().len() as i32;
        if n == 0 {
            return;
        }
        let row = (self.list.pick.cursor as i32 + d).rem_euclid(n) as usize;
        self.cursor_to(row);
        self.play_selected();
    }

    /// A key of a keyboard or headset that acts on the player (the shell's media keys); false when the app is busy with a question.
    pub fn media_key(&mut self, k: MediaKey) -> bool {
        if !matches!(self.mode, Mode::Browse) {
            return false;
        }
        match k {
            MediaKey::PlayPause => {
                if !self.port.resume() && !self.port.pause() {
                    self.play_selected();
                }
            }
            MediaKey::Next => self.step(1),
            MediaKey::Prev => self.step(-1),
            MediaKey::Stop => self.port.stop(),
        }
        self.refresh();
        true
    }

    fn poll_hold(&mut self) {
        let Mode::Hold { station, holder, stopping: true } = &self.mode else { return };
        let (station, holder) = (station.clone(), holder.clone());
        let Some(r) = self.port.stop_answer() else { return };
        self.mode = Mode::Browse;
        match r {
            Ok(m) => {
                hold_audit(&mut *self.port, "radio.sound.stopped", &holder, &m);
                self.start_station(&station);
            }
            Err(e) => {
                hold_audit(&mut *self.port, "radio.sound.stopfailed", &holder, &e);
                self.say(format!("{} {e}", holder.says), false);
            }
        }
    }

    /// The SDK dialog of the open question: make it when the question changed (or has none), keep it busy while the speaker is being freed.
    fn sync_dialog(&mut self) {
        let (key, make): (String, Option<Dialog>) = match &self.mode {
            Mode::ConfirmDelete(n) => (
                format!("confirm:{n}"),
                Some(Dialog::ask(A_DLG, &format!("Remove {n}?"), "It is taken out of My stations. Press y to confirm, or Esc to cancel.", "Yes, remove", true)),
            ),
            Mode::Hold { holder, .. } => {
                let q = holder.question("the radio");
                let footer = Footer::Custom(vec![
                    FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"),
                    FooterButton::new("Keep it", "keep", FooterRole::Secondary).with_key_hint("n"),
                    FooterButton::new("Stop it", "stop", FooterRole::Primary).with_key_hint("y"),
                ]);
                (format!("hold:{q}"), Some(Dialog::with_footer(A_DLG, &q, footer).text("y or Enter stops it, n keeps it, Esc cancels.").modal_strict()))
            }
            _ => (String::new(), None),
        };
        if key != self.dlg_for {
            self.dlg_for = key;
            self.dlg = make;
        }
        let stopping = matches!(self.mode, Mode::Hold { stopping: true, .. });
        if let Some(d) = &mut self.dlg {
            d.set_busy(stopping.then_some("Stopping..."));
        }
    }

    /// What the SDK dialog answered to this event (`confirm`, `cancel`, `stop`, `keep`), if it did.
    fn dialog_answer(&mut self, ev: &UiEvent) -> Option<String> {
        self.sync_dialog();
        let d = self.dlg.as_mut()?;
        let r = match ev {
            UiEvent::Action(a) if d.owns(*a) => d.action(*a),
            UiEvent::Key(k) => d.key(*k),
            UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) => Some(id),
            DialogEvent::Cancel => Some("cancel".to_string()),
            _ => None,
        }
    }

    fn hold_answer(&mut self, stop: Option<bool>) {
        let Mode::Hold { holder, stopping, .. } = &mut self.mode else { return };
        if *stopping {
            return;
        }
        let found = holder.clone();
        match stop {
            Some(true) => {
                *stopping = true;
                hold_audit(&mut *self.port, "radio.sound.stop", &found, "asked");
                self.port.stop_holder(&found, 3);
            }
            Some(false) => {
                hold_audit(&mut *self.port, "radio.sound.keep", &found, "kept");
                self.say(format!("{} The radio was not started.", found.says), false);
                self.mode = Mode::Browse;
            }
            None => {
                hold_audit(&mut *self.port, "radio.sound.cancel", &found, "cancelled");
                self.mode = Mode::Browse;
            }
        }
    }

    // ---- the certificate question
    fn open_trust(&mut self) {
        if let (RadioState::Failed { station, .. }, Some(problem)) = (self.snap.state.clone(), self.snap.problem.clone()) {
            if problem.station == station && problem.trustable {
                self.mode = Mode::Trust { problem, focus: 0 };
            }
        }
    }

    fn confirm_trust(&mut self, problem: &CertProblem) {
        self.mode = Mode::Browse;
        let Some(base) = self.station_named(&problem.station) else {
            self.say("That station is not in your lists any more.", false);
            return;
        };
        match self.port.trust(&base, problem) {
            Ok(st) => {
                self.port.audit("radio.trust", &format!("{} sha256 {}", problem.host, short_fingerprint(&problem.sha256)));
                self.reload();
                self.start_station(&st);
                self.say(format!("Trusting the certificate of {} for {} only. It is asked about again when the certificate is renewed.", problem.host, st.name), true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Forget the approved certificate of the chosen station.
    fn forget_trust(&mut self) {
        let Some(st) = self.cursor_station() else { return };
        let Some(pin) = self.with_pin(&st).cert_pin else { return };
        match self.port.forget_trust(&st.name) {
            Ok(_) => {
                self.port.audit("radio.trust.revoked", &format!("{} sha256 {}", pin.host, short_fingerprint(&pin.sha256)));
                self.reload();
                self.say(format!("{} no longer trusts the certificate of {}.", st.name, pin.host), true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn trust_event(&mut self, ev: &UiEvent) {
        let Mode::Trust { problem, focus } = &mut self.mode else { return };
        let answer = match ev {
            UiEvent::Action(A_TRUST_CANCEL) | UiEvent::Key(UiKey::Esc) => Some(false),
            UiEvent::Action(A_TRUST_OK) => Some(true),
            UiEvent::Key(UiKey::Enter) => Some(*focus == 1),
            UiEvent::Key(UiKey::Left | UiKey::Right | UiKey::Tab | UiKey::Up | UiKey::Down) => {
                *focus = 1 - *focus;
                None
            }
            _ => None,
        };
        match answer {
            Some(true) => {
                let problem = problem.clone();
                self.confirm_trust(&problem);
            }
            Some(false) => {
                self.mode = Mode::Browse;
                self.say("Nothing was trusted.", true);
            }
            None => {}
        }
    }

    // ---- search and the person's own list
    fn find_form() -> Form {
        Form::new("Find a station").text("Words", "", "a name, a language or a kind of music: tamil, jazz, BBC")
    }

    fn new_form() -> Form {
        Form::new("Add your own station").text("Name", "", "e.g. Jazz FM").text("Stream address", "", "https://stream.example.org/live.mp3")
    }

    /// Start looking for what the form holds: the internet directory can take seconds, so the answer is asked for on later events.
    fn start_search(&mut self, words: &str) {
        let words = words.trim().to_string();
        if words.is_empty() {
            self.say("Type a name, a language or a kind of music to search for.", false);
            self.mode = Mode::Browse;
            return;
        }
        self.port.audit("radio.search", "stations");
        self.port.search(&words);
        self.mode = Mode::Searching { words };
    }

    /// The search finished: its stations become the last entry of the list and are chosen.
    fn poll_search(&mut self) {
        let Mode::Searching { words } = &self.mode else { return };
        let Some((found, note)) = self.port.search_answer() else { return };
        let words = words.clone();
        self.mode = Mode::Browse;
        let n = found.len();
        let mut msg = if n == 0 { format!("No station matches \u{201c}{words}\u{201d}.") } else { format!("{n} station{} for \u{201c}{words}\u{201d}: Enter plays one, a keeps it in My stations.", if n == 1 { "" } else { "s" }) };
        if let Some(note) = note {
            msg.push(' ');
            msg.push_str(&note);
        }
        let mut stations: Vec<Station> = Vec::new();
        for (name, url) in found {
            if !stations.iter().any(|s| s.name == name && s.url == url) {
                stations.push(Station::new(&name, &url));
            }
        }
        self.found = Some(stations);
        self.refresh_nav();
        self.set_tab(self.base_tabs());
        self.say(msg, n > 0);
    }

    /// Keep the chosen preset in My stations (in My stations itself: ask for a station of the person's own).
    fn keep_selected(&mut self) {
        if self.tab == 0 {
            self.mode = Mode::Form(FormKind::Add, Self::new_form());
            return;
        }
        let Some(st) = self.cursor_station() else { return };
        match self.port.add(&st.name, &st.url) {
            Ok(st) => {
                self.port.audit("radio.add", &host_of(&st.url));
                self.reload();
                self.say(format!("{} is in My stations.", st.name), true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn ask_remove(&mut self) {
        if self.tab == 0 {
            if let Some(s) = self.cursor_station() {
                self.mode = Mode::ConfirmDelete(s.name);
            }
        }
    }

    fn remove_confirmed(&mut self, name: &str) {
        let host = self.mine.iter().find(|s| s.name == name).map(|s| host_of(&s.url)).unwrap_or_default();
        match self.port.remove(name) {
            Ok(()) => {
                self.port.audit("radio.remove", &host);
                self.say(format!("Removed {name}."), true);
            }
            Err(e) => self.say(e, false),
        }
        self.reload();
    }

    fn install_addon(&mut self) {
        if let RadioState::Failed { station, .. } = self.snap.state.clone() {
            if self.snap.failure_needs_addon {
                self.retry = self.stations.iter().chain(self.mine.iter()).find(|s| s.name == station).cloned();
                self.install = true;
            }
        }
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Mode::Form(kind, form) = &mut self.mode else { return };
        let kind = *kind;
        let out = match ev {
            UiEvent::Key(k) => form.key(*k),
            UiEvent::Text(t) => {
                form.insert(t);
                FormOut::None
            }
            UiEvent::Action(A_SUBMIT) => FormOut::Submit,
            UiEvent::Action(A_CANCEL) => FormOut::Cancel,
            UiEvent::Action(a) if (A_FIELD..A_FIELD + 8).contains(a) => {
                form.focus_at((*a - A_FIELD) as usize);
                FormOut::None
            }
            _ => FormOut::None,
        };
        match out {
            FormOut::Cancel => self.mode = Mode::Browse,
            FormOut::Submit => {
                let (v0, v1) = (form.value(0), form.value(1));
                match kind {
                    FormKind::Find => self.start_search(&v0),
                    FormKind::Add => match self.port.add(&v0, &v1) {
                        Ok(st) => {
                            self.port.audit("radio.add", &host_of(&st.url));
                            self.mode = Mode::Browse;
                            self.mine = self.port.mine();
                            self.refresh_nav();
                            self.set_tab(0);
                            let at = self.stations.iter().position(|s| s.name == st.name).unwrap_or(0);
                            self.cursor_to(at);
                            self.say(format!("Added {}. Press Enter to play it.", st.name), true);
                        }
                        Err(e) => {
                            if let Mode::Form(_, f) = &mut self.mode {
                                f.error = Some(e);
                            }
                        }
                    },
                }
            }
            FormOut::None => {}
        }
    }

    // ---- events
    fn handle(&mut self, ev: &UiEvent) -> Flow {
        match &self.mode {
            Mode::Searching { .. } => {
                // Esc (or Stop) gives the search up; nothing else is taken while it runs
                if matches!(ev, UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_CANCEL)) {
                    self.port.search_cancel();
                    self.mode = Mode::Browse;
                    self.say("Search stopped.", false);
                }
                return Flow::Stay;
            }
            Mode::Form(..) => {
                self.form_event(ev);
                return Flow::Stay;
            }
            Mode::Hold { .. } => {
                // the letters of the old question stay; the rest is the SDK dialog's (Enter stops it, Esc cancels, Tab walks the buttons)
                let answer = match ev {
                    UiEvent::Key(UiKey::Char('y')) => Some("stop".to_string()),
                    UiEvent::Key(UiKey::Char('n' | 'k')) => Some("keep".to_string()),
                    _ => self.dialog_answer(ev),
                };
                match answer.as_deref() {
                    Some("stop") => self.hold_answer(Some(true)),
                    Some("keep") => self.hold_answer(Some(false)),
                    Some("cancel") => self.hold_answer(None),
                    _ => {}
                }
                return Flow::Stay;
            }
            Mode::Trust { .. } => {
                self.trust_event(ev);
                return Flow::Stay;
            }
            Mode::ConfirmDelete(name) => {
                let name = name.clone();
                // `y` confirms as it did; Enter is the safe Cancel (the question is destructive); Esc and a tap on the scrim cancel
                let answer = match ev {
                    UiEvent::Key(UiKey::Char('y')) => Some("confirm".to_string()),
                    UiEvent::Key(UiKey::Char('n')) => Some("cancel".to_string()),
                    _ => self.dialog_answer(ev),
                };
                match answer.as_deref() {
                    Some("confirm") => {
                        self.remove_confirmed(&name);
                        self.mode = Mode::Browse;
                    }
                    Some("cancel") => self.mode = Mode::Browse,
                    _ => {}
                }
                return Flow::Stay;
            }
            Mode::Browse => {}
        }
        match ev {
            UiEvent::Action(a) => self.action(*a),
            UiEvent::Wheel(n) => {
                if self.nav_right > 0.0 && self.pointer_x < self.nav_right {
                    self.tree.wheel(*n);
                } else {
                    self.list.wheel(*n);
                }
                Flow::Stay
            }
            // a finger: a drag, a swipe or a long press moves the list it began over (the languages on the left, else the stations); a tap is the shell's click
            UiEvent::Gesture(g) => {
                let left = match g {
                    Gesture::DragStart { x, .. } => {
                        self.drag_nav = *x < self.nav_right;
                        self.drag_nav
                    }
                    Gesture::Drag { .. } | Gesture::DragEnd { .. } => self.drag_nav,
                    Gesture::LongPress { x, .. } => *x < self.nav_right,
                    _ => return Flow::Stay,
                };
                if left {
                    self.tree.gesture(g);
                } else {
                    self.list.gesture(g);
                }
                Flow::Stay
            }
            UiEvent::Text(t) => {
                if self.lang_focus {
                    self.tree.text(t);
                    self.cursor_to_first_match();
                } else if self.filter_focus {
                    self.list.text(t);
                }
                Flow::Stay
            }
            UiEvent::Key(k) => self.key(*k),
            _ => Flow::Stay,
        }
    }

    fn action(&mut self, a: u32) -> Flow {
        if self.tree.owns(a) {
            if a == TREE_BASE {
                // a tap on the Search languages field puts the keys there
                self.lang_focus = true;
                self.filter_focus = false;
                return Flow::Stay;
            }
            self.tree.action(a);
            self.tree_activated();
            return Flow::Stay;
        }
        if self.list.owns(a) {
            if a == LIST_BASE {
                // a tap on the Search field puts the keys there
                self.filter_focus = true;
                self.lang_focus = false;
                return Flow::Stay;
            }
            self.list.action(a);
            self.play_activated();
            return Flow::Stay;
        }
        match a {
            A_PREV => self.step(-1),
            A_PLAY_STOP => self.toggle_play(),
            A_NEXT => self.step(1),
            v if (A_VOL..=A_VOL + VOL_BARS as u32).contains(&v) => self.port.set_volume(((v - A_VOL) * 5) as u8),
            t if (A_TAB..A_TAB + 256).contains(&t) => self.set_tab((t - A_TAB) as usize),
            A_TAB_PREV => self.set_tab((self.tab + self.tabs() - 1) % self.tabs()),
            A_TAB_NEXT => self.set_tab((self.tab + 1) % self.tabs()),
            A_SEARCH => self.mode = Mode::Form(FormKind::Find, Self::find_form()),
            A_ADD => self.mode = Mode::Form(FormKind::Add, Self::new_form()),
            A_KEEP => self.keep_selected(),
            A_REMOVE => self.ask_remove(),
            A_FORGET => self.forget_trust(),
            A_REVIEW => self.open_trust(),
            A_INSTALL => self.install_addon(),
            A_BROWSE => self.set_tab(1),
            _ => {}
        }
        Flow::Stay
    }

    /// A row of the tree was activated (a tap on the row or Enter): a language or My stations opens its tab; a station is played from its tab.
    fn tree_activated(&mut self) {
        let Some(id) = self.tree.take_activated() else { return };
        let Some((tab, station)) = tree::target(&id, self.base_tabs()) else { return };
        self.set_tab(tab);
        if let Some(st) = station.and_then(|j| self.stations.get(j).cloned()) {
            self.play_station(&st);
        }
    }

    /// A row of the list was activated (Enter or a tap): play that station.
    fn play_activated(&mut self) {
        if let Some(id) = self.list.take_activated() {
            if let Some(st) = id.parse::<usize>().ok().and_then(|i| self.stations.get(i).cloned()) {
                self.play_station(&st);
            }
        }
    }

    fn key(&mut self, k: UiKey) -> Flow {
        if self.lang_focus {
            return self.lang_key(k);
        }
        if self.filter_focus {
            match k {
                UiKey::Esc if self.list.pick.filter().is_empty() => {
                    self.filter_focus = false;
                    return Flow::Stay;
                }
                UiKey::Left => return self.key_tab(false),
                UiKey::Right => return self.key_tab(true),
                other => {
                    self.list.key(other);
                    self.play_activated();
                    return Flow::Stay;
                }
            }
        }
        match k {
            UiKey::Esc => return Flow::Back,
            UiKey::Left => return self.key_tab(false),
            UiKey::Right => return self.key_tab(true),
            UiKey::Up | UiKey::Down | UiKey::Enter => {
                self.list.key(k);
                self.play_activated();
            }
            UiKey::Char(' ') => self.toggle_play(),
            UiKey::Char('s') => self.port.stop(),
            // pause and carry on (a stopped station starts again from the beginning)
            UiKey::Char('p') => {
                if !self.port.resume() {
                    self.port.pause();
                }
            }
            UiKey::Char('[') => self.step(-1),
            UiKey::Char(']') => self.step(1),
            UiKey::Char('+' | '=') => {
                let v = self.port.volume().saturating_add(5);
                self.port.set_volume(v);
            }
            UiKey::Char('-' | '_') => {
                let v = self.port.volume().saturating_sub(5);
                self.port.set_volume(v);
            }
            UiKey::Char('a') => self.keep_selected(),
            UiKey::Char('t') => self.open_trust(),
            UiKey::Char('f') => self.forget_trust(),
            UiKey::Char('n') => self.mode = Mode::Form(FormKind::Add, Self::new_form()),
            UiKey::Char('/') => self.mode = Mode::Form(FormKind::Find, Self::find_form()),
            UiKey::Char('d') => self.ask_remove(),
            UiKey::Char('l') => self.filter_focus = true,
            // the languages' search: the field of the list on a wide pane, a field above the row of tabs on a narrow one (F-SDK-990)
            UiKey::Char('g') => self.lang_focus = true,
            _ => {}
        }
        Flow::Stay
    }

    /// The keys while the languages' search field has them: letters narrow the list, Up and Down move in it, Enter opens the first match (or the
    /// one the cursor is on), Esc clears the filter and then gives the keys back.
    fn lang_key(&mut self, k: UiKey) -> Flow {
        match k {
            UiKey::Esc => {
                if self.tree.pick.filter().is_empty() {
                    self.lang_focus = false;
                } else {
                    self.tree.set_filter("");
                    self.sync_nav();
                }
            }
            UiKey::Left | UiKey::Right => {
                // a branch opens and closes by the arrow keys, as in any tree
                self.tree.key(k);
            }
            UiKey::Enter => {
                let kept = !self.kept_languages().is_empty();
                if self.tree.pick.filter().is_empty() || kept {
                    self.tree.key(UiKey::Enter);
                    self.tree_activated();
                }
            }
            other => {
                self.tree.key(other);
                if matches!(other, UiKey::Char(_) | UiKey::Backspace) {
                    self.cursor_to_first_match();
                }
            }
        }
        Flow::Stay
    }

    fn key_tab(&mut self, next: bool) -> Flow {
        let n = self.tabs();
        self.set_tab(if next { (self.tab + 1) % n } else { (self.tab + n - 1) % n });
        Flow::Stay
    }
}

impl UiApp for RadioApp {
    /// F-SDK-9999: the language shown and the station under the cursor, as plain text for the resume ticket (`state:tab=English;station=English FM 4`).
    /// The search results are not kept (they are gone after a restart), a name the text cannot carry (`;`, a control character) is left out, and a radio
    /// that has not asked the port yet holds nothing.
    fn resume_item(&self) -> Option<String> {
        let carries = |t: &str| !t.is_empty() && !t.contains(';') && !t.chars().any(char::is_control);
        if self.lazy || self.tab >= self.base_tabs() {
            return None;
        }
        let tab = self.tab_name();
        if !carries(&tab) {
            return None;
        }
        let mut out = format!("state:tab={tab}");
        if let Some(st) = self.cursor_station().filter(|s| carries(&s.name)) {
            out.push_str(&format!(";station={}", st.name));
        }
        (out.len() <= 400).then_some(out)
    }
    /// F-SDK-9999: the language and station a restart gives back (see [`RadioApp::resume_item`]). It only moves the choice: nothing is played. Another
    /// app's request, damaged text, or a language or station that is not there changes nothing.
    fn open_item(&mut self, item: &str) {
        let Some(rest) = item.strip_prefix("state:") else { return };
        let (mut tab, mut station) = (None, None);
        for part in rest.split(';') {
            match part.split_once('=') {
                Some(("tab", v)) => tab = Some(v.to_string()),
                Some(("station", v)) => station = Some(v.to_string()),
                _ => return,
            }
        }
        let Some(tab) = tab else { return };
        if self.lazy {
            self.lazy = false;
            self.load();
        }
        let Some(t) = (0..self.base_tabs()).find(|&t| self.name_of(t) == tab) else { return };
        self.set_tab(t);
        if let Some(i) = station.and_then(|n| self.stations.iter().position(|s| s.name == n)) {
            self.cursor_to(i);
        }
    }
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "Radio".into()
    }
    fn hint(&self) -> String {
        HINT.into()
    }
    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }
    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        matches!(self.mode, Mode::Form(..)) || ((self.filter_focus || self.lang_focus) && matches!(self.mode, Mode::Browse))
    }
    fn wants_touch(&self) -> bool {
        true
    }
    /// F-SDK-740 (lane W6-1): a fast lift of a finger's drag over the page or the list goes on for a while.
    fn wants_fling(&self) -> bool {
        true
    }
    /// The host tells the app where the pointer is, so the wheel and a trackpad scroll the list under it.
    fn wants_hover(&self) -> bool {
        true
    }
    /// F-SDK-233: the shell's media keys come through the app contract; the answer is the app's own `RadioApp::media_key` (used while browsing, left
    /// alone while a question is open).
    fn media_key(&mut self, k: MediaKey) -> bool {
        RadioApp::media_key(self, k)
    }
    /// F-SDK-990: one chat tool, for the languages' search (the same filter as the field and the key `G`). It reads and narrows what is shown and opens
    /// a tab: no station starts, nothing on the machine changes, so it asks nothing. To remove: delete this method, `run_tool` and `language_search`.
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        vec![iyakki_ui_sdk::assistant::ToolSpec::new(
            "radioapp_language_search",
            "Narrow the radio's list of languages to the names that hold some text (empty text shows all of them), and with open=true open the first language that matches. Answers which languages are shown.",
            r#"{"type":"object","properties":{"words":{"type":"string","description":"A part of a language name, any case; empty clears the search."},"open":{"type":"boolean","description":"Open the first language that matches."}},"required":["words"]}"#,
            false,
        )]
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "radioapp_language_search" => {
                let v = iyakki_ui_sdk::toolargs::Args::parse(args_json)?;
                let words = v.str("words").ok_or("the tool needs the text to search for (words)")?.to_string();
                Ok(self.language_search(&words, v.bool("open").unwrap_or(false)))
            }
            other => Err(format!("this app has no tool {other}")),
        }
    }
    fn take_request(&mut self) -> Option<(String, String)> {
        // the Store's Setup page, on the media tools (the same installer as the MEDIA player's)
        // the route is the port's answer (F-SDK-233), not a name the app holds
        std::mem::take(&mut self.install).then(|| self.port.addon_installer())
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.lazy && matches!(ev, UiEvent::Tick) {
            self.lazy = false;
            self.load();
        }
        if let UiEvent::Pointer(p) = ev {
            self.pointer_x = p.x;
        }
        let flow = self.handle(ev);
        self.update_nav_foot();
        // a mouse move changes nothing the player says: the heartbeat (and any press, key or action) reads the engine, not every move
        if matches!(ev, UiEvent::Tick) {
            self.refresh_from(true);
        } else if !matches!(ev, UiEvent::Pointer(p) if p.phase == iyakki_ui_sdk::event::Phase::Move) {
            self.refresh();
        }
        if matches!(ev, UiEvent::Tick) {
            // the display follows the real levels: up at once, down slowly
            for (p, l) in self.peaks.iter_mut().zip(self.snap.levels) {
                *p = if l > *p { l } else { (*p - DECAY).max(l) };
            }
        }
        flow
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let m = cx.metrics();
        let th = cx.colors_with_accent(ACCENT);
        let (w, h) = c.size();
        let area = Rect::new(0.0, 0.0, w, h);
        self.sync_dialog();
        // no background of its own: the wallpaper of the screen shows between the cards
        let pad = m.gutter();
        let mut x = pad;
        let mut mw = (w - 2.0 * pad).max(0.0);
        let mut y = m.font(PAD_TOP);
        if w >= m.font(NAV_MIN_W) {
            // the languages: a list down the left side
            let nav_w = m.font(NAV_W).min(w * NAV_SHARE);
            self.tree.pick.filter_ring = self.lang_focus;
            self.tree.draw(c, &th, &m, Rect::new(pad, y, nav_w, (h - y - pad).max(0.0)));
            self.nav_right = pad + nav_w;
            x = pad + nav_w + m.gap(Space::Xl);
            mw = (w - x - pad).max(0.0);
        } else {
            self.nav_right = 0.0;
            y = self.draw_tabs(c, &th, &m, Rect::new(x, y, mw, 0.0));
        }
        let snap = self.snap.clone();
        let short = h < m.font(SHORT_H);
        y = self.draw_card(c, &th, &m, Rect::new(x, y, mw, 0.0), &snap, short, cx.now_ms);
        let gap = m.gap(Space::Md);
        y += gap;
        if !short && y + m.font(TUNER_H) < h {
            self.draw_tuner(c, &th, &m, Rect::new(x, y, mw, m.font(TUNER_H)));
            y += m.font(TUNER_H) + gap;
        }
        y = self.draw_notices(c, &th, &m, Rect::new(x, y, mw, h), &snap);
        y = self.draw_toolbar(c, &th, &m, Rect::new(x, y, mw, h));
        // the stations of the tab
        let room = Rect::new(x, y, mw, (h - y - pad).max(0.0));
        let least = 2.0 * m.gap(Space::Md) + 2.0 * m.min_target() + m.gap(Space::Sm) + m.size(TypeRole::Caption) * FOOT_ROWS;
        if room.h >= least {
            self.list.pick.filter_ring = self.filter_focus;
            self.set_list_buttons();
            self.list.clock_ms = cx.now_ms;
            self.list.draw(c, &th, &m, room);
        }
        match &self.mode {
            Mode::Form(kind, f) => draw_form(c, &th, &m, area, f, if *kind == FormKind::Add { "Add" } else { "Find" }),
            Mode::ConfirmDelete(_) | Mode::Hold { .. } => {
                if let Some(d) = &self.dlg {
                    d.run(cx.now_ms);
                    d.draw(c, &th, &m, area);
                }
            }
            Mode::Trust { problem, focus } => draw_trust(c, &th, &m, area, problem, *focus),
            Mode::Searching { .. } | Mode::Browse => {}
        }
    }
}

impl RadioApp {
    /// The row of language tabs of a narrow pane; returns the y below it.
    fn draw_tabs(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) -> f32 {
        let size = m.size(TypeRole::Label);
        let th_h = m.font(TAB_H).max(m.min_target());
        let pad = m.font(TAB_PAD);
        let gap = m.gap(Space::Sm);
        let arrow = m.min_target();
        let mut r = r;
        // F-SDK-990: the languages' search field above the tabs, drawn while it has the keys or holds a filter (so a narrow pane that never asks for it
        // looks as it always did); the tabs keep My stations, the search results, the open tab and the languages the filter keeps
        let searching = self.lang_focus || !self.tree.pick.filter().is_empty();
        let shown: Vec<usize> = if searching {
            let kept: Vec<usize> = self.tree.rows().iter().filter(|r| r.depth == 0).filter_map(|r| tree::target(&r.id, self.base_tabs()).map(|(t, _)| t)).collect();
            (0..self.tabs()).filter(|t| kept.contains(t) || *t == self.tab).collect()
        } else {
            (0..self.tabs()).collect()
        };
        if searching {
            let f = widgets::field(c, th, m, Rect::new(r.x, r.y, r.w, 0.0), "Search languages", self.tree.pick.filter(), self.lang_focus, TREE_BASE);
            r.y += f.h + m.gap(Space::Sm);
        }
        let names: Vec<String> = shown.iter().map(|&t| self.name_of(t)).collect();
        let room = (r.w - 2.0 * arrow - 2.0 * gap).max(0.0);
        let widths: Vec<f32> = names.iter().map(|s| (c.measure(size, s, TextStyle::Bold) + 2.0 * pad).min(room)).collect();
        // start far enough along that the chosen tab is visible
        let at = shown.iter().position(|&t| t == self.tab).unwrap_or(0);
        let mut first = 0;
        while first < at && widths[first..=at].iter().sum::<f32>() + gap * (at - first) as f32 > room {
            first += 1;
        }
        chip(c, th, m, Rect::new(r.x, r.y, arrow, th_h), "‹", "Previous language", A_TAB_PREV, false, Role::Button);
        chip(c, th, m, Rect::new(r.right() - arrow, r.y, arrow, th_h), "›", "Next language", A_TAB_NEXT, false, Role::Button);
        let mut tx = r.x + arrow + gap;
        for k in first..shown.len() {
            if tx + widths[k] > r.right() - arrow - gap + 0.5 {
                break;
            }
            let i = shown[k];
            chip(c, th, m, Rect::new(tx, r.y, widths[k], th_h), &names[k], &names[k], A_TAB + i as u32, i == self.tab, Role::Tab);
            tx += widths[k] + gap;
        }
        r.y + th_h + m.gap(Space::Md)
    }

    /// The player: a tuning dial, what is on, the transport, the volume and the level display. Returns the y below it.
    #[allow(clippy::too_many_arguments)]
    fn draw_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, s: &Snap, short: bool, now_ms: u64) -> f32 {
        let pad = m.gap(Space::Lg);
        let gap = m.gap(Space::Md);
        let dial = m.font(if short || r.w < m.font(NARROW_CARD_W) { DIAL_SHORT_D } else { DIAL_D });
        let tr = m.font(TRANSPORT).max(m.min_target());
        let (cap, head, body) = (m.size(TypeRole::Caption), m.size(TypeRole::Heading), m.size(TypeRole::Body));
        let text_h = cap * 1.6 + head * 1.4 + body * 1.6;
        let top_h = dial.max(text_h);
        let inner_w = (r.w - 2.0 * pad).max(0.0);
        let vol_h = m.min_target().max(cap * 1.5 + m.font(VOL_MIN + VOL_STEP * (VOL_BARS - 1) as f32));
        let row_h = tr.max(vol_h);
        let transport_w = TRANSPORT_N * tr + 2.0 * gap;
        let vol_inline = inner_w - transport_w - gap >= m.em(VOL_EM);
        let levels_h = if short { 0.0 } else { m.font(LEVEL_H) };
        let card_h = pad + top_h + gap + row_h + if vol_inline { 0.0 } else { gap + vol_h } + if short { 0.0 } else { gap + levels_h } + pad;
        let card = Rect::new(r.x, r.y, r.w, card_h);
        let energy = (s.levels.iter().sum::<f32>() / BANDS as f32).min(1.0);
        let playing = matches!(s.state, RadioState::Playing { .. });
        // the card glows in the accent pair, stronger with the sound level
        effects::glow_card(c, m, th, card, if playing { GLOW_PLAYING + (1.0 - GLOW_PLAYING) * energy } else { GLOW_IDLE });
        // the tuning dial
        let dr = dial / 2.0;
        let (dcx, dcy) = (card.x + pad + dr, card.y + pad + top_h / 2.0);
        circle(c, dcx, dcy, dr * 1.08, with_alpha(pair(m, th).0, (HALO_BASE + HALO_GAIN * energy) as u8));
        circle(c, dcx, dcy, dr, th.well);
        ring(c, dcx, dcy, dr, m.line(Line::Normal), with_alpha(pair(m, th).0, 150));
        let spin = if s.active { now_ms as f32 * SPIN } else { 0.0 };
        for k in 0..TICKS {
            let a = spin + k as f32 * std::f32::consts::TAU / TICKS as f32;
            let lit = k % 9 == 0 && s.active;
            let (r0, r1) = (dr * 0.78, dr * 0.92);
            c.line(dcx + a.cos() * r0, dcy + a.sin() * r0, dcx + a.cos() * r1, dcy + a.sin() * r1, m.line(Line::Normal), if lit { pair(m, th).1 } else { with_alpha(th.muted, 90) });
        }
        // the needle sweeps as the station changes
        let n = self.stations.len();
        let at = self.list.cursor_id().and_then(|id| id.parse::<usize>().ok()).unwrap_or(0);
        let frac = if n > 1 { at as f32 / (n - 1) as f32 } else { 0.5 };
        let na = std::f32::consts::PI * (0.75 + 1.5 * frac);
        c.line(dcx, dcy, dcx + na.cos() * dr * 0.62, dcy + na.sin() * dr * 0.62, m.line(Line::Thick), if s.active { pair(m, th).1 } else { th.muted });
        circle(c, dcx, dcy, dr * 0.1, if s.active { pair(m, th).0 } else { th.dim });
        // what is on
        let tx = card.x + pad + dial + pad;
        let tw = (card.right() - pad - tx).max(0.0);
        let (head_t, sub, color) = match &s.state {
            RadioState::Idle => ("Nothing is playing".to_string(), format!("{} · press Enter on a station", self.tab_name()), th.muted),
            RadioState::Connecting(n) => (n.clone(), s.notice.as_ref().map_or_else(|| "tuning in…".to_string(), |t| format!("{t}…")), pair(m, th).0),
            RadioState::Playing { station, title, kbps } => {
                let sub = if title.is_empty() { format!("on air{}{}", if *kbps > 0 { format!(" · {kbps} kbit/s") } else { String::new() }, s.notice.as_ref().map_or(String::new(), |t| format!(" · {t}"))) } else { title.clone() };
                (station.clone(), sub, th.ok)
            }
            RadioState::Failed { station, why } => {
                let waiting = s.problem.as_ref().is_some_and(|p| &p.station == station);
                (format!("{station} did not play"), if waiting { "The server did not send its full certificate chain. Review its certificate below.".to_string() } else { why.clone() }, th.err)
            }
        };
        let state_word = if playing && s.paused { "❚❚ PAUSED" } else if playing { "● ON AIR" } else if s.active { "◌ TUNING" } else { "○ STANDBY" };
        let ty = card.y + pad + (top_h - text_h) / 2.0;
        let sw = fit(c, cap, state_word, TextStyle::Bold, tw);
        c.text(tx, ty, cap, if playing { pair(m, th).1 } else { th.dim }, &sw, TextStyle::Bold);
        let hd = fit(c, head, &head_t, TextStyle::Bold, tw);
        c.text(tx, ty + cap * 1.6, head, th.text, &hd, TextStyle::Bold);
        let sub_y = ty + cap * 1.6 + head * 1.4;
        let sub_w = c.measure(body, &sub, TextStyle::Regular);
        if sub_w > tw && playing {
            // a long song title scrolls
            let gapw = body * 2.0;
            let off = (now_ms as f32 * m.font(MARQUEE)) % (sub_w + gapw);
            let clip = Rect::new(tx, sub_y, tw, body * 1.5);
            c.clipped(clip, &mut |c: &mut dyn Canvas| {
                c.text(tx - off, sub_y, body, color, &sub, TextStyle::Regular);
                c.text(tx - off + sub_w + gapw, sub_y, body, color, &sub, TextStyle::Regular);
            });
        } else {
            let t = fit(c, body, &sub, TextStyle::Regular, tw);
            c.text(tx, sub_y, body, color, &t, TextStyle::Regular);
        }
        // the transport
        let by = card.y + pad + top_h + gap;
        let mut bx = card.x + pad;
        for (i, label) in ["Previous", "Play or stop", "Next"].iter().enumerate() {
            let rr = Rect::new(bx, by, tr, tr);
            let (cx_, cy_) = (rr.x + rr.w / 2.0, rr.y + rr.h / 2.0);
            let hot = i == 1;
            let tone = if s.active { pair(m, th).1 } else { pair(m, th).0 };
            circle(c, cx_, cy_, tr / 2.0, if hot { with_alpha(tone, 70) } else { th.button });
            ring(c, cx_, cy_, tr / 2.0, m.line(Line::Normal), if hot { tone } else { with_alpha(th.muted, 160) });
            let k = tr * 0.17;
            let ink = if hot { th.text } else { th.muted };
            match i {
                0 => {
                    c.path(Some(ink), None, &[Seg::Move(cx_ + k, cy_ - k), Seg::Line(cx_ + k, cy_ + k), Seg::Line(cx_ - k * 0.6, cy_), Seg::Close]);
                    c.rect(Rect::new(cx_ - k * 1.1 - m.line(Line::Thick), cy_ - k, m.line(Line::Thick), 2.0 * k), ink);
                }
                1 => {
                    if s.active {
                        c.rect(Rect::new(cx_ - k * 0.9, cy_ - k * 0.9, k * 1.8, k * 1.8), ink);
                    } else {
                        c.path(Some(ink), None, &[Seg::Move(cx_ - k * 0.7, cy_ - k * 1.1), Seg::Line(cx_ - k * 0.7, cy_ + k * 1.1), Seg::Line(cx_ + k * 1.2, cy_), Seg::Close]);
                    }
                }
                _ => {
                    c.path(Some(ink), None, &[Seg::Move(cx_ - k, cy_ - k), Seg::Line(cx_ - k, cy_ + k), Seg::Line(cx_ + k * 0.6, cy_), Seg::Close]);
                    c.rect(Rect::new(cx_ + k * 0.9, cy_ - k, m.line(Line::Thick), 2.0 * k), ink);
                }
            }
            c.hit(rr, Hit::new(A_PREV + i as u32, *label, Role::Button));
            bx += tr + gap;
        }
        // the volume: twenty bars you can tap, a compact staircase beside the transport (as on the first Radio page), not a strip across the card
        let (vx, vy, avail) = if vol_inline { (bx + gap, by, (card.right() - pad - bx - gap).max(0.0)) } else { (card.x + pad, by + tr + gap, inner_w) };
        let vw = avail.min(m.font(VOL_MAX_W)).max(avail.min(m.font(VOL_MIN_W)));
        let vol = s.volume as usize;
        let label = fit(c, cap, &format!("VOLUME {vol}%"), TextStyle::Bold, avail);
        c.text(vx, vy, cap, th.dim, &label, TextStyle::Bold);
        let seg = vw / VOL_BARS as f32;
        for i in 0..VOL_BARS {
            let on = vol >= (i + 1) * 5;
            let bh = m.font(VOL_MIN + i as f32 * VOL_STEP);
            let rr = Rect::new(vx + i as f32 * seg, vy + vol_h - bh, (seg - m.font(VOL_GAP)).max(1.0), bh);
            effects::bar(c, m, th, rr, m.line(Line::Normal), if on { mix(pair(m, th).0, pair(m, th).1, i as f32 / (VOL_BARS - 1) as f32) } else { th.field });
            c.hit(Rect::new(vx + i as f32 * seg, vy, seg, vol_h), Hit::new(A_VOL + 1 + i as u32, format!("Volume {}%", (i + 1) * 5), Role::Button).with_state(if on { Hit::CHECKED } else { 0 }));
        }
        // the level display along the bottom: each bar has a soft halo behind it and a cap above it
        if !short {
            let (sx, sw2) = (card.x + pad, inner_w);
            let base = card.bottom() - pad;
            let bw = sw2 / BANDS as f32;
            for i in 0..BANDS {
                let idle = if s.active { 0.0 } else { 0.04 + 0.03 * (((now_ms as f32 * SPIN) + i as f32 * 0.7).sin() + 1.0) };
                let lvl = self.peaks[i].max(idle).min(1.0);
                let col = mix(pair(m, th).0, pair(m, th).1, i as f32 / (BANDS - 1) as f32);
                let bh = (lvl * levels_h).max(m.line(Line::Thick));
                let bwid = (bw - m.font(LEVEL_GAP)).max(1.0);
                let bx0 = sx + i as f32 * bw;
                let one = m.line(Line::Normal);
                c.rrect(Rect::new(bx0 - one, base - bh - one, bwid + one, bh + BOTH_SIDES * one), one * HALO_RADIUS_LINES, with_alpha(col, HALO_ALPHA));
                effects::bar(c, m, th, Rect::new(bx0, base - bh, bwid, bh), one * BAR_RADIUS_LINES, col);
                c.rect(Rect::new(bx0, base - bh - m.font(CAP_LIFT), bwid, m.font(CAP_H)), with_alpha(th.text, CAP_ALPHA));
            }
        }
        card.bottom()
    }

    /// The tuner scale: one tick per station, the needle on the chosen one.
    fn draw_tuner(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
        let n = self.stations.len().max(1);
        let base = r.bottom() - m.line(Line::Normal);
        c.line(r.x, base, r.right(), base, m.line(Line::Normal), with_alpha(th.muted, 80));
        let ticks = if n * 4 <= MAX_MINOR_TICKS { n * 4 } else { n };
        let step = if n * 4 <= MAX_MINOR_TICKS { 4 } else { 1 };
        for i in 0..=ticks {
            let tx = r.x + r.w * i as f32 / ticks as f32;
            let major = i % step == 0;
            c.line(tx, base, tx, base - if major { r.h * 0.6 } else { r.h * 0.3 }, m.line(Line::Normal), with_alpha(th.muted, if major { 160 } else { 70 }));
        }
        let pos = self.list.cursor_id().and_then(|id| id.parse::<usize>().ok()).unwrap_or(0);
        let nx = r.x + r.w * if n > 1 { pos as f32 / (n - 1) as f32 } else { 0.5 };
        c.line(nx, r.y, nx, r.bottom(), m.line(Line::Thick), pair(m, th).1);
    }

    /// What needs a word or a button before the list: the status, the certificate question and the audio add-on. Returns the y below.
    fn draw_notices(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, s: &Snap) -> f32 {
        let body = m.size(TypeRole::Body);
        let gap = m.gap(Space::Sm);
        let mut y = r.y;
        let room_end = r.h - m.min_target();
        let line = |c: &mut dyn Canvas, y: &mut f32, text: &str, col: Color| note_line(c, r, y, room_end, body, text, col);
        if let Mode::Searching { words } = &self.mode {
            line(c, &mut y, &format!("Searching for \u{201c}{words}\u{201d}\u{2026} Esc gives it up."), pair(m, th).0);
        } else if let Some((msg, ok)) = self.status.clone() {
            line(c, &mut y, &msg, if ok { th.ok } else { th.err });
        }
        // a station whose server's certificate could not be checked: what it showed, and the person's decision
        if let (RadioState::Failed { station, .. }, Some(p)) = (&s.state, &s.problem) {
            if &p.station == station {
                for l in wrap(c, body, &p.message, TextStyle::Regular, r.w).iter().take(4) {
                    line(c, &mut y, l, th.muted);
                }
                if p.trustable {
                    if y + m.min_target() <= room_end {
                        let label = if p.changed { "Review the new certificate" } else { "Review certificate…" };
                        y += button_row(c, th, m, Rect::new(r.x, y, r.w, 0.0), &[(label.to_string(), A_REVIEW, false)]) + gap;
                    }
                } else {
                    line(c, &mut y, "This certificate cannot be trusted: it is not for this server's name or not within its dates.", th.err);
                }
            }
        }
        // a station that needs the audio add-on: one calm line and the way to get it (the person's click, from the vendor)
        if let RadioState::Failed { station, .. } = &s.state {
            if s.failure_needs_addon {
                line(c, &mut y, &format!("{station} sends AAC audio. RADIO needs the audio add-on (ffmpeg) to play it; it is downloaded from its builder when you ask."), th.muted);
                if y + m.min_target() <= room_end {
                    y += button_row(c, th, m, Rect::new(r.x, y, r.w, 0.0), &[("Install audio add-on".to_string(), A_INSTALL, false)]) + gap;
                }
            }
        }
        y
    }

    /// What the list's top button and the buttons on the chosen card are now: the search (or giving it up), and what can be done with the
    /// chosen station (Remove in My stations, else Keep when it is not kept yet; Forget trust while a certificate is trusted).
    fn set_list_buttons(&mut self) {
        self.list.top_button = Some(if matches!(self.mode, Mode::Searching { .. }) { ("Stop searching".into(), A_CANCEL) } else { ("Search (/)".into(), A_SEARCH) });
        let mut buttons = Vec::new();
        if let Some(st) = self.cursor_station() {
            if self.tab == 0 {
                buttons.push(("Remove (d)".to_string(), A_REMOVE));
            } else if !self.mine.iter().any(|k| k.url == st.url) {
                buttons.push(("Keep (a)".to_string(), A_KEEP));
            }
            if self.with_pin(&st).cert_pin.is_some() {
                buttons.push(("Forget trust (f)".to_string(), A_FORGET));
            }
        }
        self.list.row_buttons = buttons;
    }

    /// What is left of a toolbar now that the list carries its own buttons: Add station on a narrow pane (the languages list that holds it is
    /// not drawn), and the way out of an empty My stations. Returns the y below it.
    fn draw_toolbar(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) -> f32 {
        if r.y + m.min_target() > r.h {
            return r.y;
        }
        let mut items: Vec<(String, u32, bool)> = Vec::new();
        if self.nav_right == 0.0 {
            items.push(("+ Add station (n)".into(), A_ADD, false));
        }
        if self.tab == 0 && self.cursor_station().is_none() {
            if let Some(first) = self.langs.first() {
                items.push((format!("Browse {}", first.name), A_BROWSE, false));
            }
        }
        let mut y = r.y;
        if !items.is_empty() {
            y += button_row(c, th, m, Rect::new(r.x, r.y, r.w, 0.0), &items) + m.gap(Space::Sm);
        }
        if self.tab == 0 && self.stations.is_empty() {
            let body = m.size(TypeRole::Body);
            if y + body * 1.6 <= r.h {
                let t = fit(c, body, "No stations of your own yet. Choose a language, pick a station and press A to keep it here, or press N to add an address.", TextStyle::Regular, r.w);
                c.text(r.x, y, body, th.muted, &t, TextStyle::Regular);
                y += body * 1.6;
            }
        }
        y
    }
}

/// One line of text under the player (the status, a notice) when there is room for it; moves `y` below it.
fn note_line(c: &mut dyn Canvas, r: Rect, y: &mut f32, end: f32, body: f32, text: &str, col: Color) {
    let lh = body * 1.6;
    if *y + lh <= end {
        let t = fit(c, body, text, TextStyle::Regular, r.w);
        c.text(r.x, *y, body, col, &t, TextStyle::Regular);
        *y += lh;
    }
}

/// A rounded chip (a language tab, an arrow): the label, a name for the screen reader, a ring when chosen. Returns nothing.
#[allow(clippy::too_many_arguments)]
fn chip(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, label: &str, name: &str, action: u32, on: bool, role: Role) {
    let rad = widgets::surface(c, th, m, r, if on { th.card_sel } else { th.button }, Radius::Lg, false);
    if on {
        c.outline(r, rad, m.tokens.focus_width(), th.accent);
    }
    let size = m.size(TypeRole::Label);
    let t = fit(c, size, label, TextStyle::Bold, (r.w - m.gap(Space::Md)).max(0.0));
    let tw = c.measure(size, &t, TextStyle::Bold);
    c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - size) / 2.0).max(0.0), size, if on { th.accent } else { th.muted }, &t, TextStyle::Bold);
    c.hit(r, Hit::new(action, name, role).with_state(if on { Hit::SELECTED } else { 0 }));
}

/// A row of buttons that wraps to the next line when they do not fit. Returns the height used.
fn button_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, items: &[(String, u32, bool)]) -> f32 {
    let h = m.min_target();
    let gap = m.gap(Space::Sm);
    let size = m.size(TypeRole::Label);
    let inset = 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs);
    let (mut x, mut y) = (r.x, r.y);
    for (label, action, primary) in items {
        let bw = (c.measure(size, label, TextStyle::Bold) + inset).min(r.w);
        if x + bw > r.x + r.w + 0.5 && x > r.x {
            x = r.x;
            y += h + gap;
        }
        widgets::button(c, th, m, Rect::new(x, y, bw, h), label, *action, *primary);
        x += bw + gap;
    }
    y + h - r.y
}

/// The width of a button that shows `label` whole: the text and the padding `widgets::button` keeps on both sides (never under five text sizes).
fn btn_w(c: &mut dyn Canvas, m: &Metrics, label: &str) -> f32 {
    (c.measure(m.size(TypeRole::Label), label, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs)).max(m.em(5.0))
}

/// A modal panel centred in `area` over a scrim; returns the panel.
fn modal(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, w: f32, h: f32) -> Rect {
    c.rect(area, with_alpha(th.bg_bottom, SCRIM));
    c.hit(area, Hit::new(A_SCRIM, "Dialog backdrop", Role::Text));
    let pw = w.min(area.w - 2.0 * m.gap(Space::Md)).max(0.0);
    let ph = h.min(area.h - 2.0 * m.gap(Space::Md)).max(0.0);
    let p = Rect::new(area.x + (area.w - pw) / 2.0, area.y + (area.h - ph) / 2.0, pw, ph);
    widgets::panel(c, th, m, p);
    p
}

/// The question before a server certificate is trusted: everything the person can compare, a plain warning, Cancel first.
fn draw_trust(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, p: &CertProblem, focus: usize) {
    let pad = m.gap(Space::Xl);
    let (title, small, body) = (m.size(TypeRole::Title), m.size(TypeRole::Small), m.size(TypeRole::Body));
    let bh = m.min_target();
    let width = m.font(TRUST_W).min(area.w - 2.0 * m.gap(Space::Md));
    let inner = (width - 2.0 * pad).max(0.0);
    let rows_labels = ["STATION", "SERVER", "CERTIFICATE FOR", "ISSUED BY", "VALID UNTIL", "SHA-256"];
    let widest = rows_labels.iter().map(|l| c.measure(small, l, TextStyle::Bold)).fold(0.0, f32::max);
    let label_w = (widest + m.gap(Space::Md)).min(inner / 2.0);
    let value_w = (inner - label_w).max(0.0);
    let heading = if p.changed { "The certificate changed. Trust the new one?" } else { "Trust this station's certificate?" };
    let heading_lines = wrap(c, title, heading, TextStyle::Bold, inner);
    let warn = if p.changed {
        "This station showed a different certificate than the one you trusted. A renewed certificate looks like this, and so does someone pretending to be the station. Trust the new one only if you know the station."
    } else {
        "Only trust this if you know the station; someone on your network could pretend to be it. IYAKKI will then accept exactly this certificate for this station's server, nothing else, and ask again when it is renewed."
    };
    let warn_lines: Vec<String> = wrap(c, body, warn, TextStyle::Regular, inner).into_iter().take(WARN_LINES).collect();
    let groups: Vec<String> = fingerprint_groups(&p.sha256).split(' ').map(str::to_string).collect();
    let fp_lines: Vec<String> = groups.chunks(4).map(|g| g.join("  ")).collect();
    let rows: [(&str, String); 5] = [("STATION", p.station.clone()), ("SERVER", format!("{}:{}", p.host, p.port)), ("CERTIFICATE FOR", p.subject.clone()), ("ISSUED BY", p.issuer.clone()), ("VALID UNTIL", p.expiry())];
    let rh = body * 1.7;
    let h = 2.0 * pad + heading_lines.len() as f32 * title * 1.3 + rows.len() as f32 * rh + fp_lines.len() as f32 * rh + m.gap(Space::Md) + warn_lines.len() as f32 * body * 1.4 + m.gap(Space::Md) + bh;
    let pr = modal(c, th, m, area, width, h);
    let mut y = pr.y + pad;
    for l in &heading_lines {
        c.text(pr.x + pad, y, title, th.err, l, TextStyle::Bold);
        y += title * 1.3;
    }
    for (label, value) in &rows {
        let lt = fit(c, small, label, TextStyle::Bold, label_w);
        c.text(pr.x + pad, y + (body - small) / 2.0, small, th.dim, &lt, TextStyle::Bold);
        let v = fit(c, body, value, TextStyle::Regular, value_w);
        c.text(pr.x + pad + label_w, y, body, th.text, &v, TextStyle::Regular);
        y += rh;
    }
    for (i, l) in fp_lines.iter().enumerate() {
        if i == 0 {
            c.text(pr.x + pad, y + (body - small) / 2.0, small, th.dim, "SHA-256", TextStyle::Bold);
        }
        let v = fit(c, body, l, TextStyle::Regular, value_w);
        c.text(pr.x + pad + label_w, y, body, th.text, &v, TextStyle::Regular);
        y += rh;
    }
    y += m.gap(Space::Md);
    for l in &warn_lines {
        c.text(pr.x + pad, y, body, th.err, l, TextStyle::Regular);
        y += body * 1.4;
    }
    let by = pr.bottom() - pad - bh;
    let bw1 = btn_w(c, m, "Cancel");
    let bw2 = btn_w(c, m, "Trust this certificate");
    let g = m.gap(Space::Md);
    widgets::button(c, th, m, Rect::new(pr.x + pad, by, bw1, bh), "Cancel", A_TRUST_CANCEL, false);
    widgets::button(c, th, m, Rect::new(pr.x + pad + bw1 + g, by, bw2, bh), "Trust this certificate", A_TRUST_OK, false);
    let (fx, fw) = if focus == 0 { (pr.x + pad, bw1) } else { (pr.x + pad + bw1 + g, bw2) };
    c.outline(Rect::new(fx, by, fw, bh), m.radius(Radius::Md), m.tokens.focus_width(), th.text);
}

fn draw_form(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, f: &Form, submit: &str) {
    let pad = m.gap(Space::Xl);
    let label = m.size(TypeRole::Small);
    let fh = m.font(FIELD_H).max(m.min_target());
    let pitch = label * 1.6 + fh + m.gap(Space::Md);
    let bh = m.min_target();
    let title_h = m.size(TypeRole::Title) * 2.2;
    let err_h = if f.error.is_some() { m.size(TypeRole::Body) * 2.0 } else { 0.0 };
    let fixed = 2.0 * pad + title_h + err_h + bh + m.gap(Space::Md);
    let room = (area.h - 2.0 * m.gap(Space::Md) - fixed).max(pitch);
    let shown = ((room / pitch).floor() as usize).clamp(1, f.fields.len().max(1));
    // a form taller than the pane shows the fields around the one that has the keys
    let first = (f.focus + 1).saturating_sub(shown).min(f.fields.len().saturating_sub(shown));
    let want = fixed + shown as f32 * pitch;
    let p = modal(c, th, m, area, m.font(FORM_W), want);
    let ts = m.size(TypeRole::Title);
    c.text(p.x + pad, p.y + pad, ts, th.text, f.title, TextStyle::Bold);
    let mut fy = p.y + pad + title_h;
    for (i, fl) in f.fields.iter().enumerate().skip(first).take(shown) {
        let focused = i == f.focus;
        c.text(p.x + pad, fy, label, if focused { th.text } else { th.muted }, fl.label, TextStyle::Bold);
        let r = Rect::new(p.x + pad, fy + label * 1.5, (p.w - 2.0 * pad).max(0.0), fh);
        let rad = m.tokens.radius_for(Radius::Sm, r.h);
        c.rrect(r, rad, th.field);
        c.outline(r, rad, if focused { m.tokens.focus_width() } else { m.line(Line::Normal) }, if focused { th.accent } else { th.border });
        let size = m.size(TypeRole::Label);
        let ty = r.y + ((r.h - size) / 2.0).max(0.0);
        let tp = m.gap(Space::Md) + m.gap(Space::Xxs);
        let room = (r.w - 2.0 * tp).max(0.0);
        if fl.value.is_empty() {
            let t = fit(c, size, fl.hint, TextStyle::Regular, room);
            c.text(r.x + tp, ty, size, th.dim, &t, TextStyle::Regular);
            if focused {
                c.rect(Rect::new(r.x + tp, ty, m.line(Line::Thick), size * 1.2), th.accent);
            }
        } else {
            // the part before the caret is kept in view: a long value is cut at its left
            let chars: Vec<char> = fl.value.chars().collect();
            let caret = fl.caret.min(chars.len());
            let mut start = 0;
            while start < caret && c.measure(size, &chars[start..caret].iter().collect::<String>(), TextStyle::Regular) > room - m.gap(Space::Md) {
                start += 1;
            }
            let mut end = chars.len();
            while end > caret && c.measure(size, &chars[start..end].iter().collect::<String>(), TextStyle::Regular) > room {
                end -= 1;
            }
            let shown_text: String = chars[start..end].iter().collect();
            c.text(r.x + tp, ty, size, th.text, &shown_text, TextStyle::Regular);
            if focused {
                let cw = c.measure(size, &chars[start..caret].iter().collect::<String>(), TextStyle::Regular);
                c.rect(Rect::new(r.x + tp + cw, ty, m.line(Line::Thick), size * 1.2), th.accent);
            }
        }
        c.hit(r, Hit::new(A_FIELD + i as u32, fl.label, Role::Field).with_value(fl.value.clone()));
        fy += pitch;
    }
    let by = p.bottom() - pad - bh;
    if let Some(e) = &f.error {
        let es = m.size(TypeRole::Body);
        let t = fit(c, es, e, TextStyle::Regular, (p.w - 2.0 * pad).max(0.0));
        c.text(p.x + pad, by - err_h, es, th.err, &t, TextStyle::Regular);
    }
    let bw = btn_w(c, m, submit);
    widgets::button(c, th, m, Rect::new(p.x + pad, by, bw, bh), submit, A_SUBMIT, true);
    let bw2 = btn_w(c, m, "Cancel");
    widgets::button(c, th, m, Rect::new(p.x + pad + bw + m.gap(Space::Md), by, bw2, bh), "Cancel", A_CANCEL, false);
}

#[cfg(test)]
mod tests;
