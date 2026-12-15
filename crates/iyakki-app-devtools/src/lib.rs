//! DEV TOOLS as an SDK app (migration of the native tiles to the UI SDK, owner decision 2026-11-26): thirteen small tools for developers on one app.
//! A list of the tools on the left (on a narrow pane one "Tool" button that opens a chooser), the chosen tool's page on the right: an input box, sometimes
//! a second box, buttons, and an output that scrolls. As `UiApp` over a [`DevToolsPort`]; it does what the DEV TOOLS tile (`iyakki-tile-devtools`) does.
//!
//! * The tools are plain functions of the pure engine (`iyakki_ui_sdk::devtools::tools`): no screen, no file, no socket.
//! * `@/path/to/file` in the input box reads that file through the port (if the account may), up to 64 MB. The clipboard, the saved QR pictures, the
//!   audit line, and ping and the port checker (which open sockets) are the port's: the app reads no file, no clock and opens no socket.
//! * Every scrollable region (the tool list, the page with its output, a box with more lines than it shows) scrolls by wheel, trackpad, a finger and
//!   keys; Tab moves between the list, the boxes and the buttons; Ctrl+Enter or F5 runs the first button; Esc steps back to the list, then out.
//!
//! The QR picture is drawn in the light theme's ink on its paper whatever skin is on (a code must be dark on light to scan), from the theme's tokens.
//! Every colour is the Look's, every size the skin's.

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-devtools --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the DEV TOOLS tile (F-SDK-2364). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `devtools` domain (`tiledevtools.rs`), the person's `home`
/// (a saved QR picture, asked in their page first), the clipboard and the dock. The tools themselves are pure and run inside the sandbox (F-SDK-2364).
pub const TILE_CAPS: [&str; 5] = ["devtools", "clipboard.copy", "clipboard.paste", "home", "dock"];

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::devtools::qrcode::{self, QrState};
use iyakki_ui_sdk::devtools::tools::{self, Ctx, Kind, TOOLS};
use iyakki_ui_sdk::devtools::{DevToolsPort, MemDevTools};
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod chat_tools;
pub use chat_tools::tool_specs;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "devtools";

/// The colour of the tile: the Look's accent (the older tile's steel blue), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.accent
}

pub const HINT: &str = "↑↓ tool · Tab next box · Ctrl+Enter run · wheel or drag scrolls · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 7] = [
    "DEV TOOLS has thirteen tools: JSON (format, minify, validate, sort keys), JSON query, Base64, JWT, URL, Hash, UUID and time, Regex, Diff, Converters, Ping, Port checker and QR code. Choose one in the list (on a narrow pane press the Tool button).",
    "Type or paste into the input box, press a button (or Ctrl+Enter for the first one) and read the output below. Paste into input takes the clipboard, Copy output puts the output on it (the clipboard keeps 64 KB), Clear empties the boxes.",
    "Everything scrolls with the wheel, the trackpad, a touch drag or its scroll bar; PageUp and PageDown scroll the output. Long results show the first part; Show more adds the next.",
    "Tab and Shift+Tab move between the list, the boxes and the buttons; in the buttons Left and Right choose and Enter or Space presses. Esc goes back to the list, then leaves.",
    "For a document too big for the box, type @/path/to/file in the input box: the tool reads that file (up to 64 MB) if your account may read it.",
    "QR code: choose the kind of code (text, web address, Wi-Fi, phone, e-mail, SMS, location, contact), type into the box and the code is drawn at once, dark on light so a phone can scan it. Error correction L to M to Q to H lets more of the code be damaged and still read. Copy text puts the text of the code on the clipboard; Save as PNG and Save as SVG write a picture into your Pictures folder. A Wi-Fi code holds the password in plain form: anyone who scans it can join the network.",
    "JWT: the signature is not checked unless you type a secret and press Verify HS256. Ping and Port checker only contact the host you type; ports are limited to 256 per check and the check runs in the background (Stop ends it).",
];

// ---- action numbers (a hit region's action)
/// A tool's row is `A_TOOL + i`.
const A_TOOL: u32 = 1000;
const A_TOOL_BTN: u32 = 5;
const A_OUT: u32 = 6;
/// The page's scroll bar, the list's scroll bar.
const A_PAGE_SCROLL: u32 = 10;
const A_LIST_SCROLL: u32 = 20;
/// The boxes own four numbers each from here.
const A_INPUT: u32 = 30;
const A_AUX: u32 = 40;
const A_CHOOSER: u32 = 3000;

pub const T_ACT: u32 = 100;
pub const T_PASTE: u32 = 10_001;
pub const T_COPY: u32 = 10_002;
pub const T_CLEAR: u32 = 10_003;
pub const T_MORE: u32 = 10_004;
pub const T_STOP: u32 = 10_005;
pub const T_FLAG: u32 = 10_006;
/// The QR page: a kind of code (eight numbers from here), the level, the Wi-Fi security and hidden choices, the two saves.
pub const T_QR_KIND: u32 = 200;
pub const T_QR_LEVEL: u32 = 210;
pub const T_QR_SEC: u32 = 211;
pub const T_QR_HIDDEN: u32 = 212;
pub const T_SAVE_PNG: u32 = 213;
pub const T_SAVE_SVG: u32 = 214;

