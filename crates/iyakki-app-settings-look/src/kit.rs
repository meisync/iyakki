//! The page kit of a Settings panel (plan 2.2): sections of setting rows (a choice with a chevron, a switch or a slider with its number per row, in one rounded group under a bold heading), a row of buttons, lines of words and
//! a status line, in one `ScrollArea`. Every panel of the area builds its page from this and never draws a colour or a number of its own. The same
//! file stands in each Settings area crate (an area depends on the SDK only, so a shared copy has no other place to live until the host owns one).

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards::{section_title, tone_color, Tone};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::event::Pointer;
use iyakki_ui_sdk::settingrows::{self, fraction_to_value, value_to_fraction, Control, Group, Row, Slider, SliderDrag, Track};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

/// Action numbers: the scroll bar, the sections of rows (numbered as they are drawn), the buttons.
pub const A_SCROLL: u32 = 100;
pub const A_FORMS: u32 = 200;
pub const A_BUTTONS: u32 = 3600;
/// The "More" button of a page with many buttons (a number between the buttons and `A_HEAD`).
pub const A_MORE: u32 = A_BUTTONS + 90;
/// A page with more buttons than this keeps its main ones (the primary ones, at most two) and puts the rest behind "More".
const MAX_SHOWN: usize = 3;
/// Where a page puts a widget of its own above the rows (a list, a picker): numbers up to `A_MODAL`.
pub const A_HEAD: u32 = 3700;
/// Where a page puts its own dialogs and forms (a `Dialog` uses 8 numbers, a `ModalForm` 40).
pub const A_MODAL: u32 = 4000;

/// What a row's control is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// One of these words.
    Choice(Vec<String>),
    Switch,
    Slider { min: i64, max: i64, step: i64, unit: &'static str },
    /// A row that does something when pressed (a chevron at its right): the page gets `Ev::Button(key)`.
    Action,
}

/// One setting of a page: the key the panel knows it by, its words, its control and its value (the choice's index, 0 or 1, the number).
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub key: String,
    pub label: String,
    pub help: String,
    pub kind: Kind,
    pub enabled: bool,
    pub value: i64,
}

impl Spec {
    pub fn choice(key: &str, label: &str, help: &str, options: &[&str], value: usize) -> Spec {
        Spec { key: key.into(), label: label.into(), help: help.into(), kind: Kind::Choice(options.iter().map(|s| s.to_string()).collect()), enabled: true, value: value as i64 }
    }

    pub fn choices(key: &str, label: &str, help: &str, options: Vec<String>, value: usize) -> Spec {
        Spec { key: key.into(), label: label.into(), help: help.into(), kind: Kind::Choice(options), enabled: true, value: value as i64 }
    }

    pub fn switch(key: &str, label: &str, help: &str, on: bool) -> Spec {
        Spec { key: key.into(), label: label.into(), help: help.into(), kind: Kind::Switch, enabled: true, value: i64::from(on) }
    }

    pub fn slider(key: &str, label: &str, help: &str, min: i64, max: i64, step: i64, unit: &'static str, value: i64) -> Spec {
        Spec { key: key.into(), label: label.into(), help: help.into(), kind: Kind::Slider { min, max, step, unit }, enabled: true, value }
    }

    /// A row that does something when pressed; the page is told `Ev::Button(key)`.
    pub fn action(key: &str, label: &str, help: &str) -> Spec {
        Spec { key: key.into(), label: label.into(), help: help.into(), kind: Kind::Action, enabled: true, value: 0 }
    }

    pub fn when(mut self, enabled: bool) -> Spec {
        self.enabled = enabled;
        self
    }
}

/// A heading and its rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub specs: Vec<Spec>,
}

impl Section {
    pub fn new(title: &str, specs: Vec<Spec>) -> Section {
        Section { title: title.into(), specs }
    }
}

/// A button under the rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Btn {
    pub id: String,
    pub label: String,
    pub primary: bool,
    pub enabled: bool,
}

impl Btn {
    pub fn new(id: &str, label: &str, primary: bool) -> Btn {
        Btn { id: id.into(), label: label.into(), primary, enabled: true }
    }

    pub fn when(mut self, enabled: bool) -> Btn {
        self.enabled = enabled;
        self
    }
}

/// What the person did on the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    None,
    /// A row changed to this value (the key of the spec, the new value).
    Change(String, i64),
    /// A button was pressed (its id).
    Button(String),
    /// Esc, with nothing of the page open.
    Back,
}

