//! F-SDK-601, second slice (2026-12-02, lane C): two things the first slice listed as not built: a mouse drag that selects, and undo and redo
//! (Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z). Written before the code (TDD-RULE). To remove: delete this file, its `mod` line in lib.rs, and
//! `MultiLine::pointer`, the history fields and the three Ctrl keys in multiline.rs.

use crate::event::{Mods, Phase, Pointer, UiEvent, UiKey};
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::multiline::*;
use crate::widgetcheck_tests::*;

fn input() -> MultiLine {
    let mut t = MultiLine::new(710, "Message");
    t.set_focus(true);
    t
}

fn draw(t: &mut MultiLine) -> DisplayList {
    record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| {
        let hh = t.height(c, m, r.w).min(r.h);
        t.draw(c, th, m, Rect::new(r.x, r.y, r.w, hh));
    })
}

fn type_in(t: &mut MultiLine, s: &str) {
    for c in s.chars() {
        t.key(UiKey::Char(c));
    }
}

fn undo(t: &mut MultiLine) -> Outcome {
    t.key_mod(UiKey::Char('z'), Mods::CTRL)
}

fn redo(t: &mut MultiLine) -> Outcome {
    t.key_mod(UiKey::Char('y'), Mods::CTRL)
}

fn ptr(id: u32, x: f32, y: f32, phase: Phase) -> Pointer {
    Pointer { id, x, y, phase, t_ms: 0 }
}

#[test]
fn undo_takes_back_a_run_of_typing_in_one_step_and_redo_puts_it_back() {
    let mut t = input();
    type_in(&mut t, "abc");
    assert_eq!(undo(&mut t), Outcome::Edited);
    assert_eq!(t.text(), "", "the whole run of typing is one step");
    assert_eq!(redo(&mut t), Outcome::Edited);
    assert_eq!(t.text(), "abc");
    assert_eq!(t.caret(), 3, "the caret comes back with the text");
    assert_eq!(redo(&mut t), Outcome::Used, "nothing more to redo");
}

#[test]
fn a_caret_move_ends_the_run_so_the_next_typing_is_its_own_step() {
    let mut t = input();
    type_in(&mut t, "ab");
    t.key(UiKey::Left);
    type_in(&mut t, "X");
    assert_eq!(t.text(), "aXb");
    undo(&mut t);
    assert_eq!(t.text(), "ab");
    undo(&mut t);
    assert_eq!(t.text(), "");
}

#[test]
fn deleting_is_undone_with_its_text_and_caret_and_a_run_of_backspaces_is_one_step() {
    let mut t = input();
    t.set("hello");
    t.key(UiKey::Backspace);
    t.key(UiKey::Backspace);
    assert_eq!(t.text(), "hel");
    undo(&mut t);
    assert_eq!(t.text(), "hello");
    assert_eq!(t.caret(), 5);
}

#[test]
fn a_paste_and_a_cut_are_each_a_step_of_their_own() {
    let mut t = input();
    type_in(&mut t, "a");
    t.insert("bcd");
    assert_eq!(t.text(), "abcd");
    undo(&mut t);
    assert_eq!(t.text(), "a", "the paste alone");
    redo(&mut t);
    t.key_mod(UiKey::Char('a'), Mods::CTRL);
    assert!(matches!(t.key_mod(UiKey::Char('x'), Mods::CTRL), Outcome::Cut(_)));
    assert_eq!(t.text(), "");
    undo(&mut t);
    assert_eq!(t.text(), "abcd", "the cut alone");
}

#[test]
fn ctrl_shift_z_redoes_and_a_new_edit_forgets_what_could_be_redone() {
    let mut t = input();
    type_in(&mut t, "ab");
    undo(&mut t);
    assert_eq!(t.key_mod(UiKey::Char('z'), Mods { ctrl: true, shift: true, alt: false }), Outcome::Edited);
    assert_eq!(t.text(), "ab");
    undo(&mut t);
    type_in(&mut t, "z");
    assert_eq!(redo(&mut t), Outcome::Used);
    assert_eq!(t.text(), "z", "the new edit cut the redo off");
}

