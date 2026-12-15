//! LINUX WINDOW as an SDK app (migration of the native tiles, owner decision 2026-11-26): a graphical program of the Linux apps sandbox shown in an
//! IYAKKI window (`docs/LINUX-WINDOWS.md`). A page lists the sandbox's programs; Start opens one in a window below a status strip (its name, the size
//! of the picture, CPU, memory with its peak, processes, the sandbox's network switch). Keys (Alt and Ctrl too), the pointer, a right click, a drag and
//! the wheel go to the program; the screen is resized to the window after the size settles; the clipboard is bridged only by the two buttons (or an
//! explicit paste), as typed text. Up to four windows run in one app; `New window` puts the one on screen aside and shows the list again.
//!
//! Written only against `iyakki-ui-sdk`: the sandbox, the display and the process table are behind a [`LinuxWinPort`] (the core's in the shell,
//! `MemLinuxWin` in tests and in the browser preview), every colour comes from the theme and every size from the skin's tokens. The older tile
//! (`crates/iyakki-tile-linuxwin`) stays until the parity list in docs/development/SDK-MIGRATION-LINUXWIN-NOTES.md is closed.

use std::sync::Arc;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Image, ImageFormat, Role, TextStyle, MAX_IMAGE_BYTES, MAX_IMAGE_SIDE};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Gesture, Mods, Phase, Pointer, UiEvent, UiKey, SECONDARY};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::linuxwin::{cpu_percent, keysyms as ks, LinuxWinPort, Program, ScreenUpdate, Usage, MAX_SIZE, MAX_SLOTS, MIN_SIZE, NOTE, TEST_PROGRAMS};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "linuxwin";
/// The tile's accent (the older tile's colour).
pub const ACCENT: [u8; 4] = iyakki_ui_sdk::themecolours::LINUXWIN;
/// The header line while the list is shown, and the line while a window runs (the words of the older tile).
pub const HINT: &str = "Up/Down choose · Enter start · R refresh · Esc back";
pub const HINT_RUNNING: &str = "Keys (Alt too), mouse and wheel go to the program · New window opens another beside it · Stop closes this one · Hold Esc for two seconds to close it from the keyboard";
pub const HELP: [&str; 5] = [
    "Linux windows run a graphical program of the Linux apps sandbox in this window; closing the app stops every window.",
    "List: Up and Down choose a program, Enter or Start opens it, R reads the list again, Esc goes back.",
    "A window: every key, the pointer, a right click, a drag and the wheel go to the program (Esc too, so Esc does not leave the app). Hold Esc for two seconds to close the window from the keyboard.",
    "Stop closes the window on screen. New window puts it aside (it keeps running) and shows the list; up to four windows run at once and each has a button in the row above the picture.",
    "Copy from window and Paste into window bridge the clipboard as typed text, only when you press them.",
];

// ---- action numbers
const A_START: u32 = 1;
const A_REFRESH: u32 = 2;
const A_STOP: u32 = 3;
const A_COPY: u32 = 4;
const A_PASTE: u32 = 5;
const A_INSTALL_BASE: u32 = 6;
const A_NEW: u32 = 7;
const A_CURRENT: u32 = 8;
const A_PROGRAM_INSTALL: u32 = 10; // 10..: the offered test programs
const A_SWITCH: u32 = 30; // 30..: the other windows, by their place in the list
const A_WINDOW: u32 = 60;
const A_ROW: u32 = 100; // 100..: the programs
const A_PAGE: u32 = 400; // the scroll bar of the page (ScrollArea)

/// The area must stop changing this long before the display is asked for its size (milliseconds).
const RESIZE_SETTLE_MS: u64 = 300;
const SAMPLE_EVERY_MS: u64 = 1000;
/// The list of programs is read again this often while nothing runs (milliseconds).
const RECHECK_MS: u64 = 3000;
/// Wheel notches sent for one wheel event at most.
const MAX_NOTCHES: u32 = 20;
/// The key symbol of the left Control key (a pinch is sent as Control and the wheel, which programs read as zoom).
const KEYSYM_CTRL: u32 = 0xffe3;
/// A pinch changes by this much (a share of the first distance between the fingers) for one notch of the wheel.
const PINCH_STEP: f32 = 0.2;
/// Milliseconds in a second.
const MS_PER_S: f32 = 1000.0;
/// The size of the first window when the pane has not been drawn yet.
const DEFAULT_SIZE: (u32, u32) = (1024, 640);
/// The most programs the list draws.
const MAX_PROGRAMS: usize = 400;
/// The most text a paste carries.
const MAX_PASTE: usize = 64 * 1024;
/// Percent, kilobytes per megabyte and gigabyte.
const KB_MB: u64 = 1024;
const KB_GB: f64 = 1_048_576.0;
/// The status line keeps at least this much room for its words, in text sizes.
const STRIP_TEXT_EM: f32 = 9.0;
/// The narrowest a program row's text and a paragraph may be wrapped, in text sizes.
const MIN_PARA_EM: f32 = 6.0;

/// The largest side of the picture (what one display list image allows).
fn side_limit() -> u32 {
    MAX_SIZE.min(MAX_IMAGE_SIDE)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase_ {
    /// Linux windows are not installed (or still being installed).
    NotInstalled,
    NoAccess(String),
    Pick,
    Starting,
    Running,
    Ended(String),
}

/// The picture of a remote screen: RGBA bytes, cut into bands that each fit one display-list image (at most `MAX_IMAGE_BYTES`).
struct Frame {
    w: u32,
    h: u32,
    data: Vec<u8>,
    band_h: u32,
    /// The image of each band, made when it is drawn and dropped when a part of it changes.
    bands: Vec<Option<Image>>,
    seq: u64,
}

impl Frame {
    fn new(w: u32, h: u32) -> Option<Frame> {
        if w == 0 || h == 0 || w > side_limit() || h > side_limit() {
            return None;
        }
        let n = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        let band_h = ((MAX_IMAGE_BYTES / (w as usize * 4)).max(1) as u32).min(h);
        let count = h.div_ceil(band_h) as usize;
        Some(Frame { w, h, data: vec![0; n], band_h, bands: (0..count).map(|_| None).collect(), seq: 0 })
    }

    /// Copy a part of the picture in (cut to the picture's edge); the bands it touches are made again at the next frame.
    fn put(&mut self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]) {
        let x1 = x.saturating_add(w).min(self.w);
        let y1 = y.saturating_add(h).min(self.h);
        for yy in y.min(self.h)..y1 {
            for xx in x.min(self.w)..x1 {
                let from = ((yy - y) as usize * w as usize + (xx - x) as usize) * 4;
                let to = (yy as usize * self.w as usize + xx as usize) * 4;
                if let (Some(s), Some(d)) = (rgba.get(from..from + 4), self.data.get_mut(to..to + 4)) {
                    d.copy_from_slice(s);
                }
            }
        }
        if y < y1 {
            for b in (y / self.band_h)..=((y1 - 1) / self.band_h) {
                if let Some(slot) = self.bands.get_mut(b as usize) {
                    *slot = None;
                }
            }
        }
    }

    /// The image of band `i` and the row it starts at.
    fn band(&mut self, i: usize) -> Option<(u32, Image)> {
        let top = i as u32 * self.band_h;
        let rows = self.band_h.min(self.h.saturating_sub(top));
        if rows == 0 {
            return None;
        }
        if self.bands.get(i)?.is_none() {
            self.seq += 1;
            let from = top as usize * self.w as usize * 4;
            let to = from + rows as usize * self.w as usize * 4;
            let img = Image { format: ImageFormat::Rgba, width: self.w, height: rows, seq: self.seq, data: Arc::new(self.data.get(from..to)?.to_vec()) };
            self.bands[i] = Some(img);
        }
        self.bands[i].clone().map(|img| (top, img))
    }
}

