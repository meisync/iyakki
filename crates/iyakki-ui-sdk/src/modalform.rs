//! `ModalForm`: a modal dialog with fields (F-SDK-362): the SDK's form for adding a provider, naming a key, typing a path or a number. It ports the
//! behaviour of the older toolkit's `Form` (`iyakki-uikit` `widgets.rs`) to the SDK: Enter walks through the fields and saves on the last, Tab and
//! Shift+Tab (or Up and Down) move between them, Esc cancels, a pasted line goes into the field that has the keyboard.
//!
//! ```text
//! let mut f = ModalForm::new(700, "Add provider").with_note("Where to get a key: the provider's site.")
//!     .text("Name", "", "lowercase letters and digits").secret("API key", "kept in your vault").number("Timeout (s)", "30", Some(1.0), Some(600.0), "");
//! event(Action): if f.owns(a) { match f.action(a) { FormEvent::Submit => .., FormEvent::Cancel => .., FormEvent::Browse(i) => .., _ => {} } }
//! event(Key):    match f.key(k) { .. }       event(Text(t)): f.text_in(&t)         // a modal form takes every key
//! view:          f.draw(c, th, &metrics, area)
//! after Submit:  f.value(0), f.raw(1), f.number_of(2)   then f.clear_secrets()
//! ```
//!
//! Field kinds: **text**; **secret** (shown as bullets, never in the display list, never in a screen reader's name or value: only how many
//! characters it has is drawn, as bullets; [`ModalForm::clear_secrets`] overwrites it, and `Debug` prints no text); **path** (a text box and a Browse
//! button: the button makes `FormEvent::Browse(i)`, the app opens its file picker and sets the answer with `set_value`; a live "it exists" line is the app's
//! to write with `set_hint`); **number** (accepts digits, a sign and a point; Save is refused with an error line when the text is not a number
//! or is outside `min..=max`); **choice** (Left and Right, or the two small buttons, cycle through the options).
//!
//! Suggestions (F-SDK-3030): `set_suggestions(i, names)` shows up to six names under a text or several-line field as buttons named "Suggestion x"; a tap puts the name in
//! place of the word at the end of the field (letters, digits and `_ . :`) and says `FormEvent::Changed(i)`, after which the app asks again for the new text. The names
//! are the app's (a data source's completion); the form only draws and puts them in.
//!
//! Save is refused with the error line when a `required` field is empty or a number is wrong, and the keyboard goes to that field. The dialog
//! is the Material dialog of [`crate::modal::Dialog`] (scrim, raised surface, headline, text and filled buttons); when the area is too small for
//! all of it the body scrolls (the wheel, the scroll bar, and the keyboard follows the field it is on) and the title, the buttons and the error
//! line stay.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::event::UiKey;
use crate::formrows::mini_button;
use crate::geom::Rect;
use crate::dialogparts::{Footer, FooterButton, FooterRole};
use crate::modal::{Body, Dialog, DialogMemory, DialogSize};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// The most fields, the longest text of a field, the most bullets drawn for a secret.
pub const MAX_FIELDS: usize = 8;
pub const MAX_TEXT: usize = 4096;
const MAX_BULLETS: usize = 64;
const F_STRIDE: u32 = 4;
const F_BOX: u32 = 0;
const F_BROWSE: u32 = 1;
const F_PREV: u32 = 2;
const F_NEXT: u32 = 3;
const A_BACKDROP: u32 = 0;
/// The footer of the dialog the form is drawn as puts Cancel on `1` and the main button on `2`.
const A_CANCEL: u32 = 1;
const A_SAVE: u32 = 2;
const A_FIELD0: u32 = 8;
/// How many action numbers a modal form uses from its base.
/// F-SDK-3030: the buttons of suggestions: `MAX_SUGGEST` per field, after the field buttons. To remove: delete these two lines and the suggestion code.
pub const MAX_SUGGEST: usize = 6;
const A_SUGGEST0: u32 = A_FIELD0 + MAX_FIELDS as u32 * F_STRIDE;
const MAX_SUGGEST_CHARS: usize = 80;
pub const ACTIONS: u32 = A_SUGGEST0 + (MAX_FIELDS * MAX_SUGGEST) as u32;
/// The width of the Browse button in text sizes, and how far the longest hint's text may go before it wraps (the full width).
const EM_BROWSE: f32 = 6.0;
/// At most this many lines of the error line are kept when the dialog is short of room.
const BULLET: char = '\u{2022}';

/// What a field holds and how it is edited.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text,
    Secret,
    Path,
    Number { min: Option<f64>, max: Option<f64> },
    Choice(Vec<String>),
    /// Several lines (F-SDK-2105): Enter makes a new line, Shift+Enter saves, Up and Down move the caret between lines; the box shows this many lines and scrolls.
    Multi { rows: u8 },
}

/// What a key, a tap or pasted text meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormEvent {
    None,
    /// Save was pressed (or Enter on the last field) and every field passed its check.
    Submit,
    Cancel,
    /// The field with this number changed (its text or its choice).
    Changed(usize),
    /// Browse was pressed on a path field: the app opens its picker.
    Browse(usize),
}

