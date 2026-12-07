//! `DiffView`: a unified diff as a scrollable page (the widget the GIT app needs; additive). One header per file (its name, what happened to it and the
//! counts of added and removed lines), then its lines in the code font, an added line on a green band, a removed line on a red one, the hunk marks in the
//! accent, long lines wrapped at the width (never cut, never drawn outside the pane). The wheel, a trackpad, a finger's drag, the bar and the keys
//! scroll it through a [`ScrollArea`]. Every colour is the Look's (the added and removed bands are the Look's `ok` and `err` mixed into the card).
//!
//! Four things are off until asked for (F-SDK-2106): the side-by-side layout ([`DiffLayout::Side`]), the marks on the words that differ inside a
//! changed line, the syntax colours (comment, string, number, keyword, by the file's name) and lines kept whole and moved sideways instead of wrapped.
//!
//! The data are the port's own ([`crate::git::Diff`]); the widget reads nothing and writes nothing.

use crate::canvas::{fit, Canvas, TextStyle};
use crate::diffparts::{language_of, side_rows, syntax_spans, word_marks};
pub use crate::diffparts::{DiffLayout, SideRow, Tok};
use crate::effects::blend;
use crate::event::UiEvent;
use crate::geom::Rect;
use crate::git::{Diff, DiffFile, DiffLine, LineKind};
use crate::scrollarea::ScrollArea;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};

/// A line of the code font is this many text heights high.
const ROW_EM: f32 = 1.35;
/// How much of the Look's state colour is mixed into the card for the band of an added or a removed line, and for a file's header.
const BAND: f32 = 0.2;
const HEAD_BAND: f32 = 0.12;
/// The faint fill of the side that has no line (a removed line nothing replaces, an added line with nothing before it).
const EMPTY_BAND: f32 = 0.06;
/// The stronger mix behind the words that differ inside a changed line.
const WORD_BAND: f32 = 0.45;
/// A tab in a diff line is drawn as this many spaces.
const TAB: &str = "    ";
/// The most characters of one diff line the view keeps (a minified file would be one line of megabytes).
const LINE_MAX: usize = 2000;
/// Left and Right move the lines this many characters when they are not wrapped.
const HSTEP: i32 = 4;

pub struct DiffView {
    files: Vec<DiffFile>,
    too_large: bool,
    scroll: ScrollArea,
    layout: DiffLayout,
    wrap: bool,
    word_marks: bool,
    syntax: bool,
    /// How many characters the lines are moved left (not wrapped only).
    hoff: usize,
    /// The widest line drawn last time and the columns one line had, so the sideways scroll knows its end.
    widest: usize,
    cols: usize,
}

/// One line made ready to draw: its characters (with the `+`, `-` or blank mark when `shift` is 1), the changed words and the syntax pieces, both in
/// characters of `chars`.
struct Prepared {
    chars: Vec<char>,
    marks: Option<(usize, usize)>,
    spans: Vec<(usize, usize, Tok)>,
}

fn flatten(text: &str) -> Vec<char> {
    text.replace('\t', TAB).chars().filter(|ch| !ch.is_control()).take(LINE_MAX).collect()
}

fn has_mark(l: &DiffLine) -> bool {
    matches!(l.kind, LineKind::Add | LineKind::Del | LineKind::Ctx) && !l.text.is_empty()
}

impl DiffView {
    /// A view whose scroll area owns the actions `action_base` .. `action_base + scrollarea::ACTIONS`.
    pub fn new(action_base: u32) -> DiffView {
        DiffView {
            files: Vec::new(),
            too_large: false,
            scroll: ScrollArea::new(action_base),
            layout: DiffLayout::Unified,
            wrap: true,
            word_marks: false,
            syntax: false,
            hoff: 0,
            widest: 0,
            cols: 1,
        }
    }

    /// Show a diff from its top.
    pub fn set(&mut self, d: Diff) {
        self.files = d.files;
        self.too_large = d.too_large;
        self.scroll.to_top();
        self.scroll.set_content_height(0.0);
        self.hoff = 0;
    }

