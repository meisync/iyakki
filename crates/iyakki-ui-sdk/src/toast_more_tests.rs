//! F-SDK-602, second slice (2026-12-02, lane C): the three things the first slice listed as not built: a toast with an action button, a toast
//! that waits while the pointer is on it, and a tooltip that shows for the control that has the keyboard focus. Written before the code (TDD-RULE).
//! To remove: delete this file, its `mod` line in lib.rs and the methods named in each test.

use crate::geom::Rect;
use crate::list::DisplayList;
use crate::toast::*;
use crate::widgetcheck_tests::*;

fn draw_toasts(t: &Toasts, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        t.draw(c, th, m, r);
    })
}

#[test]
fn a_toast_with_an_action_draws_a_named_button_and_the_tap_gives_the_app_its_number_once() {
    let mut t = Toasts::new(500);
    t.push_action("Moved to the bin", Kind::Info, "Undo", 77);
    let d = draw_toasts(&t, 800.0, 480.0, false, 1.0);
    let a = action_named(&d, "Undo");
    assert!(t.owns(a), "the button's number is from the toast's own range");
    assert_eq!(t.take_chosen(), None, "nothing chosen before a tap");
    assert!(t.action(a));
    assert_eq!(t.take_chosen(), Some(77), "the app's number comes out once");
    assert_eq!(t.take_chosen(), None);
    assert!(t.is_empty(), "choosing the action puts the toast away");
}

#[test]
fn the_action_button_is_big_enough_for_a_finger_and_inside_the_area_at_every_size() {
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let mut t = Toasts::new(500);
            t.push_action("Moved the file to the bin", Kind::Good, "Undo", 1);
            let d = draw_toasts(&t, w, h, touch, s);
            let m = metrics(w, h, touch, s);
            let area = Rect::new(0.0, 0.0, w, h);
            check_hits(&d, area, &m, "toast action");
            let (r, _) = hit_named(&d, "Undo");
            assert!(r.h >= m.min_target() - 0.5 && r.w >= m.min_target() - 0.5, "{r:?} at {w}x{h} text {s}");
        }
    }
}

#[test]
fn a_tap_on_the_words_of_an_action_toast_puts_it_away_without_choosing() {
    let mut t = Toasts::new(500);
    t.push_action("Moved to the bin", Kind::Info, "Undo", 5);
    let d = draw_toasts(&t, 800.0, 480.0, false, 1.0);
    assert!(t.action(action_named(&d, "Moved to the bin")));
    assert_eq!(t.take_chosen(), None, "dismissing is not choosing");
    assert!(t.is_empty());
}

#[test]
fn a_toast_waits_while_the_pointer_is_on_it_and_goes_on_when_it_leaves() {
    let mut t = Toasts::new(500);
    t.push_for("hold me", Kind::Info, 2);
    t.push_for("not me", Kind::Info, 2);
    t.hover(Some(500));
    for _ in 0..10 {
        t.tick();
    }
    assert_eq!(t.texts(), vec!["hold me"], "the toast under the pointer stays, the other one went");
    t.hover(None);
    t.tick();
    assert_eq!(t.len(), 1);
    assert!(t.tick(), "its own time runs again after the pointer leaves");
    assert!(t.is_empty());
}

#[test]
fn a_hover_on_an_action_button_holds_its_toast_too_and_a_foreign_number_holds_nothing() {
    let mut t = Toasts::new(500);
    t.push_action_for("x", Kind::Info, "Undo", 1, 2);
    t.hover(Some(7));
    t.tick();
    t.tick();
    assert!(t.is_empty(), "not ours: nothing held");
    t.push_action_for("x", Kind::Info, "Undo", 1, 2);
    t.hover(Some(503));
    for _ in 0..5 {
        t.tick();
    }
    assert_eq!(t.len(), 1, "the button belongs to the toast");
}

fn tips() -> Tooltip {
    let mut t = Tooltip::new();
    t.tip(2, "Opens the model list");
    t
}

#[test]
fn the_control_with_the_keyboard_focus_shows_its_tip_after_the_rest_and_a_blur_hides_it() {
    let mut t = tips();
    t.focus(Some(2), Some((10.0, 10.0)));
    assert_eq!(t.shown(), None, "not at once");
    for _ in 0..TIP_DELAY {
        t.tick();
    }
    assert_eq!(t.shown().map(|s| s.0), Some("Opens the model list"));
    t.focus(None, None);
    assert_eq!(t.shown(), None);
    t.focus(Some(9), Some((1.0, 1.0)));
    for _ in 0..TIP_DELAY * 2 {
        t.tick();
    }
    assert_eq!(t.shown(), None, "a control with no words has no tip");
}

#[test]
fn a_hide_takes_the_focus_tip_away_and_the_pointer_tip_wins_while_it_shows() {
    let mut t = tips();
    t.tip(3, "Opens the folder");
    t.focus(Some(2), Some((10.0, 10.0)));
    for _ in 0..TIP_DELAY {
        t.tick();
    }
    t.hide();
    assert_eq!(t.shown(), None, "hide covers a key press");
    t.focus(Some(2), Some((10.0, 10.0)));
    t.update(Some(3), Some((40.0, 40.0)));
    for _ in 0..TIP_DELAY {
        t.tick();
    }
    assert_eq!(t.shown().map(|s| s.0), Some("Opens the folder"), "the pointer's own rest shows its tip");
}
