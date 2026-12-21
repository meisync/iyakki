//! `SelectableText`: pointer selection and copy for text an app lays out and draws itself (F-SDK-1001). A model's answer, a note, a log line a page wrapped:
//! the app keeps its own wrapping and its own drawing; it tells this widget where each line is, and the widget keeps the selection, draws its highlight and
//! says what to copy. Nothing about a frame changes while nothing is selected.
//!
//! ```text
//! frame:   st.begin(origin, &metrics);                     // origin: where the content's top left corner is in pane coordinates (a scroll area:
//!                                                          //         (area.x, area.y - view.top)); clears the lines of the last frame
//!          st.line(c, th, (x, y), size, style, text, soft); // BEFORE the app's own c.text(..): registers the line, draws its highlight under it
//! event:   match st.event(&ev) { SelEvent::Copy(s) => the person's copy slot, SelEvent::Changed | Selected => redraw, SelEvent::None => not mine }
//! ```
//!
//! A mouse drag selects from the character it began on to the one it is over (the scroll area must not take that drag: offer the event to the widget
//! first); on a touch screen a long press selects the word under the finger and a drag still scrolls. Ctrl+C reports the selection as [`SelEvent::Copy`]
//! (the app puts it in the person's copy slot through its port; the widget has no clipboard), Ctrl+A selects all, Esc or a tap clears. `soft` says a line is the
//! continuation of the one before (a wrapped line): the copy joins it with a space, not a line break.

use std::collections::{BTreeMap, HashMap};

use crate::canvas::{Canvas, TextStyle};
use crate::event::{Gesture, Phase, UiEvent, UiKey};
use crate::geom::Rect;
use crate::size::Metrics;
use crate::theme::Theme;

/// The most lines kept (a longer text is selectable only as far as these).
pub const MAX_LINES: usize = 2000;
/// The most characters of one line whose positions are measured.
pub const MAX_LINE_CHARS: usize = 400;
/// The most lines remembered for the copy of a selection that is longer than the window (F-SDK-7908).
const MEM_MAX: usize = 20_000;
/// The strength of the highlight.
const SEL_ALPHA: u8 = 110;
/// How many measured lines are kept between frames.
const CACHE: usize = 512;
/// KI-24400: two presses this close in time (milliseconds) and place (pixels) are a double click, and three a triple click.
const CLICK_MS: u64 = 450;
const CLICK_PX: f32 = 8.0;
/// KI-24401: the strength of the highlight of the search matches, and of the current one.
const MARK_ALPHA: u8 = 100;
const MARK_CUR_ALPHA: u8 = 210;

/// A place in the text: a line and a character of it (`col` may equal the line's length: the end).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

/// What an event did to the text.
#[derive(Clone, Debug, PartialEq)]
pub enum SelEvent {
    /// Not the widget's: the app goes on (a scroll area takes it).
    None,
    /// The selection changed: redraw.
    Changed,
    /// A word was selected by a long press, where the finger is (the app may open a context menu with Copy).
    Selected { x: f32, y: f32 },
    /// Ctrl+C: the selected text.
    Copy(String),
}

struct Row {
    text: Vec<char>,
    rect: Rect,
    soft: bool,
    /// The x offset of each character boundary from the line's start (`text.len() + 1` values).
    adv: std::rc::Rc<Vec<f32>>,
}

#[derive(Default)]
pub struct SelectableText {
    rows: Vec<Row>,
    origin: (f32, f32),
    touch: bool,
    sel: Option<(Pos, Pos)>,
    /// A mouse drag in progress: the character it began on and where the pointer was.
    drag: Option<(Pos, f32, f32)>,
    /// F-SDK-7908: the number of the first line of this frame (a scrolling text draws a window of its lines; a `Pos` line is the number of the line in the whole text),
    /// the window the lines are drawn in, where the pointer is during a drag, and the lines that were on screen while a selection existed (so a selection longer than
    /// the window can be copied whole).
    base: usize,
    bounds: Option<Rect>,
    pointer: Option<(f32, f32)>,
    mem: BTreeMap<usize, (Vec<char>, bool)>,
    /// KI-24400: the last mouse presses (time, place, how many in a row), a mouse button held, a tap to ignore (the tap of a double click) and a long press
    /// that may still be extended by the held finger (the word picked up and where the finger was).
    last_press: Option<(u64, f32, f32, u8)>,
    mouse_down: bool,
    skip_tap: bool,
    held: Option<(Pos, Pos, f32, f32)>,
    /// KI-24401: the search matches (line, character, length) of the whole text and which one is current.
    marks: Vec<(usize, usize, usize)>,
    mark_cur: Option<usize>,
    cache: HashMap<(u32, u8, String), std::rc::Rc<Vec<f32>>>,
}

