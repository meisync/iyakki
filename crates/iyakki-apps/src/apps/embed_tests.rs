//! KI-42401 (F-SDK-3101): the events an app embedded in a host's pane is given. The AI IDE's Board tab is the SDK Board, whose graph zooms with a pinch,
//! pans sideways with a wheel's tilt and says a node's state under the pointer; the pane gave it none of these (a pinch and a tilt were not in its list of
//! events, and the IDE answered a pointer move itself before the pane saw it).

use std::sync::{Arc, Mutex};

use super::{Embedded, Out};
use crate::apps::tests::cx_with_admin_store;
use crate::apps::{App, AppCx, Flow};
use crate::gfx::Gfx;
use crate::gfx::Icon;
use crate::ui::{Event, R, TouchPhase};

/// A child that writes down every event it is given.
pub struct Rec(pub Arc<Mutex<Vec<String>>>);
impl App for Rec {
    fn title(&self) -> &'static str {
        "REC"
    }
    fn icon(&self) -> Icon {
        Icon::Ide
    }
    fn accent(&self) -> [u8; 4] {
        [1, 2, 3, 255]
    }
    fn hint(&self) -> String {
        String::new()
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        self.0.lock().unwrap().push(format!("{ev:?}"));
        Flow::Stay
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
    fn wants_touch(&self) -> bool {
        true
    }
    fn wants_mouse_drag(&self) -> bool {
        true
    }
}

fn child() -> (Embedded, Arc<Mutex<Vec<String>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut e = Embedded::new(Box::new(Rec(log.clone())));
    e.set_rect_for_test(R::new(100.0, 100.0, 400.0, 300.0));
    (e, log)
}

#[test]
fn a_pinch_over_the_pane_and_its_end_reach_the_child_and_one_elsewhere_does_not() {
    let cx = cx_with_admin_store("embed-pinch");
    let (mut e, log) = child();
    assert_eq!(e.handle(&Event::Pinch { scale_milli: 1500, x: 200, y: 200 }, &cx), Some(Out::Stay), "the middle of the fingers is in the pane");
    assert_eq!(e.handle(&Event::PinchEnd { scale_milli: 1500 }, &cx), Some(Out::Stay), "the end of a pinch the child was told of");
    assert_eq!(log.lock().unwrap().len(), 2);
    let (mut e, log) = child();
    assert_eq!(e.handle(&Event::Pinch { scale_milli: 1500, x: 900, y: 900 }, &cx), None, "fingers on another pane are the host's");
    assert_eq!(e.handle(&Event::PinchEnd { scale_milli: 1500 }, &cx), None, "and so is the end of a pinch the child never saw");
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn a_sideways_notch_goes_to_the_child_that_has_the_pointer_like_an_up_and_down_one() {
    let cx = cx_with_admin_store("embed-sidewise");
    let (mut e, log) = child();
    assert_eq!(e.handle(&Event::ScrollX(2), &cx), Some(Out::Stay));
    assert_eq!(log.lock().unwrap().as_slice(), ["ScrollX(2)"]);
    let (mut e, log) = child();
    e.focused = false;
    assert_eq!(e.handle(&Event::Scroll(1), &cx), None, "an up and down notch is given only to a child that has the pane");
    assert_eq!(e.handle(&Event::ScrollX(1), &cx), None, "a sideways one the same");
    assert!(log.lock().unwrap().is_empty());
}

// KI-41400: the AI IDE's Board is an embedded child; the mouse's drag reached it as a finger's only if the pane passes the finger on and says it wants it.
#[test]
fn a_finger_that_goes_down_in_the_pane_is_the_childs_until_it_lifts_and_one_elsewhere_is_not_ki_41400() {
    let cx = cx_with_admin_store("embed-finger");
    let (mut e, log) = child();
    assert!(e.wants_touch() && e.wants_mouse_drag(), "the pane says what its child wants");
    assert_eq!(e.handle(&Event::Touch(TouchPhase::Down, 200, 200), &cx), Some(Out::Stay));
    assert_eq!(e.handle(&Event::Touch(TouchPhase::Move, 900, 900), &cx), Some(Out::Stay), "the drag goes on past the edge of the pane");
    assert_eq!(e.handle(&Event::Touch(TouchPhase::Up, 900, 900), &cx), Some(Out::Stay));
    assert_eq!(e.handle(&Event::Touch(TouchPhase::Move, 210, 210), &cx), None, "a finger that lifted is no longer the child's");
    assert_eq!(log.lock().unwrap().len(), 3);
    let (mut e, log) = child();
    assert_eq!(e.handle(&Event::Touch(TouchPhase::Down, 900, 900), &cx), None, "a finger on another pane is the host's");
    assert_eq!(e.handle(&Event::Touch(TouchPhase::Move, 200, 200), &cx), None);
    assert!(log.lock().unwrap().is_empty());
}
