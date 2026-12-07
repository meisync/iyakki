//! The OS top bar over a client's pane (EXPERIMENTAL, F-MOB-40): the bar the computer's own screen has on every app (the title, the clock,
//! then the gear, the speaker and Home, in that order), with a Back control at its left, drawn by the UI SDK so the phone's own Home, the
//! Home a computer serves and every app opened from it wear one bar.
//!
//! WHAT: [`BarApp`] is a tiny SDK app that draws only the bar and remembers what was tapped. [`Chrome`] owns it on a host of its own and
//! does two pure things for whoever shows an app under the bar: [`Chrome::compose`] puts the bar over an app's frame (the app is drawn in
//! a pane that is the bar's height lower), and [`Chrome::route`] splits a batch of the client's input lines into the lines for the app (a
//! finger's place moved up by the bar's height, the pane's size made lower) and the taps on the bar ([`BarTap`]).
//!
//! WHY here: the launcher is the one crate both ends link (the computer's shell and the phone's module), and it depends on the UI SDK only.
//! The bar decides nothing: a tap is handed back and the one who shows the app acts on it (leave the app, go Home, open Settings, the sound).
//!
//! HOW TO REMOVE: delete this file and the `pub mod chrome;` line; `ClientHome` in `iyakki-apps` and `home.rs` in `iyakki-mobile-wasm`
//! then show their frames without a bar.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::{Line, Space};

/// The app id of the bar (it is never a tile).
pub const BAR_ID: &str = "launcher-bar";
/// The actions of the bar's own controls.
const A_BACK: u32 = 1;
const A_HOME: u32 = 2;
const A_SETTINGS: u32 = 3;
const A_SOUND: u32 = 4;
/// In a composed frame the bar's actions are raised by this, and an app's action at or above it is dropped: the two never clash.
pub const BAR_BASE: u32 = 4_000_000_000;
/// The glyph of an icon button takes this share of the button; the chevron of Back this share, and half of it sideways.
const GLYPH_SHARE: f32 = 0.5;
const CHEVRON_SHARE: f32 = 0.34;
const HALF: f32 = 0.5;
/// The smallest pane under the bar (the SDK's own floor for a pane a client may ask for).
const MIN_PANE: f32 = 100.0;

/// What the bar shows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BarData {
    /// The computer's name, the app's name, or "IYAKKI" on the phone's own Home.
    pub title: String,
    /// The time as words (`14:05`), made by whoever has a clock; empty: no clock is drawn.
    pub clock: String,
    /// The Back control at the left (there is something to go back to).
    pub back: bool,
    /// The gear (Settings).
    pub gear: bool,
    /// The speaker.
    pub sound: bool,
    /// Home.
    pub home: bool,
}

impl BarData {
    /// The bar of the OS: the gear, the speaker and Home, no Back.
    pub fn os(title: &str) -> BarData {
        BarData { title: title.to_string(), clock: String::new(), back: false, gear: true, sound: true, home: true }
    }
}

/// A control of the bar that was tapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarTap {
    Back,
    Home,
    Settings,
    Sound,
}

impl BarTap {
    /// The tap as a key for a host that speaks in words (`bar:back`, `bar:home`, `bar:settings`, `bar:sound`).
    pub fn key(self) -> &'static str {
        match self {
            BarTap::Back => "bar:back",
            BarTap::Home => "bar:home",
            BarTap::Settings => "bar:settings",
            BarTap::Sound => "bar:sound",
        }
    }
}

/// The bar as an SDK app: it draws the strip at the top of its pane and keeps the taps for [`Chrome`].
pub struct BarApp {
    data: BarData,
    taps: Vec<BarTap>,
    /// The height the bar was drawn at, from the last frame.
    height: f32,
}

impl BarApp {
    pub fn new(data: BarData) -> BarApp {
        BarApp { data, taps: Vec::new(), height: 0.0 }
    }
}