#[derive(Clone)]
struct Field {
    label: String,
    kind: Kind,
    hint: String,
    text: Vec<char>,
    caret: usize,
    required: bool,
    choice: usize,
    /// F-SDK-3030: names offered under the box (the engine's completion); at most `MAX_SUGGEST`.
    suggest: Vec<String>,
}

impl std::fmt::Debug for Field {
    // a secret's characters never reach a log or a failed test: only the kind and how many there are
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.kind == Kind::Secret {
            write!(f, "Field {{ {:?}, secret of {} characters }}", self.label, self.text.len())
        } else {
            write!(f, "Field {{ {:?}, {:?}, {:?} }}", self.label, self.kind, self.text.iter().collect::<String>())
        }
    }
}

/// Whether a character may be in a field of this kind: a control character never, except the end of a line in a field of several lines.
fn keeps(kind: &Kind, c: char) -> bool {
    !c.is_control() || (c == '\n' && matches!(kind, Kind::Multi { .. }))
}

/// Where the lines of `text` start and end (in characters) when they are broken at a line end and wherever the next character would not fit in `width`.
/// A line that ends at a line end stops before it. `measure` gives the width of a piece of text.
pub fn wrap_lines(text: &[char], width: f32, measure: &mut dyn FnMut(&str) -> f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    while start <= text.len() {
        let mut end = start;
        let mut piece = String::new();
        while end < text.len() && text[end] != '\n' {
            piece.push(text[end]);
            if end > start && measure(&piece) > width {
                piece.pop();
                break;
            }
            end += 1;
        }
        out.push((start, end));
        if end < text.len() && text[end] == '\n' {
            start = end + 1;
        } else if end >= text.len() {
            break;
        } else {
            start = end;
        }
    }
    out
}

/// The line of `lines` a caret at character `caret` is on, and its column.
pub fn caret_line(lines: &[(usize, usize)], caret: usize) -> (usize, usize) {
    let i = lines.iter().rposition(|l| l.0 <= caret).unwrap_or(0);
    (i, caret.saturating_sub(lines.get(i).map_or(0, |l| l.0)))
}

impl Field {
    fn new(label: &str, kind: Kind, init: &str, hint: &str) -> Field {
        let text: Vec<char> = init.chars().filter(|c| keeps(&kind, *c)).take(MAX_TEXT).collect();
        Field { label: label.into(), kind, hint: hint.into(), caret: text.len(), text, required: false, choice: 0, suggest: Vec::new() }
    }

    fn editable(&self) -> bool {
        !matches!(self.kind, Kind::Choice(_))
    }

    fn string(&self) -> String {
        self.text.iter().collect()
    }

    fn insert(&mut self, ch: char) -> bool {
        if !self.editable() || !keeps(&self.kind, ch) || self.text.len() >= MAX_TEXT {
            return false;
        }
        if matches!(self.kind, Kind::Number { .. }) && !(ch.is_ascii_digit() || matches!(ch, '-' | '+' | '.')) {
            return false;
        }
        self.text.insert(self.caret, ch);
        self.caret += 1;
        true
    }

    fn cycle(&mut self, d: i64) -> bool {
        let Kind::Choice(opts) = &self.kind else { return false };
        if opts.is_empty() {
            return false;
        }
        self.choice = (self.choice as i64 + d).rem_euclid(opts.len() as i64) as usize;
        true
    }
}

/// A form in a dialog.
#[derive(Clone, Debug)]
pub struct ModalForm {
    base: u32,
    pub title: String,
    /// Words under the title that explain the form (how to get a key, for example); wrapped to the width.
    pub note: String,
    submit: String,
    fields: Vec<Field>,
    focus: usize,
    error: Option<String>,
    /// The scroll state of the body, shared by the clones.
    view: DialogMemory,
    /// Enter submits from any field (Tab and the arrows move between them).
    enter_submits: bool,
}

impl ModalForm {
    pub fn new(action_base: u32, title: &str) -> ModalForm {
        ModalForm { base: action_base, title: title.into(), note: String::new(), submit: "Save".into(), fields: Vec::new(), focus: 0, error: None, view: DialogMemory::new(), enter_submits: false }
    }

    /// Enter submits from any field, so a form with a first line that matters and optional fields after it ends with one Enter (Tab and the arrows move between the fields).
    pub fn with_enter_submits(mut self) -> ModalForm {
        self.enter_submits = true;
        self
    }

    pub fn with_note(mut self, note: &str) -> ModalForm {
        self.note = note.into();
        self
    }

    /// The label of the main button (Save by default).
    pub fn with_submit(mut self, label: &str) -> ModalForm {
        self.submit = label.into();
        self
    }

    fn add(mut self, f: Field) -> ModalForm {
        if self.fields.len() < MAX_FIELDS {
            self.fields.push(f);
        }
        self
    }

