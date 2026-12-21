//! `iyakki dev state` and `iyakki dev input click "LABEL"` (scope `debug`, and `input` for the click): what the shell is showing, as
//! bounded plain text, and where the buttons are, so a paired computer can look at the screen without a picture and press a button by
//! its name.
//!
//! The shell hands over a frame only while a request is waiting (a few seconds after the last one: [`request`], [`WANT_SECS`]) and
//! only when developer mode is on (the route checks that before it asks). The raw frame ([`Raw`]) is made safe HERE, in [`build`],
//! by rules that do not depend on the shell:
//!
//! * text inside a field flagged secret, and text made of mask characters only, becomes `[hidden]`; a text that looks like a credential
//!   ([`crate::credguard`]) is hidden too;
//! * in private apps ([`PRIVATE_APPS`]: chat, inbox, terminal, browser, editors...) no text is given at all, only the names of the
//!   buttons: a message body or a page is the person's;
//! * a button over a secret field has no name and cannot be clicked from a computer;
//! * at most [`MAX_TEXTS`] lines of at most [`MAX_LINE`] characters and [`MAX_HITS`] buttons.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub const MAX_TEXTS: usize = 400;
pub const MAX_LINE: usize = 160;
pub const MAX_HITS: usize = 300;
/// The shell draws with text capture on for this long after a request.
pub const WANT_SECS: u64 = 5;
/// A heartbeat older than this means no screen is being drawn.
pub const ALIVE_SECS: u64 = 5;
/// A snapshot this young answers a request without waiting for a new frame.
pub const FRESH_MS: u128 = 1000;

/// Apps whose text belongs to the person (messages, pages, terminal output, documents): their text is not given, only button names.
pub const PRIVATE_APPS: [&str; 10] = ["Chat", "Inbox", "CLI", "Browser", "Edit", "AI IDE", "Tales", "Data", "Voice", "Users"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn hits(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn center(&self) -> (i32, i32) {
        ((self.x + self.w / 2.0) as i32, (self.y + self.h / 2.0) as i32)
    }
}

/// A text field drawn this frame.
#[derive(Clone, Debug)]
pub struct RawField {
    pub rect: Rect,
    pub focused: bool,
    pub secret: bool,
}

/// What the shell saw, as it saw it.
#[derive(Clone, Debug, Default)]
pub struct Raw {
    /// "Home", "Sign in", or the open app's title.
    pub app: String,
    /// The page or tab of the app, when it has one ("Developer mode").
    pub page: String,
    pub size: (u32, u32),
    /// Every string drawn: left, top, text.
    pub texts: Vec<(f32, f32, String)>,
    /// Click regions in drawing order (later = on top): the name and the rectangle.
    pub hits: Vec<(String, Rect)>,
    pub fields: Vec<RawField>,
    /// F-DEV-26: what the regions of an SDK app are (role, state, the text a field holds), as the app said them when it drew. Empty from a
    /// UI program that does not send them and for the classic screens (their regions are in `hits` only).
    pub widgets: Vec<RawWidget>,
}

/// One region of an SDK app as it was registered (the rectangle before any clipping).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawWidget {
    pub rect: Rect,
    pub name: String,
    /// `button`, `link`, `item`, `tab`, `field`, `text`, `image`, `switch`, `slider`.
    pub role: String,
    /// The SDK's state bits ([`W_SELECTED`]...).
    pub state: u8,
    pub value: String,
}

pub const W_SELECTED: u8 = 1;
pub const W_CHECKED: u8 = 2;
pub const W_DISABLED: u8 = 4;
pub const W_EXPANDED: u8 = 8;
pub const W_SECRET: u8 = 16;
/// The field the keyboard writes into (not an access flag: it never crosses the tile ABI).
pub const W_FOCUSED: u8 = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub x: i32,
    pub y: i32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Over a secret field: nameless and not clickable from a computer.
    pub secret: bool,
}

/// F-DEV-26: one control of the screen with its whole text: the name the app gave it, what it is, the text it holds (a field) or says
/// (`on`, `off`, a chosen value), and every string drawn inside it joined in reading order.
#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    pub role: String,
    pub name: String,
    pub value: String,
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// `selected`, `checked`, `disabled`, `expanded`, `focused`.
    pub flags: Vec<&'static str>,
}

