//! `FormRows`: the rows of a settings page as one component (F-SDK-360). Each row has a label, an optional help line and error line and one
//! control: a switch, a check box, a radio group, a slider or a number stepper. Wide panes put two rows side by side; a narrow pane or
//! large text puts them one under the other and wraps every line (nothing is cut short with an ellipsis).
//!
//! The app keeps a `FormRows`, gives it a base action number and a rectangle, and does what it does for a `ListView`:
//! ```text
//! event(Action): if rows.owns(a) { rows.action(a) }     event(Key): if rows.key(k) { return }     event(Pointer): rows.pointer(&p)
//! view:          let used = rows.draw(c, th, &metrics, rect)      what changed: for (id, v) in rows.take_changes() { .. }
//! ```
//! Keys: Down and Tab (Up and Shift+Tab: `key_mod(k, true)`) move between rows and are left to the app at the ends; Left and Right change
//! the row under the keyboard (a radio group moves to the previous or next option, a slider and a stepper take one step, a switch or check
//! box goes off or on); Enter or Space flips a switch or check box. A tap on a control is the action `base + row * 16 + part`.
//!
//! A control is the whole line for a switch or check box (so a finger finds it), a button for each radio option, and two buttons and a track
//! for a slider (`pointer` also drags the track). A slider's value is snapped to its step. When more rows are given than fit, the rows from
//! the first that lets the focused row show are drawn: put the rows in a scroll area when a page is longer than its pane.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::event::{Phase, Pointer, UiKey};
use crate::geom::{Color, Rect};
use crate::size::{Metrics, SizeClass, TypeRole};
use crate::skin::ControlStyle;
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// How many rows fit a block of [`ACTIONS`] numbers (what an app that gives one component a fixed block sets aside). It is not a limit: a component shows every row it is given
/// and owns [`FormRows::span`] numbers, more when it has more rows. The most options of one radio group is [`MAX_OPTIONS`].
pub const MAX_ROWS: usize = 24;
pub const MAX_OPTIONS: usize = 200;
/// Action numbers per row (at least): the main control, decrease, increase, then one per radio option. A group with many options widens the
/// stride of every row ([`FormRows::stride`]) so no option loses its number.
const STRIDE: u32 = 16;
const P_MAIN: u32 = 0;
const P_DEC: u32 = 1;
const P_INC: u32 = 2;
const P_OPT0: u32 = 3;
/// How many action numbers the component uses from the base the app gave it.
pub const ACTIONS: u32 = MAX_ROWS as u32 * STRIDE;

/// The height of a switch in text sizes, a check box's side, the width of a stepper's number, the narrowest label that stays beside its
/// control, the narrowest column of two.
const SWITCH_K: f32 = 1.4;
const CHECK_K: f32 = 1.2;
const EM_NUMBER: f32 = 3.5;
const EM_LABEL_MIN: f32 = 6.0;
const EM_COLUMN: f32 = 20.0;
const TEN: f64 = 10.0;

/// What a row's control is, with its current state.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Switch(bool),
    Check(bool),
    Radio { options: Vec<String>, selected: usize },
    Slider { min: f64, max: f64, step: f64, value: f64, unit: String },
    Stepper { min: i64, max: i64, step: i64, value: i64, unit: String },
}

/// A value a control holds or changed to.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    /// The option a radio group now has.
    Index(usize),
    /// A slider's or a stepper's number.
    Number(f64),
}

/// One row: an id the app chooses (unique), the words, and the control.
#[derive(Clone, Debug, PartialEq)]
pub struct FormRow {
    pub id: String,
    pub label: String,
    /// A dimmed line under the label that says what the setting does.
    pub help: String,
    /// A line in the error colour under the help (what is wrong with the value); `None` when all is well.
    pub error: Option<String>,
    pub control: Control,
    /// A disabled row is drawn dimmed, says so to a screen reader and takes no input.
    pub enabled: bool,
}

impl FormRow {
    fn make(id: &str, label: &str, control: Control) -> FormRow {
        FormRow { id: id.into(), label: label.into(), help: String::new(), error: None, control, enabled: true }
    }

    pub fn switch(id: &str, label: &str, on: bool) -> FormRow {
        FormRow::make(id, label, Control::Switch(on))
    }

    pub fn check(id: &str, label: &str, on: bool) -> FormRow {
        FormRow::make(id, label, Control::Check(on))
    }