    pub fn text(self, label: &str, init: &str, hint: &str) -> ModalForm {
        self.add(Field::new(label, Kind::Text, init, hint))
    }

    pub fn secret(self, label: &str, hint: &str) -> ModalForm {
        self.add(Field::new(label, Kind::Secret, "", hint))
    }

    pub fn path(self, label: &str, init: &str, hint: &str) -> ModalForm {
        self.add(Field::new(label, Kind::Path, init, hint))
    }

    pub fn number(self, label: &str, init: &str, min: Option<f64>, max: Option<f64>, hint: &str) -> ModalForm {
        self.add(Field::new(label, Kind::Number { min, max }, init, hint))
    }

    /// A field of several lines (a commit message, a note): the box shows `rows` lines (1 to 12) and scrolls after them.
    pub fn multiline(self, label: &str, init: &str, rows: u8, hint: &str) -> ModalForm {
        self.add(Field::new(label, Kind::Multi { rows: rows.clamp(1, 12) }, init, hint))
    }

    pub fn choice(self, label: &str, options: &[&str], selected: usize, hint: &str) -> ModalForm {
        let mut f = Field::new(label, Kind::Choice(options.iter().map(|s| s.to_string()).collect()), "", hint);
        f.choice = selected.min(options.len().saturating_sub(1));
        self.add(f)
    }