/// F-DEV-26: the control the keyboard writes into.
#[derive(Clone, Debug, PartialEq)]
pub struct Focus {
    pub role: String,
    pub name: String,
    /// What it holds; `[hidden]` for a secret.
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub app: String,
    pub page: String,
    pub size: (u32, u32),
    /// The focused element: `a text field`, with the label next to the field after it (`a text field (Title)`), `a password field`, or empty.
    pub focused: String,
    pub focused_secret: bool,
    pub lines: Vec<Line>,
    /// The text was left out because the app is private.
    pub text_hidden: bool,
    pub buttons: Vec<Button>,
    /// Something was cut by a limit.
    pub cut: bool,
    /// F-DEV-26: every control with its role and whole text (names only in a private app).
    pub widgets: Vec<Widget>,
    /// F-DEV-26: the focused control, when the screen said which one it is.
    pub focus: Option<Focus>,
}

/// The widest step between two letters of one text drawn letter by letter (a row of day numbers or of one-letter chips steps wider and stays apart).
pub const LETTER_STEP_MAX: f32 = 36.0;

/// How wide a letter is, in parts of the text size (a rough table: it only has to tell a letter's own step from a step with a space in it).
fn letter_em(c: char) -> f32 {
    match c {
        'i' | 'l' | 'j' | 't' | 'f' | 'r' | 'I' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | '(' | ')' | '[' | ']' => 0.32,
        'm' | 'w' | 'M' | 'W' | '@' => 0.88,
        c if c.is_uppercase() => 0.68,
        _ => 0.55,
    }
}

/// F-DEV-26 (KI-1067): a heading drawn one letter at a time comes back as one text. Pieces of one or two characters that follow each other on
/// one row (three or more of them) are joined; a step wider than the letter before it leaves a space; a much wider one ends the text. Everything
/// else is returned as it was, in the same order. Running it twice changes nothing.
pub fn coalesce(texts: &[(f32, f32, String)]) -> Vec<(f32, f32, String)> {
    let short = |t: &str| {
        let n = t.trim().chars().count();
        (1..=2).contains(&n)
    };
    let mut out: Vec<(f32, f32, String)> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        // the longest stretch of short pieces on this row, each to the right of the one before
        let mut j = i;
        if short(&texts[i].2) {
            while j + 1 < texts.len() && short(&texts[j + 1].2) && (texts[j + 1].1 - texts[i].1).abs() <= 1.5 && texts[j + 1].0 > texts[j].0 && texts[j + 1].0 - texts[j].0 <= LETTER_STEP_MAX {
                j += 1;
            }
        }
        if j - i < 2 {
            out.push(texts[i].clone());
            i += 1;
            continue;
        }
        let run = &texts[i..=j];
        let width = |t: &str| t.trim().chars().map(letter_em).sum::<f32>();
        // the text size, from the steps: the middle one of step / letter width
        let mut ems: Vec<f32> = run.windows(2).map(|w| (w[1].0 - w[0].0) / width(&w[0].2)).collect();
        ems.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let em = ems[ems.len() / 2].max(1.0);
        let mut cur = (run[0].0, run[0].1, run[0].2.trim().to_string());
        for w in run.windows(2) {
            let extra = (w[1].0 - w[0].0) - width(&w[0].2) * em;
            let piece = w[1].2.trim();
            if extra > 1.5 * em {
                out.push(std::mem::replace(&mut cur, (w[1].0, w[1].1, piece.to_string())));
                continue;
            }
            if extra > 0.22 * em {
                cur.2.push(' ');
            }
            cur.2.push_str(piece);
        }
        out.push(cur);
        i = j + 1;
    }
    out
}

fn masked(t: &str) -> bool {
    let n = t.chars().count();
    n >= 3 && t.chars().all(|c| "•●*·∗▪■".contains(c))
}

/// A text can name a field only if it has a letter in it: a day number ("19"), a time or a count beside a field is not its name (KI-5800: a
/// Calendar dialog printed `focused: 19`).
fn is_label(t: &str) -> bool {
    t.chars().any(char::is_alphabetic)
}