fn style_tag(s: TextStyle) -> u8 {
    match s {
        TextStyle::Regular => 0,
        TextStyle::Bold => 1,
        TextStyle::Mono => 2,
        TextStyle::Italic => 3,
    }
}

impl SelectableText {
    pub fn new() -> SelectableText {
        SelectableText::default()
    }

    /// Start a frame: forget the lines of the last one and keep where the content is in the pane.
    pub fn begin(&mut self, origin: (f32, f32), m: &Metrics) {
        self.begin_window(origin, m, 0, Rect::new(0.0, 0.0, 0.0, 0.0));
        self.bounds = None;
    }

    /// Start a frame of a text that scrolls (F-SDK-7908): the lines drawn now are the lines `first`, `first + 1`, ... of the whole text, drawn in `window` (pane
    /// coordinates). The selection keeps its place on its lines when the text scrolls, and a drag held at the edge of the window is told ([`SelectableText::edge`]) so
    /// the app can scroll. To remove: this method, `edge`, `follow_edge`, `beyond` and the fields `base`, `bounds`, `pointer`, `mem`.
    pub fn begin_window(&mut self, origin: (f32, f32), m: &Metrics, first: usize, window: Rect) {
        self.rows.clear();
        self.origin = origin;
        self.touch = m.touch;
        self.base = first;
        self.bounds = Some(window);
    }

    /// The row that is line `n` of the whole text, if it is on screen now.
    fn row(&self, n: usize) -> Option<&Row> {
        n.checked_sub(self.base).and_then(|i| self.rows.get(i))
    }

    /// The text of line `n`, on screen now or remembered from while the selection existed.
    fn text_of(&self, n: usize) -> Option<(Vec<char>, bool)> {
        self.row(n).map(|r| (r.text.clone(), r.soft)).or_else(|| self.mem.get(&n).cloned())
    }

    fn remember_rows(&mut self) {
        for (i, r) in self.rows.iter().enumerate() {
            if self.mem.len() < MEM_MAX {
                self.mem.insert(self.base + i, (r.text.clone(), r.soft));
            }
        }
    }

    /// While a mouse drag is held: `-1` when the pointer is above the window or in the half line at its top, `1` for the bottom, else 0. The app scrolls one line
    /// towards it each time it likes (a tick) and calls [`SelectableText::follow_edge`].
    pub fn edge(&self) -> i32 {
        let (Some(b), Some((_, py)), true) = (self.bounds, self.pointer, self.drag.is_some()) else { return 0 };
        let band = self.rows.first().map_or(0.0, |r| r.rect.h / 2.0);
        if py < b.y + band {
            -1
        } else if py > b.bottom() - band {
            1
        } else {
            0
        }
    }

    /// Whether the pointer of a held drag is outside the window (above or below it), strictly: the selection then runs to the end of the last line on screen (or the start
    /// of the first), as in an editor.
    pub fn beyond(&self) -> i32 {
        let (Some(b), Some((_, py)), true) = (self.bounds, self.pointer, self.drag.is_some()) else { return 0 };
        if py < b.y {
            -1
        } else if py > b.bottom() {
            1
        } else {
            0
        }
    }

    /// Extend the selection of a held drag to the line that is at the edge now: the start of the first line on screen when the pointer is above, the end of the last
    /// when below. The app scrolls and calls this on each step, so the line that comes into view is in the selection.
    pub fn follow_edge(&mut self) {
        let dir = if self.beyond() != 0 { self.beyond() } else { self.edge() };
        let (Some((anchor, _, _)), true) = (self.drag, dir != 0) else { return };
        let end = if dir < 0 {
            Pos { line: self.base, col: 0 }
        } else {
            match self.rows.last() {
                Some(r) => Pos { line: self.base + self.rows.len() - 1, col: r.text.len() },
                None => return,
            }
        };
        self.sel = Some((anchor, end));
    }

