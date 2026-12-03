//! `MultiLine`: a multi-line text input (F-SDK-601) for a chat composer or a notes field. Lines wrap at the width, a caret, a selection (shift and
//! arrows, Ctrl+A, a long press picks a word), the box grows from [`MIN_ROWS`] lines to [`MAX_ROWS`] and then scrolls (wheel, keys, a finger), typing
//! and pasting stop at a maximum number of characters and a notice with the counts says what was left out.
//!
//! ```text
//! let mut t = MultiLine::new(710, "Message");  t.set("a prefill");  t.enter = EnterMode::Send;
//! event(ev):   match t.event(&ev) { Outcome::Submit(text) => { send(text); t.clear() }, Outcome::Copy(s) | Outcome::Cut(s) => clipboard(s),
//!                                   Outcome::PasteWanted => ask the host for the clipboard and give it back as `UiEvent::Text`, _ => {} }
//! wants_keyboard(): t.wants_keyboard()      // true while the box has the focus (a tap on it, or `t.set_focus(true)`)
//! view:        let h = t.height(c, &metrics, w);  t.draw(c, th, &metrics, Rect::new(x, y, w, h))
//! ```
//!
//! Keys: Enter sends and Shift+Enter makes a new line ([`EnterMode::Send`]), or Enter makes a new line and Ctrl+Enter or Shift+Enter sends
//! ([`EnterMode::Newline`]); the app chooses. Shift and Ctrl+Shift only reach an app that says `UiApp::wants_all_keys`. Arrows, Home and End work on
//! the wrapped lines; Ctrl+Left and Ctrl+Right jump a word; Ctrl+A selects all; Ctrl+C and Ctrl+X give the selection back to the app
//! ([`Outcome::Copy`], [`Outcome::Cut`]); Ctrl+V says [`Outcome::PasteWanted`] (the text arrives as `UiEvent::Text`, as typed text and an input
//! method's text do). Tab and Esc are left to the app. The box is one field for the screen reader, named by `label`, holding the text.

use std::collections::HashMap;

use crate::canvas::{Canvas, Hit, Role, TextStyle};
use crate::event::{Gesture, Mods, Phase, Pointer, UiEvent, UiKey};
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Space};
use crate::widgets;

/// The most characters of one message that can be typed or pasted unless the app says otherwise.
pub const DEFAULT_MAX: usize = 20_000;
/// Lines the box shows when it is empty, and the most it grows to before it scrolls.
pub const MIN_ROWS: usize = 3;
pub const MAX_ROWS: usize = 10;
/// Heartbeats for one half of the caret's blink (the host beats about 30 times a second).
const BLINK_TICKS: u32 = 15;
/// The longest text the screen reader is given as the field's value.
const A11Y_VALUE: usize = 2000;
const A_BOX: u32 = 0;
/// How many action numbers a multi-line input uses from its base.
pub const ACTIONS: u32 = 4;
/// The most undo steps kept (F-SDK-601, 2026-12-02): the oldest is dropped over this, so a long session holds at most this many copies of the text
/// (at most `DEFAULT_MAX` characters each unless the app raised the limit).
pub const HISTORY_STEPS: usize = 100;

/// What the last edit was, so a run of the same kind is one undo step (a word typed, a run of backspaces); any other edit or a caret move ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Typing,
    Erasing,
}

/// What Enter does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterMode {
    /// Enter sends, Shift+Enter makes a new line (a chat).
    Send,
    /// Enter makes a new line, Ctrl+Enter and Shift+Enter send (a notes field).
    Newline,
}

/// What an event meant for the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not the box's: the app handles it (Tab, Esc, a key of its own, an event that is not for the box).
    Ignored,
    /// Used, and nothing changed the text (a caret move, a scroll, a focus).
    Used,
    /// The text changed.
    Edited,
    /// The person asked to send this text (it is still in the box until the app calls [`MultiLine::clear`]).
    Submit(String),
    /// Ctrl+C: put this on the clipboard.
    Copy(String),
    /// Ctrl+X: put this on the clipboard (it is already out of the box).
    Cut(String),
    /// Ctrl+V: give the clipboard's text back as `UiEvent::Text`.
    PasteWanted,
}

impl Outcome {
    /// `Edited` when an undo or redo changed the text, else `Used` (the key was the box's all the same).
    fn from_changed(changed: bool) -> Outcome {
        if changed {
            Outcome::Edited
        } else {
            Outcome::Used
        }
    }
}

pub struct MultiLine {
    base: u32,
    /// The name the screen reader says.
    pub label: String,
    /// Shown dimmed while the box is empty.
    pub placeholder: String,
    pub enter: EnterMode,
    pub min_rows: usize,
    pub max_rows: usize,
    chars: Vec<char>,
    max: usize,
    cur: usize,
    anchor: Option<usize>,
    /// The first line shown.
    top: usize,
    /// The wrapped lines as (first char, one past the last char of the line's text).
    lines: Vec<(usize, usize)>,
    focus: bool,
    blink: u32,
    /// What the last edit did not take: (characters offered in all, the limit).
    cut: Option<(usize, usize)>,
    want_col: Option<usize>,
    /// The pixel column the caret keeps across lines (F-SDK-601, 2026-12-02): the width of the line's text before the caret. `None` until the box has
    /// been drawn once (the character widths are known then); `want_col` is the fallback.
    want_px: Option<f32>,
    follow: bool,
    cw: HashMap<char, f32>,
    cw_size: f32,
    laid: (u32, u32, u64),
    ver: u64,
    /// Where the box was drawn last, its line height and padding (a press maps back through these).
    area: Rect,
    line_h: f32,
    pad: f32,
    rows_shown: usize,
    drag_from: Option<usize>,
    /// A stretch lit as it is read aloud (character offsets), drawn under the text like a selection and kept in view.
    mark: Option<(usize, usize)>,
    /// Undo and redo (F-SDK-601): the text and caret before each step, newest last.
    undo: Vec<(Vec<char>, usize)>,
    redo: Vec<(Vec<char>, usize)>,
    run: Option<Run>,
    /// A mouse button is held inside the box (its drag selects).
    mouse_down: bool,
    /// F-SDK-7801 (visual): the visual boundary the caret stands on after an arrow on a line with right-to-left letters, as (caret place, boundary);
    /// valid only while the caret is still at that place.
    vis: Option<(usize, usize)>,
    /// F-SDK-7801 (W6-1): the width the lines are laid out in at the last drawing; a right-to-left paragraph is aligned against its right edge.
    avail_w: f32,
}