// ---- the scroll regions
const REGION_LIST: u8 = 1;
const REGION_PAGE: u8 = 2;
const REGION_INPUT: u8 = 3;
const REGION_AUX: u8 = 4;

// ---- named limits and proportions
/// The most characters typed or pasted into a box.
pub const BOX_MAX: usize = 200_000;
/// The biggest file `@/path` reads.
pub const FILE_MAX: u64 = 64 * 1024 * 1024;
/// Lines of output drawn at first, and how many Show more adds.
pub const SHOW_LINES: usize = 3000;
/// The most characters of one output line that are drawn (the copy has all of them).
const LINE_CAP: usize = 3000;
/// Below this many text sizes of width the tool list becomes the Tool button.
const WIDE_EM: f32 = 46.0;
/// The tool list's width in text sizes.
const LIST_EM: f32 = 14.0;
/// The tool list takes at most this part of the pane's width (one over).
const LIST_MAX_SHARE: f32 = 3.0;
/// The QR picture is at most this many text sizes wide.
const QR_EM: f32 = 18.0;
/// The most lines the boxes show before they scroll inside.
const BOX_ROWS: usize = 8;
const BOX_MIN_ROWS: usize = 2;
const BOTH_SIDES: f32 = 2.0;
/// The tool of a text tint (the regex page ends a stopped match, the JWT page judges the dates).
const JWT: usize = 3;
const REGEX: usize = 7;

/// Which part has the keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    List,
    Input,
    Aux,
    Buttons,
}

/// What an output line is tinted as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tint {
    Text,
    Ok,
    Err,
    Dim,
    Muted,
    Warn,
}

fn tint(tool: usize, line: &str, err: bool) -> Tint {
    if err {
        return Tint::Err;
    }
    match tool {
        tools::DIFF if line.starts_with("+ ") => Tint::Ok,
        tools::DIFF if line.starts_with("- ") => Tint::Err,
        tools::DIFF if line.starts_with("  ...") => Tint::Dim,
        JWT if line.contains("EXPIRED") || line.contains("NOT VALID YET") || line.starts_with("INVALID") => Tint::Err,
        JWT if line.contains("still valid") || line.starts_with("VALID") => Tint::Ok,
        JWT if line.starts_with("NOT VERIFIED") => Tint::Warn,
        tools::PORTS if line.contains("  open ") => Tint::Ok,
        tools::PORTS if line.contains("  filtered ") => Tint::Warn,
        tools::PORTS if line.contains("  closed ") => Tint::Muted,
        tools::PING if line.contains("no reply") || line.contains("no answer") => Tint::Err,
        tools::PING if line.contains("time=") => Tint::Ok,
        REGEX if line.starts_with("STOPPED") => Tint::Warn,
        _ => Tint::Text,
    }
}

fn tint_color(th: &Theme, t: Tint) -> [u8; 4] {
    match t {
        Tint::Text => th.text,
        Tint::Ok => th.ok,
        Tint::Err => th.err,
        Tint::Dim => th.dim,
        Tint::Muted => th.muted,
        Tint::Warn => th.amber,
    }
}

/// What the last button wrote.
pub struct Out {
    pub text: String,
    pub err: bool,
    pub total: usize,
    pub shown: usize,
    pub ver: u64,
}

/// The output wrapped for the width it is drawn at, kept until the text, the count shown, the width or the text size changes.
#[derive(Default)]
struct Visual {
    key: (u64, usize, u32, u32),
    lines: Vec<(String, Tint)>,
}

pub struct DevToolsApp {
    port: Box<dyn DevToolsPort>,
    tool: usize,
    focus: Focus,
    input: MultiLine,
    aux: MultiLine,
    /// The second box's text per tool (switching tools keeps what was typed).
    auxes: Vec<String>,
    flags: Vec<bool>,
    out: Out,
    /// A ping or a port check is running.
    running: bool,
    /// The button the keyboard is on.
    btn: usize,
    limit: usize,
    last_act: Option<usize>,
    qr: QrState,
    list: ScrollArea,
    page: ScrollArea,
    route: ScrollRoute,
    vis: Visual,
    chooser: Option<Dialog>,
    /// The page's buttons as drawn last frame: (label, id).
    shown_buttons: Vec<(String, u32)>,
    narrow: bool,
}