/// With Letter spacing "Wider" the shell draws a text glyph by glyph and hands each glyph over as its own text; the 400-line cap then ran out a
/// third of the way down a page and a credential written that way was not recognised (KI-18301). Runs of one-character texts on one row, in
/// reading order, are joined back into one text: a gap of more than one and a half times the run's usual step is a space.
fn join_glyphs(texts: &[&(f32, f32, String)]) -> Vec<(f32, f32, String)> {
    let mut out: Vec<(f32, f32, String)> = Vec::new();
    let mut i = 0;
    while i < texts.len() {
        let one = |t: &(f32, f32, String)| t.2.trim().chars().count() == 1;
        if !one(texts[i]) {
            out.push((texts[i].0, texts[i].1, texts[i].2.clone()));
            i += 1;
            continue;
        }
        // the run: one-character texts on this row, each starting to the right of the last and not far from it
        let mut j = i + 1;
        while j < texts.len() && one(texts[j]) && texts[j].1 == texts[i].1 && texts[j].0 > texts[j - 1].0 && texts[j].0 - texts[j - 1].0 <= 40.0 {
            j += 1;
        }
        let run = &texts[i..j];
        if run.len() < 2 {
            out.push((texts[i].0, texts[i].1, texts[i].2.clone()));
            i = j;
            continue;
        }
        let mut gaps: Vec<f32> = run.windows(2).map(|w| w[1].0 - w[0].0).collect();
        gaps.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let step = gaps[gaps.len() / 2].max(1.0);
        // only a run drawn with one even advance is joined here; letters of different widths (steps that differ) are left to `coalesce`, which knows
        // the letter widths (a wide `m` is not a space)
        if gaps.iter().any(|g| *g <= step * 1.5 && (g - step).abs() > 0.5) {
            for t in run {
                out.push((t.0, t.1, t.2.clone()));
            }
            i = j;
            continue;
        }
        let mut text = String::new();
        for (k, t) in run.iter().enumerate() {
            if k > 0 && t.0 - run[k - 1].0 > step * 1.5 {
                text.push(' ');
            }
            text.push_str(t.2.trim());
        }
        out.push((run[0].0, run[0].1, text));
        i = j;
    }
    out
}