impl MultiLine {
    pub fn new(action_base: u32, label: &str) -> MultiLine {
        MultiLine {
            base: action_base,
            label: label.into(),
            placeholder: String::new(),
            enter: EnterMode::Send,
            min_rows: MIN_ROWS,
            max_rows: MAX_ROWS,
            chars: Vec::new(),
            max: DEFAULT_MAX,
            cur: 0,
            anchor: None,
            top: 0,
            lines: vec![(0, 0)],
            focus: false,
            blink: 0,
            cut: None,
            want_col: None,
            want_px: None,
            follow: true,
            cw: HashMap::new(),
            cw_size: 0.0,
            laid: (0, 0, u64::MAX),
            ver: 0,
            area: Rect::default(),
            line_h: 1.0,
            pad: 0.0,
            rows_shown: MIN_ROWS,
            drag_from: None,
            mark: None,
            undo: Vec::new(),
            redo: Vec::new(),
            run: None,
            mouse_down: false,
            vis: None,
            avail_w: 0.0,
        }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    /// The most characters the box takes (at least 1). Text that is longer is cut and the notice says so.
    pub fn set_max(&mut self, max: usize) {
        self.max = max.max(1);
        if self.chars.len() > self.max {
            let n = self.chars.len();
            self.chars.truncate(self.max);
            self.cur = self.cur.min(self.chars.len());
            self.anchor = None;
            self.cut = Some((n, self.max));
            self.edited();
        }
    }

    pub fn max(&self) -> usize {
        self.max
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Replace the text (a draft, a prefill). The caret goes to the end; what does not fit is left out and the notice says so.
    pub fn set(&mut self, t: &str) {
        let all = clean(t);
        let n = all.len();
        self.chars = all.into_iter().take(self.max).collect();
        self.cut = (n > self.max).then_some((n, self.max));
        self.forget_history();
        self.cur = self.chars.len();
        self.anchor = None;
        self.top = 0;
        self.follow = true;
        self.edited();
    }

    /// Empty the box (after a send).
    pub fn clear(&mut self) {
        self.forget_history();
        self.chars.clear();
        self.cur = 0;
        self.anchor = None;
        self.top = 0;
        self.cut = None;
        self.follow = true;
        self.edited();
    }

    pub fn set_focus(&mut self, on: bool) {
        self.focus = on;
        self.blink = 0;
    }

    pub fn focus(&self) -> bool {
        self.focus
    }

    /// For `UiApp::wants_keyboard`: the box has the focus, so a touch shell raises its keyboard.
    pub fn wants_keyboard(&self) -> bool {
        self.focus
    }

    /// The caret as a character number.
    /// Light a stretch of the text (characters `from` to `to`, a sentence being read), or put the light out with `None`. A new stretch scrolls into view
    /// unless the person scrolled away from it since.
    pub fn set_mark(&mut self, mark: Option<(usize, usize)>) {
        let mark = mark.map(|(a, b)| (a.min(self.chars.len()), b.min(self.chars.len()))).filter(|(a, b)| a < b);
        if mark != self.mark {
            self.mark = mark;
            self.follow = true;
        }
    }

    /// The stretch that is lit, when one is.
    pub fn mark(&self) -> Option<(usize, usize)> {
        self.mark
    }

    pub fn caret(&self) -> usize {
        self.cur
    }

    /// The selected characters as (from, to), or none.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        (a != self.cur).then(|| (a.min(self.cur), a.max(self.cur)))
    }

    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection()?;
        Some(self.chars[a..b].iter().collect())
    }

    /// How many lines the text takes at the width of the last layout.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// The first line shown.
    pub fn top_line(&self) -> usize {
        self.top
    }

    /// The notice for the screen reader and the screen: the counts when text was left out or the box is nearly full.
    pub fn notice(&self) -> Option<String> {
        if let Some((n, max)) = self.cut {
            return Some(format!("{} of {} characters fit: {} left out", thousands(max), thousands(n), thousands(n - max.min(n))));
        }
        (self.chars.len() * 5 >= self.max * 4).then(|| format!("{} of {} characters", thousands(self.chars.len()), thousands(self.max)))
    }

    fn edited(&mut self) {
        self.ver += 1;
        self.want_col = None;
        self.want_px = None;
        self.blink = 0;
        self.lines = logical_lines(&self.chars);
        self.laid.2 = u64::MAX;
    }

    // ---- undo and redo (F-SDK-601, 2026-12-02) ----

