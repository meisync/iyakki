//! F-SDK-2105: a field of several lines in `ModalForm`.

use crate::event::UiKey;
use crate::modalform::*;
use crate::widgetcheck_tests::*;

fn form() -> ModalForm {
    ModalForm::new(800, "Message").text("Summary", "", "").required().multiline("Details", "", 4, "free lines")
}

fn typ(f: &mut ModalForm, s: &str) {
    for c in s.chars() {
        f.key(UiKey::Char(c));
    }
}

#[test]
fn lines_are_broken_at_the_width_and_at_line_ends_and_a_caret_finds_its_line() {
    let t: Vec<char> = "ab\ncdefgh\n\nij".chars().collect();
    let mut m = |s: &str| s.chars().count() as f32;
    assert_eq!(wrap_lines(&t, 4.0, &mut m), vec![(0, 2), (3, 7), (7, 9), (10, 10), (11, 13)]);
    assert_eq!(wrap_lines(&[], 4.0, &mut m), vec![(0, 0)]);
    let one: Vec<char> = "x".chars().collect();
    assert_eq!(wrap_lines(&one, 0.5, &mut m), vec![(0, 1)], "a character wider than the box still takes its line, no endless loop");
    let lines = wrap_lines(&t, 4.0, &mut m);
    assert_eq!(caret_line(&lines, 0), (0, 0));
    assert_eq!(caret_line(&lines, 2), (0, 2), "at the end of a line that ends in a line end");
    assert_eq!(caret_line(&lines, 3), (1, 0));
    assert_eq!(caret_line(&lines, 7), (2, 0), "at a break made by the width the caret starts the next line");
    assert_eq!(caret_line(&lines, 13), (4, 2));
}

#[test]
fn enter_makes_a_line_in_the_multi_field_shift_enter_saves_and_the_other_fields_keep_their_ways() {
    let mut f = form();
    typ(&mut f, "title");
    assert_eq!(f.key(UiKey::Enter), FormEvent::None, "Enter on a single line walks on");
    assert_eq!(f.focus(), 1);
    typ(&mut f, "one");
    assert_eq!(f.key(UiKey::Enter), FormEvent::Changed(1));
    typ(&mut f, "two");
    assert_eq!(f.raw(1), "one\ntwo");
    assert_eq!(f.value(1), "one\ntwo", "the lines stay inside, the ends are trimmed");
    assert_eq!(f.focus(), 1, "still in the field");
    assert_eq!(f.key_mod(UiKey::Enter, true), FormEvent::Submit);
    let mut e = ModalForm::new(800, "x").with_enter_submits().multiline("Notes", "", 3, "");
    assert_eq!(e.key(UiKey::Enter), FormEvent::Changed(0), "even a form whose Enter saves makes a line here");
    assert_eq!(e.key_mod(UiKey::Enter, true), FormEvent::Submit);
}

#[test]
fn up_and_down_move_the_caret_between_lines_and_leave_the_field_at_its_first_and_last_line() {
    let mut f = ModalForm::new(800, "x").text("a", "", "").multiline("b", "abc\nde\nfghij", 3, "").text("c", "", "");
    f.set_focus(1);
    // the caret is at the end: line 3, column 5
    f.key(UiKey::Up);
    f.key(UiKey::Char('X'));
    assert_eq!(f.raw(1), "abc\ndeX\nfghij", "the second line is shorter: the caret goes to its end");
    f.key(UiKey::Up);
    f.key(UiKey::Char('Y'));
    assert_eq!(f.raw(1), "abcY\ndeX\nfghij", "column 3 on the first line is its end");
    assert_eq!(f.focus(), 1);
    f.key(UiKey::Up);
    assert_eq!(f.focus(), 0, "on the first line Up goes to the field above");
    f.set_focus(1);
    for _ in 0..3 {
        f.key(UiKey::Down);
    }
    assert_eq!(f.focus(), 2, "on the last line Down goes on");
}

#[test]
fn pasted_lines_are_kept_in_the_multi_field_and_dropped_in_a_single_line_one() {
    let mut f = form();
    assert_eq!(f.text_in("a\nb"), FormEvent::Changed(0));
    assert_eq!(f.raw(0), "ab", "a single line field drops the end of a line");
    f.set_focus(1);
    assert_eq!(f.text_in("a\r\nb\n\nc\u{7}"), FormEvent::Changed(1));
    assert_eq!(f.raw(1), "a\nb\n\nc", "carriage returns and other controls are dropped");
    f.set_value(1, "x\ny");
    assert_eq!(f.raw(1), "x\ny");
    let g = ModalForm::new(800, "x").multiline("n", "p\nq", 2, "");
    assert_eq!(g.raw(0), "p\nq", "a starting text keeps its lines");
}

#[test]
fn the_multi_field_draws_at_five_sizes_and_triple_text_inside_the_dialog_with_a_name_and_its_own_height() {
    let long = "a long line that must break at the width of the box and go on ".repeat(6);
    let mut f = ModalForm::new(800, "Message").text("Summary", "title", "").multiline("Details", &format!("first\nsecond\n{long}\nfourth\nfifth"), 4, "free lines");
    f.set_focus(1);
    let one = ModalForm::new(800, "Message").text("Summary", "title", "").text("Details", "", "free lines");
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let d = record(w, h, touch, scale, &mut |c, th, m, r| f.draw(c, th, m, r));
            let (rect, _hit) = hit_named(&d, "Details");
            assert!(rect.w > 0.0 && rect.h > 0.0);
            check_ink_inside(&d, crate::geom::Rect::new(0.0, 0.0, w, h), "multi field");
            if scale == 1.0 && !touch && w >= 800.0 {
                let d1 = record(w, h, touch, scale, &mut |c, th, m, r| one.draw(c, th, m, r));
                let (r1, _) = hit_named(&d1, "Details");
                assert!(rect.h > r1.h * 2.0, "four lines are taller than one: {} against {}", rect.h, r1.h);
            }
        }
    }
}

#[test]
fn a_long_text_scrolls_inside_the_box_so_the_caret_line_is_drawn() {
    let mut f = ModalForm::new(800, "x").multiline("Details", "", 2, "");
    f.set_focus(0);
    for i in 0..9 {
        typ(&mut f, &format!("line {i}"));
        f.key(UiKey::Enter);
    }
    typ(&mut f, "the end");
    let d = record(900.0, 600.0, false, 1.0, &mut |c, th, m, r| f.draw(c, th, m, r));
    let texts = d.texts();
    assert!(texts.iter().any(|t| *t == "the end") && texts.iter().any(|t| *t == "line 8"), "{texts:?}");
    assert!(!texts.iter().any(|t| *t == "line 0"), "the first lines scrolled out of a two line box: {texts:?}");
}

#[test]
fn rows_are_kept_between_one_and_twelve_and_a_required_multi_field_must_not_be_empty() {
    let mut f = ModalForm::new(800, "x").multiline("n", "", 0, "").required();
    assert!(!f.validate() && f.error().is_some_and(|e| e.contains("required")));
    f.text_in("  \n ");
    assert!(!f.validate(), "only blanks and line ends is empty");
    f.text_in("x");
    assert!(f.validate());
    let tall = ModalForm::new(800, "x").multiline("n", "", 200, "");
    let d = record(900.0, 900.0, false, 1.0, &mut |c, th, m, r| tall.draw(c, th, m, r));
    let (r, _) = hit_named(&d, "n");
    assert!(r.h < 900.0, "twelve rows at the most");
}