impl DevToolsApp {
    pub fn new(port: Box<dyn DevToolsPort>) -> DevToolsApp {
        let mut input = MultiLine::new(A_INPUT, TOOLS[0].input_label);
        input.enter = EnterMode::Newline;
        input.min_rows = BOX_MIN_ROWS;
        input.max_rows = BOX_ROWS;
        input.set_max(BOX_MAX);
        input.placeholder = TOOLS[0].input_hint.into();
        input.set_focus(true);
        let mut aux = MultiLine::new(A_AUX, "Second box");
        aux.enter = EnterMode::Newline;
        aux.min_rows = 1;
        aux.max_rows = BOX_ROWS;
        aux.set_max(BOX_MAX);
        DevToolsApp {
            port,
            tool: 0,
            focus: Focus::Input,
            input,
            aux,
            auxes: vec![String::new(); TOOLS.len()],
            flags: vec![false; TOOLS.len()],
            out: Out { text: String::new(), err: false, total: 0, shown: SHOW_LINES, ver: 0 },
            running: false,
            btn: 0,
            limit: 200,
            last_act: None,
            qr: QrState::default(),
            list: ScrollArea::new(A_LIST_SCROLL),
            page: ScrollArea::new(A_PAGE_SCROLL),
            route: ScrollRoute::new(),
            vis: Visual::default(),
            chooser: None,
            shown_buttons: Vec::new(),
            narrow: false,
        }
    }

    /// An app over an in-memory machine: what a host shows before it has the core.
    pub fn empty() -> DevToolsApp {
        DevToolsApp::new(Box::new(MemDevTools::new()))
    }

    // ---- what a test reads
    pub fn tool(&self) -> usize {
        self.tool
    }
    pub fn focus(&self) -> Focus {
        self.focus
    }
    pub fn input_text(&self) -> String {
        self.input.text()
    }
    pub fn aux_text(&self) -> String {
        self.aux.text()
    }
    pub fn output(&self) -> &Out {
        &self.out
    }
    pub fn is_running(&self) -> bool {
        self.running
    }
    pub fn qr_note(&self) -> Option<&(String, bool)> {
        self.qr.note.as_ref()
    }
    pub fn set_input(&mut self, t: &str) {
        self.input.set(t);
    }
    pub fn set_aux(&mut self, t: &str) {
        self.aux.set(t);
    }
    pub fn flag(&self) -> bool {
        self.flags[self.tool]
    }
    pub fn chooser_open(&self) -> bool {
        self.chooser.is_some()
    }

    /// Choose tool `i` (what was typed in the second box is kept per tool).
    pub fn select(&mut self, i: usize) {
        let i = i.min(TOOLS.len() - 1);
        if i == self.tool {
            return;
        }
        self.auxes[self.tool] = self.aux.text();
        self.stop_job();
        self.tool = i;
        let a = std::mem::take(&mut self.auxes[i]);
        self.aux.set(&a);
        self.input.label = TOOLS[i].input_label.into();
        self.input.placeholder = TOOLS[i].input_hint.into();
        self.btn = 0;
        self.limit = 200;
        self.last_act = None;
        self.page.to_top();
        self.set_out(String::new(), false);
    }

    fn stop_job(&mut self) {
        if self.running {
            self.port.net_stop();
            self.running = false;
        }
    }

    fn set_out(&mut self, text: String, err: bool) {
        self.out.total = text.lines().count();
        self.out.text = text;
        self.out.err = err;
        self.out.shown = SHOW_LINES;
        self.out.ver += 1;
    }

    /// The input box's text, or the file it names (`@/path`) when the account may read it.
    fn input_value(&mut self) -> Result<String, String> {
        let t = self.input.text();
        let Some(path) = t.trim().strip_prefix('@').filter(|p| p.starts_with('/') && !p.contains('\n')) else { return Ok(t) };
        let path = path.to_string();
        self.port.read_text_file(&path, FILE_MAX)
    }

    /// Run button `act` of the open tool.
    pub fn run(&mut self, act: usize) {
        let tool = &TOOLS[self.tool];
        let Some((_, f)) = tool.actions.get(act) else { return };
        self.last_act = Some(act);
        self.stop_job();
        let input = match self.input_value() {
            Ok(t) => t,
            Err(e) => return self.set_out(e, true),
        };
        match tool.kind {
            Kind::Ping | Kind::Ports => {
                let started = if tool.kind == Kind::Ping { self.port.net_ping(&input, [5, 10][act.min(1)]) } else { self.port.net_ports(&input, &self.aux.text()) };
                match started {
                    Ok(()) => {
                        self.running = true;
                        self.set_out(String::new(), false);
                        self.poll_job();
                    }
                    Err(e) => self.set_out(e, true),
                }
            }
            Kind::Qr => self.press(T_COPY),
            Kind::Text => {
                let aux = self.aux.text();
                let ctx = Ctx { input: &input, aux: &aux, flag: self.flags[self.tool], limit: self.limit };
                match f(&ctx) {
                    Ok(t) => self.set_out(t, false),
                    Err(e) => self.set_out(e, true),
                }
            }
        }
    }

