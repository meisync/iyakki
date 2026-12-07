//! `FeaturesView`: the Features screen of the AI IDE as a component an SDK app places in its layout (F-IDE-30; the graph is F-IDE-66, the
//! resume card F-IDE-64, the Resume and Retry buttons F-IDE-65). The app keeps a `FeaturesView` in its state, gives it a [`FeaturesPort`]
//! (the person's feature ledger), a base action number and a rectangle to draw in.
//!
//! What the app does, in four lines:
//! ```text
//! event(Tick):   features.tick()                           (reads the list and the card once)
//! event(Action): if features.owns(a) { features.action(a) }   event(Key): if features.key(k) { return }   event(Wheel): features.wheel(n)
//! view:          features.draw(c, th, &metrics, rect)      features.wants_keyboard() while the Park reason is typed
//! ```
//! The list shows each feature with branch, merge status, agent, state and start. A tap opens the whole story: the summary, every decision with
//! its reason, how it was implemented (commits, test runs, row changes), the agents and notes, with Merge and Park. Expand draws the task graph
//! left to right (from the model's own layout) with a colour per state; a node opens that task's page with Resume or Retry when it offers them.
//! In a window narrower than [`GRAPH_MIN_WIDTH`] the same graph is the indented plain list. After a restart the resume card sits above the list.
//!
//! WHY a view over a port: the screen never reads the ledger; the core binds the person and checks the rights. HOW TO REMOVE: see `features.rs`.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::{Gesture, UiKey};
use crate::features::{CardChoice, CardLine, Dag, DagNode, FeatureDetail, FeatureLine, FeaturesError, FeaturesPort, NodeDo};
use crate::geom::Rect;
use crate::scrollroute::DragWheel;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};
use crate::widgets::{self, ButtonSpec};

/// The narrowest window (in pixels) that draws the graph; narrower ones get the plain list (the plan's three sizes).
pub const GRAPH_MIN_WIDTH: f32 = 600.0;
/// A node box is at most this many text sizes wide, and the graph is dropped for the list when a box would be narrower than the minimum.
const NODE_EM: f32 = 13.0;
const NODE_MIN_EM: f32 = 6.0;
/// The graph takes at most this share of the page's height (the text below it scrolls).
const GRAPH_SHARE: f32 = 0.6;
/// ... and this much while a task's own page is open under it.
const GRAPH_SHARE_OPEN: f32 = 0.35;

/// Card proportions in text leads and paddings (named so the style scan sees no loose numbers).
const HEAD_LEADS: f32 = 1.4;
const ROW_LEADS: f32 = 2.4;
const PADS: f32 = 3.0;

const A_BACK: u32 = 0;
const A_IMPORT: u32 = 1;
const A_EXPAND: u32 = 2;
const A_MERGE: u32 = 3;
const A_PARK: u32 = 4;
const A_PARK_OK: u32 = 5;
const A_PARK_CANCEL: u32 = 6;
const A_PARK_FIELD: u32 = 7;
const A_CARD_ALL: u32 = 8;
const A_CARD_TICKED: u32 = 9;
const A_CARD_LEAVE: u32 = 10;
const A_CARD_NOTNOW: u32 = 11;
const A_NODE_RESUME: u32 = 12;
const A_NODE_RETRY: u32 = 13;
const A_NODE_CLOSE: u32 = 14;
const A_MERGE_NOW: u32 = 15;
const A_MERGE_CANCEL: u32 = 16;
const A_TICK0: u32 = 20;
/// The most card lines drawn (each has a tick control).
pub const MAX_CARD: u32 = 8;
const A_NODE0: u32 = A_TICK0 + MAX_CARD;
/// The most graph nodes drawn as boxes.
pub const MAX_NODES: u32 = 32;
const A_ROW0: u32 = A_NODE0 + MAX_NODES;
/// The most list rows drawn at once.
pub const MAX_ROWS: u32 = 48;
/// How many action numbers a features view uses, from the base the app gave it.
pub const ACTIONS: u32 = A_ROW0 + MAX_ROWS;

pub struct FeaturesView {
    port: Box<dyn FeaturesPort>,
    base: u32,
    loaded: bool,
    lines: Vec<FeatureLine>,
    card: Vec<CardLine>,
    card_hidden: bool,
    ticked: Vec<String>,
    selected: usize,
    scroll: usize,
    detail: Option<FeatureDetail>,
    expanded: bool,
    node: Option<String>,
    /// The reason being typed for Park.
    park: Option<String>,
    merge_ask: bool,
    error: Option<String>,
    note: Option<String>,
    visible_rows: usize,
    drag: DragWheel,
}

