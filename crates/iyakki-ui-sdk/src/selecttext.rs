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

use std::collections::HashMap;

use crate::canvas::{Canvas, TextStyle};
use crate::event::{Gesture, UiEvent, UiKey};
use crate::geom::Rect;
use crate::size::Metrics;
use crate::theme::Theme;

/// The most lines kept (a longer text is selectable only as far as these).
pub const MAX_LINES: usize = 2000;
/// The most characters of one line whose positions are measured.
pub const MAX_LINE_CHARS: usize = 400;
/// The strength of the highlight.
const SEL_ALPHA: u8 = 110;
/// How many measured lines are kept between frames.
const CACHE: usize = 512;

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
    cache: HashMap<(u32, u8, String), std::rc::Rc<Vec<f32>>>,
}

fn style_tag(s: TextStyle) -> u8 {
    match s {
        TextStyle::Regular => 0,
        TextStyle::Bold => 1,
        TextStyle::Mono => 2,
    }
}

impl SelectableText {
    pub fn new() -> SelectableText {
        SelectableText::default()
    }

    /// Start a frame: forget the lines of the last one and keep where the content is in the pane.
    pub fn begin(&mut self, origin: (f32, f32), m: &Metrics) {
        self.rows.clear();
        self.origin = origin;
        self.touch = m.touch;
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
        if self.rows.len() >= MAX_LINES {
            return;
        }
        let adv = self.advances(c, size, style, text);
        let w = adv.last().copied().unwrap_or(0.0);
        let i = self.rows.len();
        let rect = Rect::new(at.0, at.1, w, size);
        self.rows.push(Row { text: text.chars().take(MAX_LINE_CHARS).collect(), rect, soft, adv: adv.clone() });
        if let Some((a, b)) = self.range() {
            if i >= a.line && i <= b.line {
                let from = if i == a.line { a.col } else { 0 };
                let to = if i == b.line { b.col } else { self.rows[i].text.len() };
                let (x0, x1) = (adv.get(from).copied().unwrap_or(0.0), adv.get(to).copied().unwrap_or(w));
                if x1 > x0 {
                    let col = th.accent;
                    c.rect(Rect::new(at.0 + x0, at.1, x1 - x0, size), [col[0], col[1], col[2], SEL_ALPHA]);
                }
            }
        }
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
        self.drag = None;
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
        Some(Pos { line, col })
    }

    /// Whether a pane point is over one of the lines (the drag of a pointer elsewhere is not the text's).
    fn over_text(&self, x: f32, y: f32) -> bool {
        self.rows.iter().any(|r| Rect::new(r.rect.x + self.origin.0, r.rect.y + self.origin.1, r.rect.w.max(r.rect.h), r.rect.h).contains(x, y))
    }

    /// The selected text; wrapped lines are joined with a space, other lines with a line break.
    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.range()?;
        if a == b {
            return None;
        }
        let mut out = String::new();
        for i in a.line..=b.line.min(self.rows.len().saturating_sub(1)) {
            let r = &self.rows[i];
            let from = if i == a.line { a.col } else { 0 };
            let to = if i == b.line { b.col } else { r.text.len() };
            if i > a.line {
                out.push(if r.soft { ' ' } else { '\n' });
            }
            out.extend(r.text.iter().skip(from).take(to.saturating_sub(from)));
        }
        Some(out)
    }

    pub fn select_all(&mut self) {
        let Some(last) = self.rows.last() else { return };
        self.sel = Some((Pos { line: 0, col: 0 }, Pos { line: self.rows.len() - 1, col: last.text.len() }));
    }

    /// The word under a pane point.
    fn select_word(&mut self, x: f32, y: f32) -> bool {
        let Some(p) = self.pos_at(x, y) else { return false };
        let t = &self.rows[p.line].text;
        if t.is_empty() {
            return false;
        }
        let i = p.col.min(t.len() - 1);
        if t[i].is_whitespace() {
            return false;
        }
        let (mut a, mut b) = (i, i + 1);
        while a > 0 && !t[a - 1].is_whitespace() {
            a -= 1;
        }
        while b < t.len() && !t[b].is_whitespace() {
            b += 1;
        }
        self.sel = Some((Pos { line: p.line, col: a }, Pos { line: p.line, col: b }));
        true
    }

    // ---- events

    /// One event of the pane. A mouse drag over the text selects it; a long press on a touch screen selects a word; Ctrl+C, Ctrl+A, Esc and a tap are
    /// the keyboard's and the pointer's other uses. `None` is not the widget's.
    pub fn event(&mut self, ev: &UiEvent) -> SelEvent {
        match ev {
            UiEvent::Gesture(Gesture::DragStart { x, y }) if !self.touch && self.over_text(*x, *y) => match self.pos_at(*x, *y) {
                Some(p) => {
                    self.drag = Some((p, *x, *y));
                    self.sel = Some((p, p));
                    SelEvent::Changed
                }
                None => SelEvent::None,
            },
            UiEvent::Gesture(Gesture::Drag { dx, dy }) | UiEvent::Gesture(Gesture::DragEnd { dx, dy }) => match self.drag {
                Some((anchor, x0, y0)) => {
                    if let Some(p) = self.pos_at(x0 + dx, y0 + dy) {
                        self.sel = Some((anchor, p));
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
}
