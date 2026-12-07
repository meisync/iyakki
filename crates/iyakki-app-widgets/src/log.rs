//! The event log: one line for every event the bench is given, the same words in the strip, on the Log tab, in the diagnostic pages and in a report.
//!
//! What a person typed never reaches the log by accident: a character, a pasted text and a key with Ctrl or Alt are written as `(character)` or
//! `(N chars, hidden)` unless the page that shows them is a diagnostic one (`show_text`). A secret field of a sample is therefore never in a report.

use iyakki_ui_sdk::event::{Gesture, Mods, Phase, UiEvent, UiKey};

/// How many lines the log keeps.
pub const KEEP: usize = 200;

pub fn gesture_name(g: &Gesture) -> String {
    match g {
        Gesture::Tap { x, y } => format!("gesture tap ({x:.0}, {y:.0})"),
        Gesture::LongPress { x, y } => format!("gesture long press ({x:.0}, {y:.0})"),
        Gesture::DragStart { x, y } => format!("gesture drag start ({x:.0}, {y:.0})"),
        Gesture::Drag { dx, dy } => format!("gesture drag ({dx:.0}, {dy:.0})"),
        Gesture::DragEnd { dx, dy } => format!("gesture drag end ({dx:.0}, {dy:.0})"),
        Gesture::Fling { vx, vy } => format!("gesture fling ({vx:.0}, {vy:.0}) a second"),
        Gesture::Swipe(d) => format!("gesture swipe {d:?}"),
        Gesture::Pinch { scale, x, y } => format!("gesture pinch x{scale:.2} ({x:.0}, {y:.0})"),
        Gesture::PinchEnd { scale } => format!("gesture pinch end x{scale:.2}"),
        Gesture::HeldDrag { dx, dy } => format!("gesture held drag ({dx:.0}, {dy:.0})"),
        Gesture::HeldDragEnd { dx, dy } => format!("gesture held drag end ({dx:.0}, {dy:.0})"),
    }
}

fn mods(m: Mods) -> String {
    if m.is_none() {
        String::new()
    } else {
        format!("{}+", m.text())
    }
}

fn key_name(k: UiKey, show_text: bool) -> String {
    match k {
        UiKey::Char(c) if show_text => format!("{c:?}"),
        UiKey::Char(_) => "(character)".into(),
        other => other.name(),
    }
}

/// The line for an event, or none for the heartbeat (30 a second) and nothing else.
pub fn describe(ev: &UiEvent, show_text: bool) -> Option<String> {
    Some(match ev {
        UiEvent::Tick => return None,
        UiEvent::Pointer(p) => {
            let ph = match p.phase {
                Phase::Down => "down",
                Phase::Move => "move",
                Phase::Up => "up",
                Phase::Cancel => "cancel",
            };
            format!("pointer {} {ph} ({:.0}, {:.0})", p.id, p.x, p.y)
        }
        UiEvent::Gesture(g) => gesture_name(g),
        UiEvent::Wheel(n) => format!("wheel {n}"),
        UiEvent::WheelX(n) => format!("wheelx {n}"),
        UiEvent::Key(k) => format!("key {}", key_name(*k, show_text)),
        UiEvent::KeyMod(k, m) => format!("key {}{}", mods(*m), key_name(*k, show_text)),
        UiEvent::Text(t) => {
            if show_text {
                format!("text {t:?} ({} chars)", t.chars().count())
            } else {
                format!("text ({} chars, hidden)", t.chars().count())
            }
        }
        UiEvent::Action(a) => format!("action {a}"),
        UiEvent::Drop { from, to } => format!("drop {from} onto {to}"),
        UiEvent::Resized => "resized".into(),
        UiEvent::Refresh(p) => format!("refresh {p}"),
    })
}

/// A ring of lines. A pointer move that follows a move of the same pointer takes its place (a drag makes hundreds), with a count.
#[derive(Default, Clone)]
pub struct Log {
    lines: Vec<String>,
    /// How many raw events were added in all (the count the strip shows).
    pub total: usize,
    run: usize,
}