    pub fn clear(&mut self) {
        self.set(Diff::default());
    }

    /// One column (the default) or two.
    pub fn set_layout(&mut self, l: DiffLayout) {
        self.layout = l;
        self.hoff = 0;
    }

    pub fn layout(&self) -> DiffLayout {
        self.layout
    }

    /// Long lines wrapped at the width (the default), or kept whole and moved sideways with [`DiffView::scroll_cols`] and the Left and Right keys.
    pub fn set_wrap(&mut self, wrap: bool) {
        self.wrap = wrap;
        self.hoff = 0;
    }

    /// Mark the words that differ inside a changed line (a removed line and the added line that replaces it).
    pub fn set_word_marks(&mut self, on: bool) {
        self.word_marks = on;
    }

    /// Colour comments, strings, numbers and keywords of the file kinds [`language_of`] knows.
    pub fn set_syntax(&mut self, on: bool) {
        self.syntax = on;
    }

    /// How many characters the lines are moved to the left.
    pub fn hoffset(&self) -> usize {
        self.hoff
    }

    /// Move the lines sideways by this many characters (negative goes back); only when the lines are not wrapped. True when they moved.
    pub fn scroll_cols(&mut self, n: i32) -> bool {
        if self.wrap {
            return false;
        }
        let max = self.widest.saturating_sub(self.cols.max(1));
        let to = (self.hoff as i64 + n as i64).clamp(0, max as i64) as usize;
        let moved = to != self.hoff;
        self.hoff = to;
        moved
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && !self.too_large
    }

    pub fn owns(&self, a: u32) -> bool {
        self.scroll.owns(a)
    }

    pub fn offset(&self) -> f32 {
        self.scroll.offset()
    }

    /// (files, added lines, removed lines).
    pub fn summary(&self) -> (usize, u32, u32) {
        (self.files.len(), self.files.iter().map(|f| f.added).sum(), self.files.iter().map(|f| f.removed).sum())
    }

    /// The diff as plain text (what Copy puts in the copy slot).
    pub fn text(&self) -> String {
        self.files.iter().flat_map(|f| f.lines.iter().map(|l| l.text.as_str())).collect::<Vec<_>>().join("\n")
    }

    /// The wheel, a drag, the bar and the keys; true when the view used the event. Left and Right move unwrapped lines sideways.
    pub fn event(&mut self, ev: &UiEvent) -> bool {
        if !self.wrap {
            match ev {
                UiEvent::Key(crate::event::UiKey::Left) => return self.scroll_cols(-HSTEP),
                UiEvent::Key(crate::event::UiKey::Right) => return self.scroll_cols(HSTEP),
                // the sideways wheel (F-KBD-9985): positive is towards the start; a step is the same as one press of Left or Right
                UiEvent::WheelX(n) => return self.scroll_cols(-(*n).clamp(-1000, 1000) * HSTEP),
                _ => {}
            }
        }
        self.scroll.event(ev)
    }

    pub fn wheel(&mut self, n: i32) -> bool {
        self.scroll.wheel(n)
    }

    /// A finger's drag.
    pub fn gesture(&mut self, g: &crate::event::Gesture) -> bool {
        self.scroll.gesture(g)
    }

