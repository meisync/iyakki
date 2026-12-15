//! The page kit of a Settings panel (plan 2.2): sections of `FormRows` (a choice, a switch or a slider per row), a row of buttons, lines of words and
//! a status line, in one `ScrollArea`. Every panel of the area builds its page from this and never draws a colour or a number of its own. The same
//! file stands in each Settings area crate (an area depends on the SDK only, so a shared copy has no other place to live until the host owns one).

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards::{section_title, tone_color, Tone};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Gesture, Pointer, UiEvent, UiKey};
use iyakki_settings_panel::cards::{Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control, Group, Row};
use iyakki_ui_sdk::settingrows::{fraction_to_value, value_to_fraction, Slider, SliderDrag, Track};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

/// Action numbers: the scroll bar, the sections of rows (one block each, laid one after the other, each as big as its rows need: `FormRows::span_of`), the buttons.
pub const A_SCROLL: u32 = 100;
/// The scroll bar of a list inside the page with its own scroll area (F-SDK-4300): between the page's bar and the rows.
pub const A_INNER: u32 = 150;
pub const A_FORMS: u32 = 200;
pub const A_BUTTONS: u32 = 3600;
/// Where a page puts a widget of its own above the rows (a list, a picker): numbers up to `A_MODAL`.
pub const A_HEAD: u32 = 3700;
/// Where a page puts its own dialogs and forms (a `Dialog` uses 8 numbers, a `ModalForm` 40).
pub const A_MODAL: u32 = 4000;
/// The rows of the groups (one number per control, laid out again on every frame; above the dialogs and forms of the pages).
pub const A_ROWS: u32 = 6000;

/// What a control of a row does; the frame being drawn fills the table.
#[derive(Clone, Debug, PartialEq)]
enum RowAct {
    Flip(String),
    Open(String),
    Pick(String, usize),
    Step(String, i64),
    /// The track of a slider (the pointer answers it; a tap on it changes nothing).
    Track(String),
}

