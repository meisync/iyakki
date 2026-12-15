//! F-SDK-811, full-screen top app bar (lane LE, 2026-12-03): a Material dialog on a phone-size window, shown full screen with a top bar that has
//! the close button at the left, the title, and the main action at the right. Written before the code (TDD-RULE).
//! To remove: delete this file and its `mod` line in lib.rs; in modal_draw.rs drop `draw_app_bar` and the branch that calls it.

use crate::dialogparts::Footer;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modal::*;
use crate::skin::Skin;
use crate::size::Metrics;
use crate::widgetcheck_tests::*;

/// Three phone-size windows (logical units): a small phone, a common phone and a large one.
const PHONES: [(f32, f32); 3] = [(360.0, 640.0), (390.0, 844.0), (412.0, 915.0)];

fn material(w: f32, h: f32, touch: bool) -> Metrics {
    Metrics::new(w, h, 1.0, 1.0, touch).with_skin(Skin::material())
}

fn draw_on(d: &Dialog, m: &Metrics, w: f32, h: f32) -> DisplayList {
    let th = Look::default().theme;
    let mut c = ListCanvas::new(w, h);
    d.draw(&mut c, &th, m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn rect_of(d: &DisplayList, name: &str) -> Rect {
    hit_named(d, name).0
}

fn phone_dialog() -> Dialog {
    Dialog::with_footer(800, "Edit name", Footer::SaveCancel).full_screen()
}

fn text_x(d: &DisplayList, word: &str) -> f32 {
    d.ops.iter().find_map(|o| if let Op::Text { text, x, .. } = o { (text == word).then_some(*x) } else { None }).unwrap_or_else(|| panic!("{word} not drawn"))
}

#[test]
fn on_a_phone_with_material_the_close_button_is_at_the_left_and_the_main_action_at_the_right_of_a_top_bar() {
    for (w, h) in PHONES {
        let m = material(w, h, true);
        let d = draw_on(&phone_dialog(), &m, w, h);
        let close = rect_of(&d, "Close");
        let save = rect_of(&d, "Save");
        assert!(close.x < w / 3.0, "the close button is at the left at {w}x{h}: {close:?}");
        assert!(save.x > w * 2.0 / 3.0, "the main action is at the right at {w}x{h}: {save:?}");
        assert!(close.y < h / 4.0 && save.y < h / 4.0, "both sit in the top bar at {w}x{h}");
        let x = text_x(&d, "Edit name");
        assert!(x > close.right() && x < save.x, "the title sits between the close button and the action at {w}x{h}");
    }
}

#[test]
fn the_other_footer_buttons_stay_visible_and_reachable_at_the_bottom() {
    let (w, h) = (390.0, 844.0);
    let d = draw_on(&phone_dialog(), &material(w, h, true), w, h);
    let cancel = rect_of(&d, "Cancel");
    assert!(cancel.y > h / 2.0, "Cancel is drawn below the body at {cancel:?}");
    assert!(cancel.bottom() <= h + 0.5);
}

#[test]
fn every_control_of_the_app_bar_is_named_inside_the_window_and_finger_sized_at_three_sizes() {
    for (w, h) in PHONES {
        for scale in [1.0, 3.0] {
            let m = Metrics::new(w, h, 1.0, scale, true).with_skin(Skin::material());
            let d = draw_on(&phone_dialog(), &m, w, h);
            let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "the app bar");
            assert!(n >= 3, "close, action and the other button are regions at {w}x{h} text {scale}: {n}");
        }
    }
}

#[test]
fn the_close_button_answers_as_esc_does() {
    let mut d = phone_dialog();
    let (w, h) = (390.0, 844.0);
    let close = action_named(&draw_on(&d, &material(w, h, true), w, h), "Close");
    assert_eq!(d.action(close), DialogEvent::Answer("cancel".into()));
}

#[test]
fn esc_closes_the_full_screen_dialog() {
    let mut d = phone_dialog();
    assert_eq!(d.key(UiKey::Esc), DialogEvent::Answer("cancel".into()));
}

#[test]
fn the_focus_stays_on_the_dialog_buttons_when_tab_is_pressed_again_and_again() {
    let mut d = phone_dialog();
    let n = d.buttons().len();
    for _ in 0..(3 * n + 2) {
        d.key(UiKey::Tab);
        assert!(d.focused() < n, "the focus is on a button of the dialog");
    }
}

#[test]
fn other_skins_keep_today_s_frame_the_close_button_stays_at_the_right() {
    let (w, h) = (360.0, 640.0);
    let m = Metrics::new(w, h, 1.0, 1.0, true);
    let d = draw_on(&phone_dialog(), &m, w, h);
    assert!(rect_of(&d, "Close").x > w * 2.0 / 3.0, "the classic frame keeps its close button at the right");
}

#[test]
fn a_material_dialog_on_a_wide_window_keeps_today_s_frame() {
    let (w, h) = (800.0, 1000.0);
    let m = material(w, h, true);
    let d = Dialog::with_footer(800, "Edit name", Footer::SaveCancel);
    let d = draw_on(&d, &m, w, h);
    assert!(!hits(&d).iter().any(|(_, h)| h.name == "Close") || rect_of(&d, "Close").x > w * 2.0 / 3.0, "no app bar on a wide window");
}

/// The picture of the app bar at each phone size: a golden file in tests/golden/material (the first run writes it and fails; read it, then run again).
#[test]
fn the_app_bar_at_three_phone_sizes_is_a_golden_picture() {
    for (w, h) in PHONES {
        let d = draw_on(&phone_dialog(), &material(w, h, true), w, h);
        crate::material_family_tests::golden(&format!("material-appbar-{w}x{h}"), &d);
    }
}
