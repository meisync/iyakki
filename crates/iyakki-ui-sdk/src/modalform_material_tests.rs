//! F-SDK-805: a `ModalForm` drawn on its own (every Settings area uses it) has the look of the Material dialog, and still answers by its own action
//! numbers: Cancel on the left of the filled main button, a scrim of the skin's strength, a body that scrolls, the error line above the buttons.

use crate::canvas::Hit;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::modalform::{FormEvent, ModalForm};
use crate::skin::DialogTokens;
use crate::widgetcheck_tests::*;

const B: u32 = 640;

fn draw(f: &ModalForm, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| f.draw(c, th, m, r))
}

fn fills(dl: &DisplayList, col: [u8; 4]) -> usize {
    dl.ops.iter().filter(|o| matches!(o, Op::RoundRect(_, _, c) if *c == col)).count()
}

fn rename() -> ModalForm {
    ModalForm::new(B, "Rename the share").with_note("Other computers see this name.").text("Name", "photos", "letters and digits").with_submit("Rename")
}

fn long() -> ModalForm {
    let mut f = ModalForm::new(B, "Everything about it");
    for i in 0..8 {
        f = f.text(&format!("Field {i}"), "", "a hint that takes a line of its own");
    }
    f
}

fn hit_of(dl: &DisplayList, name: &str) -> (Rect, Hit) {
    hit_named(dl, name)
}

#[test]
fn a_form_on_its_own_has_the_material_look_scrim_filled_main_button_and_text_cancel() {
    let f = rename();
    let dl = draw(&f, 800.0, 480.0, false, 1.0);
    let th = crate::look::Look::default().theme;
    let first = dl.ops.iter().find_map(|o| if let Op::Rect(_, c) = o { Some(*c) } else { None }).unwrap();
    assert_eq!(first[3], DialogTokens::default().scrim_alpha, "the scrim is the dialog token");
    assert_eq!(fills(&dl, th.accent), 1, "the main button is filled");
    assert_eq!(fills(&dl, th.button), 0, "Cancel is a text button: no face");
    let t = dl.texts();
    assert!(t.contains(&"Rename the share") && t.contains(&"Rename") && t.contains(&"Cancel"), "{t:?}");
    assert!(t.iter().any(|s| s.contains("Other computers see this name")), "the note sits under the headline: {t:?}");
}

#[test]
fn cancel_is_left_of_the_main_button_and_both_answer_by_the_forms_own_numbers() {
    let f = rename();
    let dl = draw(&f, 800.0, 480.0, false, 1.0);
    let (c, ch) = hit_of(&dl, "Cancel");
    let (s, sh) = hit_of(&dl, "Rename");
    assert!(c.x < s.x, "cancel on the left: {c:?} {s:?}");
    let (mut a, mut b) = (f.clone(), f.clone());
    assert_eq!(a.action(ch.action), FormEvent::Cancel);
    assert_eq!(b.action(sh.action), FormEvent::Submit);
    // a tap on the scrim does nothing: typed words are not thrown away
    let (_, back) = hit_of(&dl, "Behind the dialog");
    let mut d = f.clone();
    assert_eq!(d.action(back.action), FormEvent::None);
    for (_, h) in hits(&dl) {
        assert!(f.owns(h.action), "{} is the form's", h.name);
    }
}

#[test]
fn the_error_line_is_above_the_buttons_in_the_error_colour() {
    let mut f = ModalForm::new(B, "Add").text("Name", "", "").required();
    f.key(UiKey::Enter);
    let dl = draw(&f, 800.0, 480.0, false, 1.0);
    let th = crate::look::Look::default().theme;
    let (err_y, _) = dl
        .ops
        .iter()
        .find_map(|o| if let Op::Text { y, color, text, .. } = o { (*color == th.err && !text.is_empty()).then(|| (*y, ())) } else { None })
        .expect("the error is drawn in the error colour");
    let (cancel, _) = hit_of(&dl, "Cancel");
    assert!(err_y < cancel.y, "above the footer");
}