    /// A radio group; `selected` is clamped to the options. At most [`MAX_OPTIONS`] options are kept.
    pub fn radio(id: &str, label: &str, options: &[&str], selected: usize) -> FormRow {
        let options: Vec<String> = options.iter().take(MAX_OPTIONS).map(|s| s.to_string()).collect();
        let selected = selected.min(options.len().saturating_sub(1));
        FormRow::make(id, label, Control::Radio { options, selected })
    }

    pub fn slider(id: &str, label: &str, min: f64, max: f64, step: f64, value: f64) -> FormRow {
        let (min, max) = if min <= max { (min, max) } else { (max, min) };
        FormRow::make(id, label, Control::Slider { min, max, step, value: snap(value, min, max, step), unit: String::new() })
    }

    pub fn stepper(id: &str, label: &str, min: i64, max: i64, step: i64, value: i64) -> FormRow {
        let (min, max) = if min <= max { (min, max) } else { (max, min) };
        let step = step.max(1);
        FormRow::make(id, label, Control::Stepper { min, max, step, value: value.clamp(min, max), unit: String::new() })
    }

    pub fn with_help(mut self, help: &str) -> FormRow {
        self.help = help.into();
        self
    }

    pub fn with_error(mut self, error: &str) -> FormRow {
        self.error = Some(error.into());
        self
    }

    /// The unit written after a slider's or stepper's number ("%", "min").
    pub fn with_unit(mut self, unit: &str) -> FormRow {
        if let Control::Slider { unit: u, .. } | Control::Stepper { unit: u, .. } = &mut self.control {
            *u = unit.into();
        }
        self
    }

    pub fn disabled(mut self) -> FormRow {
        self.enabled = false;
        self
    }

    /// What the control holds now.
    pub fn value(&self) -> Value {
        match &self.control {
            Control::Switch(b) | Control::Check(b) => Value::Bool(*b),
            Control::Radio { selected, .. } => Value::Index(*selected),
            Control::Slider { value, .. } => Value::Number(*value),
            Control::Stepper { value, .. } => Value::Number(*value as f64),
        }
    }

    /// The number as text ("40 %"), or the empty string for a control without one.
    fn number_text(&self) -> String {
        match &self.control {
            Control::Slider { step, value, unit, .. } => with_unit(&fmt_num(*value, *step), unit),
            Control::Stepper { value, unit, .. } => with_unit(&value.to_string(), unit),
            _ => String::new(),
        }
    }
}

fn with_unit(n: &str, unit: &str) -> String {
    if unit.is_empty() {
        n.to_string()
    } else {
        format!("{n} {unit}")
    }
}

fn decimals(step: f64) -> usize {
    let (mut d, mut s) = (0usize, step.abs());
    while d < 3 && (s - s.round()).abs() > 1e-9 {
        s *= TEN;
        d += 1;
    }
    d
}

/// A number written with as many decimals as its step has.
fn fmt_num(v: f64, step: f64) -> String {
    format!("{:.*}", decimals(step), v)
}

/// `v` limited to `min..=max` and moved to the nearest step from `min`.
fn snap(v: f64, min: f64, max: f64, step: f64) -> f64 {
    let v = if v.is_finite() { v.clamp(min, max) } else { min };
    if step > 0.0 {
        (min + ((v - min) / step).round() * step).clamp(min, max)
    } else {
        v
    }
}

/// The rows of a page and what the person is doing to them.
#[derive(Clone, Debug)]
pub struct FormRows {
    base: u32,
    rows: Vec<FormRow>,
    focus: usize,
    show_focus: bool,
    changed: Vec<(String, Value)>,
    /// The slider tracks of the last drawing (row number, rectangle), for `pointer`.
    tracks: Vec<(usize, Rect)>,
    dragging: Option<usize>,
    /// Action numbers per row: [`STRIDE`], or more when a radio group has more options than fit.
    stride: u32,
}

impl FormRows {
    pub fn new(action_base: u32) -> FormRows {
        FormRows { base: action_base, rows: Vec::new(), focus: 0, show_focus: false, changed: Vec::new(), tracks: Vec::new(), dragging: None, stride: STRIDE }
    }