    /// The app's own text (`set`, `clear`) starts a new history: what the app wrote is not the person's edit to undo.
    fn forget_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.run = None;
    }

    /// Keep the text and caret before an edit. A `kind` the same as the run in progress is part of the same step and keeps nothing; a new edit
    /// forgets what could be redone.
    fn snap(&mut self, kind: Option<Run>) {
        if kind.is_some() && self.run == kind {
            return;
        }
        self.undo.push((self.chars.clone(), self.cur));
        if self.undo.len() > HISTORY_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.run = kind;
    }

    fn restore(&mut self, (chars, cur): (Vec<char>, usize)) {
        self.chars = chars;
        self.cur = cur.min(self.chars.len());
        self.anchor = None;
        self.follow = true;
        self.run = None;
        self.edited();
    }

    /// Take back the last step (Ctrl+Z). False when there is nothing to take back.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push((self.chars.clone(), self.cur));
                self.restore(prev);
                true
            }
            None => false,
        }
    }

    /// Put back what an undo took (Ctrl+Y, Ctrl+Shift+Z). False when there is nothing to put back.
    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push((self.chars.clone(), self.cur));
                self.restore(next);
                true
            }
            None => false,
        }
    }

    // ---- editing ----

    fn delete_selection(&mut self) -> bool {
        if let Some((a, b)) = self.selection() {
            self.chars.drain(a..b);
            self.cur = a;
            self.anchor = None;
            true
        } else {
            self.anchor = None;
            false
        }
    }

    /// Put `s` at the caret (over the selection). What does not fit is left out. Returns whether the text changed.
    pub fn insert(&mut self, s: &str) -> bool {
        let add = clean(s);
        if self.selection().is_some() || (!add.is_empty() && self.chars.len() < self.max) {
            let single = add.len() == 1 && self.selection().is_none();
            self.snap(single.then_some(Run::Typing));
        }
        let had = self.delete_selection();
        if add.is_empty() {
            if had {
                self.edited();
            }
            return had;
        }
        let room = self.max.saturating_sub(self.chars.len());
        let offered = add.len();
        self.cut = (offered > room).then_some((self.chars.len() + offered, self.max));
        let take = offered.min(room);
        self.chars.splice(self.cur..self.cur, add.into_iter().take(take));
        self.cur += take;
        self.follow = true;
        self.edited();
        take > 0 || had
    }

    /// F-SDK-7801 (visual): where the caret goes for the arrow that points left (`right` false) or right, by what is seen on a line with right-to-left
    /// letters: its new place and the visual boundary it stands on. `None` means "go by the logical order as before": the line has no such letter, or
    /// the key leaves the line at an edge that holds the line's logical start. At an edge that holds the logical end the caret stays where it is.
    fn visual_step(&self, right: bool) -> Option<(usize, usize)> {
        let li = self.line_of(self.cur);
        let v = self.visual_of(li)?;
        let (s, e) = self.lines[li];
        let at = self.cur.clamp(s, e);
        let from = match self.vis {
            Some((p, b)) if p == self.cur => b.min(v.order.len()),
            _ => v.boundary(at),
        };
        match v.step_from(from, right) {
            Some(r) => Some(r),
            None if v.edge_is_rtl(right) => Some((self.cur, from)),
            None => None,
        }
    }

    fn word_start(&self, from: usize) -> usize {
        let mut i = from;
        while i > 0 && self.chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !self.chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn word_end(&self, from: usize) -> usize {
        let n = self.chars.len();
        let mut i = from;
        while i < n && self.chars[i].is_whitespace() {
            i += 1;
        }
        while i < n && !self.chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    fn move_to(&mut self, p: usize, extend: bool) {
        let p = cluster_snap(&self.chars, p);
        if extend {
            self.anchor.get_or_insert(self.cur);
        } else {
            self.anchor = None;
        }
        self.cur = p;
        self.vis = None;
        self.follow = true;
        self.blink = 0;
        self.run = None;
    }

    /// The line the caret is on: the last whose first char is at or before it.
    fn line_of(&self, pos: usize) -> usize {
        self.lines.iter().rposition(|&(s, _)| s <= pos).unwrap_or(0)
    }

    fn vertical(&mut self, d: i64, extend: bool) {
        let li = self.line_of(self.cur) as i64;
        let to = li + d;
        if to < 0 || to >= self.lines.len() as i64 {
            // at the first or last line the caret goes to the start or the end, as in other fields
            let p = if to < 0 { 0 } else { self.chars.len() };
            self.move_to(p, extend);
            self.want_col = None;
            self.want_px = None;
            return;
        }
        let (ls, _) = self.lines[li as usize];
        let (s, e) = self.lines[to as usize];
        // the pixel column when the letters' widths are known (the box was drawn), else the character column
        let known = self.chars.iter().all(|c| *c == '\n' || self.cw.contains_key(c));
        // F-SDK-7801 (W6-1): when the line left or the line entered holds right-to-left letters the column is the x that is SEEN (a right-to-left
        // paragraph is aligned to the right, its letters stand in the order drawn), so the caret lands on the nearest edge there
        let seen_to = if known && !self.cw.is_empty() { self.visual_of(to as usize) } else { None };
        let seen_from = known && !self.cw.is_empty() && self.visual_of(li as usize).is_some();
        let target = if seen_to.is_some() || seen_from {
            let px = self.want_px.unwrap_or_else(|| self.x_of(li as usize, self.cur));
            self.want_px = Some(px);
            match seen_to {
                Some(v) => v.pos_at(px).clamp(s, e),
                None => {
                    let mut acc = 0.0;
                    let mut at = e;
                    for (i, ch) in self.chars[s..e].iter().enumerate() {
                        let w = self.cw.get(ch).copied().unwrap_or(0.0);
                        if px < acc + w / 2.0 {
                            at = s + i;
                            break;
                        }
                        acc += w;
                    }
                    at
                }
            }
        } else if known && !self.cw.is_empty() {
            let px = self.want_px.unwrap_or_else(|| self.chars[ls..self.cur].iter().map(|c| self.cw.get(c).copied().unwrap_or(0.0)).sum());
            let mut acc = 0.0;
            let mut at = e;
            for (i, ch) in self.chars[s..e].iter().enumerate() {
                let w = self.cw.get(ch).copied().unwrap_or(0.0);
                if px < acc + w / 2.0 {
                    at = s + i;
                    break;
                }
                acc += w;
            }
            self.want_px = Some(px);
            at
        } else {
            let col = self.want_col.unwrap_or(self.cur - ls);
            self.want_col = Some(col);
            (s + col).min(e)
        };
        let (keep_col, keep_px) = (self.want_col, self.want_px);
        self.move_to(target, extend);
        // a move to a line keeps the column it was asked to keep
        self.want_col = keep_col;
        self.want_px = keep_px;
    }

    /// A key without modifiers.
    pub fn key(&mut self, k: UiKey) -> Outcome {
        self.key_mod(k, Mods::NONE)
    }

    /// A key with the modifiers held.
    pub fn key_mod(&mut self, k: UiKey, m: Mods) -> Outcome {
        if m.alt {
            return Outcome::Ignored;
        }
        let ext = m.shift;
        match k {
            UiKey::Char(c) if m.ctrl => match c.to_ascii_lowercase() {
                'z' if m.shift => Outcome::from_changed(self.redo()),
                'z' => Outcome::from_changed(self.undo()),
                'y' => Outcome::from_changed(self.redo()),
                'a' => {
                    self.run = None;
                    self.anchor = Some(0);
                    self.cur = self.chars.len();
                    self.follow = true;
                    Outcome::Used
                }
                'c' => self.selected_text().map_or(Outcome::Used, Outcome::Copy),
                'x' => match self.selected_text() {
                    Some(s) => {
                        self.snap(None);
                        self.delete_selection();
                        self.edited();
                        Outcome::Cut(s)
                    }
                    None => Outcome::Used,
                },
                'v' => Outcome::PasteWanted,
                _ => Outcome::Ignored,
            },
            UiKey::Char(c) => {
                if c.is_control() {
                    return Outcome::Ignored;
                }
                if self.insert(&c.to_string()) {
                    Outcome::Edited
                } else {
                    Outcome::Used
                }
            }
            UiKey::Enter => {
                let send = match self.enter {
                    EnterMode::Send => !m.shift && !m.ctrl,
                    EnterMode::Newline => m.shift || m.ctrl,
                };
                if send {
                    if self.chars.iter().all(|c| c.is_whitespace()) {
                        return Outcome::Used;
                    }
                    return Outcome::Submit(self.text());
                }
                self.insert("\n");
                Outcome::Edited
            }
            UiKey::Backspace => {
                if self.selection().is_some() || self.cur > 0 {
                    self.snap(if self.selection().is_some() || m.ctrl { None } else { Some(Run::Erasing) });
                }
                if !self.delete_selection() {
                    if self.cur == 0 {
                        return Outcome::Used;
                    }
                    let from = if m.ctrl { self.word_start(self.cur) } else { cluster_before(&self.chars, self.cur) };
                    self.chars.drain(from..self.cur);
                    self.cur = from;
                }
                self.follow = true;
                self.edited();
                Outcome::Edited
            }
            UiKey::Delete => {
                if self.selection().is_some() || self.cur < self.chars.len() {
                    self.snap(if self.selection().is_some() || m.ctrl { None } else { Some(Run::Erasing) });
                }
                if !self.delete_selection() {
                    if self.cur >= self.chars.len() {
                        return Outcome::Used;
                    }
                    let to = if m.ctrl { self.word_end(self.cur) } else { cluster_after(&self.chars, self.cur) };
                    self.chars.drain(self.cur..to);
                }
                self.follow = true;
                self.edited();
                Outcome::Edited
            }
            UiKey::Left => {
                let p = match (self.selection(), ext) {
                    (Some((a, _)), false) => a,
                    _ if m.ctrl => self.word_start(self.cur),
                    _ => self.visual_step(false).map_or_else(|| cluster_before(&self.chars, self.cur), |(p, _)| p),
                };
                let vis = self.visual_step(false).filter(|_| self.selection().is_none() || ext && !m.ctrl);
                self.move_to(p, ext);
                self.vis = vis.filter(|&(p2, _)| p2 == self.cur && !m.ctrl);
                self.want_col = None;
                self.want_px = None;
                Outcome::Used
            }
            UiKey::Right => {
                let p = match (self.selection(), ext) {
                    (Some((_, b)), false) => b,
                    _ if m.ctrl => self.word_end(self.cur),
                    _ => self.visual_step(true).map_or_else(|| cluster_after(&self.chars, self.cur), |(p, _)| p),
                };
                let vis = self.visual_step(true).filter(|_| self.selection().is_none() || ext && !m.ctrl);
                self.move_to(p, ext);
                self.vis = vis.filter(|&(p2, _)| p2 == self.cur && !m.ctrl);
                self.want_col = None;
                self.want_px = None;
                Outcome::Used
            }
            UiKey::Up => {
                self.vertical(-1, ext);
                Outcome::Used
            }
            UiKey::Down => {
                self.vertical(1, ext);
                Outcome::Used
            }
            UiKey::PageUp | UiKey::PageDown => {
                let d = self.rows_shown.max(1) as i64;
                self.vertical(if k == UiKey::PageUp { -d } else { d }, ext);
                Outcome::Used
            }
            UiKey::Home => {
                // F-SDK-7801 (W6-1): on a line with right-to-left letters Home goes to the left edge that is seen
                let li = self.line_of(self.cur);
                let edge = if m.ctrl { None } else { self.visual_of(li).map(|v| v.edge_pos(false)) };
                let p = if m.ctrl { 0 } else { edge.map_or(self.lines[li].0, |(p, _)| p) };
                self.move_to(p, ext);
                self.vis = edge.filter(|&(p2, _)| p2 == self.cur);
                self.want_col = None;
                self.want_px = None;
                Outcome::Used
            }
            UiKey::End => {
                let li = self.line_of(self.cur);
                let edge = if m.ctrl { None } else { self.visual_of(li).map(|v| v.edge_pos(true)) };
                let p = if m.ctrl { self.chars.len() } else { edge.map_or(self.lines[li].1, |(p, _)| p) };
                self.move_to(p, ext);
                self.vis = edge.filter(|&(p2, _)| p2 == self.cur);
                self.want_col = None;
                self.want_px = None;
                Outcome::Used
            }
            _ => Outcome::Ignored,
        }
    }

    /// Scroll by `n` lines (the wheel: positive is towards the start). The box stops following the caret until the next edit or caret move.
    pub fn wheel(&mut self, n: i32) -> bool {
        let max = self.lines.len().saturating_sub(self.rows_shown.max(1));
        self.top = (self.top as i64 - n as i64).clamp(0, max as i64) as usize;
        self.follow = false;
        true
    }

    /// Where a point in the pane falls in the text, from the last draw.
    fn pos_at(&self, x: f32, y: f32) -> usize {
        let row = ((y - self.area.y - self.pad) / self.line_h.max(1.0)).floor().max(0.0) as usize;
        let li = (self.top + row).min(self.lines.len() - 1);
        let (s, e) = self.lines[li];
        if let Some(v) = self.visual_of(li) {
            return v.pos_at(x - (self.area.x + self.pad));
        }
        let mut acc = 0.0;
        let x0 = self.area.x + self.pad;
        for (i, ch) in self.chars[s..e].iter().enumerate() {
            let w = self.cw.get(ch).copied().unwrap_or(0.0);
            if x < x0 + acc + w / 2.0 {
                return s + i;
            }
            acc += w;
        }
        e
    }

    /// The mouse (pointer id 0, for an app that says `UiApp::wants_pointer`): a press in the box puts the caret there and gives it the focus, a move
    /// with the button held selects from the press to the pointer (and the box follows), the lift ends it and keeps the selection. The right button
    /// and fingers are not handled here (a finger scrolls by `gesture`). True when the event was the box's.
    pub fn pointer(&mut self, p: &Pointer) -> bool {
        if p.id != 0 {
            return false;
        }
        match p.phase {
            Phase::Down if self.area.contains(p.x, p.y) => {
                self.focus = true;
                let pos = self.pos_at(p.x, p.y);
                self.move_to(pos, false);
                self.mouse_down = true;
                true
            }
            Phase::Move if self.mouse_down => {
                let pos = self.pos_at(p.x, p.y);
                self.move_to(pos, true);
                true
            }
            Phase::Up | Phase::Cancel if self.mouse_down => {
                self.mouse_down = false;
                true
            }
            _ => false,
        }
    }

    /// A finger's gesture: a tap puts the caret there (and gives the box the focus), a long press picks the word, a drag scrolls the lines. True
    /// when it was the box's.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        match *g {
            Gesture::Tap { x, y } if self.area.contains(x, y) => {
                self.focus = true;
                let p = self.pos_at(x, y);
                self.move_to(p, false);
                true
            }
            Gesture::LongPress { x, y } if self.area.contains(x, y) => {
                self.focus = true;
                let p = self.pos_at(x, y);
                if self.chars.is_empty() {
                    return true;
                }
                let mut i = p.min(self.chars.len() - 1);
                if self.chars[i].is_whitespace() && i > 0 {
                    i -= 1;
                }
                let (mut a, mut b) = (i, i);
                while a > 0 && !self.chars[a - 1].is_whitespace() {
                    a -= 1;
                }
                while b < self.chars.len() && !self.chars[b].is_whitespace() {
                    b += 1;
                }
                self.anchor = Some(a);
                self.cur = b;
                self.follow = false;
                true
            }
            Gesture::DragStart { x, y } => {
                self.drag_from = self.area.contains(x, y).then_some(self.top);
                self.drag_from.is_some()
            }
            Gesture::Drag { dy, .. } | Gesture::DragEnd { dy, .. } => match self.drag_from {
                Some(from) => {
                    let rows = (-dy / self.line_h.max(1.0)).round() as i64;
                    let max = self.lines.len().saturating_sub(self.rows_shown.max(1));
                    self.top = (from as i64 + rows).clamp(0, max as i64) as usize;
                    self.follow = false;
                    if matches!(g, Gesture::DragEnd { .. }) {
                        self.drag_from = None;
                    }
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// One call for every event the box cares about: keys, text, wheel, gestures, a tap on its hit region, the heartbeat (the caret's blink).
    pub fn event(&mut self, ev: &UiEvent) -> Outcome {
        match ev {
            UiEvent::Key(k) if self.focus => self.key(*k),
            UiEvent::KeyMod(k, m) if self.focus => self.key_mod(*k, *m),
            UiEvent::Text(t) if self.focus => {
                if self.insert(t) {
                    Outcome::Edited
                } else {
                    Outcome::Used
                }
            }
            UiEvent::Wheel(n) => {
                if self.area.w > 0.0 {
                    self.wheel(*n);
                    Outcome::Used
                } else {
                    Outcome::Ignored
                }
            }
            UiEvent::Pointer(p) => {
                if self.pointer(p) {
                    Outcome::Used
                } else {
                    Outcome::Ignored
                }
            }
            UiEvent::Gesture(g) => {
                if self.gesture(g) {
                    Outcome::Used
                } else {
                    Outcome::Ignored
                }
            }
            UiEvent::Action(a) if self.owns(*a) => {
                self.focus = true;
                Outcome::Used
            }
            UiEvent::Tick => {
                self.blink = self.blink.wrapping_add(1);
                Outcome::Ignored
            }
            _ => Outcome::Ignored,
        }
    }

    // ---- layout and drawing ----

    fn size(m: &Metrics) -> f32 {
        m.size(TypeRole::Body)
    }

    fn pad_of(m: &Metrics) -> f32 {
        m.gap(Space::Md) + m.gap(Space::Xxs)
    }

    fn layout(&mut self, c: &mut dyn Canvas, size: f32, width: f32) {
        let key = (width.max(0.0).to_bits(), size.to_bits(), self.ver);
        if self.laid == key {
            return;
        }
        if self.cw_size != size {
            self.cw.clear();
            self.cw_size = size;
        }
        for &ch in &self.chars {
            if ch != '\n' && !self.cw.contains_key(&ch) {
                let w = c.measure(size, &ch.to_string(), TextStyle::Regular);
                self.cw.insert(ch, w);
            }
        }
        let w_of = |ch: char| self.cw.get(&ch).copied().unwrap_or(0.0);
        let max_w = width.max(size);
        let mut lines = Vec::new();
        let mut seg = 0;
        let n = self.chars.len();
        loop {
            let end = self.chars[seg..].iter().position(|&c| c == '\n').map_or(n, |p| seg + p);
            // wrap chars[seg..end]
            let (mut start, mut acc, mut brk) = (seg, 0.0f32, None::<usize>);
            let mut i = seg;
            while i < end {
                let cw = w_of(self.chars[i]);
                if acc + cw > max_w && i > start {
                    let cut = brk.filter(|&b| b > start).unwrap_or(i);
                    lines.push((start, cut));
                    start = cut;
                    acc = self.chars[start..i].iter().map(|&c| w_of(c)).sum();
                    brk = self.chars[start..i].iter().rposition(|&c| c == ' ').map(|p| start + p + 1);
                }
                if self.chars[i] == ' ' {
                    brk = Some(i + 1);
                }
                acc += cw;
                i += 1;
            }
            lines.push((start, end));
            if end >= n {
                break;
            }
            seg = end + 1;
        }
        self.lines = lines;
        self.laid = key;
    }

    fn rows_for(&self, lines: usize) -> usize {
        lines.clamp(self.min_rows.max(1), self.max_rows.max(self.min_rows).max(1))
    }

    /// The height the box and its notice need at this width (the box grows with its lines up to `max_rows`).
    pub fn height(&mut self, c: &mut dyn Canvas, m: &Metrics, width: f32) -> f32 {
        let (size, pad) = (Self::size(m), Self::pad_of(m));
        self.layout(c, size, (width - 2.0 * pad - m.gap(Space::Sm)).max(0.0));
        let lh = m.leading(size);
        let boxh = (self.rows_for(self.lines.len()) as f32 * lh + 2.0 * pad).max(m.control_h());
        boxh + self.notice_h(m)
    }

    fn notice_h(&self, m: &Metrics) -> f32 {
        if self.notice().is_some() {
            m.size(TypeRole::Caption) + m.gap(Space::Xs)
        } else {
            0.0
        }
    }

    /// F-SDK-7801 (visual): the line in its visual order when it holds a right-to-left letter (None: the line is left to right and keeps the old
    /// code path). The widths are the ones measured at the last drawing.
    fn visual_of(&self, li: usize) -> Option<crate::multiline_bidi::Visual> {
        let (s, e) = *self.lines.get(li)?;
        let mut v = crate::multiline_bidi::visual(&self.chars, s, e, &|c| self.cw.get(&c).copied().unwrap_or(0.0))?;
        // F-SDK-7801 (W6-1): a right-to-left paragraph is aligned against the right edge of the box
        if v.rtl_base && self.avail_w > 0.0 {
            let dx = self.avail_w - v.width();
            v.shift(dx);
        }
        Some(v)
    }

    fn x_of(&self, li: usize, pos: usize) -> f32 {
        let (s, e) = self.lines[li];
        if let Some(v) = self.visual_of(li) {
            if let Some((p, b)) = self.vis.filter(|&(p, _)| p == pos && li == self.line_of(self.cur)) {
                let _ = p;
                return v.boundary_x(b);
            }
            return v.caret_x(pos.clamp(s, e));
        }
        self.chars[s..pos.clamp(s, e)].iter().map(|c| self.cw.get(c).copied().unwrap_or(0.0)).sum()
    }

    /// Draw in `area` (take its height from [`MultiLine::height`] to let the box grow). Returns the rectangle of the box itself.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) -> Rect {
        let (size, pad) = (Self::size(m), Self::pad_of(m));
        let lh = m.leading(size);
        let nh = self.notice_h(m);
        let bar = m.gap(Space::Sm);
        self.layout(c, size, (area.w - 2.0 * pad - bar).max(0.0));
        self.avail_w = (area.w - 2.0 * pad - bar).max(0.0);
        let want = (self.rows_for(self.lines.len()) as f32 * lh + 2.0 * pad).max(m.control_h());
        let boxr = Rect::new(area.x, area.y, area.w, want.min((area.h - nh).max(m.control_h())).max(m.control_h()));
        widgets::input_box(c, th, m, boxr, self.focus);
        let rows = (((boxr.h - 2.0 * pad) / lh).floor() as usize).max(1);
        self.rows_shown = rows;
        self.line_h = lh;
        self.pad = pad;
        self.area = boxr;
        let nl = self.lines.len();
        // the lit sentence is what the box follows while one is lit; else the caret
        let cl = self.line_of(self.mark.map_or(self.cur, |m| m.0));
        if self.follow {
            if cl < self.top {
                self.top = cl;
            } else if cl >= self.top + rows {
                self.top = cl + 1 - rows;
            }
        }
        self.top = self.top.min(nl.saturating_sub(rows));
        let (x0, y0) = (boxr.x + pad, boxr.y + pad);
        let inner = Rect::new(boxr.x + 1.0, boxr.y + 1.0, (boxr.w - 2.0).max(0.0), (boxr.h - 2.0).max(0.0));
        let (top, sel, cur, focus, blink_on) = (self.top, self.selection(), self.cur, self.focus, (self.blink / BLINK_TICKS) % 2 == 0);
        let mark = self.mark;
        let mut pieces: Vec<(f32, f32, String)> = Vec::new();
        let mut rects: Vec<Rect> = Vec::new();
        let mut lit: Vec<Rect> = Vec::new();
        let mut caret = None;
        for (k, li) in (top..nl.min(top + rows)).enumerate() {
            let y = y0 + k as f32 * lh;
            let (s, e) = self.lines[li];
            // a right-to-left paragraph starts where its letters start (aligned to the right edge), any other line at the left edge
            let off = self.visual_of(li).filter(|v| v.rtl_base).map_or(0.0, |v| v.left());
            pieces.push((off, y, self.chars[s..e].iter().collect()));
            if let Some((a, b)) = mark {
                if a <= e && b > s {
                    if let Some(v) = self.visual_of(li) {
                        for (f, t) in v.spans(a.max(s), b.min(e)) {
                            lit.push(Rect::new(x0 + f, y, t - f, lh));
                        }
                    } else {
                        let (from, to) = (self.x_of(li, a.max(s)), self.x_of(li, b.min(e)));
                        if to > from {
                            lit.push(Rect::new(x0 + from, y, to - from, lh));
                        }
                    }
                }
            }
            if let Some((a, b)) = sel {
                if a <= e && b > s {
                    let (lo, hi) = (a.max(s), b.min(e));
                    if let Some(v) = self.visual_of(li) {
                        // F-SDK-7801 (visual): the stretches the selected characters take on the screen
                        for (f, t) in v.spans(lo, hi) {
                            rects.push(Rect::new(x0 + f, y, t - f, lh));
                        }
                    }
                    let from = self.x_of(li, lo);
                    let mut to = self.x_of(li, hi);
                    // the line break itself is selected: a little extra shows it
                    if b > e && self.lines.get(li + 1).is_some_and(|n| n.0 > e) {
                        to += size / 3.0;
                    }
                    if to > from && self.visual_of(li).is_none() {
                        rects.push(Rect::new(x0 + from, y, to - from, lh));
                    }
                }
            }
            if li == self.line_of(cur) {
                caret = Some(Rect::new(x0 + self.x_of(li, cur), y, m.line(Line::Thick), lh));
            }
        }
        let empty = self.chars.is_empty();
        let ph = self.placeholder.clone();
        c.clipped(inner, &mut |c| {
            for r in &lit {
                c.rect(*r, th.card_sel);
            }
            for r in &rects {
                c.rect(*r, th.card_sel);
            }
            if empty && !ph.is_empty() {
                c.text(x0, y0, size, th.dim, &ph, TextStyle::Regular);
            }
            for (off, y, s) in &pieces {
                if !s.is_empty() {
                    c.text(x0 + *off, *y, size, th.text, s, TextStyle::Regular);
                }
            }
            if focus && blink_on {
                if let Some(r) = caret {
                    c.rect(r, th.accent);
                }
            }
        });
        // the scroll bar, when the text is longer than the box
        if nl > rows {
            let track = Rect::new(boxr.right() - bar, boxr.y + pad / 2.0, bar / 2.0, (boxr.h - pad).max(0.0));
            let th_h = (track.h * rows as f32 / nl as f32).max(m.line(Line::Thick) * 2.0).min(track.h);
            let ty = track.y + (track.h - th_h) * self.top as f32 / (nl - rows).max(1) as f32;
            c.rrect(Rect::new(track.x, ty, track.w, th_h), track.w / 2.0, th.muted);
        }
        let mut value: String = self.chars.iter().take(A11Y_VALUE).collect();
        if self.chars.len() > A11Y_VALUE {
            value.push('\u{2026}');
        }
        let name = if self.label.trim().is_empty() { "Text".to_string() } else { self.label.clone() };
        c.hit(boxr, Hit { action: self.base + A_BOX, name, role: Role::Field, state: 0, value });
        if let Some(n) = self.notice() {
            let cs = m.size(TypeRole::Caption);
            let r = Rect::new(area.x, boxr.bottom() + m.gap(Space::Xs), area.w, cs);
            let ink = if self.cut.is_some() { th.err } else { th.dim };
            let t = crate::canvas::fit(c, cs, &n, TextStyle::Regular, r.w);
            c.text(r.x, r.y, cs, ink, &t, TextStyle::Regular);
            c.hit(r, Hit::new(self.base + A_BOX + 1, n, Role::Text));
        }
        boxr
    }
}

/// Text as the box keeps it: line breaks as `\n`, a tab as four spaces, no other control characters.
fn clean(s: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push('\n');
            }
            '\t' => out.extend([' '; 4]),
            c if c.is_control() && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

/// F-SDK-7801 (2026-12-03): a character that joins the one before it into one unit for the caret and delete: combining marks, variation
/// selectors, emoji skin tones, the joiners and the common marks of Hebrew, Arabic, Indic and Thai scripts. In-house table, no dependency; a
/// cluster the table does not know is edited by character as before (nothing is lost). To remove: this function and the five calls below.
fn is_extender(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2 | 0x05C4..=0x05C5 | 0x05C7
        | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED
        | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0951..=0x0957 | 0x0962..=0x0963
        | 0x0981..=0x0983 | 0x09BC | 0x09BE..=0x09CD | 0x09D7 | 0x0A01..=0x0A03 | 0x0A3C..=0x0A51 | 0x0A81..=0x0A83 | 0x0ABC | 0x0ABE..=0x0ACD
        | 0x0B01..=0x0B03 | 0x0B3C | 0x0B3E..=0x0B57 | 0x0C00..=0x0C04 | 0x0C3E..=0x0C56 | 0x0C81..=0x0C83 | 0x0CBC | 0x0CBE..=0x0CD6
        | 0x0D00..=0x0D03 | 0x0D3B..=0x0D3C | 0x0D3E..=0x0D4D | 0x0D57 | 0x0D81..=0x0D83 | 0x0DCA..=0x0DDF | 0x0F18..=0x0F19 | 0x0F35 | 0x0F37 | 0x0F39
        | 0x0F71..=0x0F84 | 0x0F86..=0x0F87 | 0x0F8D..=0x0FBC | 0x102B..=0x103E | 0x1056..=0x1059 | 0x17B4..=0x17D3 | 0x180B..=0x180D
        | 0x0B82 | 0x0BBE..=0x0BCD | 0x0E31 | 0x0E33..=0x0E3A | 0x0E47..=0x0E4E | 0x0EB1 | 0x0EB3..=0x0EBC | 0x0EC8..=0x0ECD
        | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x200C | 0x200D | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F
        | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

/// F-SDK-7801 (W6-1): whether the character at `i` (not the first) belongs to the same unit as the one before it. Besides the extenders and the joiner
/// of the old table: two regional indicators make a flag (a third starts the next one), Hangul jamo and syllables gather into one syllable, a mark that
/// is written before its letter (an Arabic number sign) holds the next character, and a conjunct (a virama and the consonant after it) is one unit.
/// To remove: this function (and call `is_extender` and the joiner where it is called).
fn joins(chars: &[char], i: usize) -> bool {
    let (prev, cur) = (chars[i - 1], chars[i]);
    if is_extender(cur) || prev == '\u{200D}' || is_prepend(prev) {
        return true;
    }
    if is_regional(cur) && is_regional(prev) {
        // the run of indicators before `cur` is odd when `cur` is the second of a pair
        let run = chars[..i].iter().rev().take_while(|c| is_regional(**c)).count();
        return run % 2 == 1;
    }
    if hangul_joins(prev, cur) {
        return true;
    }
    is_virama(prev) && cur.is_alphabetic()
}

fn is_regional(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}

/// A mark that is written before the letter it belongs to.
fn is_prepend(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x0605 | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2 | 0x0D4E | 0x110BD | 0x110CD)
}

/// The vowel killer of an Indic script: the consonant after it joins in a conjunct.
fn is_virama(c: char) -> bool {
    matches!(c as u32, 0x094D | 0x09CD | 0x0A4D | 0x0ACD | 0x0B4D | 0x0BCD | 0x0C4D | 0x0CCD | 0x0D4D)
}

/// Hangul: a leading jamo takes more leading ones, a vowel or a syllable; a vowel or an LV syllable takes a vowel or a trailing jamo; a trailing jamo
/// or an LVT syllable takes a trailing jamo.
fn hangul_joins(prev: char, cur: char) -> bool {
    #[derive(PartialEq)]
    enum H {
        L,
        V,
        T,
        LV,
        LVT,
        No,
    }
    let kind = |c: char| match c as u32 {
        0x1100..=0x115F | 0xA960..=0xA97C => H::L,
        0x1160..=0x11A7 | 0xD7B0..=0xD7C6 => H::V,
        0x11A8..=0x11FF | 0xD7CB..=0xD7FB => H::T,
        u @ 0xAC00..=0xD7A3 => {
            if (u - 0xAC00) % 28 == 0 {
                H::LV
            } else {
                H::LVT
            }
        }
        _ => H::No,
    };
    match (kind(prev), kind(cur)) {
        (H::L, H::L | H::V | H::LV | H::LVT) => true,
        (H::V | H::LV, H::V | H::T) => true,
        (H::T | H::LVT, H::T) => true,
        _ => false,
    }
}

/// The start of the unit that ends at `pos` (the one `Left` and `Backspace` step over). A joiner glues the next character to the one before it.
fn cluster_before(chars: &[char], pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let mut i = pos.min(chars.len()) - 1;
    while i > 0 && joins(chars, i) {
        i -= 1;
    }
    i
}

/// The end of the unit that starts at `pos` (the one `Right` and `Delete` step over).
pub(crate) fn cluster_after(chars: &[char], pos: usize) -> usize {
    let n = chars.len();
    if pos >= n {
        return n;
    }
    let mut i = pos + 1;
    while i < n && joins(chars, i) {
        i += 1;
    }
    i
}

/// `pos` moved back to the start of the unit it is inside (a place between a letter and its mark is not a place for a caret).
fn cluster_snap(chars: &[char], pos: usize) -> usize {
    let mut p = pos.min(chars.len());
    while p > 0 && p < chars.len() && joins(chars, p) {
        p -= 1;
    }
    p
}

/// The lines before any wrapping: the text split at its line breaks (there is always at least one, maybe empty).
fn logical_lines(chars: &[char]) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut s = 0;
    for (i, &c) in chars.iter().enumerate() {
        if c == '\n' {
            v.push((s, i));
            s = i + 1;
        }
    }
    v.push((s, chars.len()));
    v
}

/// `12345` as "12,345".
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
