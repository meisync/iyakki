//! F-SDK-7908 (lane Y4, 2026-12-02): a right click over the record or the open job log opens a menu with Copy and Select all; the app says `wants_secondary`
//! so the shell sends the right click without the app having a picture region. Written first and seen to fail before the code existed (TDD-RULE.md).
//! To remove: delete this file, its `mod` line, `UiApp::wants_secondary` (and `Host::wants_secondary`) and the code marked F-SDK-7908.

use iyakki_ui_sdk::event::{Pointer, SECONDARY};
use iyakki_ui_sdk::runlog::MemRunLog;

use super::*;

/// Where the first line of the record that holds `part` is drawn (a point inside it).
fn text_at(l: &DisplayList, part: &str) -> (f32, f32) {
    l.ops
        .iter()
        .find_map(|o| match o {
            Op::Text { x, y, size, text, .. } | Op::TextEx { x, y, size, text, .. } | Op::TextC { x, y, size, text, .. } if text.contains(part) => Some((x + 4.0, y + size / 2.0)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no text with {part}: {:?}", l.texts()))
}

/// A right click: the button goes down and up where the pointer is.
fn right_click(h: &mut Host<RunLogApp>, x: f32, y: f32) {
    for (phase, t_ms) in [(Phase::Down, 0), (Phase::Up, 40)] {
        h.event(&UiEvent::Pointer(Pointer { id: SECONDARY, x, y, phase, t_ms }));
    }
}

#[test]
fn a_right_click_over_the_record_offers_copy_and_select_all_and_both_work() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    let mut h = host(&mem, 1280, 720);
    assert!(h.wants_secondary(), "the shell sends the right button to this app");
    let (x, y) = text_at(&h.record(), "Answer: I left");
    right_click(&mut h, x, y);
    let n = names(&h.record());
    assert!(n.iter().any(|c| c == "Select all") && n.iter().any(|c| c == "Copy"), "{n:?}");
    // nothing is selected yet, so Copy is there but does nothing; Select all selects the whole record
    tap(&mut h, "Select all");
    assert!(!names(&h.record()).iter().any(|c| c == "Select all"), "the menu closed");
    let (x, y) = text_at(&h.record(), "Answer: I left");
    right_click(&mut h, x, y);
    assert_eq!(mem.clipboard(), None, "nothing was copied before the person chose Copy");
    tap(&mut h, "Copy");
    let c = mem.clipboard().expect("Copy puts the selection in the person's copy slot");
    assert!(c.contains("task aaaaaaaaaaaa") && c.contains("I left the file alone."), "{c}");
    assert!(h.app.status.as_ref().is_some_and(|s| s.0.contains("Copied")), "{:?}", h.app.status);
}

#[test]
fn a_right_click_away_from_the_text_and_the_escape_key_open_and_close_nothing_surprising() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    let mut h = host(&mem, 1280, 720);
    // far below any line: no menu
    right_click(&mut h, 1270.0, 715.0);
    assert!(!names(&h.record()).iter().any(|c| c == "Select all"));
    let (x, y) = text_at(&h.record(), "Answer: I left");
    right_click(&mut h, x, y);
    assert!(names(&h.record()).iter().any(|c| c == "Select all"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc closes the menu and does not leave the app");
    assert!(!names(&h.record()).iter().any(|c| c == "Select all"));
}