    /// Is this action number one of ours?
    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + self.span()
    }

    /// How many action numbers a component with these rows owns from its base: a stride per row (more when a radio group is wide), none for no rows. A page that
    /// puts several components one after the other (`Kit`) places each base this far after the one before, so none takes the next one's numbers.
    pub fn span_of(rows: &[FormRow]) -> u32 {
        let most = rows.iter().map(|r| if let Control::Radio { options, .. } = &r.control { options.len() as u32 } else { 0 }).max().unwrap_or(0);
        rows.len() as u32 * STRIDE.max(P_OPT0 + most)
    }

    /// The numbers this component owns now (see [`FormRows::span_of`]).
    pub fn span(&self) -> u32 {
        self.rows.len() as u32 * self.stride
    }

    /// Move the component to another base (a page that lays several out one after the other does this when a section grows).
    pub fn set_base(&mut self, base: u32) {
        self.base = base;
    }

    /// Replace the rows: all of them are kept and shown (the host scrolls). The keyboard stays on the row with the same id, or goes to the first.
    pub fn set_rows(&mut self, rows: Vec<FormRow>) {
        let keep = self.rows.get(self.focus).map(|r| r.id.clone());
        self.rows = rows;
        self.focus = keep.and_then(|id| self.rows.iter().position(|r| r.id == id)).unwrap_or(0);
        self.dragging = None;
        let most = self.rows.iter().map(|r| if let Control::Radio { options, .. } = &r.control { options.len() as u32 } else { 0 }).max().unwrap_or(0);
        self.stride = STRIDE.max(P_OPT0 + most);
    }

    pub fn rows(&self) -> &[FormRow] {
        &self.rows
    }

    pub fn row(&self, id: &str) -> Option<&FormRow> {
        self.rows.iter().find(|r| r.id == id)
    }

    fn row_mut(&mut self, id: &str) -> Option<&mut FormRow> {
        self.rows.iter_mut().find(|r| r.id == id)
    }

    pub fn value(&self, id: &str) -> Option<Value> {
        self.row(id).map(|r| r.value())
    }

    /// Set the error line of a row (`None` clears it).
    pub fn set_error(&mut self, id: &str, error: Option<&str>) {
        if let Some(r) = self.row_mut(id) {
            r.error = error.map(str::to_string);
        }
    }

    pub fn set_enabled(&mut self, id: &str, on: bool) {
        if let Some(r) = self.row_mut(id) {
            r.enabled = on;
        }
    }

    /// Set a control from the app (a setting read back from the machine). This is not a change by the person: nothing is queued.
    pub fn set_value(&mut self, id: &str, v: Value) {
        let Some(r) = self.row_mut(id) else { return };
        match (&mut r.control, v) {
            (Control::Switch(b) | Control::Check(b), Value::Bool(n)) => *b = n,
            (Control::Radio { options, selected }, Value::Index(n)) => *selected = n.min(options.len().saturating_sub(1)),
            (Control::Slider { min, max, step, value, .. }, Value::Number(n)) => *value = snap(n, *min, *max, *step),
            (Control::Stepper { min, max, value, .. }, Value::Number(n)) => *value = (n.round() as i64).clamp(*min, *max),
            _ => {}
        }
    }

    /// The row the keyboard is on.
    pub fn focused(&self) -> Option<&str> {
        self.rows.get(self.focus).map(|r| r.id.as_str())
    }

    /// What the person changed since the last call, in order: (row id, new value).
    pub fn take_changes(&mut self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.changed)
    }

    fn put(&mut self, i: usize, v: Value) {
        let Some(r) = self.rows.get_mut(i) else { return };
        let before = r.value();
        let id = r.id.clone();
        match (&mut r.control, &v) {
            (Control::Switch(b) | Control::Check(b), Value::Bool(n)) => *b = *n,
            (Control::Radio { options, selected }, Value::Index(n)) => *selected = (*n).min(options.len().saturating_sub(1)),
            (Control::Slider { min, max, step, value, .. }, Value::Number(n)) => *value = snap(*n, *min, *max, *step),
            (Control::Stepper { min, max, value, .. }, Value::Number(n)) => *value = (n.round() as i64).clamp(*min, *max),
            _ => return,
        }
        let after = r.value();
        if after != before {
            self.changed.push((id, after));
        }
    }

    /// Move a slider or stepper by `n` steps, a switch to off (`n < 0`) or on, a radio group to the previous or next option.
    fn nudge(&mut self, i: usize, n: i32) {
        let Some(r) = self.rows.get(i) else { return };
        if !r.enabled {
            return;
        }
        let v = match &r.control {
            Control::Switch(_) | Control::Check(_) => Value::Bool(n > 0),
            Control::Radio { selected, .. } => Value::Index((*selected as i64 + i64::from(n)).max(0) as usize),
            Control::Slider { step, value, .. } => Value::Number(*value + f64::from(n) * step),
            Control::Stepper { step, value, .. } => Value::Number((*value + i64::from(n) * step) as f64),
        };
        self.put(i, v);
    }

    fn toggle(&mut self, i: usize) {
        let Some(r) = self.rows.get(i) else { return };
        if r.enabled {
            if let Control::Switch(b) | Control::Check(b) = &r.control {
                let n = !*b;
                self.put(i, Value::Bool(n));
            }
        }
    }

    /// A tap on one of our controls. Returns whether it was ours.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let (i, part) = (((a - self.base) / self.stride) as usize, (a - self.base) % self.stride);
        if i >= self.rows.len() {
            return true;
        }
        self.focus = i;
        self.show_focus = false;
        match (&self.rows[i].control, part) {
            (Control::Switch(_) | Control::Check(_), P_MAIN) => self.toggle(i),
            (Control::Slider { .. } | Control::Stepper { .. }, P_DEC) => self.nudge(i, -1),
            (Control::Slider { .. } | Control::Stepper { .. }, P_INC) => self.nudge(i, 1),
            (Control::Radio { options, .. }, p) if p >= P_OPT0 && ((p - P_OPT0) as usize) < options.len() => {
                if self.rows[i].enabled {
                    self.put(i, Value::Index((p - P_OPT0) as usize));
                }
            }
            _ => {}
        }
        true
    }

    fn step_focus(&mut self, d: i64) -> bool {
        let mut i = self.focus as i64 + d;
        while i >= 0 && (i as usize) < self.rows.len() {
            if self.rows[i as usize].enabled {
                self.focus = i as usize;
                return true;
            }
            i += d;
        }
        false
    }

    /// A key. Returns whether it was used (otherwise the app may use it: Enter to save, Down at the last row to leave the form).
    pub fn key(&mut self, k: UiKey) -> bool {
        self.key_mod(k, false)
    }

    /// A key with Shift (Shift+Tab goes back, like Up).
    pub fn key_mod(&mut self, k: UiKey, shift: bool) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        self.show_focus = true;
        match k {
            UiKey::Tab if shift => self.step_focus(-1),
            UiKey::Tab | UiKey::Down => self.step_focus(1),
            UiKey::Up => self.step_focus(-1),
            UiKey::Left | UiKey::Right => {
                let d = if k == UiKey::Right { 1 } else { -1 };
                let f = self.focus;
                if self.rows[f].enabled {
                    self.nudge(f, d);
                }
                self.rows[f].enabled
            }
            UiKey::Enter | UiKey::Char(' ') => {
                let f = self.focus;
                if self.rows[f].enabled && matches!(self.rows[f].control, Control::Switch(_) | Control::Check(_)) {
                    self.toggle(f);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// A pointer event: dragging along a slider's track sets it. Returns whether the event was used.
    pub fn pointer(&mut self, p: &Pointer) -> bool {
        match p.phase {
            Phase::Down => {
                let hit = self.tracks.iter().find(|(_, r)| r.contains(p.x, p.y)).copied();
                let Some((i, r)) = hit else { return false };
                if !self.rows[i].enabled {
                    return false;
                }
                self.dragging = Some(i);
                self.focus = i;
                self.show_focus = false;
                self.set_from_x(i, r, p.x);
                true
            }
            Phase::Move => match self.dragging {
                Some(i) => {
                    if let Some((_, r)) = self.tracks.iter().find(|(n, _)| *n == i).copied() {
                        self.set_from_x(i, r, p.x);
                    }
                    true
                }
                None => false,
            },
            Phase::Up | Phase::Cancel => self.dragging.take().is_some(),
        }
    }

    fn set_from_x(&mut self, i: usize, track: Rect, x: f32) {
        let Control::Slider { min, max, .. } = &self.rows[i].control else { return };
        let (min, max) = (*min, *max);
        let f = f64::from(((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0));
        self.put(i, Value::Number(min + f * (max - min)));
    }

    /// Draw the rows in `area`; returns the height used. Rows that do not fit are not drawn (see the module text).
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) -> f32 {
        self.tracks.clear();
        if self.rows.is_empty() {
            return 0.0;
        }
        let gap = m.gap(Space::Sm);
        let cols = if m.class != SizeClass::Compact { ((area.w / m.em(EM_COLUMN)).floor() as usize).clamp(1, 2) } else { 1 };
        let cell_w = ((area.w - gap * (cols - 1) as f32) / cols as f32).max(0.0);
        // heights, then the lines of one or two rows
        let heights: Vec<f32> = (0..self.rows.len()).map(|i| parts(c, m, &self.rows[i], cell_w).h).collect();
        let lines: Vec<(usize, usize)> = (0..self.rows.len()).step_by(cols).map(|s| (s, (s + cols).min(self.rows.len()))).collect();
        let line_h: Vec<f32> = lines.iter().map(|&(s, e)| heights[s..e].iter().copied().fold(0.0, f32::max)).collect();
        let focus_line = self.focus / cols;
        let mut first = 0;
        let need = |first: usize| line_h[first..=focus_line].iter().sum::<f32>() + gap * (focus_line - first) as f32;
        while first < focus_line && need(first) > area.h {
            first += 1;
        }
        let mut y = area.y;
        for (li, &(s, e)) in lines.iter().enumerate().skip(first) {
            if y + line_h[li] > area.bottom() + 0.5 {
                break;
            }
            for (k, i) in (s..e).enumerate() {
                let cell = Rect::new(area.x + k as f32 * (cell_w + gap), y, cell_w, line_h[li]);
                self.draw_row(c, th, m, i, cell);
            }
            y += line_h[li] + gap;
        }
        (y - gap - area.y).max(0.0)
    }

    fn draw_row(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, i: usize, cell: Rect) {
        let row = self.rows[i].clone();
        let p = parts(c, m, &row, cell.w);
        let (sl, ss) = (m.size(TypeRole::Label), m.size(TypeRole::Small));
        let (pad_x, pad_y, t) = (m.gap(Space::Md), m.gap(Space::Sm), m.control_h());
        let a = |part: u32| self.base + i as u32 * self.stride + part;
        let rad = widgets::surface(c, th, m, cell, th.card, Radius::Sm, false);
        // the pointer over any part of the row lifts the whole row with the skin's state layer (no veil in a skin with none)
        if let Some(h) = m.pointer.hover.filter(|h| *h >= a(0) && *h < a(0) + self.stride) {
            widgets::state_layer(c, th, m, cell, rad, h, th.text, false);
        }
        if self.show_focus && i == self.focus {
            c.outline(cell, rad, m.tokens.focus_width(), th.accent);
        }
        let ink = if row.enabled { th.text } else { th.dim };
        let ink2 = if row.enabled { th.muted } else { th.dim };
        let state = if row.enabled { 0 } else { Hit::DISABLED };
        let said = row.error.clone().unwrap_or_else(|| row.help.clone());
        // the words
        let top = if p.inline { cell.y + ((cell.h - p.head_h) / 2.0).max(0.0) } else { cell.y + pad_y };
        let x = cell.x + pad_x;
        let mut y = top;
        for l in &p.label {
            c.text(x, y, sl, ink, l, TextStyle::Bold);
            y += m.leading(sl);
        }
        if p.num_below {
            c.text(x, y, sl, ink, &row.number_text(), TextStyle::Bold);
            y += m.leading(sl);
        }
        for l in &p.help {
            c.text(x, y, ss, ink2, l, TextStyle::Regular);
            y += m.leading(ss);
        }
        for l in &p.error {
            c.text(x, y, ss, th.err, l, TextStyle::Regular);
            y += m.leading(ss);
        }
        // the control
        let (ctrl_x, ctrl_y) = if p.inline { (cell.right() - pad_x - p.ctrl_w, cell.y + (cell.h - p.ctrl_h) / 2.0) } else { (x, cell.y + pad_y + p.head_h + m.gap(Space::Xs)) };
        match &row.control {
            Control::Switch(on) => {
                let tr = Rect::new(ctrl_x, ctrl_y, p.ctrl_w, p.ctrl_h);
                let on = *on;
                if m.skin.controls == ControlStyle::Material {
                    material_switch(c, th, m, tr, on, row.enabled, a(P_MAIN));
                } else {
                    c.rrect(tr, p.ctrl_h / 2.0, if !row.enabled { th.border } else if on { th.accent } else { th.well });
                    c.outline(tr, p.ctrl_h / 2.0, m.line(Line::Normal), th.border);
                    let d = (p.ctrl_h - 2.0 * m.gap(Space::Xs)).max(0.0);
                    let kx = if on { tr.right() - d - m.gap(Space::Xs) } else { tr.x + m.gap(Space::Xs) };
                    c.rrect(Rect::new(kx, tr.y + m.gap(Space::Xs), d, d), d / 2.0, if on { iyakki_uikit::skins::label_on(th, th.accent) } else { ink2 });
                }
                c.hit(cell, Hit::new(a(P_MAIN), row.label.clone(), Role::Switch).with_state(state | if on { Hit::CHECKED } else { 0 }).with_value(said));
            }
            Control::Check(on) => {
                let b = Rect::new(ctrl_x, ctrl_y, p.ctrl_w, p.ctrl_h);
                let on = *on;
                let r = m.tokens.radius_for(Radius::Sm, b.h);
                if on && row.enabled {
                    c.rrect(b, r, th.accent);
                    let ink = iyakki_uikit::skins::label_on(th, th.accent);
                    let w = m.line(Line::Thick);
                    c.line(b.x + b.w * 0.22, b.y + b.h * 0.52, b.x + b.w * 0.42, b.y + b.h * 0.72, w, ink);
                    c.line(b.x + b.w * 0.42, b.y + b.h * 0.72, b.x + b.w * 0.78, b.y + b.h * 0.3, w, ink);
                } else {
                    c.outline(b, r, m.line(Line::Normal), if row.enabled { th.border } else { th.dim });
                }
                c.hit(cell, Hit::new(a(P_MAIN), row.label.clone(), Role::Button).with_state(state | if on { Hit::CHECKED } else { 0 }).with_value(said));
            }
            Control::Radio { options, selected } => {
                let (ox, ow) = (x, (cell.w - 2.0 * pad_x).max(0.0));
                for (k, opt) in options.iter().enumerate() {
                    let r = Rect::new(ox, ctrl_y + k as f32 * (p.opt_h + m.gap(Space::Xxs)), ow, p.opt_h);
                    let on = k == *selected;
                    let material = m.skin.controls == ControlStyle::Material;
                    let rr = widgets::surface(c, th, m, r, if on && !material { th.card_sel } else { th.card }, Radius::Sm, false);
                    let d = sl;
                    let dot = Rect::new(r.x + m.gap(Space::Sm), r.y + (r.h - d) / 2.0, d, d);
                    c.outline(dot, d / 2.0, m.line(Line::Normal), if on && row.enabled { th.accent } else { ink2 });
                    if on {
                        c.rrect(dot.inset(d * 0.28), d / 2.0, if row.enabled { th.accent } else { th.dim });
                    }
                    let tx = dot.right() + m.gap(Space::Md);
                    let txt = fit(c, sl, opt, TextStyle::Regular, (r.right() - tx - m.gap(Space::Sm)).max(0.0));
                    c.text(tx, r.y + ((r.h - sl) / 2.0).max(0.0), sl, ink, &txt, TextStyle::Regular);
                    if on && !material {
                        c.outline(r, rr, m.line(Line::Normal), th.border);
                    }
                    c.hit(r, Hit::new(a(P_OPT0 + k as u32), format!("{}: {}", row.label, opt), Role::Button).with_state(state | if on { Hit::SELECTED | Hit::CHECKED } else { 0 }));
                }
            }
            Control::Slider { min, max, value, .. } => {
                let nt = row.number_text();
                if !p.num_below {
                    let w = c.measure(sl, &nt, TextStyle::Bold);
                    c.text(cell.right() - pad_x - w, top, sl, ink, &nt, TextStyle::Bold);
                }
                let (bw, y0) = (t, ctrl_y);
                let dec = Rect::new(x, y0, bw, t);
                let inc = Rect::new(cell.right() - pad_x - bw, y0, bw, t);
                mini_button(c, th, m, dec, false, &format!("Decrease {}", row.label), a(P_DEC), row.enabled, &nt);
                mini_button(c, th, m, inc, true, &format!("Increase {}", row.label), a(P_INC), row.enabled, &nt);
                let tr = Rect::new(dec.right() + m.gap(Space::Sm), y0, (inc.x - dec.right() - 2.0 * m.gap(Space::Sm)).max(0.0), t);
                let (th_h, d) = (m.gap(Space::Xs), sl);
                let material = m.skin.controls == ControlStyle::Material;
                // the Material slider has a thicker track, a tonal inactive part and a handle with a halo under the pointer
                let th_h = if material { m.gap(Space::Sm) } else { th_h };
                let rail = Rect::new(tr.x, tr.y + (tr.h - th_h) / 2.0, tr.w, th_h);
                c.rrect(rail, th_h / 2.0, if material { crate::effects::blend(th.accent, th.card, 0.76) } else { th.well });
                let f = if max > min { ((*value - *min) / (*max - *min)) as f32 } else { 0.0 };
                let fx = (tr.x + f * (tr.w - d).max(0.0)).min(tr.right() - d);
                let tone = if row.enabled { th.accent } else { th.dim };
                c.rrect(Rect::new(rail.x, rail.y, (fx - rail.x + d / 2.0).max(0.0), th_h), th_h / 2.0, tone);
                let knob = Rect::new(fx, tr.y + (tr.h - d) / 2.0, d, d);
                if material && row.enabled {
                    let halo = knob.inset(-d * 0.5);
                    widgets::state_layer(c, th, m, halo, halo.h / 2.0, a(P_MAIN), th.accent, false);
                }
                c.rrect(knob, d / 2.0, tone);
                self.tracks.push((i, tr));
                c.hit(tr, Hit::new(a(P_MAIN), format!("{} slider", row.label), Role::Button).with_state(state).with_value(nt));
            }
            Control::Stepper { .. } => {
                let nt = row.number_text();
                let dec = Rect::new(ctrl_x, ctrl_y, t, t);
                let inc = Rect::new(ctrl_x + p.ctrl_w - t, ctrl_y, t, t);
                mini_button(c, th, m, dec, false, &format!("Decrease {}", row.label), a(P_DEC), row.enabled, &nt);
                mini_button(c, th, m, inc, true, &format!("Increase {}", row.label), a(P_INC), row.enabled, &nt);
                let mid = Rect::new(dec.right(), ctrl_y, (inc.x - dec.right()).max(0.0), t);
                let shown = fit(c, sl, &nt, TextStyle::Bold, mid.w);
                let w = c.measure(sl, &shown, TextStyle::Bold);
                c.text(mid.x + ((mid.w - w) / 2.0).max(0.0), mid.y + ((mid.h - sl) / 2.0).max(0.0), sl, ink, &shown, TextStyle::Bold);
            }
        }
    }
}

/// The Material switch (F-SDK-813): a fully round track, outlined and empty when off with a small knob in the muted colour, filled with the accent
/// when on with a larger knob that carries a check mark; a round halo (the state layer) grows round the knob under the pointer.
fn material_switch(c: &mut dyn Canvas, th: &Theme, m: &Metrics, tr: Rect, on: bool, enabled: bool, action: u32) {
    let (h, g) = (tr.h, m.gap(Space::Xs));
    let rad = h / 2.0;
    let (track, knob) = match (enabled, on) {
        (false, _) => (th.well, th.dim),
        (true, true) => (th.accent, iyakki_uikit::skins::label_on(th, th.accent)),
        (true, false) => (th.well, th.muted),
    };
    c.rrect(tr, rad, track);
    if !on || !enabled {
        c.outline(tr, rad, m.line(Line::Thick), if enabled { th.muted } else { th.border });
    }
    let full = (h - 2.0 * g).max(0.0);
    let d = if on { full } else { full * 0.6 };
    let cx = if on { tr.right() - rad } else { tr.x + rad };
    let k = Rect::new(cx - d / 2.0, tr.y + (h - d) / 2.0, d, d);
    if enabled {
        let halo = Rect::new(cx - h * 0.7, tr.y + h / 2.0 - h * 0.7, h * 1.4, h * 1.4);
        widgets::state_layer(c, th, m, halo, halo.h / 2.0, action, if on { th.accent } else { th.text }, false);
    }
    c.rrect(k, d / 2.0, knob);
    if on && enabled && d > 0.0 {
        let w = m.line(Line::Normal);
        let ink = th.accent;
        c.line(k.x + d * 0.27, k.y + d * 0.52, k.x + d * 0.44, k.y + d * 0.69, w, ink);
        c.line(k.x + d * 0.44, k.y + d * 0.69, k.x + d * 0.74, k.y + d * 0.33, w, ink);
    }
}

/// A square button with a minus or a plus drawn as two bars (no glyph of a font), named for the screen reader.
#[allow(clippy::too_many_arguments)]
pub(crate) fn mini_button(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, plus: bool, name: &str, action: u32, enabled: bool, value: &str) {
    let rad = widgets::surface(c, th, m, r, th.button, Radius::Md, false);
    c.outline(r, rad, m.line(Line::Normal), th.border);
    let ink: Color = if enabled { th.text } else { th.dim };
    let (len, w) = (r.w / 2.0, m.line(Line::Thick));
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    c.rect(Rect::new(cx - len / 2.0, cy - w / 2.0, len, w), ink);
    if plus {
        c.rect(Rect::new(cx - w / 2.0, cy - len / 2.0, w, len), ink);
    }
    c.hit(r, Hit::new(action, name, Role::Button).with_state(if enabled { 0 } else { Hit::DISABLED }).with_value(value));
}

/// How one row lays out in a cell of a given width: its wrapped lines and the sizes of the control.
struct Parts {
    label: Vec<String>,
    help: Vec<String>,
    error: Vec<String>,
    /// The control is beside the words (else under them).
    inline: bool,
    ctrl_w: f32,
    ctrl_h: f32,
    head_h: f32,
    h: f32,
    /// A slider's number goes on a line of its own under the label (the label would be squeezed beside it).
    num_below: bool,
    /// The height of one radio option.
    opt_h: f32,
}

fn parts(c: &mut dyn Canvas, m: &Metrics, row: &FormRow, w: f32) -> Parts {
    let (sl, ss, t) = (m.size(TypeRole::Label), m.size(TypeRole::Small), m.control_h());
    let (pad_x, pad_y) = (m.gap(Space::Md), m.gap(Space::Sm));
    let inner = (w - 2.0 * pad_x).max(0.0);
    let n = match &row.control {
        Control::Radio { options, .. } => options.len(),
        _ => 0,
    };
    let opt_h = t.max(sl + 2.0 * m.gap(Space::Sm));
    let num_w = (c.measure(sl, &row.number_text(), TextStyle::Bold) + 2.0 * m.gap(Space::Sm)).max(m.em(EM_NUMBER));
    let (ctrl_w, ctrl_h, mut inline) = match &row.control {
        Control::Switch(_) => (2.0 * sl * SWITCH_K, sl * SWITCH_K, true),
        Control::Check(_) => (sl * CHECK_K, sl * CHECK_K, true),
        Control::Stepper { .. } => (2.0 * t + num_w, t, true),
        Control::Radio { .. } => (inner, n as f32 * opt_h + n.saturating_sub(1) as f32 * m.gap(Space::Xxs), false),
        Control::Slider { .. } => (inner, t, false),
    };
    let side = if matches!(row.control, Control::Slider { .. }) { c.measure(sl, &row.number_text(), TextStyle::Bold) + m.gap(Space::Md) } else { 0.0 };
    let mut text_w = if inline { inner - ctrl_w - m.gap(Space::Md) } else { inner - side };
    let mut num_below = false;
    if inline && text_w < m.em(EM_LABEL_MIN) {
        inline = false;
        text_w = inner;
    }
    if side > 0.0 && text_w < m.em(EM_LABEL_MIN) {
        num_below = true;
        text_w = inner;
    }
    let label = wrap(c, sl, TextStyle::Bold, &row.label, text_w);
    let wide = if inline { text_w } else { inner };
    let help = if row.help.is_empty() { Vec::new() } else { wrap(c, ss, TextStyle::Regular, &row.help, wide) };
    let error = row.error.as_deref().map(|e| wrap(c, ss, TextStyle::Regular, e, wide)).unwrap_or_default();
    let head_h = (label.len() + usize::from(num_below)) as f32 * m.leading(sl) + (help.len() + error.len()) as f32 * m.leading(ss);
    let h = if inline { head_h.max(ctrl_h).max(t) + 2.0 * pad_y } else { head_h + m.gap(Space::Xs) + ctrl_h + 2.0 * pad_y };
    Parts { label, help, error, inline, ctrl_w, ctrl_h, head_h, h, num_below, opt_h }
}