/// Make a raw frame safe to hand to a computer.
pub fn build(raw: &Raw) -> Snapshot {
    let secret_rects: Vec<&Rect> = raw.fields.iter().filter(|f| f.secret).map(|f| &f.rect).collect();
    let private = PRIVATE_APPS.contains(&raw.app.as_str());
    let in_secret = |x: f32, y: f32, w: f32| secret_rects.iter().any(|r| r.contains(x + 1.0, y + 1.0) || r.contains(x + w / 2.0, y + 1.0));
    let mut cut = false;
    let mut lines: Vec<Line> = Vec::new();
    if !private {
        let mut texts: Vec<&(f32, f32, String)> = raw.texts.iter().filter(|t| !t.2.trim().is_empty()).collect();
        // reading order: rows (to the nearest 6 px), then left to right
        texts.sort_by(|a, b| ((a.1 / 6.0).round() as i64, a.0 as i64).cmp(&((b.1 / 6.0).round() as i64, b.0 as i64)));
        // KI-18301 joins runs of one-character texts on a row; F-DEV-26 `coalesce` then joins letters drawn one at a time by their step
        let joined = coalesce(&join_glyphs(&texts));
        for (x, y, t) in &joined {
            let t = t.trim();
            let shown = if in_secret(*x, *y, 0.0) || masked(t) {
                "[hidden]".to_string()
            } else if crate::credguard::detect(t).is_some() {
                "[hidden: looks like a credential]".to_string()
            } else {
                t.chars().filter(|c| !c.is_control()).take(MAX_LINE).collect()
            };
            if lines.last().is_some_and(|l| l.text == shown && l.y == *y as i32 && l.x == *x as i32) {
                continue;
            }
            if lines.len() >= MAX_TEXTS {
                cut = true;
                break;
            }
            lines.push(Line { x: *x as i32, y: *y as i32, text: shown });
        }
    }
    let mut buttons: Vec<Button> = Vec::new();
    for (label, r) in raw.hits.iter().filter(|(l, r)| !l.trim().is_empty() && r.w > 0.0 && r.h > 0.0) {
        let secret = secret_rects.iter().any(|s| s.hits(r));
        let label = if secret {
            "[secret field]".to_string()
        } else if crate::credguard::detect(label).is_some() {
            "[hidden: looks like a credential]".to_string()
        } else {
            label.chars().filter(|c| !c.is_control()).take(MAX_LINE).collect()
        };
        if buttons.len() >= MAX_HITS {
            cut = true;
            break;
        }
        buttons.push(Button { label, x: r.x as i32, y: r.y as i32, w: r.w as i32, h: r.h as i32, secret });
    }
    // the focused element
    let focused_field = raw.fields.iter().find(|f| f.focused);
    let mut field_label = String::new();
    let (focused, focused_secret) = match focused_field {
        None => (String::new(), false),
        Some(f) if f.secret => ("a password field".to_string(), true),
        Some(f) => {
            // the nearest text on the same row to its left, else just above it
            let (fx, fy) = (f.rect.x, f.rect.y);
            let best = raw
                .texts
                .iter()
                .filter(|t| is_label(&t.2) && (t.1 - fy).abs() < f.rect.h && t.0 < fx)
                .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
                .or_else(|| raw.texts.iter().filter(|t| is_label(&t.2) && t.1 < fy && fy - t.1 < 48.0 && t.0 <= fx + 8.0).min_by(|a, b| (fy - a.1).partial_cmp(&(fy - b.1)).unwrap_or(std::cmp::Ordering::Equal)));
            // the dump says `a text field` for ANY text input, the name after it in brackets when there is one (KI-5800)
            let name: String = best.filter(|_| !private).map(|t| t.2.trim().chars().take(80).collect()).unwrap_or_default();
            let shown = if name.is_empty() { "a text field".to_string() } else { format!("a text field ({name})") };
            field_label = name;
            (shown, false)
        }
    };
    let (widgets, focus) = widgets_of(raw, &buttons, &lines, private, focused_field, &field_label);
    Snapshot { app: raw.app.clone(), page: raw.page.clone(), size: raw.size, focused, focused_secret, lines, text_hidden: private, buttons, cut, widgets, focus }
}

/// A word that may be handed to a computer: no control characters, cut, and never something that looks like a credential.
fn safe_word(t: &str) -> String {
    if masked(t) {
        "[hidden]".to_string()
    } else if crate::credguard::detect(t).is_some() {
        "[hidden: looks like a credential]".to_string()
    } else {
        t.chars().filter(|c| !c.is_control()).take(MAX_LINE).collect()
    }
}