impl Log {
    pub fn push(&mut self, line: String) {
        self.total += 1;
        let is_move = line.starts_with("pointer ") && line.contains(" move ");
        let prev_move = self.lines.last().is_some_and(|l| l.starts_with("pointer ") && l.contains(" move "));
        let same = prev_move && self.lines.last().is_some_and(|l| l.split(' ').nth(1) == line.split(' ').nth(1));
        if is_move && same {
            self.run += 1;
            if let Some(l) = self.lines.last_mut() {
                *l = format!("{line} (x{})", self.run + 1);
            }
            return;
        }
        self.run = 0;
        self.lines.push(line);
        if self.lines.len() > KEEP {
            self.lines.remove(0);
        }
    }

    /// What the component said about an event (not a raw event).
    pub fn said(&mut self, line: &str) {
        self.run = 0;
        self.lines.push(format!("  -> {line}"));
        if self.lines.len() > KEEP {
            self.lines.remove(0);
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn last(&self, n: usize) -> Vec<String> {
        self.lines[self.lines.len().saturating_sub(n)..].to_vec()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.run = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::event::Pointer;

    fn p(phase: Phase, x: f32) -> UiEvent {
        UiEvent::Pointer(Pointer { id: 1, x, y: 5.0, phase, t_ms: 0 })
    }

    #[test]
    fn every_kind_of_event_has_a_line_but_the_heartbeat() {
        assert_eq!(describe(&UiEvent::Tick, false), None);
        assert_eq!(describe(&p(Phase::Down, 10.0), false).as_deref(), Some("pointer 1 down (10, 5)"));
        assert_eq!(describe(&UiEvent::Wheel(-2), false).as_deref(), Some("wheel -2"));
        assert_eq!(describe(&UiEvent::Action(7), false).as_deref(), Some("action 7"));
        assert_eq!(describe(&UiEvent::Key(UiKey::Enter), false).as_deref(), Some("key enter"));
        assert_eq!(describe(&UiEvent::Resized, false).as_deref(), Some("resized"));
        assert_eq!(describe(&UiEvent::Drop { from: 1, to: 2 }, false).as_deref(), Some("drop 1 onto 2"));
        assert!(describe(&UiEvent::Gesture(Gesture::Tap { x: 1.0, y: 2.0 }), false).unwrap().starts_with("gesture tap"));
    }

    #[test]
    fn typed_characters_and_text_are_hidden_unless_the_page_shows_text() {
        let secret = UiEvent::Text("hunter2".into());
        let shown = describe(&secret, false).unwrap();
        assert!(!shown.contains("hunter2") && shown.contains("7 chars"), "{shown}");
        assert!(!describe(&UiEvent::Key(UiKey::Char('x')), false).unwrap().contains('x'));
        assert!(!describe(&UiEvent::KeyMod(UiKey::Char('q'), Mods::CTRL), false).unwrap().contains('q'));
        assert!(describe(&secret, true).unwrap().contains("hunter2"));
        assert_eq!(describe(&UiEvent::KeyMod(UiKey::Home, Mods::SHIFT), false).as_deref(), Some("key shift+home"));
    }

    #[test]
    fn a_run_of_moves_is_one_line_with_a_count_and_the_ring_is_bounded() {
        let mut l = Log::default();
        l.push(describe(&p(Phase::Down, 1.0), false).unwrap());
        for x in 0..50 {
            l.push(describe(&p(Phase::Move, x as f32), false).unwrap());
        }
        l.push(describe(&p(Phase::Up, 9.0), false).unwrap());
        assert_eq!(l.lines().len(), 3);
        assert!(l.lines()[1].ends_with("(x50)"), "{:?}", l.lines());
        assert_eq!(l.total, 52);
        for i in 0..(KEEP * 2) {
            l.push(format!("action {i}"));
        }
        assert_eq!(l.lines().len(), KEEP);
        assert_eq!(l.last(3).len(), 3);
    }
}