    /// The lines of the last frame (a test).
    pub fn line_count(&self) -> usize {
        self.rows.len()
    }

    fn advances(&mut self, c: &mut dyn Canvas, size: f32, style: TextStyle, text: &str) -> std::rc::Rc<Vec<f32>> {
        let key = (size.to_bits(), style_tag(style), text.to_string());
        if let Some(a) = self.cache.get(&key) {
            return a.clone();
        }
        if self.cache.len() >= CACHE {
            self.cache.clear();
        }
        let chars: Vec<char> = text.chars().take(MAX_LINE_CHARS).collect();
        let mut adv = Vec::with_capacity(chars.len() + 1);
        adv.push(0.0);
        let mut prefix = String::new();
        for ch in &chars {
            prefix.push(*ch);
            adv.push(c.measure(size, &prefix, style));
        }
        let rc = std::rc::Rc::new(adv);
        self.cache.insert(key, rc.clone());
        rc
    }

    /// One line of the text, at `at` (content coordinates, the top left of the line) in the size and style the app draws it in. Draws the selected part's
    /// highlight; the app draws the text itself afterwards.
    pub fn line(&mut self, c: &mut dyn Canvas, th: &Theme, at: (f32, f32), size: f32, style: TextStyle, text: &str, soft: bool) {
        self.line_spans(c, th, at, size, &[(text, style)], soft);
    }

    /// KI-24400: a line drawn in several runs of words (bold, code): the runs follow each other from `at`; the line is one line for hit testing, highlight and copy.
    pub fn line_spans(&mut self, c: &mut dyn Canvas, th: &Theme, at: (f32, f32), size: f32, spans: &[(&str, TextStyle)], soft: bool) {
        self.line_marked(c, th, at, size, "", spans, soft);
    }

    /// KI-31100: a line that begins with a list marker the app draws on its own (`•`, `3.`) left of the words: the copy carries the marker and a space before the
    /// words, and the marker takes no room of its own (every character of it sits at the start of the words, so a press there is a press on the first word).
    pub fn line_marked(&mut self, c: &mut dyn Canvas, th: &Theme, at: (f32, f32), size: f32, marker: &str, spans: &[(&str, TextStyle)], soft: bool) {
        if self.rows.len() >= MAX_LINES {
            return;
        }
        let mut chars: Vec<char> = Vec::new();
        let mut adv: Vec<f32> = vec![0.0];
        if !marker.is_empty() {
            chars.extend(marker.chars().take(16));
            chars.push(' ');
            let n = chars.len();
            adv.clear();
            adv.extend((0..n).map(|i| -((n - i) as f32) * 0.01));
            adv.push(0.0);
        }
        let lead = chars.len();
        let mut offset = 0.0f32;
        for (text, style) in spans {
            let room = MAX_LINE_CHARS.saturating_sub(chars.len());
            if room == 0 {
                break;
            }
            let part: String = text.chars().take(room).collect();
            let a = self.advances(c, size, *style, &part);
            for k in 1..a.len() {
                adv.push(offset + a[k]);
            }
            offset += a.last().copied().unwrap_or(0.0);
            chars.extend(part.chars());
        }
        let adv = std::rc::Rc::new(adv);
        let w = adv.last().copied().unwrap_or(0.0);
        let idx = self.rows.len();
        let i = self.base + idx;
        let rect = Rect::new(at.0, at.1, w, size);
        self.rows.push(Row { text: chars, rect, soft, adv: adv.clone() });
        // a selection may be longer than the window: what was on screen while it existed is kept for the copy
        if self.sel.is_some() && self.mem.len() < MEM_MAX {
            self.mem.insert(i, (self.rows[idx].text.clone(), soft));
        }
        // the search matches, under the selection
        for (n, (ml, mc, mlen)) in self.marks.iter().enumerate() {
            if *ml == i {
                let (x0, x1) = (adv.get(mc + lead).copied().unwrap_or(0.0), adv.get(mc + lead + mlen).copied().unwrap_or(w));
                if x1 > x0 {
                    let col = th.amber;
                    let a = if self.mark_cur == Some(n) { MARK_CUR_ALPHA } else { MARK_ALPHA };
                    c.rect(Rect::new(at.0 + x0, at.1, x1 - x0, size), [col[0], col[1], col[2], a]);
                }
            }
        }
        if let Some((a, b)) = self.range() {
            if i >= a.line && i <= b.line {
                let from = if i == a.line { a.col } else { 0 };
                let to = if i == b.line { b.col } else { self.rows[idx].text.len() };
                let (x0, x1) = (adv.get(from).copied().unwrap_or(0.0), adv.get(to).copied().unwrap_or(w));
                if x1 > x0 {
                    let col = th.accent;
                    c.rect(Rect::new(at.0 + x0, at.1, x1 - x0, size), [col[0], col[1], col[2], SEL_ALPHA]);
                }
            }
        }
    }