#[test]
fn a_prefill_or_a_clear_by_the_app_starts_a_new_history() {
    let mut t = input();
    type_in(&mut t, "draft");
    t.set("prefill");
    assert_eq!(undo(&mut t), Outcome::Used);
    assert_eq!(t.text(), "prefill", "the app's own text is not undone");
    type_in(&mut t, "!");
    t.clear();
    assert_eq!(undo(&mut t), Outcome::Used);
    assert_eq!(t.text(), "");
}

#[test]
fn the_history_is_bounded_so_a_long_session_does_not_grow_without_end() {
    let mut t = input();
    for _ in 0..(HISTORY_STEPS + 50) {
        t.key(UiKey::Char('x'));
        t.key(UiKey::Left); // each move ends the run: every character is a step
        t.key(UiKey::Right);
    }
    let mut steps = 0;
    while undo(&mut t) == Outcome::Edited {
        steps += 1;
    }
    assert_eq!(steps, HISTORY_STEPS, "the oldest steps were dropped");
}

#[test]
fn a_mouse_drag_selects_from_the_press_to_the_pointer_and_gives_the_box_the_focus() {
    let mut t = input();
    t.set("alpha beta gamma");
    t.set_focus(false);
    let d = draw(&mut t);
    let (r, _) = hit_named(&d, "Message");
    let y = r.y + 8.0;
    assert!(t.pointer(&ptr(0, r.x + 1.0, y, Phase::Down)));
    assert!(t.focus());
    assert_eq!(t.selection(), None, "a press alone selects nothing");
    assert!(t.pointer(&ptr(0, r.right() - 2.0, y, Phase::Move)));
    assert_eq!(t.selection(), Some((0, t.len())));
    assert!(t.pointer(&ptr(0, r.x + 1.0, y, Phase::Up)));
    assert_eq!(t.selection(), Some((0, t.len())), "the lift keeps what the drag chose, wherever it lifts");
    assert!(!t.pointer(&ptr(0, r.x + 1.0, y, Phase::Move)), "after the lift a move is not ours");
}

#[test]
fn a_press_outside_a_second_button_and_a_finger_are_not_a_mouse_selection() {
    let mut t = input();
    t.set("alpha beta");
    let d = draw(&mut t);
    let (r, _) = hit_named(&d, "Message");
    assert!(!t.pointer(&ptr(0, r.x + 2.0, r.bottom() + 40.0, Phase::Down)), "outside");
    assert!(!t.pointer(&ptr(crate::event::SECONDARY, r.x + 2.0, r.y + 8.0, Phase::Down)), "the right button is the app's menu");
    assert!(!t.pointer(&ptr(1, r.x + 2.0, r.y + 8.0, Phase::Down)), "a finger scrolls by its own gesture");
}

#[test]
fn event_routes_the_mouse_to_the_box() {
    let mut t = input();
    t.set("alpha beta gamma");
    let d = draw(&mut t);
    let (r, _) = hit_named(&d, "Message");
    let y = r.y + 8.0;
    assert_eq!(t.event(&UiEvent::Pointer(ptr(0, r.x + 1.0, y, Phase::Down))), Outcome::Used);
    t.event(&UiEvent::Pointer(ptr(0, r.right() - 2.0, y, Phase::Move)));
    assert_eq!(t.selected_text().as_deref(), Some("alpha beta gamma"));
}

/// Draw on a canvas whose letters differ in width: `i` a quarter of the text size, `W` a whole one, the rest a half.
fn draw_proportional(t: &mut MultiLine) {
    let mut c = crate::list::ListCanvas::with_measure(
        800.0,
        480.0,
        Box::new(|size, s, _| {
            s.chars()
                .map(|ch| {
                    size * match ch {
                        'i' => 0.25,
                        'W' => 1.0,
                        _ => 0.5,
                    }
                })
                .sum()
        }),
    );
    let th = crate::look::Look::default().theme;
    let m = metrics(800.0, 480.0, false, 1.0);
    let h = t.height(&mut c, &m, 800.0);
    t.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, h));
}

