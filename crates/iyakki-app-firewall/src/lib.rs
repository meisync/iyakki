//! FIREWALL as an SDK app (owner decision 2026-11-26: every app on the UI SDK; moved from the native tile `iyakki-tile-firewall`, F-FW-10): the state
//! of the firewall at a glance: on or off, what is allowed in, the outgoing part (default, rules, forwarding, port forwards) and the connections
//! blocked lately. The screen only reads. A button (or `s` or Enter) asks the shell to open Settings -> Firewall, where the rules change with the
//! 60-second Keep/Undo and their own approvals; nothing is changed from here, so there is nothing to approve here.
//!
//! Written only against `iyakki-ui-sdk`: the facts come through a [`FirewallPort`] (the shell's, over the firewall engine; `MemFirewall` in tests and
//! in the browser preview) and the words are made by `iyakki_ui_sdk::firewall::summary`, the same words the older tile says. The port writes the
//! audit lines. Colours come from the Look and every size from the skin's tokens.
//!
//! * `s`, Enter or the "Open the rules" button: open the rules page. `r` or "Read again": read the facts again (and record the read).
//! * Up, Down and the wheel scroll when the lines do not fit (a phone, or the largest text size). Esc leaves.
//!
//! The older tile (`iyakki-tile-firewall`) was deleted; this app is the only FIREWALL (docs/development/SDK-MIGRATION-FIREWALL-NOTES.md).

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::firewall::{summary, FirewallPort, FwStatus, Line, MemFirewall, Tone};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::refresh::Refresh;
use iyakki_ui_sdk::scrollroute::{steps, DragWheel};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

mod chat_tools;
pub use chat_tools::tool_specs;
#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-firewall --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the FIREWALL tile (F-SDK-262). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `firewall` domain (`tilefirewall.rs`) and the dock,
/// and sends the app event `firewall.changed` to the tile (tile ABI 3, F-SDK-7903; remove the entry and the tile only has its timers).
pub const TILE_CAPS: [&str; 3] = ["firewall", "dock", "appevents:firewall.changed"];

/// How often the facts are read again while a change waits for Keep or Undo (the countdown of "keep it within N seconds" moves), and otherwise, in milliseconds of
/// the host's clock (F-SDK-263: the screen keeps itself fresh; `r` still reads at once).
const POLL_WAITING_MS: u64 = 2_000;
/// KI-9762: a change made by a route that does not reach the engine's event (the developer client's) showed only at the half-minute read; three seconds is cheap (one
/// read of the facts through the port while the screen is open) and is the time the screen is held to.
const POLL_MS: u64 = 3_000;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "firewall";

/// The port the firewall engine's change is told through (F-SDK-3802): the host tells the screen when it is due, and the tile hands over an app
/// event with this name. No timer asks for it (the interval is never reached); the three-second read and the Keep or Undo countdown are the heartbeat's.
pub const ENGINE_PORT: &str = "firewall.changed";

/// The colour of the FIREWALL tile (the older tile's own, so the tile is the same app to the person; the Look may move it for contrast).
pub const ACCENT: [u8; 4] = iyakki_ui_sdk::themecolours::FIREWALL;

/// One line of key help for the header (the older tile's words).
pub const HINT: &str = "s open the rules in Settings · r read again · Esc back";
/// The lines of the help popup.
pub const HELP: [&str; 4] = [
    "s, Enter · open Settings -> Firewall, where the rules are changed (each change waits for Keep or Undo for 60 seconds).",
    "r · read the firewall's state again.",
    "Up, Down, wheel · scroll when the lines do not fit.",
    "This screen only shows the state; nothing is changed here.",
];

/// The action numbers are the older tile's (`T_SETTINGS`, `T_REFRESH`).
const A_OPEN: u32 = 1;
const A_READ: u32 = 2;
/// A button is this many label heights high (at least the smallest target for the pointer in use).
const BUTTON_EM: f32 = 2.1;
/// A line of text is this many text heights high (the older tile's 21 for 15).
const ROW_EM: f32 = 1.4;