/// F-DEV-26: the controls with their whole text, and the focused one. Made from the safe lists (`buttons`, `lines`), so nothing that was hidden
/// there comes back here: a secret control has no value and no text, and a private app gives roles and names only.
fn widgets_of(raw: &Raw, buttons: &[Button], lines: &[Line], private: bool, focused_field: Option<&RawField>, field_label: &str) -> (Vec<Widget>, Option<Focus>) {
    let mut widgets: Vec<Widget> = Vec::new();
    let mut focus: Option<Focus> = None;
    for b in buttons {
        let br = Rect { x: b.x as f32, y: b.y as f32, w: b.w as f32, h: b.h as f32 };
        // what the app said about this region: the same name, and the region lies in the rectangle it was registered with (clipping only shrinks it)
        let said = raw.widgets.iter().find(|w| safe_word(&w.name) == b.label && w.rect.hits(&br));
        let state = said.map_or(0, |w| w.state);
        let secret = b.secret || state & W_SECRET != 0;
        let role = said.map_or("button", |w| w.role.as_str()).chars().filter(char::is_ascii_lowercase).take(12).collect::<String>();
        let inside: Vec<&str> = if secret || private { Vec::new() } else { lines.iter().filter(|l| br.contains(l.x as f32 + 1.0, l.y as f32 + 1.0)).map(|l| l.text.as_str()).collect() };
        let value = match said {
            _ if secret => "[hidden]".to_string(),
            _ if private => String::new(),
            Some(w) => safe_word(&w.value),
            None => String::new(),
        };
        let mut flags: Vec<&'static str> = [(W_SELECTED, "selected"), (W_CHECKED, "checked"), (W_DISABLED, "disabled"), (W_EXPANDED, "expanded"), (W_FOCUSED, "focused")].into_iter().filter(|(bit, _)| state & bit != 0).map(|(_, w)| w).collect();
        flags.dedup();
        if state & W_FOCUSED != 0 && focus.is_none() {
            focus = Some(Focus { role: role.clone(), name: b.label.clone(), value: value.clone() });
        }
        widgets.push(Widget { role, name: b.label.clone(), value, text: inside.join(" ").chars().take(MAX_LINE * 2).collect(), x: b.x, y: b.y, w: b.w, h: b.h, flags });
    }
    // a classic text field: its value is the text drawn inside it
    if focus.is_none() {
        if let Some(f) = focused_field {
            let value = if f.secret {
                "[hidden]".to_string()
            } else if private || f.rect.w <= 0.0 {
                String::new()
            } else {
                lines.iter().filter(|l| f.rect.contains(l.x as f32 + 1.0, l.y as f32 + 1.0)).map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")
            };
            // KI-29100: the field's name is the one its region has in the widget list (the app described it as `field 'Address'`), else the label drawn
            // beside it; a password field and a private app give no name, as they give no value
            let name = if f.secret || private {
                String::new()
            } else {
                widgets.iter().filter(|w| w.role == "field" && !w.name.is_empty() && Rect { x: w.x as f32, y: w.y as f32, w: w.w as f32, h: w.h as f32 }.hits(&f.rect)).max_by(|a, b| overlap_area(a, &f.rect).total_cmp(&overlap_area(b, &f.rect))).map(|w| w.name.clone()).unwrap_or_else(|| field_label.to_string())
            };
            focus = Some(Focus { role: if f.secret { "password field" } else { "field" }.to_string(), name, value });
        }
    }
    (widgets, focus)
}

/// The area where a listed widget and a field's rectangle overlap (the widget with the most of it is the field's own region).
fn overlap_area(w: &Widget, r: &Rect) -> f32 {
    let (x0, x1) = ((w.x as f32).max(r.x), ((w.x + w.w) as f32).min(r.x + r.w));
    let (y0, y1) = ((w.y as f32).max(r.y), ((w.y + w.h) as f32).min(r.y + r.h));
    (x1 - x0).max(0.0) * (y1 - y0).max(0.0)
}

impl Snapshot {
    /// Plain text for people and assistants.
    pub fn text(&self) -> String {
        let mut s = format!("app: {}\n", self.app);
        if !self.page.is_empty() {
            s.push_str(&format!("page: {}\n", self.page));
        }
        s.push_str(&format!("screen: {}x{}\nfocused: {}\n", self.size.0, self.size.1, if self.focused.is_empty() { "(nothing)" } else { &self.focused }));
        if self.text_hidden {
            s.push_str("text: hidden (a private app: messages, pages and documents are the person's); button names follow\n");
        } else {
            s.push_str("text:\n");
            for l in &self.lines {
                s.push_str(&format!("  {:>4},{:<4} {}\n", l.x, l.y, l.text));
            }
        }
        s.push_str("buttons (use `iyakki dev input click \"LABEL\"`):\n");
        for b in &self.buttons {
            s.push_str(&format!("  {:>4},{:<4} {}x{}  {}{}\n", b.x, b.y, b.w, b.h, b.label, if b.secret { "  (not clickable)" } else { "" }));
        }
        if self.cut {
            s.push_str("[cut: more than the limits of lines or buttons]\n");
        }
        // F-DEV-26: the controls that said what they are (an SDK app), after everything that was printed before
        let said: Vec<&Widget> = self.widgets.iter().filter(|w| w.role != "button" || !w.value.is_empty() || !w.flags.is_empty()).collect();
        if !said.is_empty() {
            s.push_str("widgets (role, name, value, state):\n");
            for w in said {
                s.push_str(&format!("  {:>4},{:<4} {} {:?}{}{}\n", w.x, w.y, w.role, w.name, if w.value.is_empty() { String::new() } else { format!(" = {:?}", w.value) }, if w.flags.is_empty() { String::new() } else { format!(" [{}]", w.flags.join(", ")) }));
            }
        }
        if let Some(f) = &self.focus {
            s.push_str(&format!("focus: {} {:?} = {:?}\n", f.role, f.name, f.value));
        }
        s
    }