fn colour_of(th: &Theme, word: &str) -> [u8; 4] {
    match word {
        "running" => th.accent,
        "needs you" => th.amber,
        "interrupted" => th.magenta,
        "failed" => th.err,
        "done" => th.ok,
        "merged" => th.cyan,
        "queued" => th.dim,
        _ => th.muted,
    }
}

/// Breaks `text` into lines that fit `width` (words kept whole; a single longer word is cut by `fit`).
fn wrap(c: &mut dyn Canvas, size: f32, text: &str, style: TextStyle, width: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        for w in para.split_whitespace() {
            let try_s = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
            if cur.is_empty() || c.measure(size, &try_s, style) <= width {
                cur = try_s;
            } else {
                out.push(std::mem::take(&mut cur));
                cur = w.to_string();
            }
        }
        out.push(cur);
    }
    out
}

fn when(t: Option<u64>) -> String {
    match t {
        Some(s) => {
            let (d, rem) = (s / 86_400, s % 86_400);
            format!("day {d} {:02}:{:02}", rem / 3600, (rem % 3600) / 60)
        }
        None => "-".into(),
    }
}

impl FeaturesView {
    pub fn new(port: Box<dyn FeaturesPort>, action_base: u32) -> FeaturesView {
        FeaturesView { port, base: action_base, loaded: false, lines: Vec::new(), card: Vec::new(), card_hidden: false, ticked: Vec::new(), selected: 0, scroll: 0, detail: None, expanded: false, node: None, park: None, merge_ask: false, error: None, note: None, visible_rows: 6, drag: DragWheel::new() }
    }

    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action)
    }

    /// Read the list and the card the first time (and nothing after; Import and a refresh read again).
    pub fn tick(&mut self) {
        if !self.loaded {
            self.loaded = true;
            self.reload();
        }
    }

    fn reload(&mut self) {
        match self.port.list() {
            Ok(l) => {
                self.lines = l;
                self.error = None;
                self.selected = self.selected.min(self.lines.len().saturating_sub(1));
            }
            Err(e) => self.error = Some(e.sentence()),
        }
        if self.error.is_none() {
            self.card = self.port.card().unwrap_or_default();
        }
    }

    /// The ids in the list, in order.
    pub fn ids(&self) -> Vec<String> {
        self.lines.iter().map(|l| l.id.clone()).collect()
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn open_id(&self) -> Option<&str> {
        self.detail.as_ref().map(|d| d.line.id.as_str())
    }

    pub fn open_node(&self) -> Option<&str> {
        self.node.as_deref()
    }

    pub fn expanded(&self) -> bool {
        self.expanded
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn pending_merge(&self) -> bool {
        self.merge_ask
    }

    pub fn card_shown(&self) -> bool {
        !self.card.is_empty() && !self.card_hidden
    }

    pub fn wants_keyboard(&self) -> bool {
        self.park.is_some()
    }

    /// Open a feature's page (a refusal is a sentence in `error`).
    pub fn open(&mut self, id: &str) {
        self.note = None;
        match self.port.detail(id) {
            Ok(d) => {
                self.detail = Some(d);
                self.error = None;
                self.node = None;
                self.scroll = 0;
                self.park = None;
                self.merge_ask = false;
            }
            Err(e) => {
                self.error = Some(e.sentence());
                self.detail = None;
            }
        }
    }

    /// Open a task's page by its id (for the app and the tests; a tap on its box does the same).
    pub fn open_node_named(&mut self, id: &str) {
        if self.detail.as_ref().is_some_and(|d| d.dag.nodes.iter().any(|n| n.id == id)) {
            self.node = Some(id.to_string());
        }
    }

    fn back(&mut self) {
        self.detail = None;
        self.node = None;
        self.park = None;
        self.merge_ask = false;
        self.expanded = false;
        self.scroll = 0;
    }

    fn refresh_detail(&mut self) {
        if let Some(id) = self.open_id().map(str::to_string) {
            if let Ok(d) = self.port.detail(&id) {
                self.detail = Some(d);
            }
        }
        let keep = self.selected;
        self.reload();
        self.selected = keep.min(self.lines.len().saturating_sub(1));
    }

    fn say(&mut self, r: Result<String, FeaturesError>) {
        match r {
            Ok(t) => {
                self.note = Some(t);
                self.error = None;
            }
            Err(e) => self.error = Some(e.sentence()),
        }
    }

    fn choose(&mut self, c: CardChoice) {
        let hide = matches!(c, CardChoice::NotNow);
        let r = self.port.choose(&c);
        let ok = r.is_ok();
        self.say(r);
        if ok {
            if hide {
                self.card_hidden = true;
            } else {
                self.ticked.clear();
                self.card = self.port.card().unwrap_or_default();
            }
        }
    }

    fn submit_park(&mut self) {
        let Some(why) = self.park.clone() else { return };
        let Some(id) = self.open_id().map(str::to_string) else { return };
        if why.trim().is_empty() {
            self.error = Some("say why you park it: a parked feature keeps its reason".into());
            return;
        }
        let r = self.port.park(&id, &why);
        let ok = r.is_ok();
        self.say(r);
        if ok {
            self.park = None;
            self.refresh_detail();
        }
    }

    fn do_merge(&mut self) {
        self.merge_ask = false;
        let Some(id) = self.open_id().map(str::to_string) else { return };
        let r = self.port.merge(&id);
        let ok = r.is_ok();
        self.say(r);
        if ok {
            self.refresh_detail();
        }
    }

    fn do_node(&mut self, what: NodeDo) {
        let (Some(f), Some(n)) = (self.open_id().map(str::to_string), self.node.clone()) else { return };
        let r = self.port.node(&f, &n, what);
        self.say(r);
    }

    fn select(&mut self, i: usize) {
        self.selected = i.min(self.lines.len().saturating_sub(1));
        let rows = self.visible_rows.max(1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + rows {
            self.scroll = self.selected + 1 - rows;
        }
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let r = a - self.base;
        match r {
            A_BACK => self.back(),
            A_IMPORT => {
                let r = self.port.import();
                self.say(r);
                self.reload();
            }
            A_EXPAND => self.expanded = !self.expanded,
            A_MERGE => self.merge_ask = true,
            A_MERGE_NOW => self.do_merge(),
            A_MERGE_CANCEL => self.merge_ask = false,
            A_PARK => self.park = Some(String::new()),
            A_PARK_OK => self.submit_park(),
            A_PARK_CANCEL => self.park = None,
            A_PARK_FIELD => {}
            A_CARD_ALL => self.choose(CardChoice::All),
            A_CARD_TICKED => {
                let t = self.ticked.clone();
                if t.is_empty() {
                    self.error = Some("tick the tasks to resume first".into());
                } else {
                    self.choose(CardChoice::Ticked(t));
                }
            }
            A_CARD_LEAVE => self.choose(CardChoice::Leave),
            A_CARD_NOTNOW => self.choose(CardChoice::NotNow),
            A_NODE_RESUME => self.do_node(NodeDo::Resume),
            A_NODE_RETRY => self.do_node(NodeDo::Retry),
            A_NODE_CLOSE => self.node = None,
            t if (A_TICK0..A_NODE0).contains(&t) => {
                if let Some(l) = self.card.get((t - A_TICK0) as usize) {
                    let f = l.feature.clone();
                    if let Some(p) = self.ticked.iter().position(|x| *x == f) {
                        self.ticked.remove(p);
                    } else {
                        self.ticked.push(f);
                    }
                }
            }
            n if (A_NODE0..A_ROW0).contains(&n) => {
                let i = (n - A_NODE0) as usize;
                if let Some(id) = self.detail.as_ref().and_then(|d| d.dag.nodes.get(i)).map(|x| x.id.clone()) {
                    self.node = Some(id);
                }
            }
            row if row >= A_ROW0 => {
                let i = self.scroll + (row - A_ROW0) as usize;
                self.select(i);
                if let Some(id) = self.lines.get(self.selected).map(|l| l.id.clone()) {
                    self.open(&id);
                }
            }
            _ => {}
        }
        true
    }

    /// Keys: arrows move, Enter opens, Esc goes back (the task page first), `e` expands the graph, `i` imports, and on the card `a` resumes
    /// all, `r` the ticked ones, `l` leaves them stopped, `n` is Not now. Returns whether the key was used.
    pub fn key(&mut self, k: UiKey) -> bool {
        if self.park.is_some() {
            match k {
                UiKey::Char(c) if !c.is_control() => {
                    if let Some(t) = self.park.as_mut() {
                        if t.chars().count() < 200 {
                            t.push(c);
                        }
                    }
                }
                UiKey::Backspace => {
                    if let Some(t) = self.park.as_mut() {
                        t.pop();
                    }
                }
                UiKey::Enter => self.submit_park(),
                UiKey::Esc => self.park = None,
                _ => return false,
            }
            return true;
        }
        if self.merge_ask {
            return match k {
                UiKey::Char('y') | UiKey::Char('Y') => {
                    self.do_merge();
                    true
                }
                UiKey::Char('n') | UiKey::Char('N') | UiKey::Esc => {
                    self.merge_ask = false;
                    true
                }
                _ => false,
            };
        }
        if self.detail.is_none() && self.card_shown() {
            let used = match k {
                UiKey::Char('a') => Some(self.choose(CardChoice::All)),
                UiKey::Char('r') => Some(self.action(self.base + A_CARD_TICKED)).map(|_| ()),
                UiKey::Char('l') => Some(self.choose(CardChoice::Leave)),
                UiKey::Char('n') => Some(self.choose(CardChoice::NotNow)),
                _ => None,
            };
            if used.is_some() {
                return true;
            }
        }
        if self.detail.is_some() {
            return match k {
                UiKey::Esc | UiKey::Backspace | UiKey::Left => {
                    if self.node.is_some() {
                        self.node = None;
                    } else {
                        self.back();
                    }
                    true
                }
                UiKey::Char('e') => {
                    self.expanded = !self.expanded;
                    true
                }
                UiKey::Char('m') => {
                    self.merge_ask = true;
                    true
                }
                UiKey::Char('p') => {
                    self.park = Some(String::new());
                    true
                }
                UiKey::Down => {
                    self.scroll += 1;
                    true
                }
                UiKey::Up => {
                    self.scroll = self.scroll.saturating_sub(1);
                    true
                }
                _ => false,
            };
        }
        match k {
            UiKey::Up => self.select(self.selected.saturating_sub(1)),
            UiKey::Down => self.select(self.selected + 1),
            UiKey::Enter | UiKey::Right => {
                if let Some(id) = self.lines.get(self.selected).map(|l| l.id.clone()) {
                    self.open(&id);
                }
            }
            UiKey::Char('i') => {
                self.action(self.base + A_IMPORT);
            }
            _ => return false,
        }
        true
    }

    /// Typed or pasted text for the Park reason.
    pub fn text(&mut self, t: &str) -> bool {
        let Some(p) = self.park.as_mut() else { return false };
        for c in t.chars().filter(|c| !c.is_control()) {
            if p.chars().count() < 200 {
                p.push(c);
            }
        }
        true
    }

    /// The wheel scrolls the list, or the text of the open page (positive: towards the top).
    pub fn wheel(&mut self, n: i32) {
        if self.detail.is_some() {
            self.scroll = (self.scroll as i64 - n as i64).max(0) as usize;
        } else {
            let max = self.lines.len().saturating_sub(self.visible_rows.max(1));
            self.scroll = (self.scroll as i64 - n as i64).clamp(0, max as i64) as usize;
        }
    }

    /// A finger's drag scrolls like the wheel. True when the gesture was the view's.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        match self.drag.feed(g) {
            Some(n) => {
                if n != 0 {
                    self.wheel(n);
                }
                true
            }
            None => false,
        }
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        self.drag.frame(area, m.control_h());
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let mut top = inner.y;
        // what the last action did, or why it did not
        let message = |c: &mut dyn Canvas, top: &mut f32, e: &Option<String>, n: &Option<String>| {
            for (text, col) in [(e.clone(), th.err), (n.clone().filter(|_| e.is_none()), th.ok)] {
                if let Some(t) = text {
                    let s = m.size(TypeRole::Caption);
                    let tx = fit(c, s, &t, TextStyle::Regular, inner.w);
                    c.text(inner.x, *top, s, col, &tx, TextStyle::Regular);
                    *top += m.leading(s) + xs;
                }
            }
        };
        if let Some(d) = self.detail.clone() {
            self.draw_detail(c, th, m, inner, &mut top, &d, &message);
        } else {
            self.draw_list(c, th, m, inner, &mut top, &message);
        }
        let _ = sm;
    }

    #[allow(clippy::type_complexity)]
    fn draw_list(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, inner: Rect, top: &mut f32, message: &dyn Fn(&mut dyn Canvas, &mut f32, &Option<String>, &Option<String>)) {
        let (xxs, xs, sm, md) = (m.gap(Space::Xxs), m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.control_h();
        let bar = widgets::button_flow(c, th, m, Rect::new(inner.x, *top, inner.w, inner.h), &[ButtonSpec::new("Import", self.base + A_IMPORT, false)]);
        *top = bar.bottom + xs;
        let size = m.size(TypeRole::Body);
        c.text(inner.x, *top, size, th.text, &format!("Features ({})", self.lines.len()), TextStyle::Bold);
        *top += m.leading(size) + sm;
        message(c, top, &self.error, &self.note);
        // the resume card
        if self.card_shown() {
            let lead = m.leading(m.size(TypeRole::Label));
            let shown = self.card.len().min(MAX_CARD as usize);
            let labels = ["Resume all", "Resume the ticked ones", "Leave stopped", "Not now"];
            // the buttons wrap: count the rows they need at this width
            let (mut rows_b, mut x) = (1usize, 0.0f32);
            for l in labels {
                let w = widgets::button_width(c, m, l).min(inner.w - 2.0 * md);
                if x > 0.0 && x + w > inner.w - 2.0 * md {
                    rows_b += 1;
                    x = 0.0;
                }
                x += w + xs;
            }
            let h = lead * HEAD_LEADS + shown as f32 * (t.max(lead * ROW_LEADS) + xxs) + rows_b as f32 * (t + xs) + PADS * md;
            if *top + h < inner.bottom() - t {
                let card = Rect::new(inner.x, *top, inner.w, h);
                let rad = widgets::surface(c, th, m, card, th.card_sel, Radius::Md, true);
                c.outline(card, rad, m.tokens.focus_width(), th.amber);
                let title = ResumeTitle::of(self.card.len());
                let tx = fit(c, size, &title.0, TextStyle::Bold, card.w - 2.0 * md);
                c.text(card.x + md, card.y + sm, size, th.text, &tx, TextStyle::Bold);
                let mut y = card.y + sm + lead * HEAD_LEADS;
                for (i, l) in self.card.clone().iter().take(shown).enumerate() {
                    let rh = t.max(lead * ROW_LEADS);
                    let ticked = self.ticked.contains(&l.feature);
                    let box_ = Rect::new(card.x + md, y, rh, rh);
                    widgets::surface(c, th, m, box_, if ticked { th.accent } else { th.field }, Radius::Sm, false);
                    if ticked {
                        c.text(box_.x + (rh - lead * 0.6) / 2.0, box_.y + (rh - lead) / 2.0, m.size(TypeRole::Label), th.bg_top, "x", TextStyle::Bold);
                    }
                    c.hit(box_, Hit { action: self.base + A_TICK0 + i as u32, name: format!("Tick {}", l.feature), role: Role::ListItem, state: if ticked { Hit::SELECTED } else { 0 }, ..Default::default() });
                    let tw = card.w - PADS * md - rh;
                    let l1 = fit(c, m.size(TypeRole::Label), &format!("{} · {} · {} · {}", l.feature, l.title, l.agent, l.cause), TextStyle::Regular, tw);
                    c.text(box_.right() + sm, y, m.size(TypeRole::Label), th.text, &l1, TextStyle::Regular);
                    let l2 = fit(c, m.size(TypeRole::Caption), &l.how, TextStyle::Regular, tw);
                    c.text(box_.right() + sm, y + lead * 1.2, m.size(TypeRole::Caption), th.muted, &l2, TextStyle::Regular);
                    y += rh + xxs;
                }
                widgets::button_flow(
                    c,
                    th,
                    m,
                    Rect::new(card.x + md, y + xxs, card.w - 2.0 * md, rows_b as f32 * (t + xs)),
                    &[ButtonSpec::new("Resume all", self.base + A_CARD_ALL, true), ButtonSpec::new("Resume the ticked ones", self.base + A_CARD_TICKED, false), ButtonSpec::new("Leave stopped", self.base + A_CARD_LEAVE, false), ButtonSpec::new("Not now", self.base + A_CARD_NOTNOW, false)],
                );
                *top = card.bottom() + sm;
            }
        }
        let body = Rect::new(inner.x, *top, inner.w, (inner.bottom() - *top).max(0.0));
        if self.lines.is_empty() && self.error.is_none() {
            c.text(body.x + xs, body.y + xs, size, th.dim, "The ledger has nothing recorded yet.", TextStyle::Regular);
        }
        let ls = m.size(TypeRole::Label);
        let rh = t.max(m.leading(ls) * 2.5);
        let gap = xxs;
        let rows = (((body.h + gap) / (rh + gap)).floor() as usize).clamp(1, MAX_ROWS as usize);
        self.visible_rows = rows;
        self.scroll = self.scroll.min(self.lines.len().saturating_sub(rows));
        for (i, l) in self.lines.clone().iter().enumerate().skip(self.scroll).take(rows) {
            let y = body.y + (i - self.scroll) as f32 * (rh + gap);
            let r = Rect::new(body.x, y, body.w, rh);
            let sel = i == self.selected;
            widgets::surface(c, th, m, r, if sel { th.card_sel } else { th.card }, Radius::Sm, false);
            let head = format!("{}{} {}", if l.orphan { "ORPHAN " } else { "" }, l.id, l.title);
            let tx = fit(c, ls, &head, TextStyle::Bold, r.w - 2.0 * md);
            c.text(r.x + md, r.y + xxs, ls, if l.orphan { th.amber } else { th.text }, &tx, TextStyle::Bold);
            let sub = format!("{} · {} · {} · {} · started {}", if l.branch.is_empty() { "no branch" } else { &l.branch }, l.merge, if l.agent.is_empty() { "no agent" } else { &l.agent }, if l.state.is_empty() { "no state" } else { &l.state }, when(l.start));
            let cs = m.size(TypeRole::Caption);
            let st = fit(c, cs, &sub, TextStyle::Regular, r.w - 2.0 * md);
            c.text(r.x + md, r.y + xxs + m.leading(ls), cs, th.muted, &st, TextStyle::Regular);
            c.hit(r, Hit { action: self.base + A_ROW0 + (i - self.scroll) as u32, name: format!("{} {}", l.id, l.title), role: Role::ListItem, state: if sel { Hit::SELECTED } else { 0 }, ..Default::default() });
        }
    }

    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn draw_detail(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, inner: Rect, top: &mut f32, d: &FeatureDetail, message: &dyn Fn(&mut dyn Canvas, &mut f32, &Option<String>, &Option<String>)) {
        let (xxs, xs, sm, md) = (m.gap(Space::Xxs), m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.control_h();
        let bar = widgets::button_flow(
            c,
            th,
            m,
            Rect::new(inner.x, *top, inner.w, inner.h),
            &[ButtonSpec::new("Back", self.base + A_BACK, false), ButtonSpec::new(if self.expanded { "Collapse" } else { "Expand" }, self.base + A_EXPAND, false), ButtonSpec::new("Merge", self.base + A_MERGE, false), ButtonSpec::new("Park", self.base + A_PARK, false)],
        );
        *top = bar.bottom + xs;
        let size = m.size(TypeRole::Body);
        let head = fit(c, size, &format!("{} {}", d.line.id, d.line.title), TextStyle::Bold, inner.w);
        c.text(inner.x, *top, size, th.text, &head, TextStyle::Bold);
        *top += m.leading(size);
        let cs = m.size(TypeRole::Caption);
        let sub = format!("{} · {} · {} · {} · started {} · ended {}", if d.line.branch.is_empty() { "no branch" } else { &d.line.branch }, d.line.merge, if d.line.agent.is_empty() { "no agent" } else { &d.line.agent }, if d.line.state.is_empty() { "no state" } else { &d.line.state }, when(d.line.start), when(d.line.end));
        for line in wrap(c, cs, &sub, TextStyle::Regular, inner.w) {
            c.text(inner.x, *top, cs, th.muted, &line, TextStyle::Regular);
            *top += m.leading(cs);
        }
        *top += xs;
        // the reason for Park
        if let Some(why) = self.park.clone() {
            let bw = m.em(3.5).max(t).min(inner.w * 0.25);
            let f = Rect::new(inner.x, *top, (inner.w - 2.0 * (bw + sm)).max(0.0), t);
            widgets::field(c, th, m, f, "Why do you park it?", &why, true, self.base + A_PARK_FIELD);
            widgets::button(c, th, m, Rect::new(f.right() + sm, *top, bw, t), "OK", self.base + A_PARK_OK, true);
            widgets::button(c, th, m, Rect::new(f.right() + 2.0 * sm + bw, *top, bw, t), "Cancel", self.base + A_PARK_CANCEL, false);
            *top += t + sm;
        }
        // the merge question
        if self.merge_ask {
            let q = format!("Merge {} into the release?", d.line.id);
            let tx = fit(c, size, &q, TextStyle::Bold, inner.w);
            c.text(inner.x, *top, size, th.amber, &tx, TextStyle::Bold);
            *top += m.leading(size) + xxs;
            let end = widgets::button_flow(c, th, m, Rect::new(inner.x, *top, inner.w, t * 2.2), &[ButtonSpec::new("Merge now", self.base + A_MERGE_NOW, true), ButtonSpec::new("Cancel", self.base + A_MERGE_CANCEL, false)]);
            *top = end.bottom + sm;
        }
        message(c, top, &self.error, &self.note);
        // the graph (Expand): boxes when the window is wide enough, the plain list otherwise
        if self.expanded {
            let max_h = ((inner.bottom() - *top) * if self.node.is_some() { GRAPH_SHARE_OPEN } else { GRAPH_SHARE }).max(0.0);
            let used = self.draw_dag(c, th, m, Rect::new(inner.x, *top, inner.w, max_h), &d.dag);
            *top += used + sm;
        }
        // the page of the open task
        if let Some(nid) = self.node.clone().filter(|_| *top + m.leading(m.size(TypeRole::Label)) + t * 2.0 <= inner.bottom()) {
            if let Some(n) = d.dag.nodes.iter().find(|n| n.id == nid) {
                let ls = m.size(TypeRole::Label);
                let head = fit(c, ls, &format!("{} · {}", n.label, n.colour), TextStyle::Bold, inner.w);
                c.text(inner.x, *top, ls, colour_of(th, &n.colour), &head, TextStyle::Bold);
                *top += m.leading(ls) + xxs;
                let mut b = vec![ButtonSpec::new("Close task", self.base + A_NODE_CLOSE, false)];
                if n.offers.contains(&NodeDo::Resume) {
                    b.push(ButtonSpec::new("Resume", self.base + A_NODE_RESUME, true));
                }
                if n.offers.contains(&NodeDo::Retry) {
                    b.push(ButtonSpec::new("Retry", self.base + A_NODE_RETRY, true));
                }
                let end = widgets::button_flow(c, th, m, Rect::new(inner.x, *top, inner.w, t * 2.2), &b);
                *top = end.bottom + sm;
            }
        }
        // the story, as lines that scroll
        let body = Rect::new(inner.x, *top, inner.w, (inner.bottom() - *top).max(0.0));
        let (ls, cs) = (m.size(TypeRole::Label), m.size(TypeRole::Small));
        let mut all: Vec<(String, bool)> = Vec::new();
        let mut section = |all: &mut Vec<(String, bool)>, c: &mut dyn Canvas, title: &str, items: &[String]| {
            all.push((title.to_string(), true));
            if items.is_empty() {
                all.push(("none recorded".into(), false));
            }
            for i in items {
                for l in wrap(c, cs, i, TextStyle::Regular, body.w - md) {
                    all.push((l, false));
                }
            }
        };
        section(&mut all, c, "Summary", std::slice::from_ref(&d.summary));
        let decisions: Vec<String> = d.decisions.iter().map(|x| format!("{} — why: {} [{}]", x.what, x.why, x.by)).collect();
        section(&mut all, c, &format!("Decisions ({})", decisions.len()), &decisions);
        section(&mut all, c, &format!("Implementation ({})", d.implementation.len()), &d.implementation);
        section(&mut all, c, "Agents", &d.agents);
        if !d.notes.is_empty() {
            section(&mut all, c, "Notes", &d.notes);
        }
        let lh = m.leading(cs).max(m.leading(ls));
        let fit_lines = ((body.h / lh).floor() as usize).max(1);
        self.scroll = self.scroll.min(all.len().saturating_sub(fit_lines));
        c.clipped(body, &mut |c| {
            for (k, (line, head)) in all.iter().skip(self.scroll).take(fit_lines).enumerate() {
                let y = body.y + k as f32 * lh;
                if *head {
                    c.text(body.x, y, ls, th.text, line, TextStyle::Bold);
                } else {
                    let tx = fit(c, cs, line, TextStyle::Regular, body.w - md);
                    c.text(body.x + md, y, cs, th.muted, &tx, TextStyle::Regular);
                }
            }
        });
    }

    /// Draws the graph (or its plain list) in `area` and returns the height used.
    fn draw_dag(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, dag: &Dag) -> f32 {
        let (xxs, xs, sm) = (m.gap(Space::Xxs), m.gap(Space::Xs), m.gap(Space::Sm));
        let cs = m.size(TypeRole::Caption);
        let wide = area.w >= GRAPH_MIN_WIDTH && dag.cols > 0 && {
            let w = ((area.w - (dag.cols as f32 - 1.0) * m.gap(Space::Lg)) / dag.cols as f32).min(m.em(NODE_EM));
            w >= m.em(NODE_MIN_EM)
        };
        if !wide || dag.nodes.is_empty() {
            let mut y = area.y;
            for line in &dag.plain {
                if y + m.leading(cs) > area.bottom() {
                    break;
                }
                let tx = fit(c, cs, line, TextStyle::Regular, area.w);
                c.text(area.x, y, cs, th.text, &tx, TextStyle::Regular);
                y += m.leading(cs);
            }
            for n in &dag.notes {
                if y + m.leading(cs) > area.bottom() {
                    break;
                }
                let tx = fit(c, cs, n, TextStyle::Regular, area.w);
                c.text(area.x, y, cs, th.err, &tx, TextStyle::Regular);
                y += m.leading(cs);
            }
            return y - area.y;
        }
        let gap_x = m.gap(Space::Lg);
        let nw = ((area.w - (dag.cols as f32 - 1.0) * gap_x) / dag.cols as f32).min(m.em(NODE_EM));
        let nh = m.control_h().max(m.leading(cs) * 2.2).max(m.min_target());
        let gap_y = sm;
        let rect_of = |n: &DagNode| Rect::new(area.x + n.col as f32 * (nw + gap_x), area.y + n.row as f32 * (nh + gap_y), nw, nh);
        let fits = |r: Rect| r.bottom() <= area.bottom() + 0.5;
        // the edges first, under the boxes: from the task that waited to the one it waited for
        for &(from, to) in &dag.edges {
            if let (Some(a), Some(b)) = (dag.nodes.get(to), dag.nodes.get(from)) {
                let (ra, rb) = (rect_of(a), rect_of(b));
                if fits(ra) && fits(rb) {
                    c.line(ra.right(), ra.y + ra.h / 2.0, rb.x, rb.y + rb.h / 2.0, m.tokens.focus_width().max(1.0) * if b.critical && a.critical { 2.0 } else { 1.0 }, th.border);
                }
            }
        }
        let mut used: f32 = 0.0;
        for (i, n) in dag.nodes.iter().enumerate().take(MAX_NODES as usize) {
            let r = rect_of(n);
            if !fits(r) {
                continue;
            }
            used = used.max(r.bottom() - area.y);
            let col = colour_of(th, &n.colour);
            widgets::surface(c, th, m, r, th.card, Radius::Sm, false);
            c.outline(r, m.tokens.radius_for(Radius::Sm, r.h), m.tokens.focus_width() * if n.critical { 2.0 } else { 1.0 }, col);
            let tx = fit(c, cs, &n.label, TextStyle::Bold, r.w - 2.0 * xs);
            c.text(r.x + xs, r.y + xxs, cs, th.text, &tx, TextStyle::Bold);
            let word = fit(c, cs, &n.colour, TextStyle::Regular, r.w - 2.0 * xs);
            c.text(r.x + xs, r.y + xxs + m.leading(cs), cs, col, &word, TextStyle::Regular);
            c.hit(r, Hit { action: self.base + A_NODE0 + i as u32, name: n.label.clone(), role: Role::ListItem, ..Default::default() });
        }
        let mut y = area.y + used + xs;
        for n in &dag.notes {
            if y + m.leading(cs) > area.bottom() {
                break;
            }
            let tx = fit(c, cs, n, TextStyle::Regular, area.w);
                c.text(area.x, y, cs, th.err, &tx, TextStyle::Regular);
            y += m.leading(cs);
        }
        y - area.y
    }
}

/// "2 tasks were running when this computer restarted" (the model's own sentence, so the card and the chat card agree).
struct ResumeTitle(String);

impl ResumeTitle {
    fn of(n: usize) -> ResumeTitle {
        ResumeTitle(format!("{n} task{} {} running when this computer restarted", if n == 1 { "" } else { "s" }, if n == 1 { "was" } else { "were" }))
    }
}

impl From<FeaturesError> for String {
    fn from(e: FeaturesError) -> String {
        e.sentence()
    }
}