    /// The buttons of the page in order: (label, id). The first ones run the tool.
    pub fn buttons(&self) -> Vec<(String, u32)> {
        let t = &TOOLS[self.tool];
        let mut v = Vec::new();
        if t.kind == Kind::Qr {
            v.extend(qrcode::PRESETS.iter().enumerate().map(|(i, p)| (p.name.to_string(), T_QR_KIND + i as u32)));
            v.push((format!("Error correction: {}", self.qr.level.letter()), T_QR_LEVEL));
            if self.qr.preset == qrcode::WIFI {
                v.push((format!("Security: {}", qrcode::security_name(self.qr.security)), T_QR_SEC));
                v.push((format!("Hidden network: {}", if self.qr.hidden { "yes" } else { "no" }), T_QR_HIDDEN));
            }
            v.extend([("Copy text".to_string(), T_COPY), ("Save as PNG".into(), T_SAVE_PNG), ("Save as SVG".into(), T_SAVE_SVG), ("Paste into input".into(), T_PASTE), ("Clear".into(), T_CLEAR)]);
            return v;
        }
        if self.running {
            v.push(("Stop".to_string(), T_STOP));
        } else {
            v.extend(t.actions.iter().enumerate().map(|(i, (l, _))| (l.to_string(), T_ACT + i as u32)));
        }
        if let Some(l) = t.toggle {
            v.push((format!("{l}: {}", if self.flags[self.tool] { "on" } else { "off" }), T_FLAG));
        }
        v.push(("Paste into input".into(), T_PASTE));
        v.push(("Copy output".into(), T_COPY));
        v.push(("Clear".into(), T_CLEAR));
        if self.more_available() {
            v.push(("Show more".into(), T_MORE));
        }
        v
    }

    fn more_available(&self) -> bool {
        self.out.shown < self.out.total || (self.tool == tools::QUERY && self.out.text.contains("more not shown"))
    }

    /// Press the button with this id (what a click, a tap, Enter on a focused button or a chat tool does).
    pub fn press(&mut self, id: u32) {
        match id {
            T_PASTE => match self.port.clipboard_paste() {
                Some(t) => {
                    self.input.set(&t);
                    self.focus_on(Focus::Input);
                }
                None => self.set_out("The clipboard has no text to paste.".into(), true),
            },
            T_COPY if TOOLS[self.tool].kind == Kind::Qr => {
                let typed = self.input.text();
                let (payload, status) = {
                    let m = self.qr.made(&typed);
                    (m.payload.clone(), m.status.clone())
                };
                if payload.is_empty() {
                    self.qr.note = Some((status, true));
                } else {
                    self.port.clipboard_copy(&payload);
                    self.qr.note = Some(("Copied the text of the code.".into(), false));
                }
            }
            T_SAVE_PNG => self.save_qr("png"),
            T_SAVE_SVG => self.save_qr("svg"),
            T_QR_LEVEL => self.qr.level = qrcode::next_level(self.qr.level),
            T_QR_SEC => self.qr.security = qrcode::next_security(self.qr.security),
            T_QR_HIDDEN => self.qr.hidden = !self.qr.hidden,
            n if (T_QR_KIND..T_QR_KIND + qrcode::PRESETS.len() as u32).contains(&n) => {
                self.qr.texts[self.qr.preset] = self.input.text();
                self.qr.preset = (n - T_QR_KIND) as usize;
                let t = std::mem::take(&mut self.qr.texts[self.qr.preset]);
                self.input.set(&t);
                self.qr.note = None;
            }
            T_COPY => {
                if self.out.text.is_empty() {
                    return;
                }
                let t = self.out.text.clone();
                self.port.clipboard_copy(&t);
            }
            T_CLEAR => {
                self.stop_job();
                self.input.set("");
                self.aux.set("");
                self.set_out(String::new(), false);
                self.qr.note = None;
                self.qr.texts.iter_mut().for_each(String::clear);
                self.focus_on(Focus::Input);
            }
            T_MORE => {
                if self.tool == tools::QUERY && self.out.shown >= self.out.total {
                    self.limit *= 4;
                    if let Some(a) = self.last_act {
                        self.run(a);
                    }
                } else {
                    self.out.shown += SHOW_LINES;
                    self.out.ver += 1;
                }
            }
            T_STOP => self.port.net_stop(),
            T_FLAG => self.flags[self.tool] = !self.flags[self.tool],
            n if (T_ACT..T_ACT + 20).contains(&n) => self.run((n - T_ACT) as usize),
            _ => {}
        }
    }