/// What a row's control does when it is tapped or pressed (the key of the spec it belongs to).
#[derive(Clone, Debug, PartialEq)]
pub enum RowAct {
    Switch(String),
    /// Open or close the options of a choice.
    Open(String),
    Pick(String, usize),
    /// A step of a slider (or the next or previous option of a choice): minus one or plus one.
    Step(String, i64),
    /// The track of a slider: a press or a drag on it sets the value under the pointer.
    Track(String),
    /// An action row: the page is told this button.
    Press(String),
}

/// The page: its rows, buttons, lines and status.
pub struct Kit {
    sections: Vec<Section>,
    scroll: ScrollArea,
    btns: Vec<Btn>,
    /// Lines under the heading, before the rows.
    pub lead: Vec<(String, Tone)>,
    /// Lines after the buttons.
    pub tail: Vec<(String, Tone)>,
    status: Option<(String, bool)>,
    /// The meaning of each row action of the frame last drawn (a tap arrives as `A_FORMS` plus the index).
    acts: Vec<RowAct>,
    /// The tracks of the sliders of the last frame and the drag on one.
    tracks: Vec<Track>,
    drag: SliderDrag,
    /// The key of the row the keyboard is on, and of the choice whose options are open.
    focus: usize,
    open: Option<String>,
    area: Rect,
    /// The section the keyboard is in.
    cur: usize,
    /// The buttons behind "More" are shown.
    more: bool,
}

impl Default for Kit {
    fn default() -> Kit {
        Kit::new()
    }
}

impl Kit {
    pub fn new() -> Kit {
        Kit { sections: Vec::new(), scroll: ScrollArea::new(A_SCROLL), btns: Vec::new(), lead: Vec::new(), tail: Vec::new(), status: None, acts: Vec::new(), tracks: Vec::new(), drag: SliderDrag::default(), focus: 0, open: None, area: Rect::default(), cur: 0, more: false }
    }

