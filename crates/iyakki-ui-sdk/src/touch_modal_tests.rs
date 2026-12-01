//! F-SDK-444: fingers on a `Dialog` and a `ModalForm` through `Host`: a tap on a button answers, a tap behind the panel does nothing and reaches nothing under
//! it, a tap on a text field raises the keyboard flag, a choice or a switch of the form does not; a drag, a long press or a cancel answers nothing; five
//! sizes with touch metrics, text 1x and 3x.

use crate::canvas::{Canvas, Hit, Role};
use crate::cx::UiCx;
use crate::event::UiEvent;
use crate::geom::Rect;
use crate::modal::{Dialog, DialogEvent};
use crate::modalform::{FormEvent, ModalForm};
use crate::touch_support_tests::*;

const DLG: u32 = 700;
const FORM: u32 = 800;
const PAGE: u32 = 5;

struct D {
    dialog: Dialog,
    answers: Vec<DialogEvent>,
}

fn d_on(s: &mut D, ev: &UiEvent) {
    if let UiEvent::Action(a) = ev {
        s.answers.push(s.dialog.action(*a));
    }
}

fn d_paint(s: &mut D, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    let area = Rect::new(0.0, 0.0, w, h);
    // a page behind the dialog with a button the dialog must cover
    c.hit(area, Hit::new(PAGE, "Page button", Role::Button));
    s.dialog.draw(c, cx.colors(), &cx.metrics(), area);
}

fn d_rig(cfg: (f32, f32, f32)) -> Rig<D> {
    Rig::new(D { dialog: Dialog::confirm(DLG, "Remove key", "Remove this key?", "Remove", true), answers: Vec::new() }, d_on, d_paint, |_| false, cfg)
}

#[test]
fn a_tap_on_allow_or_deny_style_buttons_answers_once_and_needs_no_hover() {
    for cfg in configs() {
        let mut r = d_rig(cfg);
        assert!(r.h.hover().at.is_none());
        r.tap_named("Remove");
        assert_eq!(r.s().answers, [DialogEvent::Button(1)], "{cfg:?}");
        r.tap_named("Cancel");
        assert_eq!(r.s().answers, [DialogEvent::Button(1), DialogEvent::Button(0)], "{cfg:?}");
        assert!(r.actions().iter().all(|a| *a != PAGE), "the page behind got nothing {cfg:?}");
    }
}

#[test]
fn a_tap_behind_the_panel_does_nothing_and_does_not_dismiss_and_reaches_nothing_under_it() {
    for cfg in configs() {
        let mut r = d_rig(cfg);
        // the corners of the pane are behind the panel at every size
        for (x, y) in [(2.0, 2.0), (r.w - 2.0, r.hgt - 2.0)] {
            r.tap(x, y);
        }
        assert!(r.s().answers.iter().all(|a| *a == DialogEvent::None), "{:?} {cfg:?}", r.s().answers);
        assert!(r.actions().iter().all(|a| *a != PAGE), "the page button under the scrim was not reached {cfg:?}");
        assert!(r.has("Remove"), "the dialog is still there {cfg:?}");
    }
}

#[test]
fn a_drag_a_long_press_a_cancel_and_a_pinch_on_a_button_answer_nothing() {
    for cfg in configs() {
        let mut r = d_rig(cfg);
        let (x, y) = r.at("Remove");
        r.drag((x, y), (x + 5.0, y + 40.0));
        r.long_press(x, y);
        r.down(x, y);
        r.cancel(x, y);
        r.pinch((x, y));
        assert!(r.s().answers.is_empty(), "{:?} {cfg:?}", r.s().answers);
        r.tap_with_slop(x, y, 9.0);
        assert_eq!(r.s().answers, [DialogEvent::Button(1)], "9 units still taps {cfg:?}");
    }
}

// ---- the form ----

struct F {
    form: ModalForm,
    events: Vec<FormEvent>,
}

fn f_on(s: &mut F, ev: &UiEvent) {
    if let UiEvent::Action(a) = ev {
        let e = s.form.action(*a);
        s.events.push(e);
    }
}

fn f_paint(s: &mut F, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    s.form.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
}

