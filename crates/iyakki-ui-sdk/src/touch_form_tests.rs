//! F-SDK-443: fingers on `FormRows` through `Host`: a tap on a switch, a check box, a radio option, a stepper button; a drag along a slider's track; a drag
//! or a long press or a cancel changes nothing; five sizes with touch metrics, text 1x and 3x.

use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::event::UiEvent;
use crate::formrows::*;
use crate::geom::Rect;
use crate::touch_support_tests::*;

fn rows() -> FormRows {
    let mut f = FormRows::new(500);
    f.set_rows(vec![
        FormRow::switch("wifi", "Wi-Fi", false),
        FormRow::check("auto", "Update on its own", true),
        FormRow::radio("mode", "Power mode", &["Saver", "Balanced", "Fast"], 1),
        FormRow::slider("vol", "Volume", 0.0, 100.0, 5.0, 40.0).with_unit("%"),
        FormRow::stepper("sleep", "Sleep after", 1, 30, 5, 10).with_unit("min"),
    ]);
    f
}

fn on(f: &mut FormRows, ev: &UiEvent) {
    match ev {
        UiEvent::Action(a) => {
            f.action(*a);
        }
        UiEvent::Pointer(p) => {
            f.pointer(p);
        }
        _ => {}
    }
}

fn paint(f: &mut FormRows, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    f.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
}

fn rig(cfg: (f32, f32, f32)) -> Rig<FormRows> {
    Rig::new(rows(), on, paint, |_| false, cfg)
}

fn num(f: &FormRows, id: &str) -> f64 {
    match f.value(id) {
        Some(Value::Number(n)) => n,
        other => panic!("{id}: {other:?}"),
    }
}

#[test]
fn a_tap_flips_a_switch_and_a_check_box_and_picks_a_radio_option() {
    for cfg in configs() {
        let mut r = rig(cfg);
        assert!(r.h.hover().at.is_none());
        r.tap_named("Wi-Fi");
        assert_eq!(r.s().value("wifi"), Some(Value::Bool(true)), "{cfg:?}");
        if r.has("Update on its own") {
            r.tap_named("Update on its own");
            assert_eq!(r.s().value("auto"), Some(Value::Bool(false)), "{cfg:?}");
        }
        if r.has("Power mode: Fast") {
            r.tap_named("Power mode: Fast");
            assert_eq!(r.s().value("mode"), Some(Value::Index(2)), "{cfg:?}");
        }
        let ch = r.h.app.s.take_changes();
        assert!(!ch.is_empty() && ch[0].0 == "wifi", "{ch:?} {cfg:?}");
    }
}

#[test]
fn a_tap_on_a_stepper_button_counts_by_its_step() {
    for cfg in configs() {
        let mut r = rig(cfg);
        if !r.has("Increase Sleep after") {
            continue;
        }
        r.tap_named("Increase Sleep after");
        assert_eq!(num(r.s(), "sleep"), 15.0, "{cfg:?}");
        r.tap_named("Decrease Sleep after");
        r.tap_named("Decrease Sleep after");
        assert_eq!(num(r.s(), "sleep"), 5.0, "{cfg:?}");
    }
}

#[test]
fn a_tap_on_a_slider_step_button_nudges_and_a_finger_dragging_along_the_track_sets_the_value() {
    for cfg in configs() {
        let mut r = rig(cfg);
        if !r.has("Volume slider") {
            continue;
        }
        r.tap_named("Increase Volume");
        assert_eq!(num(r.s(), "vol"), 45.0, "{cfg:?}");
        let track = r.frame.ops.iter().find_map(|o| if let crate::list::Op::Hit(rc, h) = o { (h.name == "Volume slider").then_some(*rc) } else { None }).unwrap();
        let y = track.y + track.h / 2.0;
        // down at the left end, slide to the right end, lift: the value follows the finger
        r.down(track.x + 1.0, y);
        assert!(num(r.s(), "vol") <= 5.0, "{} {cfg:?}", num(r.s(), "vol"));
        r.mv(track.x + track.w / 2.0, y);
        assert!((num(r.s(), "vol") - 50.0).abs() <= 6.0, "{} {cfg:?}", num(r.s(), "vol"));
        r.mv(track.right() + 30.0, y);
        assert_eq!(num(r.s(), "vol"), 100.0, "{cfg:?}");
        r.up(track.right() + 30.0, y);
        // after the lift a move changes nothing
        r.mv(track.x, y);
        assert_eq!(num(r.s(), "vol"), 100.0, "{cfg:?}");
    }
}

#[test]
fn a_long_press_or_a_cancel_or_a_pinch_on_a_switch_changes_nothing() {
    for cfg in configs() {
        let mut r = rig(cfg);
        let (x, y) = r.at("Wi-Fi");
        r.long_press(x, y);
        r.down(x, y);
        r.cancel(x, y);
        r.pinch((x, y));
        assert_eq!(r.s().value("wifi"), Some(Value::Bool(false)), "{cfg:?}");
        assert!(r.actions().is_empty(), "{:?} {cfg:?}", r.actions());
        r.tap(x, y);
        assert_eq!(r.s().value("wifi"), Some(Value::Bool(true)), "{cfg:?}");
    }
}

#[test]
fn a_drag_that_starts_on_a_switch_does_not_flip_it_and_a_tap_outside_every_control_does_nothing() {
    for cfg in configs() {
        let mut r = rig(cfg);
        let (x, y) = r.at("Wi-Fi");
        r.drag((x, y), (x, y + 60.0));
        assert_eq!(r.s().value("wifi"), Some(Value::Bool(false)), "{cfg:?}");
        let w = r.w;
        if r.frame.hit_test(w - 1.0, 1.0).is_none() {
            r.tap(w - 1.0, 1.0);
            assert!(r.actions().is_empty(), "{cfg:?}");
        }
    }
}