    /// Save the QR code as a picture (`png` or `svg`) in the person's Pictures folder and say where it went.
    fn save_qr(&mut self, ext: &str) {
        let typed = self.input.text();
        let (code, status, err) = {
            let m = self.qr.made(&typed);
            (m.qr.clone(), m.status.clone(), m.err)
        };
        let Some(code) = code else {
            self.qr.note = Some((if err { status } else { "There is no code to save yet: type the text first.".into() }, true));
            return;
        };
        let bytes = if ext == "png" {
            let port = &mut self.port;
            match qrcode::png_with(&code, |w, h, data| port.png_with_dpi(w, h, data, PNG_DPI)) {
                Ok(b) => b,
                Err(e) => {
                    self.qr.note = Some((format!("Could not make the PNG: {e}"), true));
                    return;
                }
            }
        } else {
            qrcode::svg(&code).into_bytes()
        };
        let stamp = self.port.stamp();
        let name = qrcode::file_name_for(&stamp, ext);
        self.qr.note = Some(match self.port.save_picture(&name, &bytes) {
            Ok(path) => {
                // the path only: what the code holds (a Wi-Fi password, say) is not written to the log
                self.port.audit("devtools.qr.save", &path);
                (format!("Saved {path}."), false)
            }
            Err(e) => (format!("Could not save the picture: {e}"), true),
        });
    }

    /// Take what a running check has written so far.
    fn poll_job(&mut self) -> bool {
        if !self.running {
            return false;
        }
        let Some(st) = self.port.net_poll() else {
            self.running = false;
            return true;
        };
        let changed = st.text != self.out.text;
        if changed {
            self.set_out(st.text, false);
        }
        if st.finished {
            self.running = false;
        }
        changed || st.finished
    }

    fn focus_on(&mut self, f: Focus) {
        self.focus = f;
        self.input.set_focus(f == Focus::Input);
        self.aux.set_focus(f == Focus::Aux);
    }

    fn cycle(&mut self, back: bool) {
        let has_aux = TOOLS[self.tool].aux.is_some();
        let order: Vec<Focus> = [Focus::List, Focus::Input].into_iter().chain(has_aux.then_some(Focus::Aux)).chain([Focus::Buttons]).collect();
        let at = order.iter().position(|f| *f == self.focus).unwrap_or(0);
        self.focus_on(order[if back { (at + order.len() - 1) % order.len() } else { (at + 1) % order.len() }]);
    }

    fn open_chooser(&mut self) {
        let names: Vec<&str> = TOOLS.iter().map(|t| t.name).collect();
        self.chooser = Some(Dialog::choose(A_CHOOSER, "Choose a tool", &names));
    }

    /// What a box answered: copy and paste go through the port, a run is Ctrl+Enter.
    fn after_box(&mut self, o: Outcome, aux: bool) {
        match o {
            Outcome::Copy(t) | Outcome::Cut(t) => self.port.clipboard_copy(&t),
            Outcome::PasteWanted => {
                if let Some(t) = self.port.clipboard_paste() {
                    if aux {
                        self.aux.insert(&t);
                    } else {
                        self.input.insert(&t);
                    }
                }
            }
            Outcome::Submit(_) => self.run(0),
            _ => {}
        }
    }

    fn key(&mut self, k: UiKey, m: Mods) -> Flow {
        match (k, m) {
            (UiKey::Tab, mm) => self.cycle(mm.shift),
            (UiKey::Esc, _) => {
                if self.focus == Focus::List {
                    return Flow::Back;
                }
                self.focus_on(Focus::List);
            }
            (UiKey::F(5), _) => self.run(0),
            (UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End, _) if matches!(self.focus, Focus::List | Focus::Buttons) => {
                if self.focus == Focus::List {
                    self.list.key(k);
                } else {
                    self.page.key(k);
                }
            }
            // a box that shows all its lines gives the paging keys to the page
            (UiKey::PageUp | UiKey::PageDown, _) if (self.focus == Focus::Input && self.input.line_count() <= BOX_ROWS) || (self.focus == Focus::Aux && self.aux.line_count() <= BOX_ROWS) => {
                self.page.key(k);
            }
            _ => match self.focus {
                Focus::List => match k {
                    UiKey::Up => self.select(self.tool.saturating_sub(1)),
                    UiKey::Down => self.select(self.tool + 1),
                    UiKey::Enter | UiKey::Right => self.focus_on(Focus::Input),
                    _ => {}
                },
                Focus::Input => {
                    let o = self.input.key_mod(k, m);
                    self.after_box(o, false);
                }
                Focus::Aux => {
                    let o = self.aux.key_mod(k, m);
                    self.after_box(o, true);
                }
                Focus::Buttons => {
                    let b = self.buttons();
                    match k {
                        UiKey::Left => self.btn = self.btn.saturating_sub(1),
                        UiKey::Right => self.btn = (self.btn + 1).min(b.len().saturating_sub(1)),
                        UiKey::Up => {
                            self.page.key(UiKey::Up);
                        }
                        UiKey::Down => {
                            self.page.key(UiKey::Down);
                        }
                        UiKey::Enter | UiKey::Char(' ') => {
                            if let Some((_, id)) = b.get(self.btn) {
                                self.press(*id);
                            }
                        }
                        _ => {}
                    }
                }
            },
        }
        Flow::Stay
    }