    /// KI-24401: the number of the first line of this frame when the lines drawn are not the first of the text (a view that draws only what is on screen finds
    /// out which line that is while it draws). Only before the first line of the frame.
    pub fn first_line(&mut self, n: usize) {
        if self.rows.is_empty() {
            self.base = n;
        }
    }

    /// KI-24401: light the matches of a search under the text: `(line, character, length)` in the whole text, and the one that is the current match.
    pub fn set_marks(&mut self, marks: Vec<(usize, usize, usize)>, current: Option<usize>) {
        self.marks = marks;
        self.mark_cur = current;
    }

    // ---- positions and text

    /// The selection, first place first.
    fn range(&self) -> Option<(Pos, Pos)> {
        let (a, b) = self.sel?;
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    pub fn has_selection(&self) -> bool {
        self.range().is_some_and(|(a, b)| a != b)
    }

    pub fn clear(&mut self) {
        self.sel = None;
        self.held = None;
        self.drag = None;
        self.pointer = None;
        self.mem.clear();
    }

    /// The character place under a pane point: the line nearest in height, the boundary nearest in width.
    pub fn pos_at(&self, x: f32, y: f32) -> Option<Pos> {
        if self.rows.is_empty() {
            return None;
        }
        let (px, py) = (x - self.origin.0, y - self.origin.1);
        let line = self
            .rows
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let d = |r: &Rect| if py < r.y { r.y - py } else if py > r.y + r.h { py - (r.y + r.h) } else { 0.0 };
                d(&a.rect).partial_cmp(&d(&b.rect)).unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)?;
        let r = &self.rows[line];
        let rel = px - r.rect.x;
        let col = (0..r.adv.len()).min_by(|&a, &b| (r.adv[a] - rel).abs().partial_cmp(&(r.adv[b] - rel).abs()).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
        Some(Pos { line: self.base + line, col })
    }

    /// Whether a pane point is over one of the lines (the drag of a pointer elsewhere is not the text's).
    pub fn over_text(&self, x: f32, y: f32) -> bool {
        self.rows.iter().any(|r| Rect::new(r.rect.x + self.origin.0, r.rect.y + self.origin.1, r.rect.w.max(r.rect.h), r.rect.h).contains(x, y))
    }

    /// The selected text; wrapped lines are joined with a space, other lines with a line break.
    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.range()?;
        if a == b {
            return None;
        }
        let mut out = String::new();
        // the lines on screen now, else the ones remembered from while the selection existed (a line neither has is left out)
        for i in a.line..=b.line.min(a.line + MEM_MAX) {
            let Some((text, soft)) = self.text_of(i) else { continue };
            let from = if i == a.line { a.col } else { 0 };
            let to = if i == b.line { b.col } else { text.len() };
            if i > a.line && !out.is_empty() {
                out.push(if soft { ' ' } else { '\n' });
            }
            out.extend(text.iter().skip(from).take(to.saturating_sub(from)));
        }
        Some(out)
    }

    pub fn select_all(&mut self) {
        let Some(last) = self.rows.last() else { return };
        self.sel = Some((Pos { line: self.base, col: 0 }, Pos { line: self.base + self.rows.len() - 1, col: last.text.len() }));
        self.remember_rows();
    }

