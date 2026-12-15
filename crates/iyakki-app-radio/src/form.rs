//! The small form of the Radio app (add a station, find a station): text fields with a caret, walked with Tab, Up, Down and Enter as the toolkit's
//! form is. The SDK has no form widget (docs/development/SDK-MIGRATION-CALENDAR-NOTES.md), so this is the app's own, text fields only.

use iyakki_ui_sdk::event::UiKey;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormOut {
    None,
    Submit,
    Cancel,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub label: &'static str,
    pub hint: &'static str,
    pub value: String,
    /// The caret, counted in characters.
    pub caret: usize,
}

#[derive(Clone, Debug)]
pub struct Form {
    pub title: &'static str,
    pub fields: Vec<Field>,
    pub focus: usize,
    pub error: Option<String>,
}

/// The most characters a field takes (the toolkit's form takes 4096).
pub const MAX_FIELD: usize = 4096;

impl Form {
    pub fn new(title: &'static str) -> Form {
        Form { title, fields: vec![], focus: 0, error: None }
    }

    pub fn text(mut self, label: &'static str, init: &str, hint: &'static str) -> Form {
        self.fields.push(Field { label, hint, value: init.to_string(), caret: init.chars().count() });
        self
    }

    pub fn value(&self, i: usize) -> String {
        self.fields.get(i).map(|f| f.value.trim().to_string()).unwrap_or_default()
    }

    /// A click on a field.
    pub fn focus_at(&mut self, i: usize) {
        if i < self.fields.len() {
            self.focus = i;
        }
    }

    fn byte_at(s: &str, chars: usize) -> usize {
        s.char_indices().nth(chars).map_or(s.len(), |(b, _)| b)
    }

    /// Typed, pasted or composed text for the field that has the focus.
    pub fn insert(&mut self, text: &str) {
        if let Some(f) = self.fields.get_mut(self.focus) {
            for c in text.chars().filter(|c| !c.is_control()) {
                if f.value.chars().count() >= MAX_FIELD {
                    break;
                }
                let at = Self::byte_at(&f.value, f.caret);
                f.value.insert(at, c);
                f.caret += 1;
            }
        }
    }

    pub fn key(&mut self, k: UiKey) -> FormOut {
        let n = self.fields.len().max(1);
        match k {
            UiKey::Esc => return FormOut::Cancel,
            UiKey::Enter => {
                if self.focus + 1 < n {
                    // Enter walks through the fields, and submits on the last
                    self.focus += 1;
                    return FormOut::None;
                }
                return FormOut::Submit;
            }
            UiKey::Tab | UiKey::Down => self.focus = (self.focus + 1) % n,
            UiKey::Up => self.focus = (self.focus + n - 1) % n,
            UiKey::Left | UiKey::Right => {
                if let Some(f) = self.fields.get_mut(self.focus) {
                    f.caret = if k == UiKey::Right { (f.caret + 1).min(f.value.chars().count()) } else { f.caret.saturating_sub(1) };
                }
            }
            UiKey::Backspace => {
                if let Some(f) = self.fields.get_mut(self.focus) {
                    if f.caret > 0 {
                        let at = Self::byte_at(&f.value, f.caret - 1);
                        f.value.remove(at);
                        f.caret -= 1;
                    }
                }
            }
            UiKey::Delete => {
                if let Some(f) = self.fields.get_mut(self.focus) {
                    if f.caret < f.value.chars().count() {
                        let at = Self::byte_at(&f.value, f.caret);
                        f.value.remove(at);
                    }
                }
            }
            UiKey::Char(c) => self.insert(&c.to_string()),
            // keys the app is only given when it asks (F-SDK-342): the form does not use them
            UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown | UiKey::F(_) => {}
        }
        FormOut::None
    }
}