    /// Say what happened: a plain line at the top of the page (`ok` false is shown as an error).
    pub fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some((text.into(), ok));
    }

    /// Show the outcome of a call to a port: its message, or its refusal. True when it went through.
    pub fn result(&mut self, r: Result<String, String>) -> bool {
        match r {
            Ok(m) => {
                self.say(m, true);
                true
            }
            Err(e) => {
                self.say(e, false);
                false
            }
        }
    }

    pub fn status(&self) -> Option<(&str, bool)> {
        self.status.as_ref().map(|(t, ok)| (t.as_str(), *ok))
    }

    pub fn clear_status(&mut self) {
        self.status = None;
    }

    /// How many rows the page was given but could not number: none now (the rows are numbered as they are drawn); kept for the pages that ask.
    pub fn dropped(&self) -> usize {
        0
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn buttons(&self) -> &[Btn] {
        &self.btns
    }

    pub fn set_buttons(&mut self, b: Vec<Btn>) {
        self.btns = b;
    }

    pub fn offset(&self) -> f32 {
        self.scroll.offset()
    }

    /// A place of the pane in the page's content coordinates (what the closure of `draw` was told), for a finger on a widget drawn in it.
    pub fn to_content(&self, x: f32, y: f32) -> (f32, f32) {
        (x - self.area.x, y - self.area.y + self.scroll.offset())
    }

    pub fn scroll_mut(&mut self) -> &mut ScrollArea {
        &mut self.scroll
    }

    /// The value of a row as the page shows it now.
    pub fn value(&self, key: &str) -> Option<i64> {
        self.sections.iter().flat_map(|s| s.specs.iter()).find(|s| s.key == key).map(|s| s.value)
    }

    /// Put the sections in. The values are the page's; the rows are drawn from them.
    pub fn set(&mut self, sections: Vec<Section>) {
        self.sections = sections;
        let n = self.focusable();
        self.focus = self.focus.min(n.saturating_sub(1));
        if let Some(k) = &self.open {
            if !self.sections.iter().flat_map(|s| s.specs.iter()).any(|sp| &sp.key == k && matches!(sp.kind, Kind::Choice(_))) {
                self.open = None;
            }
        }
    }

    fn focusable(&self) -> usize {
        self.sections.iter().flat_map(|s| s.specs.iter()).filter(|sp| sp.enabled).count()
    }

    fn spec_mut(&mut self, key: &str) -> Option<&mut Spec> {
        self.sections.iter_mut().flat_map(|s| s.specs.iter_mut()).find(|sp| sp.key == key)
    }

    /// Change a row's value as a tap or a key would; the change comes back for the page to save.
    fn put(&mut self, key: &str, v: i64) -> Ev {
        let Some(sp) = self.spec_mut(key) else { return Ev::None };
        let v = match &sp.kind {
            Kind::Switch => v.clamp(0, 1),
            Kind::Choice(o) => v.clamp(0, o.len().saturating_sub(1) as i64),
            Kind::Slider { min, max, .. } => v.clamp(*min, *max),
            Kind::Action => return Ev::None,
        };
        if v == sp.value {
            return Ev::None;
        }
        sp.value = v;
        Ev::Change(key.to_string(), v)
    }

    fn apply(&mut self, a: RowAct) -> Ev {
        match a {
            RowAct::Switch(k) => {
                let v = self.value(&k).unwrap_or(0);
                self.put(&k, 1 - v.clamp(0, 1))
            }
            RowAct::Open(k) => {
                self.open = if self.open.as_deref() == Some(&k) { None } else { Some(k) };
                Ev::None
            }
            RowAct::Pick(k, i) => {
                self.open = None;
                self.put(&k, i as i64)
            }
            RowAct::Track(_) => Ev::None,
            RowAct::Press(k) => {
                self.more = false;
                Ev::Button(k)
            }
            RowAct::Step(k, d) => {
                let step = match self.sections.iter().flat_map(|s| s.specs.iter()).find(|sp| sp.key == k).map(|sp| sp.kind.clone()) {
                    Some(Kind::Slider { step, .. }) => step.max(1),
                    _ => 1,
                };
                let v = self.value(&k).unwrap_or(0);
                self.put(&k, v + d * step)
            }
        }
    }

    fn focused_key(&self) -> Option<(String, Kind)> {
        self.sections.iter().flat_map(|s| s.specs.iter()).filter(|sp| sp.enabled).nth(self.focus).map(|sp| (sp.key.clone(), sp.kind.clone()))
    }

    /// One event for the page.
    pub fn event(&mut self, ev: &UiEvent) -> Ev {
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.open.take().is_some() {
                    return Ev::None;
                }
                return Ev::Back;
            }
            UiEvent::Action(a) => {
                if *a == A_MORE {
                    self.more = !self.more;
                    return Ev::None;
                }
                if let Some(i) = a.checked_sub(A_BUTTONS).map(|n| n as usize).filter(|n| *n < self.btns.len()) {
                    self.more = false;
                    return if self.btns[i].enabled { Ev::Button(self.btns[i].id.clone()) } else { Ev::None };
                }
                if self.scroll.action(*a) {
                    return Ev::None;
                }
                if let Some(act) = a.checked_sub(A_FORMS).and_then(|n| self.acts.get(n as usize)).filter(|_| *a < A_BUTTONS).cloned() {
                    return self.apply(act);
                }
                return Ev::None;
            }
            UiEvent::Key(k) => {
                let n = self.focusable();
                let at = self.focus.min(n.saturating_sub(1));
                match k {
                    UiKey::Down | UiKey::Tab if n > 0 && at + 1 < n => {
                        self.focus = at + 1;
                        return Ev::None;
                    }
                    UiKey::Up if n > 0 && at > 0 => {
                        self.focus = at - 1;
                        return Ev::None;
                    }
                    UiKey::Left | UiKey::Right => {
                        if let Some((key, kind)) = self.focused_key() {
                            let d = if *k == UiKey::Right { 1 } else { -1 };
                            return match kind {
                                Kind::Switch => self.put(&key, i64::from(d > 0)),
                                Kind::Choice(_) | Kind::Slider { .. } => self.apply(RowAct::Step(key, d)),
                                Kind::Action => Ev::None,
                            };
                        }
                    }
                    UiKey::Enter | UiKey::Char(' ') => {
                        if let Some((key, kind)) = self.focused_key() {
                            return match kind {
                                Kind::Switch => self.apply(RowAct::Switch(key)),
                                Kind::Choice(_) => self.apply(RowAct::Open(key)),
                                Kind::Slider { .. } => Ev::None,
                                Kind::Action => Ev::Button(key),
                            };
                        }
                    }
                    _ => {}
                }
                self.scroll.event(ev);
            }
            UiEvent::Pointer(p) => {
                let q = Pointer { x: p.x - self.area.x, y: p.y - self.area.y + self.scroll.offset(), ..*p };
                // a slider: a press on its track and the moves after it are the slider's; the page does not scroll with that finger
                let was = self.drag.active();
                if let Some((act, f)) = self.drag.pointer(&q, &self.tracks) {
                    if let Some(RowAct::Track(key)) = act.checked_sub(A_FORMS).and_then(|n| self.acts.get(n as usize)).cloned() {
                        if let Some(sp) = self.sections.iter().flat_map(|s| s.specs.iter()).find(|sp| sp.key == key).cloned() {
                            if let (Kind::Slider { min, max, step, .. }, true) = (&sp.kind, sp.enabled) {
                                let v = fraction_to_value(f, *min as f64, *max as f64, *step as f64) as i64;
                                return self.put(&key, v);
                            }
                        }
                    }
                    return Ev::None;
                }
                if was {
                    return Ev::None;
                }
                self.scroll.event(ev);
            }
            _ => {
                self.scroll.event(ev);
            }
        }
        Ev::None
    }

    /// Draw the page in `area`. `head` draws something above the first line (a preview) in content coordinates and returns its height.
    pub fn draw(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect, head: &mut dyn FnMut(&mut dyn Canvas, &UiCx, Rect) -> f32) {
        self.area = area;
        let th = cx.colors();
        let m = cx.metrics();
        let Kit { sections, scroll, btns, lead, tail, status, more, acts, focus, open, tracks, .. } = self;
        acts.clear();
        tracks.clear();
        let mut flat = 0usize;
        scroll.draw(c, th, &m, area, &mut |c, view| {
            let gap = m.gap(Space::Md);
            let mut y = 0.0;
            if let Some((t, ok)) = status.as_ref() {
                y += lines(c, th, &m, y, view.w, t, if *ok { Tone::Ok } else { Tone::Err }) + gap;
            }
            y += head(c, cx, Rect::new(0.0, y, view.w, view.h));
            for (t, tone) in lead.iter() {
                y += lines(c, th, &m, y, view.w, t, *tone);
            }
            y += gap;
            for sec in sections.iter() {
                let mut rows: Vec<Row> = Vec::new();
                for sp in &sec.specs {
                    let mut mine = |a: RowAct, acts: &mut Vec<RowAct>| {
                        acts.push(a);
                        A_FORMS + acts.len() as u32 - 1
                    };
                    let focused = sp.enabled && flat == *focus;
                    if sp.enabled {
                        flat += 1;
                    }
                    match &sp.kind {
                        Kind::Switch => {
                            let act = if sp.enabled { mine(RowAct::Switch(sp.key.clone()), acts) } else { 0 };
                            rows.push(Row::switch(&sp.label, &sp.help, sp.value != 0, act).focused(focused));
                        }
                        Kind::Choice(opts) => {
                            let cur = opts.get(sp.value.max(0) as usize).cloned().unwrap_or_default();
                            let act = if sp.enabled { mine(RowAct::Open(sp.key.clone()), acts) } else { 0 };
                            rows.push(Row::pick(&sp.label, &sp.help, &cur, act).focused(focused));
                            if open.as_deref() == Some(&sp.key) && sp.enabled {
                                for (k, o) in opts.iter().enumerate() {
                                    let a = mine(RowAct::Pick(sp.key.clone(), k), acts);
                                    rows.push(Row::option(o, k as i64 == sp.value, a).named(&format!("{}: {o}", sp.label)));
                                }
                            }
                        }
                        Kind::Action => {
                            let act = if sp.enabled { mine(RowAct::Press(sp.key.clone()), acts) } else { 0 };
                            rows.push(Row::go(&sp.label, &sp.help, act).focused(focused));
                        }
                        Kind::Slider { min, max, unit, .. } => {
                            let (less, more_a, track) = if sp.enabled { (mine(RowAct::Step(sp.key.clone(), -1), acts), mine(RowAct::Step(sp.key.clone(), 1), acts), mine(RowAct::Track(sp.key.clone()), acts)) } else { (0, 0, 0) };
                            let text = if unit.is_empty() { sp.value.to_string() } else { format!("{} {unit}", sp.value) };
                            rows.push(Row::new(&sp.label, if sp.help.is_empty() { None } else { Some(&sp.help) }, Control::Slider(Slider { text, fraction: value_to_fraction(sp.value as f64, *min as f64, *max as f64), less, more: more_a, track }), 0).focused(focused));
                        }
                    }
                }
                y += settingrows::group_tracks(c, th, &m, Rect::new(0.0, y, view.w, 0.0), &Group::new(&sec.title, rows), tracks);
            }
            y += buttons(c, th, &m, y, view.w, btns, *more) + gap;
            for (t, tone) in tail.iter() {
                y += lines(c, th, &m, y, view.w, t, *tone);
            }
            y + gap
        });
    }
}