/// Everything that belongs to one window of the app: the one on screen is `cur`, the others are parked.
struct Sess {
    slot: u32,
    name: String,
    live: bool,
    pm: Option<Frame>,
    pressed: bool,
    last_pos: Option<(i32, i32)>,
    /// The scale of the pinch when the last notch was sent.
    pinch: Option<f32>,
    want: (u32, u32),
    want_since: u64,
    sent: (u32, u32),
    usage: Usage,
    cpu: f32,
    peak_kb: u64,
    last_sample: Option<(u64, Usage)>,
    remote_clip: Option<String>,
}

impl Sess {
    fn empty() -> Sess {
        Sess { slot: 0, name: String::new(), live: false, pm: None, pressed: false, last_pos: None, pinch: None, want: (0, 0), want_since: 0, sent: (0, 0), usage: Usage::default(), cpu: 0.0, peak_kb: 0, last_sample: None, remote_clip: None }
    }

    fn frame_size(&self) -> (u32, u32) {
        self.pm.as_ref().map_or((0, 0), |p| (p.w, p.h))
    }

    /// Take what the display sent: copy the changed parts of its picture into ours. True when the picture changed.
    fn sync(&mut self, port: &mut dyn LinuxWinPort) -> bool {
        let mut changed = false;
        for u in port.updates(self.slot) {
            match u {
                ScreenUpdate::Full { w, h, rgba } => {
                    self.pm = Frame::new(w.max(1), h.max(1));
                    if let Some(pm) = &mut self.pm {
                        pm.put(0, 0, w, h, &rgba);
                    }
                    changed = true;
                }
                ScreenUpdate::Rect { x, y, w, h, rgba } => {
                    if let Some(pm) = &mut self.pm {
                        pm.put(x, y, w, h, &rgba);
                    }
                    changed = true;
                }
                ScreenUpdate::Clip(t) => self.remote_clip = Some(t),
            }
        }
        changed
    }
}

pub struct LinuxWinApp {
    port: Box<dyn LinuxWinPort>,
    phase: Phase_,
    programs: Vec<Program>,
    sel: usize,
    note: Option<(String, bool)>,
    cur: Sess,
    parked: Vec<Sess>,
    /// Where the remote screen was drawn last (the app's units).
    view: Rect,
    /// Device pixels to a unit of the app on the screen this pane is on (1 on an ordinary screen): the remote screen is asked for at this many times the area's size so the
    /// picture is sharp (F-SDK-4802).
    scale: f32,
    page: ScrollArea,
    follow: bool,
    sel_span: (f32, f32),
    network: bool,
    now: u64,
    checked: u64,
    can_install: bool,
    installing: bool,
    full_cli: bool,
    all_hosts: bool,
    job_running: bool,
    loaded: bool,
    /// The count of a held Esc in a running window (F-SDK-7520): it closes the window from the keyboard.
    held: iyakki_ui_sdk::exitchord::HeldEsc,
}

// ------------------------------------------------------------------------------------------------ keys

/// A key as RFB key events `(down, keysym)`: modifiers go down before the key and up after it; a repeat is the same sequence again.
pub fn key_syms(k: UiKey, m: Mods) -> Vec<(bool, u32)> {
    let (mut mods, sym): (Vec<u32>, u32) = {
        let mut mods = Vec::new();
        if m.ctrl {
            mods.push(ks::CONTROL_L);
        }
        if m.alt {
            mods.push(ks::ALT_L);
        }
        let sym = match k {
            UiKey::Char(c) => {
                if (m.ctrl || m.alt) && c.is_ascii_uppercase() {
                    mods.push(ks::SHIFT_L);
                }
                ks::from_char(if m.ctrl || m.alt { c.to_ascii_lowercase() } else { c })
            }
            UiKey::Enter => ks::RETURN,
            UiKey::Backspace => ks::BACKSPACE,
            UiKey::Delete => ks::DELETE,
            UiKey::Tab if m.shift => {
                mods.push(ks::SHIFT_L);
                ks::ISO_LEFT_TAB
            }
            UiKey::Tab => ks::TAB,
            UiKey::Esc => ks::ESCAPE,
            UiKey::Up => ks::UP,
            UiKey::Down => ks::DOWN,
            UiKey::Left => ks::LEFT,
            UiKey::Right => ks::RIGHT,
            UiKey::Home => ks::HOME,
            UiKey::End => ks::END,
            UiKey::PageUp => ks::PAGE_UP,
            UiKey::PageDown => ks::PAGE_DOWN,
            UiKey::F(n) => ks::function_key(n),
        };
        // Shift with a key that is not a character (an arrow, Home, ...) is a held Shift; with Tab it is the back-tab above
        if m.shift && !matches!(k, UiKey::Char(_) | UiKey::Tab) {
            mods.push(ks::SHIFT_L);
        }
        (mods, sym)
    };
    let mut v: Vec<(bool, u32)> = mods.iter().map(|x| (true, *x)).collect();
    v.push((true, sym));
    v.push((false, sym));
    mods.reverse();
    v.extend(mods.into_iter().map(|x| (false, x)));
    v
}

/// Program names (words of them) that are terminal emulators: there Ctrl+C is the interrupt and the copy is Ctrl+Shift+C.
const TERMINAL_WORDS: [&str; 18] = ["xterm", "terminal", "konsole", "alacritty", "kitty", "foot", "wezterm", "urxvt", "rxvt", "tilix", "terminator", "tmux", "sakura", "guake", "st", "lxterminal", "qterminal", "console"];

/// Is this program a terminal emulator (by its name)?
pub fn terminal_like(program: &str) -> bool {
    program.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| TERMINAL_WORDS.contains(&w))
}