#[test]
fn up_and_down_keep_the_pixel_column_when_the_letters_differ_in_width() {
    let mut t = input();
    // line 1 is eight wide letters, line 2 is twenty narrow ones: the same character column is a very different place
    t.set("WWWWWWWW\niiiiiiiiiiiiiiiiiiii");
    draw_proportional(&mut t);
    for _ in 0..12 {
        t.key(UiKey::Left); // caret at column 8 of line 2 (the end is column 20)
    }
    let line2_start = 9;
    assert_eq!(t.caret(), line2_start + 8);
    t.key(UiKey::Up);
    assert_eq!(t.caret(), 2, "eight narrow letters are two wide ones across, not eight characters");
    t.key(UiKey::Down);
    assert_eq!(t.caret(), line2_start + 8, "and back to the place it left");
}

#[test]
fn without_a_drawing_yet_the_character_column_is_the_fallback() {
    let mut t = input();
    t.set("abcdef\nab\nabcdef");
    t.key(UiKey::Up);
    assert_eq!(t.caret(), 9, "as before: to the end of the short line");
    t.key(UiKey::Up);
    assert_eq!(t.caret(), 6);
}

// ---- F-SDK-7801 (2026-12-03, lane V): the caret and delete go by cluster, not by character ----

#[test]
fn a_letter_with_a_combining_mark_is_one_unit_for_the_arrows_and_for_delete() {
    let mut t = input();
    t.set("e\u{301}x"); // e + combining acute accent + x
    t.key_mod(UiKey::End, Mods::CTRL);
    assert_eq!(t.caret(), 3);
    t.key(UiKey::Left);
    assert_eq!(t.caret(), 2, "x is one unit");
    t.key(UiKey::Left);
    assert_eq!(t.caret(), 0, "the letter and its accent are one unit: the caret never stands between them");
    t.key(UiKey::Right);
    assert_eq!(t.caret(), 2);
    t.key(UiKey::Backspace);
    assert_eq!(t.text(), "x", "Backspace takes the accent with its letter");
    t.set("e\u{301}x");
    t.key_mod(UiKey::Home, Mods::CTRL);
    t.key(UiKey::Delete);
    assert_eq!(t.text(), "x", "Delete takes the letter with its accent");
}

#[test]
fn a_joined_emoji_and_a_skin_tone_are_one_unit() {
    let mut t = input();
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"; // man ZWJ woman ZWJ girl
    t.set(&format!("a{family}b{}", "\u{1F44D}\u{1F3FD}"));
    t.key_mod(UiKey::End, Mods::CTRL);
    t.key(UiKey::Backspace);
    assert_eq!(t.text(), format!("a{family}b"), "a thumb and its skin tone go together");
    t.key(UiKey::Left);
    t.key(UiKey::Backspace);
    assert_eq!(t.text(), "ab", "the whole family goes in one step");
}

#[test]
fn a_selection_by_the_arrows_holds_the_whole_unit() {
    let mut t = input();
    t.set("ae\u{301}\u{302}b"); // a, e, acute, circumflex, b
    t.key_mod(UiKey::Home, Mods::CTRL);
    t.key(UiKey::Right);
    t.key(UiKey::Right);
    assert_eq!(t.caret(), 4, "e with two marks is one unit");
    t.key_mod(UiKey::Left, Mods::SHIFT);
    assert_eq!(t.selected_text().as_deref(), Some("e\u{301}\u{302}"));
}

#[test]
fn a_mark_alone_at_the_start_and_a_bare_joiner_do_not_hang_or_panic() {
    let mut t = input();
    t.set("\u{301}\u{200D}");
    for k in [UiKey::Left, UiKey::Right, UiKey::Backspace, UiKey::Delete, UiKey::Backspace] {
        t.key(k);
    }
    t.set("\u{200D}");
    t.key_mod(UiKey::End, Mods::CTRL);
    t.key(UiKey::Backspace);
    assert_eq!(t.text(), "");
}