pub struct FirewallApp {
    port: Box<dyn FirewallPort>,
    lines: Vec<Line>,
    /// The sentence the port last refused with, shown above the lines.
    refused: Option<&'static str>,
    /// The first row (of the wrapped lines) on the screen.
    scroll: usize,
    /// A finger dragging the lines (when Settings hosts this view, the shell gives it fingers).
    drag: DragWheel,
    /// Whether the port has been asked at all (a deferred app asks at its first heartbeat).
    loaded: bool,
    /// The facts of the last read (what the chat tool answers from).
    facts: Option<iyakki_ui_sdk::firewall::FwFacts>,
    /// A change waits for Keep or Undo: the countdown is read again every two seconds.
    waiting: bool,
    /// The host's clock at which the facts are read again; `None` until the first heartbeat has set it.
    next_poll_ms: Option<u64>,
    /// The first heartbeat has come: the host's first refresh of the engine's port is due in that same tick (the plan names it from then on).
    engine_armed: bool,
    /// That first refresh of the engine's port is still to come, and it is not a change: the facts were read at the start or by the heartbeat.
    engine_entry: bool,
}

impl FirewallApp {
    /// The wheel, a trackpad's steps and a finger's drag: positive is towards the first line.
    fn scroll_by_wheel(&mut self, n: i32) {
        self.scroll = (self.scroll as i64 - steps(n)).max(0) as usize;
    }

    /// The app over a port; it reads the facts at once (and the port records the read).
    pub fn new(port: Box<dyn FirewallPort>) -> FirewallApp {
        let mut app = FirewallApp::deferred(port);
        app.refresh();
        app
    }

    /// The app over a port that is not asked yet: the first heartbeat asks. A WASM tile starts like this, because its door to the core opens with the first
    /// event, not while the module is being made.
    pub fn deferred(port: Box<dyn FirewallPort>) -> FirewallApp {
        FirewallApp { port, lines: Vec::new(), refused: None, scroll: 0, drag: DragWheel::new(), loaded: false, facts: None, waiting: false, next_poll_ms: None, engine_armed: false, engine_entry: false }
    }

    /// A change waits for Keep or Undo (the facts said so at the last read).
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// An app over a port that does not answer: what a host shows before it has the core (it says so in words).
    pub fn empty() -> FirewallApp {
        FirewallApp::new(Box::new(MemFirewall::down()))
    }

    /// The lines of facts on the screen now.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The sentence of the last refusal, if the port refused.
    pub fn refusal(&self) -> Option<&'static str> {
        self.refused
    }

    fn refresh(&mut self) {
        self.loaded = true;
        match self.port.facts() {
            Ok(f) => {
                self.waiting = matches!(f.status, FwStatus::Pending { .. });
                self.lines = summary(&f);
                self.refused = None;
                self.facts = Some(f);
            }
            Err(e) => {
                self.waiting = false;
                self.facts = None;
                self.lines.clear();
                self.refused = Some(e.sentence());
            }
        }
    }

    /// The heartbeat: the first one reads (a deferred app) or sets the clock (an app that read at once); then the facts are read again when they are due.
    fn heartbeat(&mut self, now_ms: u64) {
        let interval = |waiting: bool| if waiting { POLL_WAITING_MS } else { POLL_MS };
        match self.next_poll_ms {
            None if !self.loaded => {
                self.refresh();
                self.next_poll_ms = Some(now_ms + interval(self.waiting));
            }
            None => self.next_poll_ms = Some(now_ms + interval(self.waiting)),
            Some(at) if now_ms >= at => {
                self.refresh();
                self.next_poll_ms = Some(now_ms + interval(self.waiting));
            }
            Some(_) => {}
        }
    }

    fn open_rules(&mut self) {
        if let Err(e) = self.port.open_rules() {
            self.refused = Some(e.sentence());
        }
    }

    /// The lines to show: the refusal (when there is one) and then the facts.
    fn shown(&self) -> Vec<Line> {
        self.refused.map(|s| Line { text: s.to_string(), tone: Tone::Bad }).into_iter().chain(self.lines.iter().cloned()).collect()
    }
}