    /// Mark the field added last as one that must not be empty.
    pub fn required(mut self) -> ModalForm {
        if let Some(f) = self.fields.last_mut() {
            f.required = true;
        }
        self
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    pub fn len(&self) -> usize {
        self.fields.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// The field the keyboard is on.
    pub fn focus(&self) -> usize {
        self.focus
    }

    pub fn set_focus(&mut self, i: usize) {
        if i < self.fields.len() {
            self.focus = i;
        }
    }

    /// The text of field `i` without blanks at its ends.
    pub fn value(&self, i: usize) -> String {
        self.fields.get(i).map(|f| f.string().trim().to_string()).unwrap_or_default()
    }

    /// F-SDK-3030: offer these names under field `i` (a text or several-line field): at most six, each cut to 80 characters. A tap on one puts it in place of the
    /// word being typed ([`FormEvent::Changed`]); an empty list takes the buttons away. The app asks again after every change of the text.
    pub fn set_suggestions(&mut self, i: usize, names: Vec<String>) {
        if let Some(f) = self.fields.get_mut(i).filter(|f| matches!(f.kind, Kind::Text | Kind::Multi { .. })) {
            f.suggest = names.into_iter().filter(|n| !n.trim().is_empty()).map(|n| n.chars().take(MAX_SUGGEST_CHARS).collect()).take(MAX_SUGGEST).collect();
        }
    }

    /// F-SDK-3030: the names offered under field `i` now.
    pub fn suggestions(&self, i: usize) -> Vec<String> {
        self.fields.get(i).map(|f| f.suggest.clone()).unwrap_or_default()
    }

    /// F-SDK-3030: the word the caret ends: the letters, digits and `_ . :` before the end of the text (empty when the text ends in anything else).
    pub fn word_at_end(&self, i: usize) -> String {
        let Some(f) = self.fields.get(i) else { return String::new() };
        let w: Vec<char> = f.text.iter().rev().take_while(|c| c.is_alphanumeric() || matches!(**c, '_' | '.' | ':')).cloned().collect();
        w.into_iter().rev().collect()
    }

    /// The label of field `i` (empty when there is none).
    pub fn label_of(&self, i: usize) -> String {
        self.fields.get(i).map(|f| f.label.clone()).unwrap_or_default()
    }

    /// The exact text of field `i` (a secret keeps its spaces).
    pub fn raw(&self, i: usize) -> String {
        self.fields.get(i).map(Field::string).unwrap_or_default()
    }

    /// The number in field `i`, if it holds one.
    pub fn number_of(&self, i: usize) -> Option<f64> {
        self.value(i).parse::<f64>().ok().filter(|n| n.is_finite())
    }

    /// The option a choice field has.
    pub fn choice_of(&self, i: usize) -> usize {
        self.fields.get(i).map_or(0, |f| f.choice)
    }

    /// Put text in field `i` (the answer of a file picker, a suggestion); the caret goes to the end.
    pub fn set_value(&mut self, i: usize, v: &str) {
        if let Some(f) = self.fields.get_mut(i) {
            if f.editable() {
                f.text = v.chars().filter(|c| keeps(&f.kind, *c)).take(MAX_TEXT).collect();
                f.caret = f.text.len();
            }
        }
    }

    pub fn set_choice(&mut self, i: usize, n: usize) {
        if let Some(f) = self.fields.get_mut(i) {
            if let Kind::Choice(o) = &f.kind {
                f.choice = n.min(o.len().saturating_sub(1));
            }
        }
    }

    /// Change the line under field `i` (a live check of a path: "this folder exists").
    pub fn set_hint(&mut self, i: usize, hint: &str) {
        if let Some(f) = self.fields.get_mut(i) {
            f.hint = hint.into();
        }
    }

    /// The error line under the fields (the owner's, for example "the key was refused"); `None` clears it.
    pub fn set_error(&mut self, e: Option<&str>) {
        self.error = e.map(str::to_string);
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Overwrite and empty every secret field (call it after the secret was taken).
    pub fn clear_secrets(&mut self) {
        for f in self.fields.iter_mut().filter(|f| f.kind == Kind::Secret) {
            for ch in f.text.iter_mut() {
                *ch = '\0';
            }
            f.text.clear();
            f.caret = 0;
        }
    }

    /// Check every field; on the first that fails the keyboard goes there and the error line says what is wrong.
    pub fn validate(&mut self) -> bool {
        for i in 0..self.fields.len() {
            let f = &self.fields[i];
            let v = f.string();
            let v = v.trim();
            let bad = if f.required && v.is_empty() && f.editable() {
                Some(format!("{} is required", f.label))
            } else if let (Kind::Number { min, max }, false) = (&f.kind, v.is_empty()) {
                let ok = v.parse::<f64>().ok().filter(|n| n.is_finite()).is_some_and(|n| min.is_none_or(|a| n >= a) && max.is_none_or(|b| n <= b));
                if ok {
                    None
                } else {
                    Some(match (min, max) {
                        (Some(a), Some(b)) => format!("{} must be a number from {a} to {b}", f.label),
                        (Some(a), None) => format!("{} must be a number, {a} or more", f.label),
                        (None, Some(b)) => format!("{} must be a number, {b} or less", f.label),
                        (None, None) => format!("{} must be a number", f.label),
                    })
                }
            } else {
                None
            };
            if let Some(e) = bad {
                self.focus = i;
                self.error = Some(e);
                return false;
            }
        }
        self.error = None;
        true
    }

    fn submit(&mut self) -> FormEvent {
        if self.validate() {
            FormEvent::Submit
        } else {
            FormEvent::None
        }
    }

    pub fn action(&mut self, a: u32) -> FormEvent {
        if !self.owns(a) {
            return FormEvent::None;
        }
        let r = a - self.base;
        // F-SDK-3030: a suggestion takes the place of the word at the end of its field
        if r >= A_SUGGEST0 {
            let (i, n) = (((r - A_SUGGEST0) as usize) / MAX_SUGGEST, ((r - A_SUGGEST0) as usize) % MAX_SUGGEST);
            let Some(name) = self.fields.get(i).and_then(|f| f.suggest.get(n)).cloned() else { return FormEvent::None };
            let word = self.word_at_end(i).chars().count();
            self.focus = i;
            if let Some(f) = self.fields.get_mut(i) {
                f.text.truncate(f.text.len().saturating_sub(word));
                f.text.extend(name.chars().filter(|c| keeps(&f.kind, *c)));
                f.text.truncate(MAX_TEXT);
                f.caret = f.text.len();
                f.suggest.clear();
            }
            return FormEvent::Changed(i);
        }
        match r {
            A_BACKDROP => FormEvent::None,
            A_SAVE => self.submit(),
            A_CANCEL => FormEvent::Cancel,
            _ if r >= A_FIELD0 => {
                let (i, part) = (((r - A_FIELD0) / F_STRIDE) as usize, (r - A_FIELD0) % F_STRIDE);
                if i >= self.fields.len() {
                    return FormEvent::None;
                }
                self.focus = i;
                match part {
                    F_BROWSE if self.fields[i].kind == Kind::Path => FormEvent::Browse(i),
                    F_PREV if self.fields[i].cycle(-1) => FormEvent::Changed(i),
                    F_NEXT if self.fields[i].cycle(1) => FormEvent::Changed(i),
                    _ => FormEvent::None,
                }
            }
            _ => FormEvent::None,
        }
    }

    /// Pasted or composed text goes into the field that has the keyboard (control characters, such as the end of a line, are dropped).
    pub fn text_in(&mut self, t: &str) -> FormEvent {
        let i = self.focus;
        let Some(f) = self.fields.get_mut(i) else { return FormEvent::None };
        let mut any = false;
        for ch in t.chars() {
            any |= f.insert(ch);
        }
        if any {
            FormEvent::Changed(i)
        } else {
            FormEvent::None
        }
    }

    pub fn key(&mut self, k: UiKey) -> FormEvent {
        self.key_mod(k, false)
    }

    pub fn key_mod(&mut self, k: UiKey, shift: bool) -> FormEvent {
        let n = self.fields.len();
        let i = self.focus;
        let multi = matches!(self.fields.get(i).map(|f| &f.kind), Some(Kind::Multi { .. }));
        if multi {
            match k {
                UiKey::Enter if !shift => {
                    let added = self.fields.get_mut(i).is_some_and(|f| f.insert('\n'));
                    return if added { FormEvent::Changed(i) } else { FormEvent::None };
                }
                UiKey::Up | UiKey::Down => {
                    let f = &mut self.fields[i];
                    let lines = wrap_lines(&f.text, f32::MAX, &mut |t| t.chars().count() as f32);
                    let (line, col) = caret_line(&lines, f.caret);
                    let target = if k == UiKey::Up { line.checked_sub(1) } else { (line + 1 < lines.len()).then_some(line + 1) };
                    if let Some(t) = target {
                        let (a, b) = lines[t];
                        f.caret = a + col.min(b - a);
                        return FormEvent::None;
                    }
                }
                _ => {}
            }
        }
        match k {
            UiKey::Esc => return FormEvent::Cancel,
            UiKey::Enter => {
                if i + 1 < n && !self.enter_submits && !multi {
                    self.focus += 1;
                    return FormEvent::None;
                }
                return self.submit();
            }
            UiKey::Tab if shift => {
                if n > 0 {
                    self.focus = (i + n - 1) % n;
                }
            }
            UiKey::Tab | UiKey::Down => {
                if n > 0 {
                    self.focus = (i + 1) % n;
                }
            }
            UiKey::Up => {
                if n > 0 {
                    self.focus = (i + n - 1) % n;
                }
            }
            _ => {}
        }
        let Some(f) = self.fields.get_mut(i) else { return FormEvent::None };
        match k {
            UiKey::Left | UiKey::Right if !f.editable() => {
                if f.cycle(if k == UiKey::Right { 1 } else { -1 }) {
                    return FormEvent::Changed(i);
                }
            }
            UiKey::Left => f.caret = f.caret.saturating_sub(1),
            UiKey::Right => f.caret = (f.caret + 1).min(f.text.len()),
            UiKey::Backspace if f.editable() && f.caret > 0 => {
                f.caret -= 1;
                f.text.remove(f.caret);
                return FormEvent::Changed(i);
            }
            UiKey::Delete if f.editable() && f.caret < f.text.len() => {
                f.text.remove(f.caret);
                return FormEvent::Changed(i);
            }
            UiKey::Char(ch) if f.insert(ch) => return FormEvent::Changed(i),
            _ => {}
        }
        FormEvent::None
    }

    fn box_h(m: &Metrics) -> f32 {
        m.control_h().max(m.size(TypeRole::Label) + 2.0 * m.gap(Space::Sm))
    }

    /// The height of the box of a field: one line, or the lines of a field of several lines.
    fn box_of(f: &Field, m: &Metrics) -> f32 {
        match f.kind {
            Kind::Multi { rows } => {
                // at a very large text size the box shows fewer lines (it scrolls), so a form on a phone still fits its dialog
                let rows = if m.text_scale >= BIG_TEXT { rows.min(BIG_TEXT_ROWS) } else { rows };
                (m.leading(m.size(TypeRole::Label)) * f32::from(rows) + 2.0 * m.gap(Space::Sm)).max(Self::box_h(m))
            }
            _ => Self::box_h(m),
        }
    }

    /// The height of field `i`: its label (wrapped), the box, the Browse button under it when the box is too narrow to share a line, the hint.
    fn field_h(&self, c: &mut dyn Canvas, m: &Metrics, iw: f32, i: usize) -> f32 {
        let (ss, sc, sm) = (m.size(TypeRole::Small), m.size(TypeRole::Caption), m.gap(Space::Sm));
        let f = &self.fields[i];
        let mut h = wrap(c, ss, TextStyle::Bold, &f.label, iw).len() as f32 * m.leading(ss) + m.gap(Space::Xxs) + Self::box_of(f, m) + sm;
        if f.kind == Kind::Path && browse_below(c, m, iw) {
            h += Self::box_h(m) + sm;
        }
        if !f.suggest.is_empty() {
            h += chip_rows(c, m, iw, &f.suggest).1 + sm;
        }
        if !self.fields[i].hint.is_empty() {
            h += wrap(c, sc, TextStyle::Regular, &f.hint, iw).len() as f32 * m.leading(sc) + sm;
        }
        h
    }

    /// Draw fields `first..last` with their labels, boxes and hints from (`x`, `y`), `iw` wide; returns the `y` under them.
    /// The panel of a [`ModalForm`] and the body of a form [`crate::modal::Dialog`] both call it.
    #[allow(clippy::too_many_arguments)]
    fn draw_fields(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, iw: f32, first: usize, last: usize) -> f32 {
        let (ss, sc, sl) = (m.size(TypeRole::Small), m.size(TypeRole::Caption), m.size(TypeRole::Label));
        let sm = m.gap(Space::Sm);
        for i in first..last {
            let f = &self.fields[i];
            let bh = Self::box_of(f, m);
            let focused = i == self.focus;
            for l in wrap(c, ss, TextStyle::Bold, &f.label, iw) {
                c.text(x, y, ss, iyakki_uikit::skins::legible(if focused { th.text } else { th.muted }, th.panel), &l, TextStyle::Bold);
                y += m.leading(ss);
            }
            y += m.gap(Space::Xxs);
            let below = f.kind == Kind::Path && browse_below(c, m, iw);
            let a = |part: u32| self.base + A_FIELD0 + i as u32 * F_STRIDE + part;
            let row = Rect::new(x, y, iw, bh);
            match &f.kind {
                Kind::Choice(opts) => {
                    let side = bh;
                    mini_button(c, th, m, Rect::new(row.x, y, side, bh), false, &format!("Previous {}", f.label), a(F_PREV), true, "");
                    mini_button(c, th, m, Rect::new(row.right() - side, y, side, bh), true, &format!("Next {}", f.label), a(F_NEXT), true, "");
                    let mid = Rect::new(row.x + side + sm, y, (row.w - 2.0 * side - 2.0 * sm).max(0.0), bh);
                    let shown = opts.get(f.choice).cloned().unwrap_or_default();
                    if focused {
                        c.outline(mid, m.tokens.radius_for(Radius::Sm, mid.h), m.tokens.focus_width(), th.accent);
                    }
                    let t = fit(c, sl, &shown, TextStyle::Regular, (mid.w - 2.0 * sm).max(0.0));
                    let tw = c.measure(sl, &t, TextStyle::Regular);
                    c.text(mid.x + ((mid.w - tw) / 2.0).max(0.0), mid.y + ((mid.h - sl) / 2.0).max(0.0), sl, th.text, &t, TextStyle::Regular);
                    c.hit(mid, Hit::new(a(F_BOX), format!("{}: {}", f.label, shown), Role::Button).with_value(shown));
                }
                kind => {
                    let mut input = row;
                    if *kind == Kind::Path {
                        let b = if below {
                            Rect::new(row.x, y + bh + sm, iw, bh)
                        } else {
                            let bw = m.em(EM_BROWSE).min(iw / 2.0);
                            input = Rect::new(row.x, y, (iw - bw - sm).max(0.0), bh);
                            Rect::new(row.right() - bw, y, bw, bh)
                        };
                        widgets::surface(c, th, m, b, th.button, Radius::Md, false);
                        let word = fit(c, sl, "Browse", TextStyle::Bold, (b.w - 2.0 * m.gap(Space::Sm)).max(0.0));
                        let ww = c.measure(sl, &word, TextStyle::Bold);
                        c.text(b.x + ((b.w - ww) / 2.0).max(0.0), b.y + ((b.h - sl) / 2.0).max(0.0), sl, iyakki_uikit::skins::legible(th.text, th.button), &word, TextStyle::Bold);
                        // named for what it browses for (the screen reader), its visible word is Browse
                        c.hit(b, Hit::new(a(F_BROWSE), format!("Browse for {}", f.label), Role::Button));
                    }
                    let secret = *kind == Kind::Secret;
                    let shown: Vec<char> = if secret { vec![BULLET; f.text.len().min(MAX_BULLETS)] } else { f.text.clone() };
                    let caret = if secret { f.caret.min(shown.len()) } else { f.caret };
                    if let Kind::Multi { .. } = kind {
                        draw_multi(c, th, m, input, &shown, caret, focused);
                    } else {
                        draw_input(c, th, m, input, &shown, caret, focused);
                    }
                    let hit = Hit::new(a(F_BOX), f.label.clone(), Role::Field);
                    c.hit(input, if secret { hit.with_state(Hit::SECRET) } else { hit.with_value(f.string().chars().take(256).collect::<String>()) });
                }
            }
            y += bh + sm;
            if below {
                y += bh + sm;
            }
            // F-SDK-3030: the suggestions, as buttons in rows under the box
            if !f.suggest.is_empty() {
                let (spots, total) = chip_rows(c, m, iw, &f.suggest);
                for (n, r) in spots.into_iter().enumerate() {
                    let r = Rect::new(x + r.x, y + r.y, r.w, r.h);
                    widgets::surface(c, th, m, r, th.button, Radius::Md, false);
                    let t = fit(c, sl, &f.suggest[n], TextStyle::Regular, (r.w - 2.0 * sm).max(0.0));
                    let tw = c.measure(sl, &t, TextStyle::Regular);
                    c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - sl) / 2.0).max(0.0), sl, th.text, &t, TextStyle::Regular);
                    c.hit(r, Hit::new(self.base + A_SUGGEST0 + (i * MAX_SUGGEST + n) as u32, format!("Suggestion {}", f.suggest[n]), Role::Button));
                }
                y += total + sm;
            }
            if !self.fields[i].hint.is_empty() {
                for l in wrap(c, sc, TextStyle::Regular, &f.hint, iw) {
                    c.text(x, y, sc, iyakki_uikit::skins::legible(th.dim, th.panel), &l, TextStyle::Regular);
                    y += m.leading(sc);
                }
                y += sm;
            }
        }
        y
    }