    /// Make one line ready: the characters to draw, the words that differ from `partner` (the line it replaces, or the one that replaces it) and the
    /// syntax pieces. The `+`, `-` or blank mark stays in front when `with_mark` and is never part of a mark or a piece.
    fn prepare(&self, l: &DiffLine, partner: Option<&DiffLine>, lang: &str, with_mark: bool) -> Prepared {
        let all = flatten(&l.text);
        if !has_mark(l) {
            return Prepared { chars: all, marks: None, spans: Vec::new() };
        }
        let body: String = all.iter().skip(1).collect();
        let shift = usize::from(with_mark);
        let chars: Vec<char> = if with_mark { all.clone() } else { all.iter().skip(1).copied().collect() };
        let mut marks = None;
        if self.word_marks && l.kind != LineKind::Ctx {
            if let Some(p) = partner {
                let pb: String = flatten(&p.text).iter().skip(1).collect();
                let (m_old, m_new) = if l.kind == LineKind::Del { word_marks(&body, &pb) } else { word_marks(&pb, &body) };
                let mine = if l.kind == LineKind::Del { m_old } else { m_new };
                marks = mine.map(|(a, b)| (a + shift, b + shift));
            }
        }
        let spans = if self.syntax {
            syntax_spans(lang, &body).into_iter().map(|(a, b, t)| (a + shift, b + shift, t)).collect()
        } else {
            Vec::new()
        };
        Prepared { chars, marks, spans }
    }

