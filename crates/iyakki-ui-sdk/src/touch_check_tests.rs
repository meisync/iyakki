//! F-SDK-440: the conformance helper `touchcheck` passes a sound app and names the problems of an unsound one (a control too small to press, one with no
//! area, one under another, an app that panics on a tap, one with no controls).

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role};
use crate::cx::UiCx;
use crate::event::UiEvent;
use crate::geom::Rect;
use crate::touchcheck::*;

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Tiny,
    NoArea,
    Covered,
    Panics,
    Nothing,
    Leaves,
}

struct Buttons(Fault);

impl UiApp for Buttons {
    fn id(&self) -> &'static str {
        "buttons"
    }
    fn title(&self) -> String {
        "Buttons".into()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match (ev, self.0) {
            (UiEvent::Action(_), Fault::Panics) => panic!("boom"),
            (UiEvent::Action(2), Fault::Leaves) => Flow::Back,
            _ => Flow::Stay,
        }
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        if self.0 == Fault::Nothing {
            return;
        }
        let t = cx.metrics().min_target();
        let w = c.size().0;
        c.hit(Rect::new(0.0, 0.0, w, t), Hit::new(1, "First", Role::Button));
        c.hit(Rect::new(0.0, t + 4.0, w, t), Hit::new(2, "Second", Role::Button));
        match self.0 {
            Fault::Tiny => c.hit(Rect::new(0.0, 2.0 * t + 8.0, w, t / 3.0), Hit::new(3, "Small", Role::Button)),
            Fault::NoArea => c.hit(Rect::new(0.0, 2.0 * t + 8.0, 0.0, 0.0), Hit::new(3, "Nothing", Role::Button)),
            Fault::Covered => c.hit(Rect::new(0.0, 0.0, w, t), Hit::new(9, "Cover", Role::Button)),
            _ => {}
        }
    }
}

fn problems(f: Fault) -> Vec<String> {
    tap_every_region(&|| Buttons(f), 360.0, 740.0, 1.0).err().unwrap_or_default()
}

#[test]
fn a_sound_app_passes_at_every_size_and_every_region_is_tapped() {
    let taps = assert_touchable(&|| Buttons(Fault::None));
    assert_eq!(taps, 2 * SIZES.len() * SCALES.len());
    let r = tap_every_region(&|| Buttons(Fault::None), 800.0, 480.0, 3.0).unwrap();
    assert_eq!((r.regions, r.tapped, r.shadowed, r.clipped, r.back), (2, 2, 0, 0, 0));
}

#[test]
fn a_control_too_small_for_a_finger_is_named() {
    let p = problems(Fault::Tiny);
    assert!(p.iter().any(|l| l.contains("\"Small\"") && l.contains("only")), "{p:?}");
}

#[test]
fn a_control_with_no_area_is_named() {
    let p = problems(Fault::NoArea);
    assert!(p.iter().any(|l| l.contains("no area")), "{p:?}");
}

#[test]
fn a_control_under_another_is_counted_and_the_top_one_still_answers() {
    let r = tap_every_region(&|| Buttons(Fault::Covered), 360.0, 740.0, 1.0).unwrap();
    assert_eq!((r.regions, r.shadowed, r.tapped), (3, 1, 2), "{r:?}");
}

#[test]
fn a_tap_that_panics_is_named_and_the_check_goes_on() {
    let p = problems(Fault::Panics);
    assert_eq!(p.iter().filter(|l| l.contains("panicked")).count(), 2, "{p:?}");
}

#[test]
fn an_app_that_leaves_on_a_tap_is_counted_and_an_app_with_no_control_fails_the_assert() {
    let r = tap_every_region(&|| Buttons(Fault::Leaves), 360.0, 740.0, 1.0).unwrap();
    assert_eq!((r.tapped, r.back), (2, 1));
    let caught = std::panic::catch_unwind(|| assert_touchable(&|| Buttons(Fault::Nothing)));
    let msg = caught.err().and_then(|e| e.downcast_ref::<String>().cloned()).unwrap_or_default();
    assert!(msg.contains("WHAT:") && msg.contains("no control has a hit region"), "{msg}");
}