/// What a row's control is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// One of these words.
    Choice(Vec<String>),
    Switch,
    Slider { min: i64, max: i64, step: i64, unit: &'static str },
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

    pub fn when(mut self, enabled: bool) -> Spec {
        self.enabled = enabled;
        self
    }

    /// The words under the title: the first sentence of the help (one quiet line).
    fn subtitle(&self) -> String {
        let t = &self.help;
        let end = t.char_indices().find(|(i, ch)| *ch == '.' && t[*i + 1..].starts_with(' ')).map(|(i, _)| i + 1).unwrap_or(t.len());
        let s = &t[..end];
        if s.chars().count() > 110 {
            format!("{}\u{2026}", s.chars().take(107).collect::<String>().trim_end())
        } else {
            s.to_string()
        }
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

/// A list inside the page with a scroll area of its own (F-SDK-4300: the Keyboard page's scroll test), drawn after one section.
///
/// The nested-scroll rule of the kit: a wheel goes to the list while the pointer was last over its window, and on to the page when the
/// list cannot use it (it is at that end); a drag that starts on the list, and a press on its bar, are the list's; everything else
/// (keys, a wheel elsewhere, a drag that starts elsewhere) scrolls the page. Without a pointer (the keyboard) the page scrolls.
pub struct InnerList {
    /// The line above the list.
    pub title: String,
    /// One name per row (each is a named text for a screen reader and a test).
    pub rows: Vec<String>,
    /// The section after whose rows the list is drawn.
    pub after: usize,
    /// How many rows the window shows at once.
    pub window_rows: usize,
    scroll: ScrollArea,
    /// Where the window was drawn last, in the page's content coordinates (the coordinates its scroll area works in).
    rect: Rect,
}

/// The page: its rows, buttons, lines and status.
pub struct Kit {
    sections: Vec<Section>,
    /// The controls of the last frame, by action number (from `A_ROWS`).
    row_acts: Vec<RowAct>,
    /// The choice whose options are open, and the row the keyboard is on (over all sections).
    open: Option<String>,
    cur_row: usize,
    kbd: bool,
    /// The tracks of the sliders of the last frame and the drag on one.
    tracks: Vec<Track>,
    drag: SliderDrag,
    scroll: ScrollArea,
    btns: Vec<Btn>,
    /// Lines under the heading, before the rows.
    pub lead: Vec<(String, Tone)>,
    /// Lines after the buttons.
    pub tail: Vec<(String, Tone)>,
    status: Option<(String, bool)>,
    /// Rows that could not be given action numbers (the page has more than fit between the rows and the buttons); said in red at the top, never dropped quietly.
    dropped: usize,
    area: Rect,
    /// A list with its own scroll area inside the page (F-SDK-4300), if the page has one.
    inner: Option<InnerList>,
    /// Where the pointer was last (pane coordinates), for the nested-scroll rule: a wheel carries no place of its own.
    last_pointer: Option<(f32, f32)>,
    /// The drag under way began on the inner list (its moves and its end are the list's).
    inner_drag: bool,
}

impl Default for Kit {
    fn default() -> Kit {
        Kit::new()
    }
}

impl Kit {
    pub fn new() -> Kit {
        Kit { sections: Vec::new(), row_acts: Vec::new(), open: None, cur_row: 0, kbd: false, tracks: Vec::new(), drag: SliderDrag::default(), scroll: ScrollArea::new(A_SCROLL), btns: Vec::new(), lead: Vec::new(), tail: Vec::new(), status: None, dropped: 0, area: Rect::default(), inner: None, last_pointer: None, inner_drag: false }
    }

    /// Put a list with its own scroll area after section `after` (F-SDK-4300). Called again (a page's `sync`), it keeps where the list
    /// was scrolled to and only takes the new words.
    pub fn set_inner_list(&mut self, after: usize, title: &str, rows: Vec<String>, window_rows: usize) {
        match self.inner.as_mut() {
            Some(i) => {
                i.title = title.to_string();
                i.rows = rows;
                i.after = after;
                i.window_rows = window_rows.max(1);
            }
            None => self.inner = Some(InnerList { title: title.to_string(), rows, after, window_rows: window_rows.max(1), scroll: ScrollArea::new(A_INNER), rect: Rect::default() }),
        }
    }

    /// How far the inner list is scrolled (None: the page has none).
    pub fn inner_offset(&self) -> Option<f32> {
        self.inner.as_ref().map(|i| i.scroll.offset())
    }

    /// A place of the pane in the page's content coordinates (where the inner list's scroll area works).
    fn to_content(&self, x: f32, y: f32) -> (f32, f32) {
        (x - self.area.x, y - self.area.y + self.scroll.offset())
    }

    /// Whether a place of the pane is over the inner list's window (as drawn last).
    fn over_inner(&self, x: f32, y: f32) -> bool {
        let (cx, cy) = self.to_content(x, y);
        self.inner.as_ref().is_some_and(|i| i.rect.contains(cx, cy))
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

    /// How many rows the page was given but could not number (0 on every real page); the page says so in red and the host logs it.
    pub fn dropped(&self) -> usize {
        self.dropped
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

    pub fn scroll_mut(&mut self) -> &mut ScrollArea {
        &mut self.scroll
    }

    /// The value of a row as the page shows it now.
    pub fn value(&self, key: &str) -> Option<i64> {
        self.sections.iter().flat_map(|s| s.specs.iter()).find(|s| s.key == key).map(|s| s.value)
    }

    /// Put the sections in (the new values; an open list of choices stays open while its row is still there).
    pub fn set(&mut self, sections: Vec<Section>) {
        if self.open.as_ref().is_some_and(|key| !sections.iter().any(|s| s.specs.iter().any(|sp| &sp.key == key))) {
            self.open = None;
        }
        self.sections = sections;
    }

    /// The rows in the order they are drawn, as `(section, spec)`.
    fn flat(&self) -> Vec<(usize, usize)> {
        self.sections.iter().enumerate().flat_map(|(i, s)| (0..s.specs.len()).map(move |j| (i, j))).collect()
    }

    /// Make this change on the spec and say it.
    fn apply(&mut self, key: &str, n: i64) -> Ev {
        for s in self.sections.iter_mut() {
            if let Some(sp) = s.specs.iter_mut().find(|sp| sp.key == key) {
                sp.value = n;
            }
        }
        Ev::Change(key.to_string(), n)
    }

    /// What a control of the last frame does.
    fn do_act(&mut self, act: RowAct) -> Ev {
        match act {
            RowAct::Flip(key) => {
                let v = self.value(&key).unwrap_or(0);
                self.apply(&key, i64::from(v == 0))
            }
            RowAct::Open(key) => {
                self.open = if self.open.as_deref() == Some(key.as_str()) { None } else { Some(key) };
                Ev::None
            }
            RowAct::Pick(key, i) => {
                self.open = None;
                self.apply(&key, i as i64)
            }
            RowAct::Track(_) => Ev::None,
            RowAct::Step(key, d) => {
                let Some(sp) = self.sections.iter().flat_map(|s| s.specs.iter()).find(|sp| sp.key == key).cloned() else { return Ev::None };
                match sp.kind {
                    Kind::Slider { min, max, step, .. } => {
                        let n = (sp.value + d * step).clamp(min, max);
                        if n == sp.value {
                            Ev::None
                        } else {
                            self.apply(&key, n)
                        }
                    }
                    Kind::Choice(o) => {
                        let n = (sp.value + d).clamp(0, o.len() as i64 - 1);
                        if n == sp.value {
                            Ev::None
                        } else {
                            self.apply(&key, n)
                        }
                    }
                    Kind::Switch => self.apply(&key, i64::from(d > 0)),
                }
            }
        }
    }

    /// The keyboard: Up and Down move between rows, Left and Right change the row (a slider takes a step, a choice the previous or next option, a switch goes off or
    /// on), Enter or Space flips a switch or opens a choice. At the ends Up and Down are left to the page (it scrolls).
    fn row_key(&mut self, k: UiKey) -> Option<Ev> {
        let flat = self.flat();
        if flat.is_empty() {
            return None;
        }
        self.cur_row = self.cur_row.min(flat.len() - 1);
        let (si, sj) = flat[self.cur_row];
        let sp = self.sections[si].specs[sj].clone();
        match k {
            UiKey::Down if self.cur_row + 1 < flat.len() => {
                self.cur_row += 1;
                self.kbd = true;
                Some(Ev::None)
            }
            UiKey::Up if self.cur_row > 0 => {
                self.cur_row -= 1;
                self.kbd = true;
                Some(Ev::None)
            }
            UiKey::Left | UiKey::Right if sp.enabled => {
                self.kbd = true;
                Some(self.do_act(RowAct::Step(sp.key, if k == UiKey::Right { 1 } else { -1 })))
            }
            UiKey::Enter | UiKey::Char(' ') if sp.enabled && self.kbd => Some(match sp.kind {
                Kind::Switch => self.do_act(RowAct::Flip(sp.key)),
                Kind::Choice(_) => self.do_act(RowAct::Open(sp.key)),
                Kind::Slider { .. } => Ev::None,
            }),
            _ => None,
        }
    }

    /// One event for the page.
    pub fn event(&mut self, ev: &UiEvent) -> Ev {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Ev::Back,
            UiEvent::Action(a) => {
                if let Some(i) = a.checked_sub(A_BUTTONS).map(|n| n as usize).filter(|n| *n < self.btns.len()) {
                    return if self.btns[i].enabled { Ev::Button(self.btns[i].id.clone()) } else { Ev::None };
                }
                if self.scroll.action(*a) {
                    return Ev::None;
                }
                // F-SDK-4300: the inner list's bar
                if self.inner.as_mut().is_some_and(|i| i.scroll.action(*a)) {
                    return Ev::None;
                }
                if let Some(act) = a.checked_sub(A_ROWS).and_then(|n| self.row_acts.get(n as usize)).cloned() {
                    self.kbd = false;
                    return self.do_act(act);
                }
                return Ev::None;
            }
            UiEvent::Key(k) => {
                if let Some(ev) = self.row_key(*k) {
                    return ev;
                }
                self.scroll.event(ev);
                return Ev::None;
            }
            UiEvent::Pointer(p) => {
                // F-SDK-4300: remember where the pointer is (a wheel has no place of its own)
                self.last_pointer = Some((p.x, p.y));
                let q = Pointer { x: p.x - self.area.x, y: p.y - self.area.y + self.scroll.offset(), ..*p };
                // a slider: a press on its track and the moves after it are the slider's; the page does not scroll with that finger
                let was = self.drag.active();
                if let Some((act, f)) = self.drag.pointer(&q, &self.tracks) {
                    if let Some(RowAct::Track(key)) = act.checked_sub(A_ROWS).and_then(|n| self.row_acts.get(n as usize)).cloned() {
                        if let Some(sp) = self.sections.iter().flat_map(|s| s.specs.iter()).find(|sp| sp.key == key).cloned() {
                            if let (Kind::Slider { min, max, step, .. }, true) = (&sp.kind, sp.enabled) {
                                let v = fraction_to_value(f, *min as f64, *max as f64, *step as f64) as i64;
                                return if v != sp.value { self.apply(&key, v) } else { Ev::None };
                            }
                        }
                    }
                    return Ev::None;
                }
                if was {
                    return Ev::None;
                }
                // a press on the inner list's bar, or the drag of its thumb, is the list's
                if self.inner.as_mut().is_some_and(|i| i.scroll.pointer(&q)) {
                    return Ev::None;
                }
                self.scroll.event(ev);
                return Ev::None;
            }
            // F-SDK-4300, the nested-scroll rule: over the inner list the wheel is the list's, and what the list cannot use (it is at
            // that end) goes on to the page
            UiEvent::Wheel(n) => {
                let over = self.last_pointer.is_some_and(|(x, y)| self.over_inner(x, y));
                if !(over && self.inner.as_mut().is_some_and(|i| i.scroll.wheel(*n))) {
                    self.scroll.event(ev);
                }
            }
            UiEvent::Gesture(_) if self.drag.active() => {}
            UiEvent::Gesture(g) => match *g {
                // a drag that starts on the list moves the list until it ends
                Gesture::DragStart { x, y } if self.over_inner(x, y) => {
                    let (cx, cy) = self.to_content(x, y);
                    self.inner_drag = self.inner.as_mut().is_some_and(|i| i.scroll.gesture(&Gesture::DragStart { x: cx, y: cy }));
                    if !self.inner_drag {
                        self.scroll.event(ev);
                    }
                }
                Gesture::Drag { .. } | Gesture::DragEnd { .. } if self.inner_drag => {
                    if let Some(i) = self.inner.as_mut() {
                        i.scroll.gesture(g);
                    }
                    if matches!(g, Gesture::DragEnd { .. }) {
                        self.inner_drag = false;
                    }
                }
                _ => {
                    self.scroll.event(ev);
                }
            },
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
        let Kit { sections, row_acts, open, cur_row, kbd, tracks, scroll, btns, lead, tail, status, dropped, inner, .. } = self;
        row_acts.clear();
        tracks.clear();
        let ci = CInk { th, m: &m };
        let mut flat_at = 0usize;
        scroll.draw(c, th, &m, area, &mut |c, view| {
            let gap = m.gap(Space::Md);
            let mut y = 0.0;
            if *dropped > 0 {
                y += lines(c, th, &m, y, view.w, &format!("{dropped} rows not shown"), Tone::Err) + gap;
            }
            if let Some((t, ok)) = status.as_ref() {
                y += lines(c, th, &m, y, view.w, t, if *ok { Tone::Ok } else { Tone::Err }) + gap;
            }
            y += head(c, cx, Rect::new(0.0, y, view.w, view.h));
            for (t, tone) in lead.iter() {
                y += lines(c, th, &m, y, view.w, t, *tone);
            }
            y += gap;
            for (i, s) in sections.iter().enumerate() {
                let mut rs: Vec<Row> = Vec::new();
                let mut focus = None;
                for sp in s.specs.iter() {
                    if *kbd && flat_at == *cur_row {
                        focus = Some(rs.len());
                    }
                    flat_at += 1;
                    let sub = sp.subtitle();
                    let act = |a: RowAct, acts: &mut Vec<RowAct>| -> u32 {
                        if sp.enabled {
                            acts.push(a);
                            A_ROWS + acts.len() as u32 - 1
                        } else {
                            0
                        }
                    };
                    match &sp.kind {
                        Kind::Switch => {
                            let id = act(RowAct::Flip(sp.key.clone()), row_acts);
                            rs.push(Row::new(&sp.label, &sub, Control::Switch(sp.value != 0), id));
                        }
                        Kind::Choice(o) => {
                            let now = o.get(sp.value.max(0) as usize).cloned().unwrap_or_default();
                            let id = act(RowAct::Open(sp.key.clone()), row_acts);
                            rs.push(Row::new(&sp.label, &sub, Control::Choice(now), id));
                            if open.as_deref() == Some(sp.key.as_str()) && sp.enabled {
                                for (n, opt) in o.iter().enumerate() {
                                    let id = act(RowAct::Pick(sp.key.clone(), n), row_acts);
                                    rs.push(Row::new(&format!("{}: {opt}", sp.label), "", Control::Value(if n as i64 == sp.value { "\u{2713}".into() } else { String::new() }), id));
                                }
                            }
                        }
                        Kind::Slider { min, max, unit, .. } => {
                            let less = act(RowAct::Step(sp.key.clone(), -1), row_acts);
                            let more = act(RowAct::Step(sp.key.clone(), 1), row_acts);
                            let track = act(RowAct::Track(sp.key.clone()), row_acts);
                            let text = if unit.is_empty() { sp.value.to_string() } else { format!("{} {unit}", sp.value) };
                            rs.push(Row::new(&sp.label, &sub, Control::Slider(Slider { text, fraction: value_to_fraction(sp.value as f64, *min as f64, *max as f64), less, more, track }), 0));
                        }
                    }
                    if !sp.enabled {
                        if let Some(r) = rs.last_mut() {
                            r.tone = CTone::Muted;
                        }
                    }
                }
                // a section with the one row of the same name says it once
                let head = if s.specs.len() == 1 && s.specs[0].label == s.title { "" } else { s.title.as_str() };
                y = rows::draw_tracks(ci, c, 0.0, y, view.w, &Group::new(head, rs).with_focus(focus), tracks);
                // F-SDK-4300: the inner list after its section: its title, then a window of `window_rows` rows with its own scroll area
                if let Some(il) = inner.as_mut().filter(|il| il.after == i) {
                    y += lines(c, th, &m, y, view.w, &il.title, Tone::Neutral);
                    let row_h = m.min_target();
                    let win = Rect::new(0.0, y, view.w, row_h * il.window_rows as f32);
                    il.rect = win;
                    c.rrect(win, 0.0, th.well);
                    let size = m.size(TypeRole::Body);
                    let InnerList { scroll: isc, rows, .. } = il;
                    isc.draw(c, th, &m, win, &mut |c, v| {
                        for (n, name) in rows.iter().enumerate() {
                            let ry = n as f32 * row_h;
                            // only the rows in the window are drawn and named (one cut at an edge still is)
                            if ry + row_h <= v.top || ry >= v.top + v.h {
                                continue;
                            }
                            c.text(m.gap(Space::Md), ry + (row_h - size) / 2.0, size, th.muted, name, TextStyle::Regular);
                            c.hit(Rect::new(0.0, ry, v.w, row_h), Hit::new(0, name.as_str(), Role::Text));
                        }
                        rows.len() as f32 * row_h
                    });
                    y += win.h + gap;
                }
            }
            if !btns.is_empty() {
                // the buttons under the rows are rows of one more group (a chevron each), never a wall of loose buttons
                let rs: Vec<Row> = btns.iter().enumerate().map(|(i, b)| Row::new(&b.label, "", Control::Chevron, if b.enabled { A_BUTTONS + i as u32 } else { 0 })).collect();
                y = rows::draw(ci, c, 0.0, y, view.w, &Group::new("Actions", rs));
            }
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

/// A row of buttons that wraps; returns the height used. A button that cannot be pressed is drawn dimmed and has no hit region.
pub fn buttons(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, btns: &[Btn]) -> f32 {
    if btns.is_empty() {
        return 0.0;
    }
    let size = m.size(TypeRole::Label);
    let (g, h) = (m.gap(Space::Sm), m.min_target());
    let (mut x, mut line) = (0.0f32, 0usize);
    for (i, b) in btns.iter().enumerate() {
        let bw = (c.measure(size, &b.label, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs)).min(w);
        if x > 0.0 && x + bw > w {
            x = 0.0;
            line += 1;
        }
        let r = Rect::new(x, y + line as f32 * (h + g), bw, h);
        if b.enabled {
            widgets::button(c, th, m, r, &b.label, A_BUTTONS + i as u32, b.primary);
        } else {
            c.rrect(r, m.radius(iyakki_ui_sdk::tokens::Radius::Md), th.card);
            let t = fit(c, size, &b.label, TextStyle::Bold, (r.w - 2.0 * g).max(0.0));
            c.text(r.x + g, r.y + ((r.h - size) / 2.0).max(0.0), size, th.muted, &t, TextStyle::Bold);
            c.hit(r, Hit::new(0, b.label.clone(), Role::Button).with_state(Hit::DISABLED));
        }
        x += bw + g;
    }
    (line + 1) as f32 * (h + g) - g
}
