//! F-SDK-600 by finger: raw touch sequences through `Host` into a `Picker` (tap the field, tap an option, drag the options, long press, tap outside),
//! and `touchcheck::assert_touchable` over an app that holds one, closed and open; five sizes with touch metrics, text 1x and 3x.

use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::event::{Gesture, UiEvent};
use crate::geom::Rect;
use crate::listview::Item;
use crate::picker::*;
use crate::touch_support_tests::*;
use crate::touchcheck::assert_touchable;

const BASE: u32 = 800;

fn make(open: bool) -> Picker {
    let mut p = Picker::new(BASE, "Model");
    p.set_options((0..30).map(|i| Item::new(&format!("m{i:02}"), &format!("Model {i:02}"))).collect());
    if open {
        p.open();
    }
    p
}

fn on(p: &mut Picker, ev: &UiEvent) {
    match ev {
        UiEvent::Action(a) => {
            p.action(*a);
        }
        UiEvent::Gesture(g) => {
            p.gesture(g);
        }
        _ => {}
    }
}

fn paint(p: &mut Picker, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    p.draw(c, cx.colors(), &cx.metrics(), Rect::new(8.0, 8.0, (w - 16.0).max(0.0), 40.0), Rect::new(0.0, 0.0, w, h));
}

fn rig(open: bool, cfg: (f32, f32, f32)) -> Rig<Picker> {
    Rig::new(make(open), on, paint, |p| p.is_open(), cfg)
}

#[test]
fn a_tap_on_the_field_opens_it_and_a_tap_on_an_option_chooses_it_and_closes() {
    for cfg in configs() {
        let mut r = rig(false, cfg);
        assert!(!r.h.wants_keyboard());
        r.tap_named("Model");
        assert!(r.s().is_open(), "{cfg:?}");
        assert!(r.h.wants_keyboard(), "an open panel with a search raises the keyboard {cfg:?}");
        assert!(r.h.hover().at.is_none());
        let first = r.s().shown()[0].clone();
        r.tap_named(&first);
        assert!(!r.s().is_open(), "{cfg:?}");
        assert_eq!(r.s().value(), Some("m00"), "{cfg:?}");
        assert_eq!(r.actions().len(), 2, "one action for the field, one for the option {cfg:?}");
    }
}

#[test]
fn a_tap_outside_the_panel_and_the_cancel_button_close_it_choosing_nothing() {
    for cfg in configs() {
        let mut r = rig(true, cfg);
        r.tap(1.0, 1.0);
        assert!(!r.s().is_open() && r.s().value().is_none(), "{cfg:?}");
        r.tap_named("Model");
        assert!(r.s().is_open());
        r.tap_named("Cancel");
        assert!(!r.s().is_open() && r.s().value().is_none(), "{cfg:?}");
    }
}

#[test]
fn a_drag_over_the_options_scrolls_them_and_neither_chooses_nor_closes() {
    for cfg in configs() {
        let mut r = rig(true, cfg);
        let first = r.s().shown()[0].clone();
        let (x, y) = r.at(&first);
        let second = r.s().shown()[1].clone();
        let pitch = r.at(&second).1 - y;
        r.drag((x, y), (x, y - 3.0 * pitch));
        assert!(r.s().is_open() && r.s().value().is_none(), "{cfg:?}");
        assert!(!r.has(&first), "the first option scrolled away {cfg:?}");
        assert!(r.actions().is_empty(), "a drag that starts on an option is not a tap of it {cfg:?}");
        assert!(!r.gestures().iter().any(|g| matches!(g, Gesture::Tap { .. })));
    }
}

#[test]
fn a_long_press_on_an_option_chooses_nothing() {
    for cfg in configs() {
        let mut r = rig(true, cfg);
        let first = r.s().shown()[0].clone();
        let (x, y) = r.at(&first);
        r.long_press(x, y);
        assert!(r.s().is_open() && r.s().value().is_none(), "{cfg:?}");
    }
}

struct PickerApp(Picker);

impl UiApp for PickerApp {
    fn id(&self) -> &'static str {
        "picker-app"
    }
    fn title(&self) -> String {
        "Picker".into()
    }
    fn wants_keyboard(&self) -> bool {
        self.0.is_open()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        on(&mut self.0, ev);
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        paint(&mut self.0, c, cx)
    }
}

#[test]
fn touchcheck_taps_every_control_of_the_closed_and_of_the_open_picker() {
    assert!(assert_touchable(&|| PickerApp(make(false))) >= 10);
    assert!(assert_touchable(&|| PickerApp(make(true))) >= 10);
}