    /// The word under a pane point (a run of letters and digits; a run of other marks if the press is on one).
    fn select_word(&mut self, x: f32, y: f32) -> bool {
        let Some(p) = self.pos_at(x, y) else { return false };
        let Some(t) = self.row(p.line).map(|r| &r.text) else { return false };
        if t.is_empty() {
            return false;
        }
        let i = p.col.min(t.len() - 1);
        if t[i].is_whitespace() {
            return false;
        }
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let same = |a: char, b: char| if word(a) { word(b) } else { !word(b) && !b.is_whitespace() };
        let (mut a, mut b) = (i, i + 1);
        while a > 0 && same(t[i], t[a - 1]) {
            a -= 1;
        }
        while b < t.len() && same(t[i], t[b]) {
            b += 1;
        }
        self.sel = Some((Pos { line: p.line, col: a }, Pos { line: p.line, col: b }));
        self.mem.clear();
        self.remember_rows();
        true
    }

    /// KI-24400: the paragraph under a pane point: the line and the wrapped lines that belong to it.
    fn select_paragraph(&mut self, x: f32, y: f32) -> bool {
        let Some(p) = self.pos_at(x, y) else { return false };
        let Some(at) = p.line.checked_sub(self.base).filter(|i| *i < self.rows.len()) else { return false };
        let mut a = at;
        while a > 0 && self.rows[a].soft {
            a -= 1;
        }
        let mut b = at;
        while b + 1 < self.rows.len() && self.rows[b + 1].soft {
            b += 1;
        }
        self.sel = Some((Pos { line: self.base + a, col: 0 }, Pos { line: self.base + b, col: self.rows[b].text.len() }));
        self.mem.clear();
        self.remember_rows();
        true
    }

    /// The start and the end of the word (or the single place) under a pane point, for a selection grown from it.
    fn word_at(&self, x: f32, y: f32) -> Option<(Pos, Pos)> {
        let p = self.pos_at(x, y)?;
        let t = &self.row(p.line)?.text;
        if t.is_empty() {
            return Some((p, p));
        }
        let i = p.col.min(t.len() - 1);
        if t[i].is_whitespace() {
            return Some((Pos { line: p.line, col: i }, Pos { line: p.line, col: i }));
        }
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let same = |a: char, b: char| if word(a) { word(b) } else { !word(b) && !b.is_whitespace() };
        let (mut a, mut b) = (i, i + 1);
        while a > 0 && same(t[i], t[a - 1]) {
            a -= 1;
        }
        while b < t.len() && same(t[i], t[b]) {
            b += 1;
        }
        Some((Pos { line: p.line, col: a }, Pos { line: p.line, col: b }))
    }

    // ---- events