    /// F-DEV-26 (`iyakki dev state --text-dump`): every text on the screen, whole, one per entry, in reading order: the lines, then the names
    /// and values of the controls that are not among them. No positions: a test compares words, it needs no picture and no OCR.
    pub fn text_dump(&self) -> Vec<String> {
        let mut out: Vec<String> = self.lines.iter().map(|l| l.text.clone()).collect();
        for w in &self.widgets {
            for t in [&w.name, &w.value] {
                if !t.is_empty() && !out.iter().any(|o| o == t) {
                    out.push(t.clone());
                }
            }
        }
        out
    }

    pub fn json(&self) -> Value {
        json!({
            "app": self.app, "page": self.page, "screen": [self.size.0, self.size.1], "focused": self.focused, "focused_secret": self.focused_secret,
            "text_hidden": self.text_hidden, "cut": self.cut,
            "lines": self.lines.iter().map(|l| json!({ "x": l.x, "y": l.y, "text": l.text })).collect::<Vec<_>>(),
            "buttons": self.buttons.iter().map(|b| json!({ "label": b.label, "x": b.x, "y": b.y, "w": b.w, "h": b.h, "secret": b.secret })).collect::<Vec<_>>(),
            "text": self.text(),
            "widgets": self.widgets.iter().map(|w| json!({ "role": w.role, "name": w.name, "value": w.value, "text": w.text, "x": w.x, "y": w.y, "w": w.w, "h": w.h, "flags": w.flags })).collect::<Vec<_>>(),
            "focus": self.focus.as_ref().map(|f| json!({ "role": f.role, "name": f.name, "value": f.value })),
            "dump": self.text_dump(),
        })
    }

    /// The point to tap for the button called `label`: an exact name (any case) first, else the one button whose name contains it. The
    /// button must not be over a secret field and must not be covered by another one at its centre.
    pub fn target(&self, label: &str) -> Result<(i32, i32, String), String> {
        let want = label.trim().to_lowercase();
        if want.is_empty() {
            return Err("which button? iyakki dev input click \"LABEL\"".into());
        }
        let ok = |b: &&Button| b.w > 0 && b.h > 0;
        let mut found: Vec<&Button> = self.buttons.iter().filter(ok).filter(|b| b.label.to_lowercase() == want).collect();
        if found.is_empty() {
            found = self.buttons.iter().filter(ok).filter(|b| b.label.to_lowercase().contains(&want)).collect();
        }
        // the same name drawn twice in the same place is one button
        found.dedup_by(|a, b| a.label == b.label && a.x == b.x && a.y == b.y);
        let b = match found.as_slice() {
            [] => return Err(format!("no button called {label:?} on the screen now; `iyakki dev state` lists them")),
            [b] => *b,
            many => {
                let names: Vec<String> = many.iter().take(6).map(|b| format!("{:?}", b.label)).collect();
                return Err(format!("{} buttons match {label:?}: {}: give more of the name", many.len(), names.join(", ")));
            }
        };
        if b.secret {
            return Err("that button is over a secret field: it cannot be clicked from a computer".into());
        }
        let (cx, cy) = Rect { x: b.x as f32, y: b.y as f32, w: b.w as f32, h: b.h as f32 }.center();
        // covered? the last button (drawn on top) that contains the centre must be this one
        if let Some(top) = self.buttons.iter().rev().filter(ok).find(|o| cx >= o.x && cx < o.x + o.w && cy >= o.y && cy < o.y + o.h) {
            if top != b && top.label != b.label {
                return Err(format!("{:?} is covered by {:?} at that place", b.label, top.label));
            }
            if top.secret {
                return Err("that place is over a secret field: it cannot be clicked from a computer".into());
            }
        }
        Ok((cx, cy, b.label.clone()))
    }
}

// -------------------------------------------------------------------------------------------- the hand-off to the shell

#[derive(Default)]
struct Slot {
    want_until: Option<Instant>,
    alive: Option<Instant>,
    snap: Option<(Snapshot, Instant)>,
    fresh: bool,
}