impl UiApp for FirewallApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Firewall".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }

    /// The engine's change comes through its port (F-SDK-3802); no timer is set for it.
    fn refresh_plan(&self) -> Vec<Refresh> {
        vec![Refresh::every(ENGINE_PORT, u32::MAX)]
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        FirewallApp::run_tool(self, tool, args_json)
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7487): Tab and Shift+Tab move a focus ring over the buttons of FIREWALL, Enter or Space press the focused one.
    /// The screen uses no Tab; its own Enter and Space keys still reach it while no control is focused (the walk takes them only after Tab). Remove this
    /// method (and the test `the_keyboard_walk_reaches_every_button*`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => {
                if !self.engine_armed {
                    self.engine_armed = true;
                    self.engine_entry = true;
                }
                self.heartbeat(cx.now_ms)
            }
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Action(A_OPEN) | UiEvent::Key(UiKey::Char('s')) | UiEvent::Key(UiKey::Enter) => self.open_rules(),
            UiEvent::Action(A_READ) | UiEvent::Key(UiKey::Char('r')) => self.refresh(),
            // the engine reported a change (F-SDK-3802): read again; the plan's first refresh of the port is not news, the facts are read already
            UiEvent::Refresh(ENGINE_PORT) => {
                if !std::mem::take(&mut self.engine_entry) {
                    self.refresh();
                }
            }
            UiEvent::Key(UiKey::Down) => self.scroll += 1,
            UiEvent::Key(UiKey::Up) => self.scroll = self.scroll.saturating_sub(1),
            // positive = towards older content, which is up
            UiEvent::Wheel(n) => self.scroll_by_wheel(*n),
            UiEvent::Gesture(g) => {
                if let Some(n) = self.drag.feed(g) {
                    self.scroll_by_wheel(n);
                }
            }
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(ACCENT);
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);

        // the two buttons, the second on its own row when they do not fit side by side
        let lab = m.size(TypeRole::Label);
        let bh = m.min_target().max(lab * BUTTON_EM);
        let (mut px, mut py) = (x, gap);
        for (label, action, primary) in [("Open the rules", A_OPEN, true), ("Read again", A_READ, false)] {
            let bw = (c.measure(lab, label, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(width);
            if px > x && px + bw > x + width {
                px = x;
                py += bh + gap;
            }
            widgets::button(c, &th, &m, Rect::new(px, py, bw, bh), label, action, primary);
            px += bw + gap;
        }
        let top = py + bh + m.gap(Space::Lg);

        // the lines, wrapped; a pane that cannot hold them all scrolls by rows and says so in its last row
        let size = m.size(TypeRole::Body);
        let (row_h, para_gap) = (size * ROW_EM, m.gap(Space::Sm));
        self.drag.frame(Rect::new(0.0, top, w, (h - top).max(0.0)), row_h);
        let mut rows: Vec<(String, Tone, usize, bool)> = Vec::new();
        let shown = self.shown();
        for (i, l) in shown.iter().enumerate() {
            let parts = wrap(c, size, TextStyle::Regular, &l.text, width);
            let n = parts.len();
            rows.extend(parts.into_iter().enumerate().map(|(j, p)| (p, l.tone, i, j + 1 == n)));
        }
        let height_of = |last: bool| row_h + if last { para_gap } else { 0.0 };
        let avail = (h - top - g).max(0.0);
        let total: f32 = rows.iter().map(|r| height_of(r.3)).sum();
        let cap = m.size(TypeRole::Caption) * ROW_EM;
        let (limit, first) = if total <= avail {
            (avail, 0)
        } else {
            let limit = (avail - cap - gap).max(0.0);
            // the most rows that fit when the end is on the screen
            let (mut used, mut fitting) = (0.0, 0);
            for r in rows.iter().rev() {
                used += height_of(r.3);
                if used > limit {
                    break;
                }
                fitting += 1;
            }
            (limit, self.scroll.min(rows.len().saturating_sub(fitting.max(1))))
        };
        self.scroll = first;
        let mut y = top;
        let mut spans: Vec<(usize, f32, f32)> = Vec::new();
        for r in rows.iter().skip(first) {
            if y + row_h > top + limit {
                break;
            }
            let color = match r.1 {
                Tone::Good => th.ok,
                Tone::Bad => th.err,
                Tone::Plain => th.muted,
            };
            c.text(x, y, size, color, &r.0, TextStyle::Regular);
            let same = spans.last().is_some_and(|s| s.0 == r.2);
            if !same {
                spans.push((r.2, y, y));
            }
            if let Some(s) = spans.last_mut() {
                s.2 = y + row_h;
            }
            y += height_of(r.3);
        }
        for (i, y0, y1) in spans {
            c.hit(Rect::new(x, y0, width, y1 - y0), Hit::new(0, shown[i].text.clone(), Role::Text));
        }
        if total > avail {
            let note = fit(c, m.size(TypeRole::Caption), "Scroll for more: Up, Down or the wheel.", TextStyle::Regular, width);
            c.text(x, top + avail - cap, m.size(TypeRole::Caption), th.muted, &note, TextStyle::Regular);
        }
    }
}

#[cfg(test)]
mod tests;