/// A section's heading with the gap under it; returns the height used.
pub fn section_head(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, title: &str) -> f32 {
    section_title(c, th, m, r, title) + m.gap(Space::Sm)
}

/// Wrapped lines of one tone at `y`; returns the height used. The whole text is one named region for a screen reader.
pub fn lines(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, text: &str, tone: Tone) -> f32 {
    let size = m.size(TypeRole::Body);
    let lead = m.leading(size);
    let ink = if tone == Tone::Neutral { th.muted } else { tone_color(th, tone) };
    let ls = wrap(c, size, TextStyle::Regular, text, w);
    for (i, l) in ls.iter().enumerate() {
        c.text(0.0, y + i as f32 * lead, size, ink, l, TextStyle::Regular);
    }
    let h = ls.len() as f32 * lead;
    c.hit(Rect::new(0.0, y, w, h), Hit::new(0, text, Role::Text));
    h
}

/// A row of buttons that wraps; returns the height used. A button that cannot be pressed is drawn dimmed and has no hit region. A page with many buttons
/// shows its main ones (the primary ones, at most two) and a "More" button; while `more` is on the rest stand under them.
pub fn buttons(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, btns: &[Btn], more: bool) -> f32 {
    if btns.is_empty() {
        return 0.0;
    }
    let fold = btns.len() > MAX_SHOWN;
    let mut main: Vec<usize> = if fold { btns.iter().enumerate().filter(|(_, b)| b.primary).map(|(i, _)| i).take(2).collect() } else { (0..btns.len()).collect() };
    if main.is_empty() {
        main.push(0);
    }
    let rest: Vec<usize> = if fold { (0..btns.len()).filter(|i| !main.contains(i)).collect() } else { Vec::new() };
    let mut used = flow(c, th, m, y, w, btns, &main, fold);
    if fold && more {
        used += m.gap(Space::Sm) + flow(c, th, m, y + used + m.gap(Space::Sm), w, btns, &rest, false);
    }
    used
}