/// The key to send to the program. With the Mac profile Command+C reaches the window as Ctrl+C and Command+V as Ctrl+V; a terminal program would take
/// the first as an interrupt, so for a terminal they become Ctrl+Shift+C and Ctrl+Shift+V (its copy and paste). Control+C always stays the interrupt;
/// every other program gets Ctrl+C and Ctrl+V, which are copy and paste there.
pub fn key_for_program(k: UiKey, m: Mods, program: &str, from_command: bool) -> (UiKey, Mods) {
    match k {
        UiKey::Char(c @ ('c' | 'v')) if m.ctrl && from_command && terminal_like(program) => (UiKey::Char(c.to_ascii_uppercase()), m),
        other => (other, m),
    }
}

/// Ctrl+V as key events (what pasting into the program does after the text is on its clipboard).
pub fn paste_keys() -> Vec<(bool, u32)> {
    key_syms(UiKey::Char('v'), Mods::CTRL)
}

/// The size to ask the remote screen for: the area, kept within what the sandbox's script, the protocol and one picture take.
pub fn wanted_size(view: Rect) -> (u32, u32) {
    wanted_size_at(view, 1.0)
}

/// The size of the remote screen that fills `view` sharply on a screen with `scale` device pixels to a unit of the app (F-SDK-4802): the area's size times the scale, so one
/// remote pixel is one device pixel; the limits are the same as at scale 1.
pub fn wanted_size_at(view: Rect, scale: f32) -> (u32, u32) {
    let hi = side_limit();
    let k = scale.clamp(1.0, MAX_SCALE);
    (((view.w.max(0.0) * k) as u32).clamp(MIN_SIZE, hi), ((view.h.max(0.0) * k) as u32).clamp(MIN_SIZE, hi))
}

/// The most device pixels to a unit the picture is made sharp for.
pub const MAX_SCALE: f32 = 4.0;

/// A position in the app as a position in the remote screen, when inside the area.
pub fn to_remote(view: Rect, x: f32, y: f32) -> Option<(i32, i32)> {
    to_remote_at(view, x, y, 1.0)
}

/// The same on a screen with `scale` device pixels to a unit: the remote screen has `scale` pixels where the app has one unit.
pub fn to_remote_at(view: Rect, x: f32, y: f32, scale: f32) -> Option<(i32, i32)> {
    let k = scale.clamp(1.0, MAX_SCALE);
    let (px, py) = (x - view.x, y - view.y);
    (px >= 0.0 && py >= 0.0 && px < view.w && py < view.h).then_some(((px * k) as i32, (py * k) as i32))
}

/// "85 MB", "1.2 GB": short figures for the strip.
pub fn mem_text(kb: u64) -> String {
    if kb >= KB_MB * KB_MB { format!("{:.1} GB", kb as f64 / KB_GB) } else { format!("{} MB", kb / KB_MB) }
}

impl LinuxWinApp {
    /// The app over a port (a fake in tests): it reads what is installed at once.
    pub fn new(port: Box<dyn LinuxWinPort>) -> LinuxWinApp {
        let mut a = LinuxWinApp::deferred(port);
        a.load();
        a
    }

    /// The app over a port that is not asked yet: the first heartbeat asks.
    pub fn deferred(port: Box<dyn LinuxWinPort>) -> LinuxWinApp {
        LinuxWinApp {
            port,
            phase: Phase_::NotInstalled,
            programs: Vec::new(),
            sel: 0,
            note: None,
            cur: Sess::empty(),
            parked: Vec::new(),
            view: Rect::new(0.0, 0.0, 0.0, 0.0),
            scale: 1.0,
            page: ScrollArea::new(A_PAGE),
            follow: false,
            sel_span: (0.0, 0.0),
            network: false,
            now: 0,
            checked: 0,
            can_install: false,
            installing: false,
            full_cli: false,
            all_hosts: false,
            job_running: false,
            held: iyakki_ui_sdk::exitchord::HeldEsc::new(),
            loaded: false,
        }
    }

    /// An app over an in-memory port with nothing installed: what a host shows before it has the core.
    pub fn empty() -> LinuxWinApp {
        LinuxWinApp::new(Box::new(iyakki_ui_sdk::linuxwin::MemLinuxWin::not_installed()))
    }

    fn load(&mut self) {
        self.loaded = true;
        self.can_install = self.port.can_install();
        self.full_cli = self.port.full_cli();
        self.all_hosts = self.port.all_hosts();
        self.refresh();
    }

    // ---- what the tests and the chat tools read

    pub fn phase(&self) -> &Phase_ {
        &self.phase
    }
    pub fn programs(&self) -> &[Program] {
        &self.programs
    }
    pub fn selected(&self) -> usize {
        self.sel
    }
    pub fn note(&self) -> Option<&(String, bool)> {
        self.note.as_ref()
    }
    pub fn running(&self) -> bool {
        self.phase == Phase_::Running
    }
    /// How many windows the app has: the one on screen (also while it starts) and the others.
    pub fn windows(&self) -> usize {
        self.parked.len() + usize::from(self.cur.live || self.phase == Phase_::Starting)
    }
    /// The names of the other windows, in the order of the buttons.
    pub fn parked_names(&self) -> Vec<String> {
        self.parked.iter().map(|p| p.name.clone()).collect()
    }
    /// The slot of the window on screen (or being started).
    pub fn slot(&self) -> u32 {
        self.cur.slot
    }
    /// The picture's size, when there is one.
    pub fn frame_size(&self) -> (u32, u32) {
        self.cur.frame_size()
    }
    pub fn usage(&self) -> Usage {
        self.cur.usage
    }
    pub fn cpu(&self) -> f32 {
        self.cur.cpu
    }
    pub fn peak_kb(&self) -> u64 {
        self.cur.peak_kb
    }
    pub fn program_name(&self) -> &str {
        &self.cur.name
    }
    /// Where the picture was drawn last.
    pub fn view_rect(&self) -> Rect {
        self.view
    }

    fn say(&mut self, t: impl Into<String>, good: bool) {
        self.note = Some((t.into(), good));
    }

    /// Read what is installed (files only) and set the phase when nothing is running.
    pub fn refresh(&mut self) {
        self.checked = self.now;
        self.job_running = self.port.base_install_running();
        if matches!(self.phase, Phase_::Starting | Phase_::Running) {
            return;
        }
        if !self.full_cli {
            self.phase = Phase_::NoAccess("Linux windows run programs of your choosing, so they need the full command-line permission (administrators and operators have it).".into());
            return;
        }
        match self.port.sandbox() {
            Ok(sb) if sb.ready => {
                self.programs = sb.programs;
                self.programs.truncate(MAX_PROGRAMS);
                self.sel = self.sel.min(self.programs.len().saturating_sub(1));
                self.network = sb.network;
                if !matches!(self.phase, Phase_::Ended(_)) {
                    self.phase = Phase_::Pick;
                }
            }
            Ok(_) => {
                self.programs.clear();
                self.phase = Phase_::NotInstalled;
            }
            Err(e) => self.phase = Phase_::Ended(e),
        }
    }