fn slots() -> std::sync::MutexGuard<'static, HashMap<PathBuf, Slot>> {
    static S: OnceLock<Mutex<HashMap<PathBuf, Slot>>> = OnceLock::new();
    S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the three shell-side calls go when the shell is not in the process that answers `iyakki dev state` (the UI program over the core's
/// socket, F-SPLIT-03): the core keeps the slots, the program asks it. The safety rules of [`build`] still run in the core, on the raw frame.
pub trait RemoteState: Send + Sync {
    /// "A screen is being drawn here" (the core's `alive`).
    fn heartbeat(&self);
    /// Should this frame be drawn with text capture on?
    fn wanted(&self) -> bool;
    /// A captured frame, raw.
    fn publish(&self, raw: &Raw);
}

static REMOTE: OnceLock<std::sync::Arc<dyn RemoteState>> = OnceLock::new();

/// Send the shell-side calls of this process to `r` instead of the slots of this process (once: the first program start wins; `false` when one is
/// installed already). Only the UI program over the socket installs one.
pub fn install_remote(r: std::sync::Arc<dyn RemoteState>) -> bool {
    REMOTE.set(r).is_ok()
}

/// The shell side, every beat: "a screen is being drawn here".
pub fn heartbeat(data_dir: &Path) {
    if let Some(r) = REMOTE.get() {
        return r.heartbeat();
    }
    local_heartbeat(data_dir)
}

/// The slots of THIS process, whatever [`install_remote`] says: what the core's own end of the remote calls uses (a process that is both the
/// core and the program, as a test harness is, must not send the core's call back to itself).
pub fn local_heartbeat(data_dir: &Path) {
    slots().entry(data_dir.to_path_buf()).or_default().alive = Some(Instant::now());
}

pub fn alive(data_dir: &Path) -> bool {
    slots().get(data_dir).and_then(|s| s.alive).is_some_and(|t| t.elapsed() < Duration::from_secs(ALIVE_SECS))
}

/// The shell side: should this frame be drawn with text capture on?
pub fn wanted(data_dir: &Path) -> bool {
    if let Some(r) = REMOTE.get() {
        return r.wanted();
    }
    local_wanted(data_dir)
}

/// See [`local_heartbeat`].
pub fn local_wanted(data_dir: &Path) -> bool {
    slots().get(data_dir).and_then(|s| s.want_until).is_some_and(|t| Instant::now() < t)
}

/// The shell side: a captured frame.
pub fn publish(data_dir: &Path, raw: &Raw) {
    if let Some(r) = REMOTE.get() {
        return r.publish(raw);
    }
    local_publish(data_dir, raw)
}

/// See [`local_heartbeat`].
pub fn local_publish(data_dir: &Path, raw: &Raw) {
    let snap = build(raw);
    let mut g = slots();
    let s = g.entry(data_dir.to_path_buf()).or_default();
    s.snap = Some((snap, Instant::now()));
    s.fresh = true;
}

/// The listener side: ask for a frame and wait up to `wait_ms` for it (a snapshot younger than [`FRESH_MS`] answers at once). `Err`
/// when no screen is being drawn.
pub fn fetch(data_dir: &Path, wait_ms: u64) -> Result<Snapshot, String> {
    if !alive(data_dir) {
        return Err("no screen is being drawn on the device right now (is anyone signed in? the shell may be asleep)".into());
    }
    {
        let mut g = slots();
        let s = g.entry(data_dir.to_path_buf()).or_default();
        s.want_until = Some(Instant::now() + Duration::from_secs(WANT_SECS));
        if let Some((snap, at)) = &s.snap {
            if at.elapsed().as_millis() < FRESH_MS {
                return Ok(snap.clone());
            }
        }
        s.fresh = false;
    }
    let end = Instant::now() + Duration::from_millis(wait_ms);
    loop {
        {
            let g = slots();
            if let Some(s) = g.get(data_dir) {
                if s.fresh {
                    if let Some((snap, _)) = &s.snap {
                        return Ok(snap.clone());
                    }
                }
            }
        }
        if Instant::now() >= end {
            return Err("the screen did not answer in time; try again".into());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Forget everything (developer mode went off): no frame is kept.
pub fn clear(data_dir: &Path) {
    slots().remove(data_dir);
}

#[cfg(test)]
#[path = "devmode_devtools_tests.rs"]
mod devtools_tests;
