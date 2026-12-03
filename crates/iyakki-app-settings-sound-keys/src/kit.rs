//! The page kit of a Settings panel (plan 2.2): sections of `FormRows` (a choice, a switch or a slider per row), a row of buttons, lines of words and
//! a status line, in one `ScrollArea`. Every panel of the area builds its page from this and never draws a colour or a number of its own. The same
//! file stands in each Settings area crate (an area depends on the SDK only, so a shared copy has no other place to live until the host owns one).

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards::{section_title, tone_color, Tone};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Gesture, Pointer, UiEvent, UiKey};
use iyakki_ui_sdk::formrows::{FormRow, FormRows, Value};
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

    fn row(&self) -> FormRow {
        let r = match &self.kind {
            Kind::Choice(o) => {
                let o: Vec<&str> = o.iter().map(String::as_str).collect();
                FormRow::radio(&self.key, &self.label, &o, self.value.max(0) as usize)
            }
            Kind::Switch => FormRow::switch(&self.key, &self.label, self.value != 0),
            Kind::Slider { min, max, step, unit } => FormRow::slider(&self.key, &self.label, *min as f64, *max as f64, *step as f64, self.value as f64).with_unit(unit),
        };
        let r = r.with_help(&self.help);
        if self.enabled {
            r
        } else {
            r.disabled()
        }
    }

    fn same_shape(&self, row: &FormRow) -> bool {
        let fresh = self.row();
        fresh.id == row.id && fresh.label == row.label && fresh.help == row.help && fresh.enabled == row.enabled && std::mem::discriminant(&fresh.control) == std::mem::discriminant(&row.control) && match (&fresh.control, &row.control) {
            (iyakki_ui_sdk::formrows::Control::Radio { options: a, .. }, iyakki_ui_sdk::formrows::Control::Radio { options: b, .. }) => a == b,
            _ => true,
        }
    }

    fn put(&self) -> Value {
        match self.kind {
            Kind::Choice(_) => Value::Index(self.value.max(0) as usize),
            Kind::Switch => Value::Bool(self.value != 0),
            Kind::Slider { .. } => Value::Number(self.value as f64),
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
    forms: Vec<FormRows>,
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
    /// The section the keyboard is in.
    cur: usize,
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
        Kit { sections: Vec::new(), forms: Vec::new(), scroll: ScrollArea::new(A_SCROLL), btns: Vec::new(), lead: Vec::new(), tail: Vec::new(), status: None, dropped: 0, area: Rect::default(), cur: 0, inner: None, last_pointer: None, inner_drag: false }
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

    /// Put the sections in. When the rows are the same ones (only values changed) the controls are updated in place, so a slider that is being dragged keeps its grip.
    pub fn set(&mut self, sections: Vec<Section>) {
        // lay the blocks of numbers one after the other, each as big as its rows need; what would run into the buttons' numbers is counted, said and logged
        let mut sections = sections;
        let mut at = A_FORMS;
        let mut dropped = 0;
        for s in sections.iter_mut() {
            let mut rows: Vec<FormRow> = s.specs.iter().map(Spec::row).collect();
            let room = (A_BUTTONS - at.min(A_BUTTONS)) / 16;
            if FormRows::span_of(&rows) > A_BUTTONS - at.min(A_BUTTONS) {
                // keep as many rows as get a number (a radio group may widen the stride, so count down until the block fits)
                let mut keep = (room as usize).min(rows.len());
                while keep > 0 && FormRows::span_of(&rows[..keep]) > A_BUTTONS - at.min(A_BUTTONS) {
                    keep -= 1;
                }
                dropped += rows.len() - keep;
                s.specs.truncate(keep);
                rows.truncate(keep);
            }
            at += FormRows::span_of(&rows);
        }
        if dropped != self.dropped && dropped > 0 {
            eprintln!("settings page: {dropped} rows have no action number and are not shown");
        }
        self.dropped = dropped;
        while self.forms.len() < sections.len() {
            self.forms.push(FormRows::new(A_FORMS));
        }
        let mut at = A_FORMS;
        for (i, s) in sections.iter().enumerate() {
            self.forms[i].set_base(at);
            at += FormRows::span_of(&s.specs.iter().map(Spec::row).collect::<Vec<_>>());
        }
        for (i, s) in sections.iter().enumerate() {
            let rows = self.forms[i].rows();
            let same = rows.len() == s.specs.len() && s.specs.iter().zip(rows).all(|(sp, r)| sp.same_shape(r));
            if same {
                for sp in &s.specs {
                    self.forms[i].set_value(&sp.key, sp.put());
                }
            } else {
                self.forms[i].set_rows(s.specs.iter().map(Spec::row).collect());
            }
        }
        for f in self.forms.iter_mut().skip(sections.len()) {
            f.set_rows(Vec::new());
            f.set_base(u32::MAX / 2); // owns nothing a page uses
        }
        self.sections = sections;
    }

    fn changes(&mut self) -> Ev {
        for (i, f) in self.forms.iter_mut().enumerate() {
            let mut ch = f.take_changes();
            if !ch.is_empty() {
                let (id, v) = ch.remove(0);
                let n = match v {
                    Value::Bool(b) => i64::from(b),
                    Value::Index(n) => n as i64,
                    Value::Number(n) => n.round() as i64,
                };
                if let Some(sp) = self.sections.get_mut(i).and_then(|s| s.specs.iter_mut().find(|sp| sp.key == id)) {
                    sp.value = n;
                }
                return Ev::Change(id, n);
            }
        }
        Ev::None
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
                for (i, f) in self.forms.iter_mut().enumerate() {
                    if f.owns(*a) {
                        f.action(*a);
                        self.cur = i;
                        break;
                    }
                }
                return self.changes();
            }
            UiEvent::Key(k) => {
                let n = self.sections.len();
                self.cur = self.cur.min(n.saturating_sub(1));
                let mut used = false;
                if n > 0 {
                    used = self.forms[self.cur].key(*k);
                    if !used && matches!(k, UiKey::Down | UiKey::Tab) && self.cur + 1 < n {
                        self.cur += 1;
                        used = true;
                    } else if !used && *k == UiKey::Up && self.cur > 0 {
                        self.cur -= 1;
                        used = true;
                    }
                }
                if !used {
                    self.scroll.event(ev);
                }
                return self.changes();
            }
            UiEvent::Pointer(p) => {
                // F-SDK-4300: remember where the pointer is (a wheel has no place of its own)
                self.last_pointer = Some((p.x, p.y));
                let q = Pointer { x: p.x - self.area.x, y: p.y - self.area.y + self.scroll.offset(), ..*p };
                // a press on the inner list's bar, or the drag of its thumb, is the list's
                if self.inner.as_mut().is_some_and(|i| i.scroll.pointer(&q)) {
                    return Ev::None;
                }
                let mut used = false;
                for f in self.forms.iter_mut() {
                    used |= f.pointer(&q);
                }
                if !used {
                    self.scroll.event(ev);
                }
                return self.changes();
            }
            // F-SDK-4300, the nested-scroll rule: over the inner list the wheel is the list's, and what the list cannot use (it is at
            // that end) goes on to the page
            UiEvent::Wheel(n) => {
                let over = self.last_pointer.is_some_and(|(x, y)| self.over_inner(x, y));
                if !(over && self.inner.as_mut().is_some_and(|i| i.scroll.wheel(*n))) {
                    self.scroll.event(ev);
                }
            }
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
        let Kit { sections, forms, scroll, btns, lead, tail, status, dropped, inner, .. } = self;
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
                if !s.title.is_empty() {
                    y += section_head(c, th, &m, Rect::new(0.0, y, view.w, 0.0), &s.title);
                }
                y += forms[i].draw(c, th, &m, Rect::new(0.0, y, view.w, 100000.0)) + gap;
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
            y += buttons(c, th, &m, y, view.w, btns) + gap;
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