#[test]
fn a_long_form_scrolls_inside_a_small_pane_and_the_keyboard_follows_its_field() {
    let mut f = long();
    for (w, h, touch) in [(360.0, 740.0, true), (800.0, 480.0, false)] {
        let area = Rect::new(0.0, 0.0, w, h);
        let dl = draw(&f, w, h, touch, 1.0);
        check_hits(&visible_only(&dl, area), area, &metrics(w, h, touch, 1.0), "long form");
        hit_of(&dl, "Cancel");
        hit_of(&dl, "Save");
    }
    let dl = draw(&f, 800.0, 360.0, false, 1.0);
    assert!(f.scrolls(), "taller than the pane: scrolls");
    assert!(f.wheel(-3), "the wheel moves the body");
    let moved = draw(&f, 800.0, 360.0, false, 1.0);
    assert_ne!(dl.to_text(), moved.to_text(), "the body moved");
    // the keyboard on the last field: the next frames bring it into view
    let mut f = long();
    for _ in 0..7 {
        f.key(UiKey::Tab);
    }
    let area = Rect::new(0.0, 0.0, 800.0, 360.0);
    let mut inside = false;
    for _ in 0..3 {
        let dl = draw(&f, 800.0, 360.0, false, 1.0);
        inside = hits(&dl).iter().any(|(r, h)| h.name == "Field 7" && r.y >= area.y && r.bottom() <= area.bottom());
    }
    assert!(inside, "the field with the keyboard is in view");
}

#[test]
fn no_focus_ring_sits_on_the_buttons_while_the_keyboard_is_in_a_field() {
    let f = rename();
    let ring = |dl: &DisplayList| dl.ops.iter().filter(|o| matches!(o, Op::Outline(..))).count();
    let one = ring(&draw(&f, 800.0, 480.0, false, 1.0));
    // the one outline is the field's own focus ring
    assert_eq!(one, ring(&draw(&f, 800.0, 480.0, false, 1.0)));
    let dl = draw(&f, 800.0, 480.0, false, 1.0);
    let (s, _) = hit_of(&dl, "Rename");
    assert!(!dl.ops.iter().any(|o| matches!(o, Op::Outline(r, ..) if (r.x - s.x).abs() < 6.0 && (r.y - s.y).abs() < 6.0)), "no ring on the main button");
}

#[test]
fn at_three_times_the_text_every_control_is_named_big_enough_and_inside() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let f = long();
            let area = Rect::new(0.0, 0.0, w, h);
            let dl = draw(&f, w, h, touch, scale);
            check_hits(&visible_only(&dl, area), area, &metrics(w, h, touch, scale), "ModalForm as a dialog");
            check_ink_inside(&dl, area, "ModalForm as a dialog");
            hit_of(&dl, "Cancel");
            hit_of(&dl, "Save");
        }
    }
}

/// F-SDK-870 (lane lb-scroll): a finger drag on a long form moves its body, as the wheel does (the Settings host gives the finger to the app).
/// Without `ModalForm::gesture` the drag was dropped by every Settings kit, so the last fields could only be reached by the wheel or the keys.
#[test]
fn a_long_form_scrolls_by_a_finger_drag() {
    use crate::event::Gesture;
    let mut f = long();
    let before = draw(&f, 800.0, 360.0, true, 1.0);
    assert!(f.scrolls(), "taller than the pane: scrolls");
    assert!(f.gesture(&Gesture::DragStart { x: 400.0, y: 180.0 }), "the finger starts on the body");
    assert!(f.gesture(&Gesture::Drag { dx: 0.0, dy: -120.0 }), "the finger's drag moves the body");
    let moved = draw(&f, 800.0, 360.0, true, 1.0);
    assert_ne!(before.to_text(), moved.to_text(), "the body moved under the finger");
}