impl UiApp for BarApp {
    fn id(&self) -> &'static str {
        BAR_ID
    }
    fn title(&self) -> String {
        self.data.title.clone()
    }
    /// The bar never moves by itself.
    fn changed_by_tick(&self) -> bool {
        false
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Action(a) = ev {
            match *a {
                A_BACK if self.data.back => self.taps.push(BarTap::Back),
                A_HOME if self.data.home => self.taps.push(BarTap::Home),
                A_SETTINGS if self.data.gear => self.taps.push(BarTap::Settings),
                A_SOUND if self.data.sound => self.taps.push(BarTap::Sound),
                _ => {}
            }
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, _) = c.size();
        let (th, m) = (cx.colors(), cx.metrics());
        let side = m.min_target();
        let pad = m.gap(Space::Xs);
        let (title_size, clock_size) = (m.size(TypeRole::Label), m.size(TypeRole::Small));
        // as high as a finger needs, and as the title needs at a large text size
        let bar_h = side.max(m.leading(title_size)) + pad + pad;
        self.height = bar_h;
        let hair = m.line(Line::Hair);
        c.rect(Rect::new(0.0, 0.0, w, bar_h), th.bg_top);
        c.rect(Rect::new(0.0, bar_h - hair, w, hair), th.border);
        let g = m.gutter().min(m.gap(Space::Md));
        let mut left = g;
        let mut right = w - g;
        // right to left: Home, the speaker, the gear (so they read gear, speaker, Home as on the computer's screen)
        let buttons: [(bool, u32, &str, &str); 3] = [(self.data.home, A_HOME, "home", "Home"), (self.data.sound, A_SOUND, "speaker", "Sound"), (self.data.gear, A_SETTINGS, "settings", "Settings")];
        for (on, action, icon, name) in buttons {
            if !on || right - side < left {
                continue;
            }
            let r = Rect::new(right - side, (bar_h - side) * HALF, side, side);
            let inset = side * (1.0 - GLYPH_SHARE) * HALF;
            c.icon(icon, Rect::new(r.x + inset, r.y + inset, side - inset - inset, side - inset - inset), th.text);
            c.hit(r, Hit::new(action, name, Role::Button));
            right = r.x;
        }
        if self.data.back && left + side <= right {
            let r = Rect::new(left, (bar_h - side) * HALF, side, side);
            // a chevron pointing left: two strokes that meet at the middle of the button's left half
            let (cx0, cy0, reach) = (r.x + side * HALF, r.y + side * HALF, side * CHEVRON_SHARE * HALF);
            let stroke = m.line(Line::Thick);
            c.line(cx0 + reach * HALF, cy0 - reach, cx0 - reach * HALF, cy0, stroke, th.text);
            c.line(cx0 - reach * HALF, cy0, cx0 + reach * HALF, cy0 + reach, stroke, th.text);
            c.hit(r, Hit::new(A_BACK, "Back", Role::Button));
            left = r.x + side + pad;
        }
        // the clock at the right of what is left, then the title in the rest; the clock gives way first
        let room = (right - left - pad).max(0.0);
        let clock_w = if self.data.clock.is_empty() { 0.0 } else { c.measure(clock_size, &self.data.clock, TextStyle::Regular) };
        let title_w = c.measure(title_size, &self.data.title, TextStyle::Bold);
        let clock_fits = clock_w > 0.0 && title_w + pad + clock_w <= room;
        if clock_fits {
            c.text(right - pad - clock_w, (bar_h - m.leading(clock_size)) * HALF, clock_size, th.muted, &self.data.clock, TextStyle::Regular);
        }
        let title_room = if clock_fits { room - clock_w - pad } else { room };
        let title = fit(c, title_size, &self.data.title, TextStyle::Bold, title_room.max(0.0));
        c.text(left, (bar_h - m.leading(title_size)) * HALF, title_size, th.text, &title, TextStyle::Bold);
    }
}

/// The bar over a pane of `w` by `h` units. See the module text.
pub struct Chrome {
    host: Host<BarApp>,
    /// Which pointers went down on the bar (their moves and lifts are the bar's too).
    on_bar: Vec<u32>,
}

impl Chrome {
    /// The bar for a whole pane of `w` by `h` units, drawn with `look` at the person's text size, for fingers.
    pub fn new(data: BarData, look: Look, text_scale: f32, w: f32, h: f32) -> Chrome {
        let mut host = Host::new(BarApp::new(data), look, Arrangement::single(w as u32, h as u32), Box::new(MemDock::knowing(&[BAR_ID])), Box::new(MemWallpaper::default()));
        host.touch = true;
        host.text_scale = text_scale;
        host.resize(w, h);
        let mut c = Chrome { host, on_bar: Vec::new() };
        c.host.record();
        c
    }