    /// The height of the note above the fields (0 without one): it is part of the body, so it scrolls and is never cut.
    fn note_h(&self, c: &mut dyn Canvas, m: &Metrics, iw: f32) -> f32 {
        if self.note.is_empty() {
            return 0.0;
        }
        let ss = m.size(TypeRole::Small);
        wrap(c, ss, TextStyle::Regular, &self.note, iw).len() as f32 * m.leading(ss) + m.gap(Space::Sm)
    }

    /// The note, then every field with all its hints, for the body of a form [`crate::modal::Dialog`]; returns the `y` under them.
    pub(crate) fn draw_body(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, iw: f32) -> f32 {
        if !self.note.is_empty() {
            let ss = m.size(TypeRole::Small);
            for l in wrap(c, ss, TextStyle::Regular, &self.note, iw) {
                c.text(x, y, ss, th.muted, &l, TextStyle::Regular);
                y += m.leading(ss);
            }
            y += m.gap(Space::Sm);
        }
        self.draw_fields(c, th, m, x, y, iw, 0, self.fields.len())
    }

    /// Where field `i` starts and how high it is in the body (all hints shown), so a scroll area can keep the focused field in view.
    pub(crate) fn field_span(&self, c: &mut dyn Canvas, m: &Metrics, iw: f32, i: usize) -> (f32, f32) {
        let top: f32 = self.note_h(c, m, iw) + (0..i.min(self.fields.len())).map(|k| self.field_h(c, m, iw, k)).sum::<f32>();
        let h = if i < self.fields.len() { self.field_h(c, m, iw, i) } else { 0.0 };
        (top, h)
    }