    fn chooser_event(&mut self, ev: &UiEvent) -> Flow {
        let r = match (ev, self.chooser.as_mut()) {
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
            DialogEvent::Answer(id) => {
                if let Some(n) = Dialog::choice_of(&id) {
                    self.select(n);
                    self.focus_on(Focus::Input);
                }
                self.chooser = None;
            }
            DialogEvent::Cancel => self.chooser = None,
            _ => {}
        }
        Flow::Stay
    }

    /// Where a wheel step or a finger goes: the box under the pointer when it has more lines than it shows, else the region under the pointer.
    fn scroll_event(&mut self, ev: &UiEvent) {
        match ev {
            UiEvent::Wheel(n) => match self.route.wheel_target() {
                Some(REGION_INPUT) => {
                    self.input.wheel(*n);
                }
                Some(REGION_AUX) => {
                    self.aux.wheel(*n);
                }
                Some(REGION_LIST) => {
                    self.list.wheel(*n);
                }
                _ => {
                    self.page.wheel(*n);
                }
            },
            UiEvent::Gesture(g) => match self.route.gesture_target(g) {
                Some(REGION_INPUT) => {
                    self.input.gesture(g);
                }
                Some(REGION_AUX) => {
                    self.aux.gesture(g);
                }
                Some(REGION_LIST) => {
                    self.list.gesture(g);
                }
                _ => {
                    self.page.gesture(g);
                }
            },
            UiEvent::Pointer(p) => {
                if !self.list.pointer(p) {
                    self.page.pointer(p);
                }
            }
            _ => {}
        }
    }
}

/// The pixel density written into a saved PNG.
const PNG_DPI: f32 = 96.0;

impl DevToolsApp {
    /// The output wrapped for `width`, made again only when something it depends on changed.
    fn wrapped(&mut self, c: &mut dyn Canvas, size: f32, width: f32) {
        let key = (self.out.ver, self.out.shown, width.to_bits(), size.to_bits());
        if self.vis.key == key {
            return;
        }
        let mut lines = Vec::new();
        for l in self.out.text.lines().take(self.out.shown) {
            let l: String = l.chars().take(LINE_CAP).collect();
            let t = tint(self.tool, &l, self.out.err);
            if l.is_empty() {
                lines.push((String::new(), t));
                continue;
            }
            for w in wrap(c, size, TextStyle::Mono, &l, width) {
                lines.push((w, t));
            }
        }
        self.vis = Visual { key, lines };
    }

    /// The QR picture: dark modules on light paper from the light theme (a code must be dark on light to scan, whatever the skin).
    fn draw_qr(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, at: (f32, f32), w: f32) -> f32 {
        let typed = self.input.text();
        let made = self.qr.made(&typed);
        let (small, gap) = (m.size(TypeRole::Small), m.gap(Space::Sm));
        let mut y = at.1;
        if let Some(q) = &made.qr {
            let side = w.min(m.em(QR_EM));
            let n = q.size + BOTH_SIDES as usize * qrcode::QUIET;
            let cell = (side / n as f32).max(1.0);
            let side = cell * n as f32;
            let paper = iyakki_ui_sdk::theme::LIGHT;
            c.rrect(Rect::new(at.0, y, side, side), m.radius(Radius::Sm), paper.card);
            for row in 0..q.size {
                let mut col = 0;
                while col < q.size {
                    if q.get(col, row) {
                        let start = col;
                        while col < q.size && q.get(col, row) {
                            col += 1;
                        }
                        let r = Rect::new(at.0 + (start + qrcode::QUIET) as f32 * cell, y + (row + qrcode::QUIET) as f32 * cell, (col - start) as f32 * cell, cell);
                        c.rect(r, paper.text);
                    } else {
                        col += 1;
                    }
                }
            }
            c.hit(Rect::new(at.0, y, side, side), Hit::new(0, "QR code", Role::Image).with_value(made.status.clone()));
            y += side + gap;
        }
        let col = if made.err { th.err } else { th.muted };
        let status = fit(c, small, &made.status, TextStyle::Regular, w);
        c.text(at.0, y, small, col, &status, TextStyle::Regular);
        y += m.leading(small);
        if let Some((note, bad)) = self.qr.note.clone() {
            let rows = wrap(c, small, TextStyle::Regular, &note, w);
            for r in rows {
                c.text(at.0, y, small, if bad { th.err } else { th.ok }, &r, TextStyle::Regular);
                y += m.leading(small);
            }
        }
        y - at.1
    }