/// Draw the buttons `which` (indexes into `btns`) in a wrapping flow, then a "More" button when `with_more`; returns the height used.
#[allow(clippy::too_many_arguments)]
fn flow(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, btns: &[Btn], which: &[usize], with_more: bool) -> f32 {
    let size = m.size(TypeRole::Label);
    let (g, h) = (m.gap(Space::Sm), m.min_target());
    let (mut x, mut line) = (0.0f32, 0usize);
    let mut items: Vec<(usize, Option<&Btn>)> = which.iter().map(|i| (*i, btns.get(*i))).collect();
    if with_more {
        items.push((usize::MAX, None));
    }
    for (i, b) in items {
        let label = b.map_or("More", |b| b.label.as_str());
        let bw = (c.measure(size, label, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs)).min(w);
        if x > 0.0 && x + bw > w {
            x = 0.0;
            line += 1;
        }
        let r = Rect::new(x, y + line as f32 * (h + g), bw, h);
        match b {
            None => {
                widgets::button(c, th, m, r, label, A_MORE, false);
            }
            Some(b) if b.enabled => {
                widgets::button(c, th, m, r, &b.label, A_BUTTONS + i as u32, b.primary);
            }
            Some(b) => {
                c.rrect(r, m.radius(iyakki_ui_sdk::tokens::Radius::Md), th.card);
                let t = fit(c, size, &b.label, TextStyle::Bold, (r.w - 2.0 * g).max(0.0));
                c.text(r.x + g, r.y + ((r.h - size) / 2.0).max(0.0), size, th.muted, &t, TextStyle::Bold);
                c.hit(r, Hit::new(0, b.label.clone(), Role::Button).with_state(Hit::DISABLED));
            }
        }
        x += bw + g;
    }
    (line + 1) as f32 * (h + g) - g
}