    /// The height of every field with all its hints at width `iw` (the body of a form dialog).
    pub(crate) fn fields_height(&self, c: &mut dyn Canvas, m: &Metrics, iw: f32) -> f32 {
        self.note_h(c, m, iw) + (0..self.fields.len()).map(|i| self.field_h(c, m, iw, i)).sum::<f32>()
    }

    /// Move the action numbers of the form: a form body of a dialog sits behind the dialog's own numbers.
    pub fn with_base(mut self, base: u32) -> ModalForm {
        self.base = base;
        self
    }

    /// Draw the form as a Material dialog (the one of [`crate::modal::Dialog`]) over the whole `area`: the scrim of the skin, the raised surface, the title
    /// as the headline and the note under it, the fields in a body that scrolls, the error line, and Cancel (a text button) at the left of the main
    /// button (filled). The action numbers are the form's own (`base + 1` Cancel, `base + 2` the main button, the fields behind them), so
    /// [`ModalForm::action`] answers every tap; the keyboard stays in the fields (no ring on the buttons).
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        self.as_dialog().draw(c, th, m, area);
    }

    /// F-SDK-811b: [`ModalForm::draw`] for a form that has been answered and is only finishing its exit (`dismiss`, until `is_closed`): it looks the same but
    /// registers no scrim and no buttons, so a tap meant for the page under it is not swallowed while it fades.
    pub fn draw_closing(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        self.as_dialog().draw_closing(c, th, m, area);
    }

    /// The dialog this form is drawn as. The scroll state is the form's own, so a form drawn again each frame keeps its place.
    fn as_dialog(&self) -> Dialog {
        let footer = Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new(&self.submit, "save", FooterRole::Primary)]);
        let d = Dialog::with_footer(self.base, &self.title, footer).size(DialogSize::Large).modal_strict().no_footer_ring().with_body(Body::Form(Box::new(self.clone()))).drag_body();
        d.remember(&self.view)
    }

    /// F-SDK-811: the host's clock (`UiCx::now_ms`) for the entry transition of this form's dialog: call it in `view` each frame while the form is open. 0 is no
    /// clock (the form is drawn whole). See [`crate::modal::DialogMemory::tick`].
    pub fn tick(&self, now_ms: u64) {
        self.view.tick(now_ms);
    }

    /// The same as [`ModalForm::tick`], under the name [`crate::modal::Dialog::run`] has: call it in `view` with `UiCx::now_ms` before drawing the form.
    pub fn run(&self, now_ms: u64) {
        self.view.tick(now_ms);
    }

    /// F-SDK-811: begin the exit; keep drawing the form until [`ModalForm::is_closed`].
    pub fn dismiss(&self, now_ms: u64) {
        self.view.dismiss(now_ms);
    }

    /// The exit has begun.
    pub fn is_closing(&self) -> bool {
        self.view.is_closing()
    }

    /// The exit is over (at once when no clock ever ran): drop the form.
    pub fn is_closed(&self, m: &Metrics) -> bool {
        self.view.is_closed(m)
    }

    /// The wheel over the body of a long form (the form scrolls inside its dialog).
    pub fn wheel(&mut self, n: i32) -> bool {
        self.view.wheel(n)
    }

    /// A pointer on the scroll bar of the body of a long form.
    pub fn pointer(&mut self, p: &crate::event::Pointer) -> bool {
        self.view.pointer(p)
    }

    /// A drag of a finger on the body of a long form (F-SDK-870). True when the body moved.
    pub fn gesture(&mut self, g: &crate::event::Gesture) -> bool {
        self.view.gesture(g)
    }

    /// Whether the body is taller than its window (it scrolls).
    pub fn scrolls(&self) -> bool {
        self.view.scrolls()
    }
}

