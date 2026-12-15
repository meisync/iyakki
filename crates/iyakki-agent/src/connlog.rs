//! A short connection log of one SSH tunnel or one VPN profile (F-SDK-6301): the last lines of what the manager did and saw, oldest first.
//! What: a ring of at most [`MAX_LINES`] lines, each `HH:MM:SS` (UTC, from the Unix second the manager was given) then plain words. Why: the
//! netservices pages show the log the person can read and copy, and the managers had no call that returned one. How to remove: delete this
//! file and the `log` call of the two managers; the pages say "the core did not serve the log" as before.
//! A line is built by the manager from its own state words only (never from a key, a password or a server address); the page masks what looks
//! like a secret as well.

use std::collections::VecDeque;

/// How many lines one profile keeps.
pub const MAX_LINES: usize = 100;

/// A longest line (characters); longer text is cut.
const MAX_LINE: usize = 240;

#[derive(Default)]
pub struct Ring(VecDeque<String>);

impl Ring {
    /// Adds a line stamped with `now` (Unix seconds); the oldest line goes when the ring is full.
    pub fn push(&mut self, now: u64, text: &str) {
        let s = now % 86_400;
        let one_line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_LINE).collect();
        if self.0.len() >= MAX_LINES {
            self.0.pop_front();
        }
        self.0.push_back(format!("{:02}:{:02}:{:02} {}", s / 3600, (s / 60) % 60, s % 60, one_line));
    }

    /// The lines, oldest first.
    pub fn lines(&self) -> Vec<String> {
        self.0.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_stamped_cut_and_the_oldest_goes_first() {
        let mut r = Ring::default();
        r.push(3_661, "Started");
        assert_eq!(r.lines(), vec!["01:01:01 Started".to_string()]);
        r.push(3_662, &"x".repeat(1000));
        assert!(r.lines()[1].chars().count() <= 9 + MAX_LINE);
        for i in 0..(MAX_LINES as u64 + 5) {
            r.push(i, "again\nline");
        }
        assert_eq!(r.lines().len(), MAX_LINES);
        assert!(!r.lines().iter().any(|l| l.contains('\n')));
        assert!(!r.lines().iter().any(|l| l.contains("Started")), "the first lines were pushed out");
    }
}