    /// The lowest slot no window of the app uses.
    fn free_slot(&self) -> Option<u32> {
        let used = |n: u32| self.parked.iter().any(|p| p.slot == n) || ((self.cur.live || self.phase == Phase_::Starting) && self.cur.slot == n);
        (0..MAX_SLOTS).find(|n| !used(*n))
    }

    /// Start the selected program: the sandbox, the display and the connection come up in the background (the port's).
    pub fn start(&mut self) {
        let Some(p) = self.programs.get(self.sel).cloned() else { return self.say("Choose a program first (or install a test program).", false) };
        if !self.full_cli {
            return;
        }
        // a sandbox with its network on can reach any server: only an account allowed every host runs it (as the CLI does)
        match self.port.network() {
            Ok(on) if on && !self.all_hosts => return self.say("The sandbox has its network on, so it can reach any server; your account may not run it. Turn the network off on the Linux apps page.", false),
            Ok(on) => self.network = on,
            Err(e) => return self.say(e, false),
        }
        let Some(slot) = self.free_slot() else { return self.say(format!("At most {MAX_SLOTS} windows run at once in the app; close one first."), false) };
        let (w, h) = if self.view.w < 1.0 { DEFAULT_SIZE } else { wanted_size_at(self.view, self.scale) };
        if let Err(e) = self.port.begin_start(&p, w, h, slot) {
            return self.say(e, false);
        }
        self.cur = Sess { slot, name: p.name.clone(), want: (w, h), sent: (w, h), ..Sess::empty() };
        self.phase = Phase_::Starting;
        self.note = None;
    }

    /// Stop the window on screen (or its start) and everything of the sandbox that runs for it.
    pub fn stop(&mut self) {
        if self.phase == Phase_::Starting {
            self.port.cancel_start(self.cur.slot);
        } else if self.cur.live {
            self.port.stop(self.cur.slot);
        }
        self.cur = Sess { slot: self.cur.slot, name: self.cur.name.clone(), ..Sess::empty() };
    }

    /// Stop every window of the app (the app is closing).
    pub fn stop_all(&mut self) {
        self.stop();
        for p in std::mem::take(&mut self.parked) {
            self.port.stop(p.slot);
        }
    }

    /// Put the window on screen aside (it keeps running) and show the list, to start another one beside it.
    pub fn new_window(&mut self) {
        if !self.running() {
            return;
        }
        if self.windows() >= MAX_SLOTS as usize {
            return self.say(format!("At most {MAX_SLOTS} windows run at once in the app; close one first."), false);
        }
        let s = std::mem::replace(&mut self.cur, Sess::empty());
        self.parked.push(s);
        self.phase = Phase_::Pick;
        self.note = None;
        self.refresh();
    }

    /// Bring the `i`-th other window onto the screen. The one that was on screen goes aside, unless nothing runs there.
    pub fn switch_to(&mut self, i: usize) {
        if i >= self.parked.len() || self.phase == Phase_::Starting {
            return;
        }
        let mut p = self.parked.remove(i);
        if self.running() {
            std::mem::swap(&mut self.cur, &mut p);
            self.parked.insert(i, p);
        } else {
            std::mem::swap(&mut self.cur, &mut p);
        }
        self.phase = Phase_::Running;
        self.note = None;
        self.cur.sync(&mut *self.port);
    }