    /// One event of the pane. A mouse drag over the text selects it; a long press on a touch screen selects a word; Ctrl+C, Ctrl+A, Esc and a tap are
    /// the keyboard's and the pointer's other uses. `None` is not the widget's.
    pub fn event(&mut self, ev: &UiEvent) -> SelEvent {
        match ev {
            // KI-24400: the mouse button (a mouse works on a touch-first screen too) and the double and triple click
            UiEvent::Pointer(p) if p.id == 0 && matches!(p.phase, Phase::Up | Phase::Cancel) => {
                self.mouse_down = false;
                SelEvent::None
            }
            UiEvent::Pointer(p) if p.id == 0 && p.phase == Phase::Down => {
                self.mouse_down = true;
                self.skip_tap = false;
                let n = match self.last_press {
                    Some((t, lx, ly, n)) if p.t_ms.saturating_sub(t) <= CLICK_MS && (p.x - lx).abs() <= CLICK_PX && (p.y - ly).abs() <= CLICK_PX => (n + 1).min(3),
                    _ => 1,
                };
                self.last_press = Some((p.t_ms, p.x, p.y, n));
                if n < 2 || !self.over_text(p.x, p.y) {
                    return SelEvent::None;
                }
                let done = if n == 2 { self.select_word(p.x, p.y) } else { self.select_paragraph(p.x, p.y) };
                if done {
                    self.skip_tap = true;
                    SelEvent::Changed
                } else {
                    SelEvent::None
                }
            }
            UiEvent::Gesture(Gesture::Tap { .. }) if self.skip_tap => {
                self.skip_tap = false;
                SelEvent::None
            }
            UiEvent::Gesture(Gesture::HeldDrag { dx, dy }) | UiEvent::Gesture(Gesture::HeldDragEnd { dx, dy }) if self.held.is_some() => {
                let Some((w0, w1, x0, y0)) = self.held else { return SelEvent::None };
                let (fx, fy) = (x0 + dx, y0 + dy);
                if let Some((a, b)) = self.word_at(fx, fy) {
                    // grown from the word that was picked up, towards the word under the finger
                    self.sel = Some(if b <= w0 { (w1, a) } else if a >= w1 { (w0, b) } else { (w0, w1) });
                    self.mem.clear();
                    self.remember_rows();
                }
                if matches!(ev, UiEvent::Gesture(Gesture::HeldDragEnd { .. })) {
                    self.held = None;
                    SelEvent::Selected { x: fx, y: fy }
                } else {
                    SelEvent::Changed
                }
            }
            UiEvent::Gesture(Gesture::DragStart { x, y }) if (!self.touch || self.mouse_down) && self.over_text(*x, *y) => match self.pos_at(*x, *y) {
                Some(p) => {
                    self.drag = Some((p, *x, *y));
                    self.pointer = Some((*x, *y));
                    self.sel = Some((p, p));
                    // what is on screen now is remembered from here on, so the copy can be longer than the window
                    self.mem.clear();
                    self.remember_rows();
                    SelEvent::Changed
                }
                None => SelEvent::None,
            },
            UiEvent::Gesture(Gesture::Drag { dx, dy }) | UiEvent::Gesture(Gesture::DragEnd { dx, dy }) => match self.drag {
                Some((anchor, x0, y0)) => {
                    self.pointer = Some((x0 + dx, y0 + dy));
                    if let Some(p) = self.pos_at(x0 + dx, y0 + dy) {
                        self.sel = Some((anchor, p));
                    }
                    // held outside the window: the selection runs to the end of the line at the edge
                    if self.beyond() != 0 {
                        self.follow_edge();
                    }
                    if matches!(ev, UiEvent::Gesture(Gesture::DragEnd { .. })) {
                        self.drag = None;
                    }
                    SelEvent::Changed
                }
                None => SelEvent::None,
            },
            UiEvent::Gesture(Gesture::LongPress { x, y }) if self.over_text(*x, *y) => {
                if self.select_word(*x, *y) {
                    self.held = self.sel.map(|(a, b)| (a, b, *x, *y));
                    SelEvent::Selected { x: *x, y: *y }
                } else {
                    SelEvent::None
                }
            }
            UiEvent::Gesture(Gesture::Tap { .. }) if self.sel.is_some() => {
                self.clear();
                SelEvent::Changed
            }
            UiEvent::Key(UiKey::Esc) if self.sel.is_some() => {
                self.clear();
                SelEvent::Changed
            }
            UiEvent::KeyMod(UiKey::Char(c), m) if m.ctrl && !m.alt && c.eq_ignore_ascii_case(&'c') => match self.selected_text() {
                Some(t) => SelEvent::Copy(t),
                None => SelEvent::None,
            },
            UiEvent::KeyMod(UiKey::Char(c), m) if m.ctrl && !m.alt && c.eq_ignore_ascii_case(&'a') && !self.rows.is_empty() => {
                self.select_all();
                SelEvent::Changed
            }
            _ => SelEvent::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Mods;
    use crate::list::{DisplayList, ListCanvas};
    use crate::look::Look;

    /// The width of one character at size 14 in the shared test measure.
    const CH: f32 = 7.7;

    /// Draw three lines (the second continues the first) and return the widget.
    fn drawn(sel: &mut SelectableText) -> DisplayList {
        let th = Look::default().theme;
        let mut l = ListCanvas::new(400.0, 200.0);
        let m = Metrics::new(400.0, 200.0, 1.0, 1.0, false);
        sel.begin((10.0, 20.0), &m);
        for (i, (t, soft)) in [("hello brave world", false), ("and more words", true), ("next paragraph", false)].iter().enumerate() {
            sel.line(&mut l, &th, (0.0, i as f32 * 20.0), 14.0, TextStyle::Regular, t, *soft);
            l.text(10.0, 20.0 + i as f32 * 20.0, 14.0, th.text, t, TextStyle::Regular);
        }
        l.finish()
    }

    #[test]
    fn a_mouse_drag_selects_from_character_to_character_and_ctrl_c_copies_it_with_wrapped_lines_joined_by_a_space() {
        let mut s = SelectableText::new();
        drawn(&mut s);
        assert_eq!(s.line_count(), 3);
        let x0 = 10.0 + 6.0 * CH;
        let start = s.pos_at(x0, 25.0).unwrap();
        assert_eq!((start.line, start.col), (0, 6));
        assert_eq!(s.event(&UiEvent::Gesture(Gesture::DragStart { x: x0, y: 25.0 })), SelEvent::Changed);
        // to the end of the second line
        s.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 10.0 + 14.0 * CH - x0, dy: 20.0 }));
        let t = s.selected_text().unwrap();
        assert_eq!(t, "brave world and more words");
        assert!(!t.contains('\n'), "a wrapped line is joined by a space: {t:?}");
        let e = s.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
        assert_eq!(e, SelEvent::Copy(t));
        assert_eq!(s.event(&UiEvent::Key(UiKey::Esc)), SelEvent::Changed);
        assert!(!s.has_selection());
        assert_eq!(s.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL)), SelEvent::None, "nothing selected, nothing to copy");
    }

    #[test]
    fn a_new_paragraph_is_a_line_break_in_the_copy_and_select_all_takes_everything() {
        let mut s = SelectableText::new();
        drawn(&mut s);
        assert_eq!(s.event(&UiEvent::KeyMod(UiKey::Char('a'), Mods::CTRL)), SelEvent::Changed);
        assert_eq!(s.selected_text().unwrap(), "hello brave world and more words\nnext paragraph");
    }

    #[test]
    fn the_highlight_is_drawn_only_while_something_is_selected_and_the_frame_is_otherwise_unchanged() {
        let mut s = SelectableText::new();
        let plain = drawn(&mut s).to_text();
        s.event(&UiEvent::KeyMod(UiKey::Char('a'), Mods::CTRL));
        let lit = drawn(&mut s).to_text();
        assert_ne!(plain, lit);
        assert!(lit.matches("rect ").count() >= 3, "one highlight per selected line");
        s.clear();
        assert_eq!(drawn(&mut s).to_text(), plain);
    }

    #[test]
    fn a_long_press_on_a_touch_screen_selects_the_word_and_a_finger_drag_is_left_to_the_scroll_area() {
        let mut s = SelectableText::new();
        let th = Look::default().theme;
        let mut l = ListCanvas::new(400.0, 200.0);
        let m = Metrics::new(400.0, 200.0, 1.0, 1.0, true);
        s.begin((10.0, 20.0), &m);
        s.line(&mut l, &th, (0.0, 0.0), 14.0, TextStyle::Regular, "hello brave world", false);
        assert_eq!(s.event(&UiEvent::Gesture(Gesture::DragStart { x: 20.0, y: 25.0 })), SelEvent::None, "the finger scrolls");
        let e = s.event(&UiEvent::Gesture(Gesture::LongPress { x: 10.0 + 8.0 * CH, y: 25.0 }));
        assert!(matches!(e, SelEvent::Selected { .. }), "{e:?}");
        assert_eq!(s.selected_text().as_deref(), Some("brave"));
        assert_eq!(s.event(&UiEvent::Gesture(Gesture::Tap { x: 0.0, y: 0.0 })), SelEvent::Changed);
        assert!(!s.has_selection());
        // a press over empty space selects nothing
        assert_eq!(s.event(&UiEvent::Gesture(Gesture::LongPress { x: 390.0, y: 150.0 })), SelEvent::None);
    }

    // ---- F-SDK-7908 (lane S3, test first): a drag held at the edge of the text scrolls it, and the selection keeps its place when the text moves

    /// A window of the text lines `first..first + 4`, 20 high each, with the text window known (`bounds`): what an app that scrolls draws.
    fn window(sel: &mut SelectableText, first: usize) -> DisplayList {
        let th = Look::default().theme;
        let mut l = ListCanvas::new(400.0, 200.0);
        let m = Metrics::new(400.0, 200.0, 1.0, 1.0, false);
        sel.begin_window((10.0, 20.0), &m, first, Rect::new(10.0, 20.0, 380.0, 80.0));
        for i in 0..4 {
            let t = format!("line number {}", first + i);
            sel.line(&mut l, &th, (0.0, i as f32 * 20.0), 14.0, TextStyle::Regular, &t, false);
            l.text(10.0, 20.0 + i as f32 * 20.0, 14.0, th.text, &t, TextStyle::Regular);
        }
        l.finish()
    }

    #[test]
    fn a_selection_stays_on_its_lines_when_the_text_scrolls_and_the_highlight_moves_with_them() {
        let mut s = SelectableText::new();
        window(&mut s, 10);
        s.event(&UiEvent::Gesture(Gesture::DragStart { x: 12.0, y: 25.0 }));
        s.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 60.0, dy: 40.0 }));
        let before = s.selected_text().unwrap();
        assert_eq!(before.lines().next(), Some("line number 10"), "{before:?}");
        // the text scrolls by one: the same lines are selected, one row higher
        let lit = window(&mut s, 11);
        assert_eq!(s.selected_text().unwrap(), before, "the selection is the same text (a line that is no longer on screen is remembered while the drag lasted)");
        let highlighted: Vec<f32> = lit.ops.iter().filter_map(|o| if let crate::list::Op::Rect(r, _) = o { Some(r.y) } else { None }).collect();
        assert!(highlighted.len() >= 2 && highlighted[0] < 20.0 + 20.0 + 0.5, "{highlighted:?}");
    }

    #[test]
    fn a_drag_held_at_the_top_or_the_bottom_edge_says_so_and_following_it_extends_the_selection_by_the_line_that_comes_into_view() {
        let mut s = SelectableText::new();
        window(&mut s, 10);
        assert_eq!(s.edge(), 0, "no drag, no edge");
        s.event(&UiEvent::Gesture(Gesture::DragStart { x: 12.0, y: 45.0 }));
        s.event(&UiEvent::Gesture(Gesture::Drag { dx: 5.0, dy: 20.0 }));
        assert_eq!(s.edge(), 0, "inside the window");
        // below the window: down
        s.event(&UiEvent::Gesture(Gesture::Drag { dx: 5.0, dy: 120.0 }));
        assert_eq!(s.edge(), 1);
        s.follow_edge();
        let t = s.selected_text().unwrap();
        assert!(t.ends_with("line number 13") || t.contains("line number 13"), "the last line on screen is in: {t:?}");
        // scrolled by one: the line that came in is in the selection after the next follow
        window(&mut s, 11);
        s.follow_edge();
        assert!(s.selected_text().unwrap().contains("line number 14"), "{:?}", s.selected_text());
        // above the window: up
        s.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -100.0 }));
        assert_eq!(s.edge(), -1);
        // a pointer in the half row at the very edge counts too, for a host that sends no moves outside the pane
        s.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: 35.0 - 45.0 + 0.0 }));
        assert!(s.edge() <= 0);
        // letting go ends it
        s.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 0.0, dy: 0.0 }));
        assert_eq!(s.edge(), 0);
    }

    #[test]
    fn the_lines_that_scrolled_through_the_window_during_a_drag_are_kept_for_the_copy_and_forgotten_when_the_selection_is_cleared() {
        let mut s = SelectableText::new();
        window(&mut s, 0);
        s.event(&UiEvent::Gesture(Gesture::DragStart { x: 12.0, y: 25.0 }));
        s.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: 200.0 }));
        for first in 1..=6 {
            s.follow_edge();
            window(&mut s, first);
        }
        s.follow_edge();
        s.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 0.0, dy: 200.0 }));
        let t = s.selected_text().unwrap();
        for i in 0..=9 {
            assert!(t.contains(&format!("line number {i}")), "line {i} is in the copy: {t:?}");
        }
        assert_eq!(t.lines().count(), 10, "no line twice, none missing");
        s.clear();
        assert!(s.selected_text().is_none());
    }
}