    /// The page of the open tool in content coordinates; returns its height. `origin` is where the content's top left is on the pane.
    fn draw_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view: iyakki_ui_sdk::scrollarea::View, origin: (f32, f32)) -> f32 {
        let w = view.w;
        let (gap, tool) = (m.gap(Space::Md), &TOOLS[self.tool]);
        let (title, small, mono) = (m.size(TypeRole::Large), m.size(TypeRole::Small), m.size(TypeRole::Small));
        let mut y = 0.0;
        let t = fit(c, title, tool.name, TextStyle::Bold, w);
        c.text(0.0, y, title, th.text, &t, TextStyle::Bold);
        c.hit(Rect::new(0.0, y, w, m.leading(title)), Hit::new(0, tool.name, Role::Text));
        y += m.leading(title);
        for l in wrap(c, small, TextStyle::Regular, tool.blurb, w) {
            c.text(0.0, y, small, th.muted, &l, TextStyle::Regular);
            y += m.leading(small);
        }
        y += gap;

        // the boxes (and the label above each)
        let input_label = if tool.kind == Kind::Qr { qrcode::PRESETS[self.qr.preset].label } else { tool.input_label };
        self.input.label = input_label.into();
        self.input.placeholder = if tool.kind == Kind::Qr { qrcode::PRESETS[self.qr.preset].hint.into() } else { tool.input_hint.into() };
        c.text(0.0, y, small, th.dim, input_label, TextStyle::Regular);
        y += m.leading(small);
        let h = self.input.height(c, m, w);
        let r = self.input.draw(c, th, m, Rect::new(0.0, y, w, h));
        let n = self.input.line_count();
        self.record_box(REGION_INPUT, n, r, origin, view);
        y += h + gap;
        if let Some((label, rows, hint)) = tool.aux {
            self.aux.label = label.into();
            self.aux.placeholder = hint.into();
            self.aux.min_rows = rows.max(1);
            c.text(0.0, y, small, th.dim, label, TextStyle::Regular);
            y += m.leading(small);
            let h = self.aux.height(c, m, w);
            let r = self.aux.draw(c, th, m, Rect::new(0.0, y, w, h));
            let n = self.aux.line_count();
            self.record_box(REGION_AUX, n, r, origin, view);
            y += h + gap;
        }

        // the buttons, in a flow that wraps; the keyboard's one has a ring
        let buttons = self.buttons();
        let (bh, bgap) = (m.control_h(), m.gap(Space::Xs));
        let (mut x, mut by) = (0.0, y);
        for (i, (label, id)) in buttons.iter().enumerate() {
            let bw = widgets::button_width(c, m, label).min(w);
            if x > 0.0 && x + bw > w + 0.5 {
                x = 0.0;
                by += bh + bgap;
            }
            let b = Rect::new(x, by, bw, bh);
            widgets::button_with(c, th, m, b, &ButtonSpec::new(label, *id, i == 0 && tool.kind != Kind::Qr));
            if self.focus == Focus::Buttons && i == self.btn {
                c.outline(b, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
            }
            x += bw + bgap;
        }
        self.shown_buttons = buttons;
        y = by + bh + gap;

        // the QR picture or the output
        if tool.kind == Kind::Qr {
            y += self.draw_qr(c, th, m, (0.0, y), w) + gap;
        } else {
            y += self.draw_output(c, th, m, view, y, w, mono);
        }
        y
    }

    fn record_box(&mut self, id: u8, lines: usize, r: Rect, origin: (f32, f32), view: iyakki_ui_sdk::scrollarea::View) {
        // a box that shows all its lines gives the wheel to the page
        if lines > BOX_ROWS {
            let top = origin.1 - view.top;
            self.route.region(id, Rect::new(origin.0 + r.x, top + r.y, r.w, r.h));
        }
    }

    fn draw_output(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view: iyakki_ui_sdk::scrollarea::View, y0: f32, w: f32, size: f32) -> f32 {
        let pad = m.gap(Space::Md);
        let lh = m.leading(size);
        self.wrapped(c, size, (w - BOTH_SIDES * pad).max(size));
        let n = self.vis.lines.len();
        let h = if n == 0 { m.control_h() } else { n as f32 * lh + BOTH_SIDES * pad };
        let panel = Rect::new(0.0, y0, w, h);
        widgets::surface(c, th, m, panel, th.well, Radius::Sm, false);
        c.hit(Rect::new(0.0, y0, w, h.min(m.min_target())), Hit::new(A_OUT, "Output", Role::Text).with_value(format!("{} lines", self.out.total)));
        if n == 0 {
            let t = fit(c, size, "The output appears here.", TextStyle::Regular, w - BOTH_SIDES * pad);
            c.text(pad, y0 + (h - size) / 2.0, size, th.dim, &t, TextStyle::Regular);
            return h;
        }
        let first = (((view.top - y0 - pad) / lh).floor().max(0.0) as usize).min(n);
        let last = ((((view.top + view.h - y0 - pad) / lh).ceil().max(0.0)) as usize + 1).min(n);
        for i in first..last {
            let (text, t) = &self.vis.lines[i];
            if !text.is_empty() {
                c.text(pad, y0 + pad + i as f32 * lh, size, tint_color(th, *t), text, TextStyle::Mono);
            }
        }
        h
    }
}