/// The keyboard is wanted while the field in focus takes text: fields 0 (text), 1 (number) and 3 (path) do, 2 (a choice) does not.
fn f_keyboard(s: &F) -> bool {
    matches!(s.form.focus(), 0 | 1 | 3)
}

fn f_rig(cfg: (f32, f32, f32)) -> Rig<F> {
    let form = ModalForm::new(FORM, "Add a station").text("Name", "", "Any name").required().number("Port", "80", Some(1.0), Some(65535.0), "").choice("Mode", &["Open", "Closed"], 0, "").path("Folder", "", "");
    Rig::new(F { form, events: Vec::new() }, f_on, f_paint, f_keyboard, cfg)
}

#[test]
fn save_and_cancel_are_always_reachable_and_cancel_answers_cancel() {
    for cfg in configs() {
        let mut r = f_rig(cfg);
        assert!(r.has("Save") && r.has("Cancel"), "the buttons are drawn {cfg:?}");
        r.tap_named("Save");
        assert_eq!(r.s().events, [FormEvent::None], "the required field is empty: no submit {cfg:?}");
        assert!(r.s().form.error().is_some() || r.s().form.focus() == 0, "{cfg:?}");
        r.tap_named("Cancel");
        assert_eq!(r.s().events.last(), Some(&FormEvent::Cancel), "{cfg:?}");
    }
}

#[test]
fn a_tap_on_a_text_field_raises_the_keyboard_flag_and_typed_text_lets_save_submit() {
    for cfg in configs() {
        let mut r = f_rig(cfg);
        if !r.has("Name") {
            continue;
        }
        r.tap_named("Name");
        assert!(r.h.wants_keyboard(), "{cfg:?}");
        assert_eq!(r.s().form.focus(), 0);
        r.h.app.s.form.text_in("Jazz");
        r.redraw();
        r.tap_named("Save");
        assert_eq!(r.s().events.last(), Some(&FormEvent::Submit), "{cfg:?}");
    }
}

#[test]
fn a_tap_on_a_choice_moves_the_focus_off_the_keyboard_and_next_changes_it() {
    for cfg in configs() {
        let mut r = f_rig(cfg);
        if !(r.has("Next Mode") && r.has("Port")) {
            continue;
        }
        r.tap_named("Port");
        assert!(r.h.wants_keyboard() && r.s().form.focus() == 1, "{cfg:?}");
        r.tap_named("Next Mode");
        assert_eq!(r.s().events.last(), Some(&FormEvent::Changed(2)), "{cfg:?}");
        assert_eq!(r.s().form.choice_of(2), 1, "{cfg:?}");
        assert!(!r.h.wants_keyboard(), "a choice takes no typing: the keyboard goes {cfg:?}");
        r.tap_named("Previous Mode");
        assert_eq!(r.s().form.choice_of(2), 0, "{cfg:?}");
    }
}

#[test]
fn a_tap_on_browse_asks_the_app_to_open_its_picker() {
    for cfg in configs() {
        let mut r = f_rig(cfg);
        if !r.has("Browse for Folder") {
            continue;
        }
        r.tap_named("Browse for Folder");
        assert_eq!(r.s().events.last(), Some(&FormEvent::Browse(3)), "{cfg:?}");
    }
}

#[test]
fn a_tap_behind_the_form_does_nothing_and_a_drag_or_a_cancel_on_save_does_not_submit() {
    for cfg in configs() {
        let mut r = f_rig(cfg);
        r.h.app.s.form.set_value(0, "x");
        r.redraw();
        r.tap(2.0, 2.0);
        assert!(r.s().events.iter().all(|e| *e == FormEvent::None), "{cfg:?}");
        let (x, y) = r.at("Save");
        r.drag((x, y), (x, y + 50.0));
        r.long_press(x, y);
        r.down(x, y);
        r.cancel(x, y);
        r.pinch((x, y));
        assert!(r.s().events.iter().all(|e| *e == FormEvent::None), "{:?} {cfg:?}", r.s().events);
        r.tap(x, y);
        assert_eq!(r.s().events.last(), Some(&FormEvent::Submit), "{cfg:?}");
    }
}