    /// The host of the bar, for whoever keeps its look fresh.
    pub fn host(&mut self) -> &mut Host<BarApp> {
        &mut self.host
    }

    /// What the bar shows from now on.
    pub fn set(&mut self, data: BarData) {
        if self.host.app.data != data {
            self.host.app.data = data;
            self.host.record();
        }
    }

    pub fn data(&self) -> &BarData {
        &self.host.app.data
    }

    /// The whole pane (the bar and the app under it).
    pub fn size(&self) -> (f32, f32) {
        (self.host.pane.w, self.host.pane.h)
    }

    /// The bar's height in units.
    pub fn bar_height(&self) -> f32 {
        self.host.app.height
    }

    /// The pane left for the app under the bar.
    pub fn inner_size(&self) -> (f32, f32) {
        let (w, h) = self.size();
        (w, (h - self.bar_height()).max(MIN_PANE))
    }

    /// The bar over the app's frame (display-list text of a pane of [`Chrome::inner_size`]): one frame of the whole pane. The app's
    /// drawing is cut at its pane; the bar's controls are the last regions, so they win under a finger.
    pub fn compose(&mut self, inner: &str) -> Result<String, String> {
        let app = DisplayList::parse(inner)?;
        let bar = self.host.record();
        let (w, h) = self.size();
        let top = self.bar_height();
        let mut ops = Vec::with_capacity(app.ops.len() + bar.ops.len() + 2);
        ops.push(Op::PushClip(Rect::new(0.0, top, w, (h - top).max(0.0))));
        ops.extend(app.translated(0.0, top, 0, BAR_BASE).ops);
        ops.push(Op::PopClip);
        ops.extend(bar.translated(0.0, 0.0, BAR_BASE, u32::MAX - BAR_BASE).ops);
        Ok(DisplayList { width: w, height: h, ops }.to_text())
    }

    /// Split a batch of the client's input lines: the lines for the app under the bar (in its own pane's units) and the taps on the bar.
    /// A finger that came down on the bar belongs to the bar until it lifts. A line this cannot read is passed on unchanged, so the app's
    /// own reader refuses the batch in its own words.
    pub fn route(&mut self, batch: &str) -> (String, Vec<BarTap>) {
        let top = self.bar_height();
        let (mut for_app, mut for_bar): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        for line in batch.lines().filter(|l| !l.is_empty()) {
            let f: Vec<&str> = line.split(' ').collect();
            match (f.first().copied(), f.len()) {
                (Some("ptr"), 6) => {
                    let (id, y) = (f[1].parse::<u32>().ok(), f[4].parse::<f32>().ok());
                    let (Some(id), Some(y)) = (id, y) else {
                        for_app.push(line.to_string());
                        continue;
                    };
                    if f[2] == "down" {
                        self.on_bar.retain(|p| *p != id);
                        if y < top {
                            self.on_bar.push(id);
                        }
                    }
                    if self.on_bar.contains(&id) {
                        for_bar.push(line.to_string());
                        if f[2] == "up" || f[2] == "cancel" {
                            self.on_bar.retain(|p| *p != id);
                        }
                    } else {
                        for_app.push(format!("ptr {} {} {} {} {}", f[1], f[2], f[3], y - top, f[5]));
                    }
                }
                (Some("resize"), 3) => match (f[1].parse::<f32>(), f[2].parse::<f32>()) {
                    (Ok(w), Ok(h)) if w.is_finite() && h.is_finite() => {
                        self.host.resize(w, h);
                        self.host.record();
                        let (iw, ih) = self.inner_size();
                        for_app.push(format!("resize {iw} {ih}"));
                    }
                    _ => for_app.push(line.to_string()),
                },
                (Some("action"), 2) => match f[1].parse::<u32>() {
                    Ok(n) if n >= BAR_BASE => for_bar.push(format!("action {}", n - BAR_BASE)),
                    _ => for_app.push(line.to_string()),
                },
                _ => for_app.push(line.to_string()),
            }
        }
        if !for_bar.is_empty() {
            // the bar's own lines were made above from lines that parsed, so a refusal here cannot happen; if it does, the bar took nothing
            let _ = iyakki_ui_sdk::wire::apply_batch(&mut self.host, &for_bar.join("\n"));
        }
        (for_app.join("\n"), std::mem::take(&mut self.host.app.taps))
    }
}