/// Whether the Browse button of a path field goes under its box (the two would not both be wide enough for their words on one line).
/// F-SDK-3030: where each suggestion's button goes (relative to the field's left edge and the first row) and the height of all the rows: they flow left to right and
/// wrap at the width, and a button is at least a smallest target high.
fn chip_rows(c: &mut dyn Canvas, m: &Metrics, iw: f32, names: &[String]) -> (Vec<Rect>, f32) {
    let (sl, sm) = (m.size(TypeRole::Label), m.gap(Space::Sm));
    let h = ModalForm::box_h(m).max(m.min_target());
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut out = Vec::new();
    for n in names {
        let shown: String = n.chars().take(MAX_SUGGEST_CHARS).collect();
        let w = (c.measure(sl, &shown, TextStyle::Regular) + 2.0 * sm).max(m.min_target()).min(iw);
        if x > 0.0 && x + w > iw + 0.5 {
            x = 0.0;
            y += h + m.gap(Space::Xs);
        }
        out.push(Rect::new(x, y, w, h));
        x += w + m.gap(Space::Xs);
    }
    (out, y + h)
}

fn browse_below(c: &mut dyn Canvas, m: &Metrics, iw: f32) -> bool {
    let sl = m.size(TypeRole::Label);
    iw < 2.0 * (c.measure(sl, "Browse", TextStyle::Bold) + 2.0 * m.gap(Space::Lg)) + m.gap(Space::Sm)
}