impl UiApp for DevToolsApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        DevToolsApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Developer tools".into()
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
        matches!(self.focus, Focus::Input | Focus::Aux)
    }

    fn wants_hover(&self) -> bool {
        true
    }

    /// The finger is the app's own (the boxes, the list, the page) except over the chooser, which scrolls by the wheel steps the shell makes of a drag.
    fn wants_touch(&self) -> bool {
        self.chooser.is_none()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.route.track(ev, cx.hover.at);
        if matches!(ev, UiEvent::Tick) {
            self.poll_job();
            // the carets blink
            self.input.event(ev);
            self.aux.event(ev);
            return Flow::Stay;
        }
        if self.chooser.is_some() {
            return self.chooser_event(ev);
        }
        match ev {
            UiEvent::Key(k) => return self.key(*k, Mods::NONE),
            UiEvent::KeyMod(UiKey::Enter, m) if m.ctrl => self.run(0),
            UiEvent::KeyMod(k, m) => return self.key(*k, *m),
            UiEvent::Text(t) => match self.focus {
                Focus::Aux => {
                    self.aux.insert(t);
                }
                _ => {
                    self.focus_on(Focus::Input);
                    self.input.insert(t);
                }
            },
            UiEvent::Action(A_TOOL_BTN) => self.open_chooser(),
            UiEvent::Action(A_OUT) => self.focus_on(Focus::Buttons),
            UiEvent::Action(a) if (A_TOOL..A_TOOL + TOOLS.len() as u32).contains(a) => {
                self.select((*a - A_TOOL) as usize);
                self.focus_on(Focus::Input);
            }
            UiEvent::Action(a) if self.input.owns(*a) => {
                self.focus_on(Focus::Input);
                self.input.event(ev);
            }
            UiEvent::Action(a) if self.aux.owns(*a) => {
                self.focus_on(Focus::Aux);
                self.aux.event(ev);
            }
            UiEvent::Action(a) if self.page.owns(*a) => {
                self.page.action(*a);
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
            }
            UiEvent::Action(a) => {
                if let Some(i) = self.shown_buttons.iter().position(|(_, id)| id == a) {
                    self.btn = i;
                    self.focus_on(Focus::Buttons);
                }
                self.press(*a);
            }
            UiEvent::Wheel(_) | UiEvent::Gesture(_) | UiEvent::Pointer(_) => self.scroll_event(ev),
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        self.poll_job();
        self.route.begin_frame();
        let g = m.gutter();
        let gap = m.gap(Space::Md);
        let area = Rect::new(g, gap, (w - 2.0 * g).max(0.0), (h - gap - g).max(0.0));
        self.narrow = area.w < m.em(WIDE_EM);
        let page_area;
        if self.narrow {
            // one button that opens the chooser
            let b = Rect::new(area.x, area.y, area.w, m.control_h());
            widgets::button_with(c, &th, &m, b, &ButtonSpec::new(&format!("Tool: {}", TOOLS[self.tool].name), A_TOOL_BTN, false));
            page_area = Rect::new(area.x, b.bottom() + gap, area.w, (area.h - b.h - gap).max(0.0));
        } else {
            let lw = m.em(LIST_EM).min(area.w / LIST_MAX_SHARE);
            let list_area = Rect::new(area.x, area.y, lw, area.h);
            self.route.region(REGION_LIST, list_area);
            let tool = self.tool;
            let focus_list = self.focus == Focus::List;
            let mut list = std::mem::replace(&mut self.list, ScrollArea::new(A_LIST_SCROLL));
            list.draw(c, &th, &m, list_area, &mut |cc0, view| {
                let mut hc = HitClip::over(cc0, view, m.min_target());
                let cc: &mut dyn Canvas = &mut hc;
                let rh = m.min_target();
                let mut y = 0.0;
                for (i, t) in TOOLS.iter().enumerate() {
                    let r = Rect::new(0.0, y, view.w, rh);
                    widgets::row(cc, &th, &m, r, t.name, i == tool, A_TOOL + i as u32);
                    if i == tool && focus_list {
                        cc.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
                    }
                    y += rh + m.gap(Space::Xxs);
                }
                y
            });
            self.list = list;
            page_area = Rect::new(list_area.right() + gap, area.y, (area.w - lw - gap).max(0.0), area.h);
        }
        self.route.region(REGION_PAGE, page_area);
        let mut page = std::mem::replace(&mut self.page, ScrollArea::new(A_PAGE_SCROLL));
        let origin = (page_area.x, page_area.y);
        page.draw(c, &th, &m, page_area, &mut |cc, view| {
            let mut hc = HitClip::over(cc, view, m.min_target());
            self.draw_page(&mut hc, &th, &m, view, origin)
        });
        self.page = page;

        if let Some(d) = &self.chooser {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
    }
}

#[cfg(test)]
mod tests;
