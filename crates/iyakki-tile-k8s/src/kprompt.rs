//! The kubectl prompt for the developer namespace (F-K8S-33): a window of the K8S tile with a one-line field, the lines it printed and a
//! card for a change. Everything is asked of the core through [`crate::port::K8sPort`] (`kube_prompt`, `kube_prompt_answer`): the tile
//! runs no `kubectl`, picks no namespace by itself and never skips the card. Reads run at once; a change needs the tile's Allow changes
//! switch and then the card, which names the exact command.

use crate::ui::{Key, TextField};

/// What the core said to a line (a mirror of `iyakki_shared::kubeprompt::KubePromptStep`; the tile names no shared crate).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptStep {
    Done { text: String, truncated: bool },
    Ask { id: u64, words: String },
    Refused(String),
}

/// The most lines kept in the window.
pub const KEEP_LINES: usize = 400;

/// The window: the namespace in use, the field, what was printed and the card waiting for an answer.
pub struct PromptWindow {
    pub field: TextField,
    pub namespaces: Vec<String>,
    pub ns: usize,
    /// (text, ok): ok false is drawn as a problem.
    pub lines: Vec<(String, bool)>,
    /// The card: the request's number and the words naming the command.
    pub asking: Option<(u64, String)>,
    pub scroll: usize,
    history: Vec<String>,
    hist_at: usize,
}

impl PromptWindow {
    pub fn new(namespaces: Vec<String>) -> PromptWindow {
        PromptWindow { field: TextField::new("get pods", false), namespaces, ns: 0, lines: Vec::new(), asking: None, scroll: 0, history: Vec::new(), hist_at: 0 }
    }

    /// The namespace lines go to (empty: the core takes the only one).
    pub fn namespace(&self) -> String {
        self.namespaces.get(self.ns).cloned().unwrap_or_default()
    }

    pub fn next_namespace(&mut self) {
        if !self.namespaces.is_empty() {
            self.ns = (self.ns + 1) % self.namespaces.len();
        }
    }

    pub fn push(&mut self, text: &str, ok: bool) {
        for l in text.lines() {
            self.lines.push((l.to_string(), ok));
        }
        if text.is_empty() {
            self.lines.push((String::new(), ok));
        }
        let over = self.lines.len().saturating_sub(KEEP_LINES);
        self.lines.drain(..over);
        self.scroll = 0;
    }

    /// The line the person typed, remembered for Up and Down.
    pub fn remember(&mut self, line: &str) {
        if !line.trim().is_empty() && self.history.last().map(String::as_str) != Some(line) {
            self.history.push(line.to_string());
        }
        self.hist_at = self.history.len();
    }

    /// Up and Down walk the history; PageUp and PageDown scroll the output; the rest goes to the field. (Enter and Esc are the tile's.)
    pub fn key(&mut self, k: &Key) {
        match k {
            Key::Up if self.hist_at > 0 => {
                self.hist_at -= 1;
                self.field.set(&self.history[self.hist_at].clone());
            }
            Key::Down if self.hist_at + 1 < self.history.len() => {
                self.hist_at += 1;
                self.field.set(&self.history[self.hist_at].clone());
            }
            Key::Down if self.hist_at + 1 == self.history.len() => {
                self.hist_at = self.history.len();
                self.field.set("");
            }
            Key::PageUp => self.scroll = (self.scroll + 10).min(self.lines.len()),
            Key::PageDown => self.scroll = self.scroll.saturating_sub(10),
            Key::Up | Key::Down => {}
            other => {
                self.field.handle(other);
            }
        }
    }
}

/// The file named by `-f FILE` or `--filename FILE` in a line, if any.
pub fn file_of(line: &str) -> Option<String> {
    let mut it = line.split_whitespace();
    while let Some(w) = it.next() {
        if w == "-f" || w == "--filename" {
            return it.next().map(str::to_string);
        }
        if let Some(p) = w.strip_prefix("--filename=").or_else(|| w.strip_prefix("-f=")) {
            return Some(p.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_of_a_line_is_found_in_every_spelling() {
        assert_eq!(file_of("apply -f job.yaml"), Some("job.yaml".into()));
        assert_eq!(file_of("apply --filename=a/b.json"), Some("a/b.json".into()));
        assert_eq!(file_of("delete -f=x.yaml"), Some("x.yaml".into()));
        assert_eq!(file_of("get pods -o wide"), None);
        assert_eq!(file_of("apply -f"), None);
    }

    #[test]
    fn the_window_keeps_a_bounded_output_a_history_and_the_namespace_in_turn() {
        let mut w = PromptWindow::new(vec!["dev-a".into(), "dev-b".into()]);
        assert_eq!(w.namespace(), "dev-a");
        w.next_namespace();
        assert_eq!(w.namespace(), "dev-b");
        w.next_namespace();
        assert_eq!(w.namespace(), "dev-a");
        for i in 0..(KEEP_LINES + 50) {
            w.push(&format!("line {i}"), true);
        }
        assert_eq!(w.lines.len(), KEEP_LINES);
        assert_eq!(w.lines.last().unwrap().0, format!("line {}", KEEP_LINES + 49));
        w.remember("get pods");
        w.remember("get pods");
        w.remember("logs job/b");
        w.key(&Key::Up);
        assert_eq!(w.field.value, "logs job/b");
        w.key(&Key::Up);
        assert_eq!(w.field.value, "get pods");
        w.key(&Key::Down);
        assert_eq!(w.field.value, "logs job/b");
        w.key(&Key::Down);
        assert_eq!(w.field.value, "", "past the newest line the field is empty again");
        assert_eq!(PromptWindow::new(vec![]).namespace(), "");
    }
}