/// A one-line box with the text (`shown`) and a caret at character `caret` when focused. The text scrolls so that the caret is in view.
fn draw_input(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, shown: &[char], caret: usize, focused: bool) {
    widgets::input_box(c, th, m, r, focused);
    let sl = m.size(TypeRole::Label);
    let pad = m.gap(Space::Md);
    let inner = Rect::new(r.x + pad, r.y, (r.w - 2.0 * pad).max(0.0), r.h);
    let caret = caret.min(shown.len());
    // the first character shown: drop characters from the left until the text up to the caret fits
    let mut s = caret.saturating_sub(MAX_TEXT_SHOWN);
    while s < caret && c.measure(sl, &shown[s..caret].iter().collect::<String>(), TextStyle::Regular) > inner.w - m.gap(Space::Sm) {
        s += 1;
    }
    let text: String = shown[s..].iter().collect();
    let before: String = shown[s..caret].iter().collect();
    let cx = inner.x + c.measure(sl, &before, TextStyle::Regular);
    let y = r.y + ((r.h - sl) / 2.0).max(0.0);
    c.clipped(inner, &mut |cc| {
        cc.text(inner.x, y, sl, th.text, &text, TextStyle::Regular);
        if focused {
            cc.rect(Rect::new(cx, y, m.line(Line::Thick), sl * CARET_K), th.accent);
        }
    });
}

/// The longest stretch of text before the caret looked at when scrolling, and the caret's height in text sizes.
const MAX_TEXT_SHOWN: usize = 256;
const CARET_K: f32 = 1.2;
/// The text size factor from which a field of several lines shows at most [`BIG_TEXT_ROWS`] lines.
const BIG_TEXT: f32 = 2.0;
const BIG_TEXT_ROWS: u8 = 1;

/// A box of several lines: the text broken at the width and at its line ends, the lines that fit shown from the one that keeps the caret in view, the
/// caret at its line and column. A line that goes on past the box is clipped by the box, never drawn outside it.
fn draw_multi(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, shown: &[char], caret: usize, focused: bool) {
    widgets::input_box(c, th, m, r, focused);
    let sl = m.size(TypeRole::Label);
    let lead = m.leading(sl);
    let pad = m.gap(Space::Md);
    let vpad = m.gap(Space::Sm);
    let inner = Rect::new(r.x + pad, r.y + vpad, (r.w - 2.0 * pad).max(0.0), (r.h - 2.0 * vpad).max(0.0));
    let lines = wrap_lines(shown, (inner.w - m.gap(Space::Sm)).max(0.0), &mut |t| c.measure(sl, t, TextStyle::Regular));
    let fit_rows = ((inner.h / lead).floor() as usize).max(1);
    let (cl, ccol) = caret_line(&lines, caret.min(shown.len()));
    let first = (cl + 1).saturating_sub(fit_rows);
    c.clipped(inner, &mut |cc| {
        for (k, &(a, b)) in lines.iter().enumerate().skip(first).take(fit_rows) {
            let y = inner.y + (k - first) as f32 * lead;
            let text: String = shown[a..b].iter().collect();
            cc.text(inner.x, y, sl, th.text, &text, TextStyle::Regular);
            if focused && k == cl {
                let before: String = shown[a..a + ccol.min(b - a)].iter().collect();
                let cx = inner.x + cc.measure(sl, &before, TextStyle::Regular);
                cc.rect(Rect::new(cx, y, m.line(Line::Thick), sl * CARET_K), th.accent);
            }
        }
    });
}
