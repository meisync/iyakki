//! `TextSearch`: find words in a long text a view lays out (KI-24401). The view hands the widget the lines of its text each frame (`find`), the person types a
//! query, and the widget keeps the matches (case ignored), the one that is current, and a request to scroll to it (`take_jump`). It draws a one-row bar
//! (the query, "n of m", Previous, Next, Close). It never reads or changes the text; the view draws the highlights (`SelectableText::set_marks`) and does the
//! scrolling. Any long-text view can use it: Chat is the first.
//!
//! ```text
//! open (Ctrl+F or the Search button)  ->  keys go to `key` first  ->  each frame: `find(&lines)`, then `take_jump()` to scroll, `matches()` to mark
//! ```

use crate::canvas::Canvas;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::size::Metrics;
use crate::theme::Theme;
use crate::tokens::Space;
use crate::widgets;

/// The most matches kept (a one-letter query on a long text).
pub const MAX_MATCHES: usize = 5000;
/// The most characters of the query.
pub const MAX_QUERY: usize = 200;
/// The number of action numbers the bar uses from its base: the field, Previous, Next, Close.
pub const ACTIONS: u32 = 4;

/// One match: the line it is on and the character it starts at (characters, not bytes) and how many characters it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub line: usize,
    pub col: usize,
    pub len: usize,
}

#[derive(Default)]
pub struct TextSearch {
    open: bool,
    query: String,
    matches: Vec<Match>,
    cur: usize,
    jump: bool,
    /// The query the matches were found for: a changed query starts at the first match.
    found_for: Option<String>,
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

impl TextSearch {
    pub fn new() -> TextSearch {
        TextSearch::default()
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    /// Close the bar and forget the matches (the words stay for the next time).
    pub fn close(&mut self) {
        self.open = false;
        self.matches.clear();
        self.cur = 0;
        self.jump = false;
        self.found_for = None;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, q: &str) {
        self.query = q.chars().take(MAX_QUERY).collect();
    }

    pub fn push_str(&mut self, t: &str) {
        for c in t.chars().filter(|c| !c.is_control()) {
            if self.query.chars().count() < MAX_QUERY {
                self.query.push(c);
            }
        }
    }

    pub fn matches(&self) -> &[Match] {
        &self.matches
    }

    pub fn count(&self) -> usize {
        self.matches.len()
    }

    /// The current match, 1-based, if there is one.
    pub fn position(&self) -> Option<usize> {
        (!self.matches.is_empty()).then_some(self.cur + 1)
    }

    pub fn current(&self) -> Option<Match> {
        self.matches.get(self.cur).copied()
    }

    /// The index of the current match in `matches()`.
    pub fn current_index(&self) -> Option<usize> {
        (!self.matches.is_empty()).then_some(self.cur)
    }

    /// "2 of 5", "No matches", or nothing while the query is empty.
    pub fn label(&self) -> String {
        if self.query.is_empty() || !self.open {
            String::new()
        } else if self.matches.is_empty() {
            "No matches".into()
        } else {
            format!("{} of {}", self.cur + 1, self.matches.len())
        }
    }

    /// Find the query in `lines` (each frame while open; cheap for a screenful). A changed query starts at the first match and asks to scroll to it; the same
    /// query on a longer text keeps the place.
    pub fn find(&mut self, lines: &[String]) {
        if !self.open || self.query.is_empty() {
            self.matches.clear();
            self.cur = 0;
            self.found_for = None;
            return;
        }
        let q: Vec<char> = self.query.chars().map(fold).collect();
        let mut out = Vec::new();
        'all: for (line, text) in lines.iter().enumerate() {
            let t: Vec<char> = text.chars().map(fold).collect();
            if t.len() < q.len() {
                continue;
            }
            let mut i = 0;
            while i + q.len() <= t.len() {
                if t[i..i + q.len()] == q[..] {
                    if out.len() >= MAX_MATCHES {
                        break 'all;
                    }
                    out.push(Match { line, col: i, len: q.len() });
                    i += q.len();
                } else {
                    i += 1;
                }
            }
        }
        let fresh = self.found_for.as_deref() != Some(self.query.as_str());
        self.matches = out;
        if fresh {
            self.cur = 0;
            self.jump = !self.matches.is_empty();
            self.found_for = Some(self.query.clone());
        } else if self.cur >= self.matches.len() {
            self.cur = self.matches.len().saturating_sub(1);
        }
    }

    pub fn next(&mut self) {
        if !self.matches.is_empty() {
            self.cur = (self.cur + 1) % self.matches.len();
            self.jump = true;
        }
    }

    pub fn prev(&mut self) {
        if !self.matches.is_empty() {
            self.cur = (self.cur + self.matches.len() - 1) % self.matches.len();
            self.jump = true;
        }
    }

    /// The match to scroll to, once, after the current one changed.
    pub fn take_jump(&mut self) -> Option<Match> {
        if std::mem::take(&mut self.jump) {
            self.current()
        } else {
            None
        }
    }

    /// A key while the bar is open: typing, Backspace, Enter (next; with `shift` previous), Esc (close). Returns whether the search used it (always false when closed).
    pub fn key(&mut self, k: UiKey, shift: bool) -> bool {
        if !self.open {
            return false;
        }
        match k {
            UiKey::Char(c) if !c.is_control() => self.push_str(&c.to_string()),
            UiKey::Backspace => {
                self.query.pop();
            }
            UiKey::Enter if shift => self.prev(),
            UiKey::Enter => self.next(),
            UiKey::Esc => self.close(),
            _ => return false,
        }
        true
    }

    /// Draw the bar in `area` (one row high): the query field, the count, Previous, Next and Close. `base` is the first of [`ACTIONS`] action numbers: field,
    /// Previous, Next, Close. Returns the height used.
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, base: u32) -> f32 {
        let t = m.control_h();
        let (sm, xs) = (m.gap(Space::Sm), m.gap(Space::Xs));
        let close_w = t;
        let prev_w = widgets::button_width(c, m, "Previous");
        let next_w = widgets::button_width(c, m, "Next");
        let label = self.label();
        let small = m.size(crate::size::TypeRole::Small);
        let label_w = if label.is_empty() { 0.0 } else { c.measure(small, &label, crate::canvas::TextStyle::Regular) + sm };
        let mut right = area.right();
        right -= close_w;
        crate::icons::icon_button(c, th, m, Rect::new(right, area.y, close_w, t), "close", "Close search", base + 3);
        right -= xs + next_w;
        widgets::button(c, th, m, Rect::new(right, area.y, next_w, t), "Next", base + 2, false);
        right -= xs + prev_w;
        widgets::button(c, th, m, Rect::new(right, area.y, prev_w, t), "Previous", base + 1, false);
        right -= xs + label_w;
        if !label.is_empty() {
            c.text(right, area.y + ((t - small) / 2.0).max(0.0), small, th.muted, &label, crate::canvas::TextStyle::Regular);
        }
        let fw = (right - xs - area.x).max(0.0);
        widgets::field(c, th, m, Rect::new(area.x, area.y, fw, t), "Find in this conversation", &self.query, true, base);
        t
    }
}