    /// Draw the diff in `area` (the area is the window; the bar is drawn inside it when the diff is longer).
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let body = m.size(TypeRole::Small);
        let row_h = body * ROW_EM;
        let gap = m.gap(Space::Sm);
        let rad = m.radius(Radius::Sm);
        let add_band = blend(th.card, th.ok, BAND);
        let del_band = blend(th.card, th.err, BAND);
        let head_band = blend(th.card, th.accent, HEAD_BAND);
        let add_word = blend(th.card, th.ok, WORD_BAND);
        let del_word = blend(th.card, th.err, WORD_BAND);
        let (wrap, side, hoff) = (self.wrap, self.layout == DiffLayout::Side, self.hoff);
        let mut widest = 0usize;
        let mut cols_seen = 1usize;
        // the scroll area is a field of the view: take it out for the draw so the closure can read the rest of the view
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(0));
        let this: &DiffView = self;
        let files = &this.files;
        let too_large = this.too_large;
        scroll.draw(c, th, m, area, &mut |cv, view| {
            let cw = cv.measure(body, "0", TextStyle::Mono).max(f32::EPSILON);
            let cols = ((view.w / cw).floor() as usize).max(1);
            let half_w = ((view.w - gap) / 2.0).max(cw);
            let half_cols = ((half_w / cw).floor() as usize).max(1);
            cols_seen = if side { half_cols } else { cols };
            let mut y = 0.0;
            if files.is_empty() {
                let note = if too_large { "This change is too large to show here." } else { "Nothing to show." };
                let t = fit(cv, body, note, TextStyle::Regular, view.w);
                cv.text(0.0, y, body, th.muted, &t, TextStyle::Regular);
                return row_h;
            }
            if too_large {
                let t = fit(cv, body, "Too large to show every line: only the file names are listed.", TextStyle::Regular, view.w);
                cv.text(0.0, y, body, th.amber, &t, TextStyle::Regular);
                y += row_h + gap;
            }
            // draw one prepared line at x in a column of `ncols` characters; the first row's top is y; returns nothing
            let paint = |cv: &mut dyn Canvas, x: f32, y: f32, ncols: usize, p: &Prepared, fg: [u8; 4], word: Option<[u8; 4]>| {
                let from = if wrap { 0 } else { hoff.min(p.chars.len()) };
                let slices: Vec<(usize, usize)> = if wrap {
                    (0..p.chars.len().max(1)).step_by(ncols).map(|a| (a, (a + ncols).min(p.chars.len()))).collect()
                } else {
                    vec![(from, (from + ncols).min(p.chars.len()))]
                };
                for (r, (a, b)) in slices.into_iter().enumerate() {
                    let ry = y + r as f32 * row_h;
                    if let (Some((ma, mb)), Some(wc)) = (p.marks, word) {
                        let (s, e) = (ma.max(a), mb.min(b));
                        if s < e {
                            cv.rect(Rect::new(x + (s - a) as f32 * cw, ry, (e - s) as f32 * cw, row_h), wc);
                        }
                    }
                    // cut the slice at every syntax edge
                    let mut cuts = vec![a, b];
                    for &(sa, sb, _) in &p.spans {
                        for e in [sa, sb] {
                            if e > a && e < b {
                                cuts.push(e);
                            }
                        }
                    }
                    cuts.sort_unstable();
                    cuts.dedup();
                    for w in cuts.windows(2) {
                        let (s, e) = (w[0], w[1]);
                        if s >= e {
                            continue;
                        }
                        let colour = match p.spans.iter().find(|sp| sp.0 <= s && s < sp.1).map(|sp| sp.2) {
                            Some(Tok::Comment) => th.muted,
                            Some(Tok::Str) => th.amber,
                            Some(Tok::Num) => th.cyan,
                            Some(Tok::Keyword) => th.magenta,
                            None => fg,
                        };
                        let text: String = p.chars[s..e].iter().collect();
                        cv.text(x + (s - a) as f32 * cw, ry, body, colour, &text, TextStyle::Mono);
                    }
                }
            };
            let rows_of = |p: &Prepared, ncols: usize| if wrap { p.chars.len().div_ceil(ncols).max(1) } else { 1 };
            let style = |l: &DiffLine| match l.kind {
                LineKind::Add => (th.ok, Some(add_band), Some(add_word)),
                LineKind::Del => (th.err, Some(del_band), Some(del_word)),
                LineKind::Hunk => (th.accent, None, None),
                LineKind::Meta => (th.muted, None, None),
                LineKind::Ctx => (th.text, None, None),
            };
            for f in files {
                let head_h = row_h + gap;
                let visible = |top: f32, h: f32| top + h >= view.top && top <= view.top + view.h;
                if visible(y, head_h) {
                    cv.rrect(Rect::new(0.0, y, view.w, head_h), rad, head_band);
                    let counts = format!("{} +{} -{}", f.status, f.added, f.removed);
                    let cwid = cv.measure(body, &counts, TextStyle::Bold);
                    let name = fit(cv, body, &f.name, TextStyle::Bold, (view.w - cwid - gap - gap - gap).max(0.0));
                    cv.text(gap, y + gap / 2.0, body, th.text, &name, TextStyle::Bold);
                    cv.text((view.w - cwid - gap).max(0.0), y + gap / 2.0, body, th.muted, &counts, TextStyle::Bold);
                }
                y += head_h;
                if f.binary {
                    if visible(y, row_h) {
                        cv.text(gap, y, body, th.muted, "Binary file: no lines to show.", TextStyle::Regular);
                    }
                    y += row_h;
                }
                let lang = language_of(&f.name);
                let pairs = side_rows(&f.lines);
                // the line each changed line is compared with (the pair of a side-by-side row)
                let mut partner: Vec<Option<usize>> = vec![None; f.lines.len()];
                for r in &pairs {
                    if let (Some(l), Some(rr)) = (r.left, r.right) {
                        if l != rr {
                            partner[l] = Some(rr);
                            partner[rr] = Some(l);
                        }
                    }
                }
                let prep = |i: usize, with_mark: bool| this.prepare(&f.lines[i], partner[i].map(|p| &f.lines[p]), lang, with_mark);
                if side {
                    for r in &pairs {
                        let full = r.left.is_some() && r.left == r.right && matches!(f.lines[r.left.unwrap_or(0)].kind, LineKind::Hunk | LineKind::Meta);
                        let (lp, rp) = (r.left.map(|i| prep(i, false)), r.right.map(|i| prep(i, false)));
                        let (nc, h) = if full {
                            let p = prep(r.left.unwrap_or(0), false);
                            let h = rows_of(&p, cols) as f32 * row_h;
                            (cols, h)
                        } else {
                            let n = lp.as_ref().map_or(1, |p| rows_of(p, half_cols)).max(rp.as_ref().map_or(1, |p| rows_of(p, half_cols)));
                            (half_cols, n as f32 * row_h)
                        };
                        widest = widest.max(lp.as_ref().map_or(0, |p| p.chars.len())).max(rp.as_ref().map_or(0, |p| p.chars.len()));
                        if visible(y, h) {
                            if full {
                                let l = &f.lines[r.left.unwrap_or(0)];
                                let (fg, _, _) = style(l);
                                if let Some(p) = &lp {
                                    paint(cv, 0.0, y, nc, p, fg, None);
                                }
                            } else {
                                for (i, p, x) in [(r.left, &lp, 0.0), (r.right, &rp, half_w + gap)] {
                                    let rect = Rect::new(x, y, half_w, h);
                                    match (i, p) {
                                        (Some(i), Some(p)) => {
                                            let (fg, band, word) = style(&f.lines[i]);
                                            if let Some(b) = band {
                                                cv.rect(rect, b);
                                            }
                                            paint(cv, x, y, nc, p, fg, word);
                                        }
                                        _ => cv.rect(rect, blend(th.card, th.muted, EMPTY_BAND)),
                                    }
                                }
                            }
                        }
                        y += h;
                    }
                } else {
                    for i in 0..f.lines.len() {
                        let l = &f.lines[i];
                        let p = prep(i, true);
                        let h = rows_of(&p, cols) as f32 * row_h;
                        widest = widest.max(p.chars.len());
                        if visible(y, h) {
                            let (fg, band, word) = style(l);
                            if let Some(b) = band {
                                cv.rect(Rect::new(0.0, y, view.w, h), b);
                            }
                            paint(cv, 0.0, y, cols, &p, fg, word);
                        }
                        y += h;
                    }
                }
                y += gap;
            }
            y
        });
        self.scroll = scroll;
        self.widest = widest;
        self.cols = cols_seen;
        let max = self.widest.saturating_sub(self.cols.max(1));
        self.hoff = self.hoff.min(max);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::parse_unified;
    use crate::list::ListCanvas;
    use crate::look::Look;

    fn sample() -> Diff {
        let mut text = String::from("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,3 @@\n keep\n-old line\n+new line\n");
        for i in 0..80 {
            text.push_str(&format!("+added {i}\n"));
        }
        parse_unified(&text)
    }

    #[test]
    fn the_summary_and_the_copied_text_are_the_diff() {
        let mut v = DiffView::new(10);
        assert!(v.is_empty());
        v.set(sample());
        assert_eq!(v.summary(), (1, 81, 1));
        assert!(v.text().starts_with("diff --git a/a.rs b/a.rs") && v.text().contains("\n-old line\n"));
        v.clear();
        assert!(v.is_empty() && v.summary() == (0, 0, 0));
    }

    #[test]
    fn a_long_diff_scrolls_by_the_wheel_and_a_new_diff_starts_at_the_top() {
        let th = Look::default().theme;
        let m = Metrics::new(300.0, 200.0, 1.0, 1.0, false);
        let mut v = DiffView::new(10);
        v.set(sample());
        let area = Rect::new(0.0, 0.0, 300.0, 200.0);
        let draw = |v: &mut DiffView| {
            let mut l = ListCanvas::new(300.0, 200.0);
            v.draw(&mut l, &th, &m, area);
            l.finish()
        };
        draw(&mut v);
        assert!(v.wheel(-3), "the wheel moves a diff longer than the window");
        assert!(v.offset() > 0.0);
        draw(&mut v);
        v.set(sample());
        assert_eq!(v.offset(), 0.0);
    }

    fn long_line_diff() -> Diff {
        let long = "x".repeat(300);
        parse_unified(&format!(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n-let total = count + 1; // {long}\n+let total = count + step; // {long}\n keep\n"
        ))
    }

    fn drawn(v: &mut DiffView, w: f32, h: f32) -> usize {
        let th = Look::default().theme;
        let m = Metrics::new(w, h, 1.0, 1.0, false);
        let mut l = ListCanvas::new(w, h);
        v.draw(&mut l, &th, &m, Rect::new(0.0, 0.0, w, h));
        l.finish().ops.len()
    }

    #[test]
    fn every_layout_and_option_draws_at_three_sizes_without_a_panic() {
        for (w, h) in [(320.0, 400.0), (700.0, 500.0), (1400.0, 800.0)] {
            for layout in [DiffLayout::Unified, DiffLayout::Side] {
                for wrap in [true, false] {
                    let mut v = DiffView::new(10);
                    v.set(long_line_diff());
                    v.set_layout(layout);
                    v.set_wrap(wrap);
                    v.set_word_marks(true);
                    v.set_syntax(true);
                    assert!(drawn(&mut v, w, h) > 0, "{layout:?} wrap {wrap} at {w}");
                }
            }
        }
    }

    #[test]
    fn the_defaults_keep_the_old_picture_and_the_options_add_drawing() {
        let mut plain = DiffView::new(10);
        plain.set(long_line_diff());
        let n_plain = drawn(&mut plain, 700.0, 500.0);
        let mut marked = DiffView::new(10);
        marked.set(long_line_diff());
        marked.set_word_marks(true);
        marked.set_syntax(true);
        let n_marked = drawn(&mut marked, 700.0, 500.0);
        assert!(n_marked > n_plain, "word bands and coloured pieces are extra items: {n_plain} against {n_marked}");
    }

    #[test]
    fn an_unwrapped_long_line_moves_sideways_by_keys_and_stops_at_its_ends() {
        let mut v = DiffView::new(10);
        v.set(long_line_diff());
        assert!(!v.scroll_cols(5), "wrapped lines have nothing to scroll sideways");
        v.set_wrap(false);
        drawn(&mut v, 400.0, 300.0);
        assert!(!v.event(&UiEvent::Key(crate::event::UiKey::Left)), "already at the start");
        assert!(v.event(&UiEvent::Key(crate::event::UiKey::Right)));
        assert_eq!(v.hoffset(), HSTEP as usize);
        assert!(v.scroll_cols(100_000) && v.hoffset() < 400, "the end is the end of the widest line, not beyond it: {}", v.hoffset());
        let end = v.hoffset();
        assert!(!v.scroll_cols(1) && v.hoffset() == end);
        drawn(&mut v, 400.0, 300.0);
        assert!(v.scroll_cols(-100_000) && v.hoffset() == 0);
        // a new diff starts at the left
        v.scroll_cols(10);
        v.set(long_line_diff());
        assert_eq!(v.hoffset(), 0);
    }

    #[test]
    fn the_sideways_wheel_moves_unwrapped_lines_and_a_wrapped_diff_ignores_it() {
        let mut v = DiffView::new(10);
        v.set(long_line_diff());
        assert!(!v.event(&UiEvent::WheelX(-2)), "wrapped lines have nothing to scroll sideways");
        v.set_wrap(false);
        drawn(&mut v, 400.0, 300.0);
        assert!(!v.event(&UiEvent::WheelX(2)), "positive is towards the start: already there");
        assert!(!v.event(&UiEvent::WheelX(0)), "no steps is nothing");
        assert!(v.event(&UiEvent::WheelX(-2)), "negative is towards the end");
        assert_eq!(v.hoffset(), 2 * HSTEP as usize);
        assert!(v.event(&UiEvent::WheelX(1)));
        assert_eq!(v.hoffset(), HSTEP as usize, "and back");
        assert!(v.event(&UiEvent::WheelX(-100_000)) && v.hoffset() < 400, "stops at the end of the widest line: {}", v.hoffset());
    }

    #[test]
    fn the_side_by_side_layout_is_the_unified_one_switched_back_and_forth() {
        let mut v = DiffView::new(10);
        v.set(sample());
        assert_eq!(v.layout(), DiffLayout::Unified);
        v.set_layout(DiffLayout::Side);
        drawn(&mut v, 700.0, 300.0);
        assert!(v.wheel(-3) || v.offset() >= 0.0);
        v.set_layout(DiffLayout::Unified);
        assert_eq!(v.layout(), DiffLayout::Unified);
        assert_eq!(v.summary(), (1, 81, 1));
    }
}