    /// Install the base system of the Linux windows (a detached job; administrators).
    pub fn install_base(&mut self) {
        if !self.can_install {
            return self.say("Only an administrator can install it.", false);
        }
        match self.port.start_base_install() {
            Ok(()) => {
                self.job_running = true;
                self.say("Started: Install Linux windows. Progress is beside the clock.", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Install one of the test programs (apt takes a while, so the port does it in the background); the list refreshes after.
    pub fn install_program(&mut self, i: usize) {
        let Some((pkg, _)) = TEST_PROGRAMS.get(i) else { return };
        if !self.can_install {
            return self.say("Only an administrator can install programs for the sandbox.", false);
        }
        if self.installing {
            return self.say("An install is running already.", false);
        }
        match self.port.begin_install(pkg) {
            Ok(()) => {
                self.installing = true;
                self.say(format!("Installing {pkg} with apt: this takes a minute (the network of the sandbox is on only while it runs) ..."), true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Put typed text on the program's clipboard and press Ctrl+V there. Only ever called for an explicit paste (the button or a paste).
    pub fn paste_text(&mut self, t: &str) {
        if !self.running() {
            return;
        }
        let t: String = t.chars().take(MAX_PASTE).collect();
        self.port.cut_text(self.cur.slot, &t);
        self.keys(&paste_keys());
        self.say("Pasted your clipboard text into the program (as text only).", true);
    }

    /// Copy the program's clipboard text to the person's clipboard.
    pub fn copy_from_window(&mut self) {
        match self.cur.remote_clip.clone().filter(|t| !t.is_empty()) {
            Some(t) => {
                self.port.set_clipboard(&t);
                self.say("Copied the program's clipboard text.", true);
            }
            None => self.say("The program has not copied any text yet.", false),
        }
    }

    fn paste_from_clipboard(&mut self) {
        match self.port.clipboard_text().filter(|t| !t.is_empty()) {
            Some(t) => self.paste_text(&t),
            None => self.say("Your clipboard has no text.", false),
        }
    }

    fn keys(&mut self, seq: &[(bool, u32)]) {
        for (down, sym) in seq {
            self.port.key(self.cur.slot, *down, *sym);
        }
    }

    fn pointer(&mut self, x: i32, y: i32, buttons: u8) {
        self.cur.last_pos = Some((x, y));
        self.port.pointer(self.cur.slot, x, y, buttons);
    }

    // ---- the heartbeat

    fn tick(&mut self) {
        if self.installing {
            if let Some(r) = self.port.install_answer() {
                self.installing = false;
                match r {
                    Ok(()) => self.say("Installed. It is in the list now.", true),
                    Err(e) => self.say(e, false),
                }
                self.refresh();
            }
        }
        if self.phase == Phase_::Starting {
            match self.port.start_answer(self.cur.slot) {
                Some(Ok(())) => {
                    self.cur.live = true;
                    self.phase = Phase_::Running;
                    self.cur.pm = None;
                    self.cur.sync(&mut *self.port);
                }
                Some(Err(e)) => self.phase = Phase_::Ended(e),
                None => {}
            }
        }
        if !self.parked.is_empty() {
            self.serve_parked();
        }
        if self.phase == Phase_::Running {
            self.cur.sync(&mut *self.port);
            if let Some(why) = self.port.ended(self.cur.slot) {
                self.window_ended(why);
                return;
            }
            self.maybe_resize();
            self.sample();
        } else if matches!(self.phase, Phase_::NotInstalled | Phase_::Pick) && self.now.saturating_sub(self.checked) > RECHECK_MS {
            self.refresh();
        }
    }

    /// The window on screen ended: another one comes forward, or the page says why.
    fn window_ended(&mut self, why: String) {
        let name = self.cur.name.clone();
        self.stop();
        if self.parked.is_empty() {
            self.phase = Phase_::Ended(why);
        } else {
            self.phase = Phase_::Pick;
            self.switch_to(self.parked.len() - 1);
            self.say(format!("The window {name} ended: {why}"), false);
        }
    }

    /// The other windows keep their picture and clipboard up to date; one whose program ended is dropped from the list.
    fn serve_parked(&mut self) {
        let mut i = 0;
        while i < self.parked.len() {
            self.parked[i].sync(&mut *self.port);
            let slot = self.parked[i].slot;
            if let Some(why) = self.port.ended(slot) {
                let p = self.parked.remove(i);
                self.port.stop(p.slot);
                self.say(format!("The window {} ended: {why}", p.name), false);
            } else {
                i += 1;
            }
        }
    }

    /// Ask the display for the size of the area once the area has stopped changing.
    fn maybe_resize(&mut self) {
        if self.view.w < 1.0 || self.view.h < 1.0 {
            return;
        }
        let want = wanted_size_at(self.view, self.scale);
        if want != self.cur.want {
            self.cur.want = want;
            self.cur.want_since = self.now;
            return;
        }
        let have = self.cur.frame_size();
        if want != self.cur.sent && want != have && self.now.saturating_sub(self.cur.want_since) >= RESIZE_SETTLE_MS {
            self.cur.sent = want;
            if !self.port.request_resize(self.cur.slot, want.0, want.1) {
                // a server that cannot resize keeps its size; the picture is drawn as it is
                self.cur.sent = have;
            }
        }
    }

    fn sample(&mut self) {
        let now = self.now;
        if self.cur.last_sample.is_some_and(|(t, _)| now.saturating_sub(t) < SAMPLE_EVERY_MS) {
            return;
        }
        let u = self.port.usage(self.cur.slot);
        if let Some((t, before)) = self.cur.last_sample {
            self.cur.cpu = cpu_percent(before, u, now.saturating_sub(t) as f32 / MS_PER_S);
        }
        self.cur.peak_kb = self.cur.peak_kb.max(u.rss_kb);
        self.cur.usage = u;
        self.cur.last_sample = Some((now, u));
    }

    // ---- events

    fn pick_key(&mut self, k: UiKey) -> Flow {
        match k {
            UiKey::Up if self.sel > 0 => {
                self.sel -= 1;
                self.follow = true;
            }
            UiKey::Down if self.sel + 1 < self.programs.len() => {
                self.sel += 1;
                self.follow = true;
            }
            UiKey::Enter if self.phase == Phase_::Pick => self.start(),
            UiKey::Char('r' | 'R') => {
                self.note = None;
                self.refresh();
            }
            UiKey::Esc => return Flow::Back,
            UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End => {
                self.page.key(k);
            }
            _ => {}
        }
        Flow::Stay
    }

    fn pointer_event(&mut self, p: &Pointer) {
        if !self.running() {
            self.page.pointer(p);
            return;
        }
        let at = to_remote_at(self.view, p.x, p.y, self.scale);
        let rel = (((p.x - self.view.x) * self.scale) as i32, ((p.y - self.view.y) * self.scale) as i32);
        if p.id == SECONDARY {
            if p.phase == Phase::Down {
                if let Some((x, y)) = at {
                    self.pointer(x, y, 0);
                    self.pointer(x, y, 4);
                    self.pointer(x, y, 0);
                }
            }
            return;
        }
        match p.phase {
            Phase::Down => {
                if let Some((x, y)) = at {
                    if self.cur.pressed {
                        // the shell repeats the press while the button is held: a drag
                        self.pointer(x, y, 1);
                    } else {
                        self.cur.pressed = true;
                        self.pointer(x, y, 0);
                        self.pointer(x, y, 1);
                    }
                }
            }
            Phase::Move => {
                if self.cur.pressed {
                    self.pointer(rel.0, rel.1, 1);
                } else if let Some((x, y)) = at {
                    if self.cur.last_pos != Some((x, y)) {
                        self.pointer(x, y, 0);
                    }
                } else {
                    self.cur.last_pos = None;
                }
            }
            Phase::Up | Phase::Cancel => {
                if self.cur.pressed {
                    self.cur.pressed = false;
                    self.pointer(rel.0, rel.1, 0);
                }
            }
        }
    }

    /// A finger on a touch screen, for the program: a long press is a right click at the place, and a pinch is Control and the wheel at the place between
    /// the fingers (one notch for each [`PINCH_STEP`] of change), which programs read as zoom. Other gestures (a tap, a drag) already came as the pointer.
    fn touch_gesture(&mut self, g: &Gesture) {
        match *g {
            Gesture::LongPress { x, y } => {
                if let Some((px, py)) = to_remote_at(self.view, x, y, self.scale) {
                    self.pointer(px, py, 0);
                    self.pointer(px, py, 4);
                    self.pointer(px, py, 0);
                }
            }
            Gesture::Pinch { scale, x, y } => {
                let Some((px, py)) = to_remote_at(self.view, x, y, self.scale) else { return };
                let from = *self.cur.pinch.get_or_insert(1.0);
                let notches = ((scale - from).abs() / PINCH_STEP).floor() as u32;
                if notches == 0 {
                    return;
                }
                let notches = notches.min(MAX_NOTCHES);
                let mask = if scale > from { 8u8 } else { 16u8 };
                self.keys(&[(true, KEYSYM_CTRL)]);
                self.pointer(px, py, 0);
                for _ in 0..notches {
                    self.pointer(px, py, mask);
                    self.pointer(px, py, 0);
                }
                self.keys(&[(false, KEYSYM_CTRL)]);
                self.cur.pinch = Some(from + (scale - from).signum() * notches as f32 * PINCH_STEP);
            }
            Gesture::PinchEnd { .. } => self.cur.pinch = None,
            _ => {}
        }
    }

    fn wheel(&mut self, n: i32) {
        if let (true, Some((px, py))) = (self.running(), self.cur.last_pos) {
            let mask = if n > 0 { 8u8 } else { 16u8 };
            for _ in 0..n.unsigned_abs().min(MAX_NOTCHES) {
                self.pointer(px, py, mask);
                self.pointer(px, py, 0);
            }
        } else if !self.running() {
            self.page.wheel(n);
        }
    }

    fn action(&mut self, a: u32) {
        match a {
            A_START => self.start(),
            A_REFRESH => {
                if matches!(self.phase, Phase_::Ended(_)) {
                    self.phase = Phase_::Pick;
                }
                self.note = None;
                self.refresh();
            }
            A_STOP => {
                self.stop();
                self.phase = Phase_::Pick;
                if self.parked.is_empty() {
                    self.refresh();
                } else {
                    self.switch_to(self.parked.len() - 1);
                }
            }
            A_NEW => self.new_window(),
            A_COPY => self.copy_from_window(),
            A_PASTE => self.paste_from_clipboard(),
            A_INSTALL_BASE => self.install_base(),
            i if (A_SWITCH..A_SWITCH + MAX_SLOTS).contains(&i) => self.switch_to((i - A_SWITCH) as usize),
            i if (A_PROGRAM_INSTALL..A_PROGRAM_INSTALL + TEST_PROGRAMS.len() as u32).contains(&i) => self.install_program((i - A_PROGRAM_INSTALL) as usize),
            i if (A_ROW..A_ROW + MAX_PROGRAMS as u32).contains(&i) && self.phase == Phase_::Pick => self.sel = ((i - A_ROW) as usize).min(self.programs.len().saturating_sub(1)),
            _ => {}
        }
    }

    // ---- drawing

    fn strip_text(&self) -> String {
        let (w, h) = self.cur.frame_size();
        format!("{} · {}x{} · CPU {:.0}% · memory {} (peak {}) · {} process(es) · network {}", self.cur.name, w, h, self.cur.cpu, mem_text(self.cur.usage.rss_kb), mem_text(self.cur.peak_kb), self.cur.usage.procs, if self.network { "on" } else { "off" })
    }

    /// The rows a flow of buttons of these widths takes in `w`, and its height (what `widgets::button_flow` draws).
    fn flow_height(m: &Metrics, widths: &[f32], w: f32) -> f32 {
        let (h, gap) = (m.control_h(), m.gap(Space::Xs));
        let (mut x, mut rows) = (0.0f32, 1.0f32);
        for bw in widths {
            let bw = bw.min(w);
            if x > 0.0 && x + bw > w + 0.5 {
                x = 0.0;
                rows += 1.0;
            }
            x += bw + gap;
        }
        rows * h + (rows - 1.0) * gap
    }

    fn draw_running(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (gap, pad) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let body = m.size(TypeRole::Body);
        // the buttons of the strip, from the right; the labels the older tile had
        let labels: [(&str, u32); 4] = [("Stop", A_STOP), ("New window", A_NEW), ("Paste into window", A_PASTE), ("Copy from window", A_COPY)];
        let widths: Vec<f32> = labels.iter().map(|(l, _)| widgets::button_width(c, m, l)).collect();
        let min_text = m.em(STRIP_TEXT_EM);
        let one_row = widths.iter().sum::<f32>() + gap * widths.len() as f32 + min_text + 2.0 * pad <= area.w;
        let text = self.strip_text();
        let strip_h = if one_row { m.control_h() + 2.0 * gap } else { body * 1.5 + pad + Self::flow_height(m, &widths, (area.w - 2.0 * pad).max(0.0)) + 2.0 * gap };
        let strip = Rect::new(area.x, area.y, area.w, strip_h.min(area.h));
        c.rect(strip, th.card);
        if one_row {
            let mut x = strip.right() - pad;
            let by = strip.y + gap;
            for ((label, action), bw) in labels.iter().zip(&widths) {
                x -= bw;
                let mut b = ButtonSpec::new(label, *action, false);
                b.danger = *action == A_STOP;
                widgets::button_with(c, th, m, Rect::new(x, by, *bw, m.control_h()), &b);
                x -= gap;
            }
            let t = fit(c, body, &text, TextStyle::Regular, (x - strip.x - 2.0 * pad).max(0.0));
            c.text(strip.x + pad, strip.y + (strip.h - body) / 2.0, body, th.muted, &t, TextStyle::Regular);
        } else {
            let t = fit(c, body, &text, TextStyle::Regular, (strip.w - 2.0 * pad).max(0.0));
            c.text(strip.x + pad, strip.y + gap, body, th.muted, &t, TextStyle::Regular);
            let specs: Vec<ButtonSpec> = labels
                .iter()
                .map(|(l, a)| {
                    let mut b = ButtonSpec::new(l, *a, false);
                    b.danger = *a == A_STOP;
                    b
                })
                .collect();
            widgets::button_flow(c, th, m, Rect::new(strip.x + pad, strip.y + gap + body * 1.5 + pad, (strip.w - 2.0 * pad).max(0.0), strip.h), &specs);
        }
        let mut view = Rect::new(area.x, strip.bottom(), area.w, (area.bottom() - strip.bottom()).max(0.0));
        if !self.parked.is_empty() {
            // one row of buttons: the window on screen is marked, a press on another brings it forward
            let mut tabs: Vec<(String, Option<usize>)> = self.parked.iter().enumerate().map(|(i, p)| (format!("{}: {}", p.slot + 1, p.name), Some(i))).collect();
            tabs.push((format!("{}: {}", self.cur.slot + 1, self.cur.name), None));
            tabs.sort_by(|a, b| a.0.cmp(&b.0));
            let tw: Vec<f32> = tabs.iter().map(|(l, _)| widgets::button_width(c, m, l)).collect();
            let h = Self::flow_height(m, &tw, (view.w - 2.0 * pad).max(0.0)) + 2.0 * gap;
            let row = Rect::new(view.x, view.y, view.w, h.min(view.h));
            c.rect(row, th.card);
            let specs: Vec<ButtonSpec> = tabs
                .iter()
                .map(|(l, which)| {
                    let (action, primary) = match which {
                        Some(i) => (A_SWITCH + *i as u32, false),
                        None => (A_CURRENT, true),
                    };
                    ButtonSpec::new(l, action, primary)
                })
                .collect();
            widgets::button_flow(c, th, m, Rect::new(row.x + pad, row.y + gap, (row.w - 2.0 * pad).max(0.0), row.h), &specs);
            view = Rect::new(view.x, row.bottom(), view.w, (view.bottom() - row.bottom()).max(0.0));
        }
        self.view = view;
        c.rect(view, th.well);
        c.hit(view, Hit::new(A_WINDOW, "linux window", Role::Image));
        let scale = self.scale;
        let Some(pm) = &mut self.cur.pm else { return };
        let (ox, oy) = (view.x, view.y);
        c.clipped(view, &mut |cc| {
            for i in 0..pm.bands.len() {
                if let Some((top, img)) = pm.band(i) {
                    // the picture has `scale` pixels to a unit: drawn at its own pixel size divided by that, one remote pixel is one device pixel
                    let r = Rect::new(ox, oy + top as f32 / scale, img.width as f32 / scale, img.height as f32 / scale);
                    if r.y < view.bottom() {
                        cc.image(r, &img);
                    }
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn para(c: &mut dyn Canvas, y: &mut f32, size: f32, color: [u8; 4], w: f32, text: &str, gap: f32) {
        let lines = wrap(c, size, TextStyle::Regular, text, w);
        for l in lines {
            c.text(0.0, *y, size, color, &l, TextStyle::Regular);
            *y += size * 1.4;
        }
        *y += gap;
    }

    fn draw_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (phase, programs, note, sel) = (self.phase.clone(), self.programs.clone(), self.note.clone(), self.sel);
        let (can_install, job_running, parked) = (self.can_install, self.job_running, self.parked.iter().enumerate().map(|(i, p)| (i, format!("{}: {}", p.slot + 1, p.name))).collect::<Vec<_>>());
        let starting = self.cur.name.clone();
        let mut span = (0.0, 0.0);
        self.page.draw(c, th, m, area, &mut |c, view| {
            let (body, gap) = (m.size(TypeRole::Body), m.gap(Space::Md));
            let w = view.w.max(m.em(MIN_PARA_EM));
            let mut y = 0.0;
            c.text(0.0, y, m.size(TypeRole::Title), th.text, "Linux windows", TextStyle::Bold);
            y += m.size(TypeRole::Title) * 1.8;
            if !parked.is_empty() && phase != Phase_::Starting {
                c.text(0.0, y, body, th.muted, "Running:", TextStyle::Regular);
                y += body * 1.6;
                let specs: Vec<ButtonSpec> = parked.iter().map(|(i, l)| ButtonSpec::new(l, A_SWITCH + *i as u32, false)).collect();
                let end = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, area.h), &specs);
                y = end.bottom + gap;
            }
            match &phase {
                Phase_::NoAccess(msg) => Self::para(c, &mut y, body, th.err, w, msg, gap),
                Phase_::NotInstalled => {
                    Self::para(c, &mut y, body, th.muted, w, NOTE, gap);
                    if job_running {
                        Self::para(c, &mut y, body, th.ok, w, "Installing: progress is beside the clock in the top bar.", gap);
                    } else if can_install {
                        Self::para(c, &mut y, body, th.dim, w, "Install makes a Debian 12 sandbox named gui and installs the display server with apt (about 250 MB, needs the network). Nothing is shipped in IYAKKI.", gap);
                        let bw = widgets::button_width(c, m, "Install Linux windows").min(w);
                        let r = widgets::button(c, th, m, Rect::new(0.0, y, bw, m.control_h()), "Install Linux windows", A_INSTALL_BASE, true);
                        y = r.bottom() + gap;
                    } else {
                        Self::para(c, &mut y, body, th.dim, w, "Ask an administrator to install it (Store, Setup, Linux windows).", gap);
                    }
                }
                Phase_::Starting => Self::para(c, &mut y, body, th.muted, w, &format!("Starting {starting} ... the sandbox, the display and the connection come up in a few seconds."), gap),
                Phase_::Ended(msg) => {
                    Self::para(c, &mut y, body, th.err, w, &format!("Stopped: {msg}"), gap);
                    let bw = widgets::button_width(c, m, "Back to the list").min(w);
                    let r = widgets::button(c, th, m, Rect::new(0.0, y, bw, m.control_h()), "Back to the list", A_REFRESH, true);
                    y = r.bottom() + gap;
                }
                Phase_::Pick => {
                    Self::para(c, &mut y, body, th.muted, w, "Choose a graphical program of the sandbox. It opens in this window; closing the app stops it.", gap);
                    if programs.is_empty() {
                        Self::para(c, &mut y, body, th.dim, w, "No graphical program is installed yet. Install a test program below, or any package with apt on the Linux apps page.", gap);
                    }
                    for (i, p) in programs.iter().enumerate() {
                        let r = widgets::row(c, th, m, Rect::new(0.0, y, w, m.min_target()), &format!("{}  ({})", p.name, p.exec.join(" ")), i == sel, A_ROW + i as u32);
                        if i == sel {
                            span = (r.y, r.h);
                        }
                        y = r.bottom() + m.gap(Space::Xxs);
                    }
                    y += gap;
                    let installs: Vec<String> = TEST_PROGRAMS.iter().map(|(pkg, _)| format!("Install {pkg}")).collect();
                    let mut specs: Vec<ButtonSpec> = Vec::new();
                    if !programs.is_empty() {
                        specs.push(ButtonSpec::new("Start", A_START, true));
                    }
                    specs.push(ButtonSpec::new("Refresh", A_REFRESH, false));
                    if can_install {
                        for (i, label) in installs.iter().enumerate() {
                            specs.push(ButtonSpec::new(label, A_PROGRAM_INSTALL + i as u32, false));
                        }
                    }
                    let end = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, area.h), &specs);
                    y = end.bottom + gap;
                }
                Phase_::Running => {}
            }
            if let Some((t, good)) = &note {
                Self::para(c, &mut y, body, if *good { th.ok } else { th.err }, w, t, gap);
            }
            y
        });
        self.sel_span = span;
        if self.follow {
            self.follow = false;
            self.page.ensure_visible(span.0, span.1);
        }
    }
}

/// The most characters one `linuxwin_type` call types into a window.
const MAX_TYPED: usize = 2000;

/// The tools of the app for the person's assistant: the list of programs and windows is free; starting, stopping, installing and typing into a window ask
/// every time (a window runs a program of the person's choosing). Each one calls the function the screen calls.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("linuxwin_status", "List the sandbox's programs, the windows that run and the note the screen shows", none, false),
        ToolSpec::new(
            "linuxwin_start",
            "Start a program of the sandbox in a window (the window on screen, if any, is kept aside); the program is named by its id or its name",
            r#"{"type":"object","properties":{"program":{"type":"string"}},"required":["program"]}"#,
            true,
        ),
        ToolSpec::new("linuxwin_stop", "Stop the window on screen and everything of the sandbox that runs for it", none, true),
        ToolSpec::new(
            "linuxwin_install",
            "Install one of the offered test programs (xterm, x11-apps, mousepad) with apt in the sandbox, or the base system with `base` (administrators)",
            r#"{"type":"object","properties":{"package":{"type":"string","description":"xterm, x11-apps, mousepad or base"}},"required":["package"]}"#,
            true,
        ),
        ToolSpec::new(
            "linuxwin_type",
            "Type text into the window on screen, or press one key there (enter, tab, esc, backspace, delete, up, down, left, right)",
            r#"{"type":"object","properties":{"text":{"type":"string"},"key":{"type":"string"}}}"#,
            true,
        ),
    ]
}

impl LinuxWinApp {
    /// Run one of the app's tools (what the person's assistant asked); the answer is a sentence.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        match tool {
            "linuxwin_status" => {
                if let Phase_::NoAccess(why) | Phase_::Ended(why) = &self.phase {
                    return Ok(why.clone());
                }
                let progs = if self.programs.is_empty() { "no programs installed".to_string() } else { self.programs.iter().map(|p| format!("{} ({})", p.name, p.id)).collect::<Vec<_>>().join(", ") };
                let mut windows: Vec<String> = Vec::new();
                if self.running() || self.phase == Phase_::Starting {
                    windows.push(format!("{} (on screen{})", self.cur.name, if self.running() { "" } else { ", starting" }));
                }
                windows.extend(self.parked.iter().map(|p| format!("{} (aside)", p.name)));
                let windows = if windows.is_empty() { "no windows".to_string() } else { windows.join(", ") };
                let note = self.note.as_ref().map_or(String::new(), |(t, _)| format!(" {t}"));
                Ok(format!("Programs: {progs}. Windows: {windows}.{note}"))
            }
            "linuxwin_start" => {
                let want = args.str("program").map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).ok_or("a program is needed")?;
                if !self.full_cli {
                    return Err("Linux windows need the full command-line permission.".into());
                }
                if self.phase == Phase_::Starting {
                    return Err("A window is starting; wait for it.".into());
                }
                let Some(i) = self.programs.iter().position(|p| p.id.to_lowercase() == want || p.name.to_lowercase() == want) else {
                    return Err(format!("the sandbox has no program `{want}`; use linuxwin_status for the list"));
                };
                if self.running() {
                    self.new_window();
                    if self.running() {
                        return Err(self.note.as_ref().map_or("The window could not be put aside.".to_string(), |n| n.0.clone()));
                    }
                }
                self.sel = i;
                self.start();
                if self.phase == Phase_::Starting {
                    Ok(format!("Starting {}.", self.programs[i].name))
                } else {
                    Err(self.note.as_ref().map_or("Nothing was started.".to_string(), |n| n.0.clone()))
                }
            }
            "linuxwin_stop" => {
                if !self.running() && self.phase != Phase_::Starting {
                    return Err("No window is on screen.".into());
                }
                let name = self.cur.name.clone();
                self.action(A_STOP);
                Ok(format!("{name} was stopped."))
            }
            "linuxwin_install" => {
                let pkg = args.str("package").map(str::trim).filter(|s| !s.is_empty()).ok_or("a package is needed")?.to_string();
                self.note = None;
                if pkg == "base" {
                    self.install_base();
                } else {
                    let i = TEST_PROGRAMS.iter().position(|(p, _)| *p == pkg).ok_or_else(|| format!("`{pkg}` is not one of the offered programs: xterm, x11-apps, mousepad, or base"))?;
                    self.install_program(i);
                }
                match &self.note {
                    Some((t, true)) => Ok(t.clone()),
                    Some((e, false)) => Err(e.clone()),
                    None => Err("Nothing was started.".into()),
                }
            }
            "linuxwin_type" => {
                if !self.running() {
                    return Err("No window is running to type into.".into());
                }
                let text = args.str("text").unwrap_or("");
                let key = args.str("key").map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty());
                if text.is_empty() && key.is_none() {
                    return Err("give the text to type or a key to press".into());
                }
                let mut typed = 0;
                for c in text.chars().take(MAX_TYPED) {
                    let k = if c == '\n' { UiKey::Enter } else { UiKey::Char(c) };
                    self.keys(&key_syms(k, Mods::NONE));
                    typed += 1;
                }
                if text.chars().count() > MAX_TYPED {
                    return Err(format!("only {MAX_TYPED} characters are typed at once; {typed} were typed, send the rest in another call"));
                }
                if let Some(k) = key {
                    let uk = match k.as_str() {
                        "enter" | "return" => UiKey::Enter,
                        "tab" => UiKey::Tab,
                        "esc" | "escape" => UiKey::Esc,
                        "backspace" => UiKey::Backspace,
                        "delete" => UiKey::Delete,
                        "up" => UiKey::Up,
                        "down" => UiKey::Down,
                        "left" => UiKey::Left,
                        "right" => UiKey::Right,
                        other => return Err(format!("the key `{other}` is not known: enter, tab, esc, backspace, delete, up, down, left, right")),
                    };
                    self.keys(&key_syms(uk, Mods::NONE));
                }
                Ok(format!("Typed into {}.", self.cur.name))
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}

impl Drop for LinuxWinApp {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl UiApp for LinuxWinApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        LinuxWinApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "LINUX WINDOW".into()
    }

    fn hint(&self) -> String {
        if self.running() { HINT_RUNNING.into() } else { HINT.into() }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn wants_pointer(&self) -> bool {
        true
    }

    /// The program rows light under the pointer (F-SDK-4802): the SDK's own row draws the hover when the host sends the moves.
    fn wants_hover(&self) -> bool {
        true
    }

    fn wants_alt(&self) -> bool {
        self.running()
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        self.scale = cx.screen().scale.clamp(1.0, MAX_SCALE);
        if !self.loaded && matches!(ev, UiEvent::Tick) {
            self.load();
        }
        match ev {
            UiEvent::Tick => self.tick(),
            UiEvent::Action(a) => {
                if !self.running() && self.page.action(*a) {
                    return Flow::Stay;
                }
                self.action(*a)
            }
            UiEvent::Key(_) | UiEvent::KeyMod(..) if self.running() => {
                if let Some((k, m)) = ev.key_parts() {
                    // F-SDK-7520: a held Esc (no other key between) closes the window; the presses before it still reach the program
                    if k == UiKey::Esc && !m.ctrl && !m.alt && !m.shift {
                        if self.held.press(cx.now_ms) {
                            // the same as the Stop button
                            self.action(A_STOP);
                            return Flow::Stay;
                        }
                    } else {
                        self.held.other_key();
                    }
                    let from_command = self.port.last_press_was_command();
                    let (k, m) = key_for_program(k, m, &self.cur.name, from_command);
                    let seq = key_syms(k, m);
                    self.keys(&seq);
                }
            }
            UiEvent::Key(k) => return self.pick_key(*k),
            UiEvent::Text(t) if self.running() => self.paste_text(t),
            UiEvent::Pointer(p) => self.pointer_event(p),
            UiEvent::Wheel(n) => self.wheel(*n),
            UiEvent::Gesture(g) if !self.running() => {
                self.page.gesture(g);
            }
            UiEvent::Gesture(g) => self.touch_gesture(g),
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        self.scale = cx.screen().scale.clamp(1.0, MAX_SCALE);
        let (w, h) = c.size();
        let th = cx.colors();
        let m = cx.metrics();
        if self.running() {
            self.draw_running(c, th, &m, Rect::new(0.0, 0.0, w, h));
        } else {
            c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
            // the size a start asks the display for: what the window area will be below its strip
            let strip = m.control_h() + 2.0 * m.gap(Space::Xs);
            self.view = Rect::new(0.0, strip, w, (h - strip).max(0.0));
            let g = m.gutter();
            self.draw_page(c, th, &m, Rect::new(g, g, (w - 2.0 * g).max(0.0), (h - 2.0 * g).max(0.0)));
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod touch_gesture_tests;
