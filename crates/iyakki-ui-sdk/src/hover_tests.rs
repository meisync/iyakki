//! F-SDK-341: pointer hover through `Host` (the one driver every target uses), the region flag in `UiCx`, and proof that nothing else changed.

use std::cell::RefCell;
use std::rc::Rc;

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role};
use crate::cx::{Hover, UiCx};
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Phase, Pointer, UiEvent};
use crate::geom::Rect;
use crate::host::Host;
use crate::look::Look;
use crate::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

type Seen = Rc<RefCell<Vec<(Option<u32>, bool, bool, bool)>>>;

/// Two buttons, side by side, and a card behind both. What the app saw of the hover is written down at every draw.
struct Pad {
    events: Rc<RefCell<Vec<UiEvent>>>,
    seen: Seen,
    hover: bool,
}

const A: Rect = Rect::new(10.0, 10.0, 100.0, 40.0);
const B: Rect = Rect::new(150.0, 10.0, 100.0, 40.0);

impl UiApp for Pad {
    fn id(&self) -> &'static str {
        "pad"
    }
    fn title(&self) -> String {
        "Pad".into()
    }
    fn wants_hover(&self) -> bool {
        self.hover
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        self.events.borrow_mut().push(ev.clone());
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        c.hit(Rect::new(0.0, 0.0, w, h), Hit::new(1, "Card", Role::ListItem));
        c.hit(A, Hit::new(2, "First", Role::Button));
        c.hit(B, Hit::new(3, "Second", Role::Button));
        self.seen.borrow_mut().push((cx.hover.action, cx.hovering(2), cx.hovered(B), cx.hover.at.is_some()));
    }
}

fn pad(hover: bool, touch: bool) -> (Host<Pad>, Rc<RefCell<Vec<UiEvent>>>, Seen) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen: Seen = Rc::default();
    let mut h = Host::new(Pad { events: events.clone(), seen: seen.clone(), hover }, Look::default(), Arrangement::single(400, 200), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    h.touch = touch;
    h.record();
    (h, events, seen)
}

#[test]
fn a_move_with_no_button_reaches_the_app_as_a_pointer_move_and_makes_no_gesture_and_no_action() {
    let (mut h, events, _) = pad(true, false);
    h.mouse(20.0, 20.0, Phase::Move, 5);
    h.mouse(21.0, 22.0, Phase::Move, 10);
    h.tick(400);
    let ev: Vec<UiEvent> = events.borrow().iter().filter(|e| !matches!(e, UiEvent::Tick)).cloned().collect();
    assert_eq!(ev.len(), 2, "{ev:?}");
    assert!(ev.iter().all(|e| matches!(e, UiEvent::Pointer(p) if p.phase == Phase::Move)), "{ev:?}");
}

#[test]
fn the_region_under_the_pointer_is_the_topmost_one_and_the_flag_follows_the_pointer_in_and_out() {
    let (mut h, _, seen) = pad(true, false);
    h.record();
    assert_eq!(seen.borrow().last().unwrap().0, None, "no pointer yet: nothing hovered");
    h.mouse(20.0, 20.0, Phase::Move, 1);
    h.record();
    assert_eq!(*seen.borrow().last().unwrap(), (Some(2), true, false, true), "over First: the button, not the card behind");
    h.mouse(160.0, 20.0, Phase::Move, 2);
    h.record();
    assert_eq!(*seen.borrow().last().unwrap(), (Some(3), false, true, true), "over Second");
    h.mouse(300.0, 150.0, Phase::Move, 3);
    h.record();
    assert_eq!(seen.borrow().last().unwrap().0, Some(1), "over the card only");
    h.pointer_left();
    h.record();
    assert_eq!(*seen.borrow().last().unwrap(), (None, false, false, false), "the pointer left the pane");
    assert_eq!(h.hover(), Hover::default());
}

#[test]
fn a_frame_that_puts_another_control_under_a_still_pointer_changes_the_flag() {
    let (mut h, _, _) = pad(true, false);
    h.mouse(300.0, 150.0, Phase::Move, 1);
    assert_eq!(h.hover().action, Some(1));
    // a new frame arrives drawn some other way, with a button where the pointer is
    let mut c = crate::list::ListCanvas::new(400.0, 200.0);
    c.hit(Rect::new(250.0, 100.0, 100.0, 100.0), Hit::new(9, "Late", Role::Button));
    h.set_last(c.finish());
    assert_eq!(h.hover().action, Some(9));
}

#[test]
fn a_touch_host_has_no_hover_a_cancel_clears_it_and_another_device_is_not_the_mouse() {
    let (mut h, _, seen) = pad(true, true);
    h.pointer(Pointer { id: 1, x: 20.0, y: 20.0, phase: Phase::Move, t_ms: 0 });
    h.record();
    assert_eq!(seen.borrow().last().unwrap().0, None, "a finger does not hover");
    let (mut m, _, _) = pad(true, false);
    m.mouse(20.0, 20.0, Phase::Move, 0);
    assert!(m.hover().at.is_some());
    m.pointer(Pointer { id: 0, x: 20.0, y: 20.0, phase: Phase::Cancel, t_ms: 1 });
    assert_eq!(m.hover(), Hover::default());
    let (mut m2, _, _) = pad(true, false);
    m2.pointer(Pointer { id: 7, x: 20.0, y: 20.0, phase: Phase::Move, t_ms: 1 });
    assert_eq!(m2.hover(), Hover::default());
}

#[test]
fn pressing_and_lifting_still_make_the_same_tap_action_and_drop_as_before_hover_existed() {
    let (mut h, events, _) = pad(true, false);
    h.mouse(20.0, 20.0, Phase::Move, 0);
    h.mouse(20.0, 20.0, Phase::Down, 10);
    h.mouse(20.0, 20.0, Phase::Up, 60);
    assert_eq!(events.borrow().iter().filter(|e| matches!(e, UiEvent::Action(_))).count(), 1, "one tap, one action: {:?}", events.borrow());
    assert!(events.borrow().iter().any(|e| *e == UiEvent::Action(2)));
    // a drag from First onto Second is still a drop
    h.mouse(20.0, 20.0, Phase::Down, 100);
    h.mouse(80.0, 20.0, Phase::Move, 120);
    h.mouse(160.0, 20.0, Phase::Move, 140);
    h.mouse(160.0, 20.0, Phase::Up, 160);
    assert!(events.borrow().iter().any(|e| *e == UiEvent::Drop { from: 2, to: 3 }), "{:?}", events.borrow());
}

#[test]
fn an_app_that_does_not_ask_for_hover_is_told_so() {
    let (h, _, _) = pad(false, false);
    assert!(!h.wants_hover(), "the flag of the app is what the host reports");
    struct Plain;
    impl UiApp for Plain {
        fn id(&self) -> &'static str {
            "plain"
        }
        fn title(&self) -> String {
            "Plain".into()
        }
        fn event(&mut self, _: &UiEvent, _: &mut UiCx) -> Flow {
            Flow::Stay
        }
        fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
    }
    assert!(!Plain.wants_hover(), "the default is no hover");
}

fn draw_pad(probe: bool) -> (Vec<u8>, crate::list::DisplayList) {
    let (mut h, _, _) = pad(true, false);
    let mut g = Gfx::new(400, 200);
    let mut rc = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: 400.0, h: 200.0 }, 1.0).with_hover_probes(probe);
    h.draw(&mut rc);
    let hits = rc.take_hits();
    (g.rgba().to_vec(), hits)
}

#[test]
fn the_pixel_canvas_keeps_the_hit_regions_for_the_host_only_when_asked_and_draws_the_same_pixels() {
    let (plain_px, plain_hits) = draw_pad(false);
    let (probe_px, hits) = draw_pad(true);
    assert!(plain_px == probe_px, "probing changes no pixel");
    assert!(plain_hits.ops.is_empty(), "nothing kept unless asked");
    assert_eq!(hits.ops.iter().filter(|o| matches!(o, crate::list::Op::Hit(..))).count(), 3);
    assert_eq!(hits.hit_test(20.0, 20.0).map(|x| x.action), Some(2));
    // handed to a host, the frame is what is under the pointer
    let (mut h, _, _) = pad(true, false);
    h.set_last(hits);
    h.mouse(160.0, 20.0, Phase::Move, 0);
    assert_eq!(h.hover().action, Some(3));
}

#[test]
fn a_hit_region_inside_a_clip_is_under_the_pointer_only_inside_the_clip() {
    struct Clipped;
    impl UiApp for Clipped {
        fn id(&self) -> &'static str {
            "clipped"
        }
        fn title(&self) -> String {
            "C".into()
        }
        fn wants_hover(&self) -> bool {
            true
        }
        fn event(&mut self, _: &UiEvent, _: &mut UiCx) -> Flow {
            Flow::Stay
        }
        fn view(&mut self, c: &mut dyn Canvas, _: &UiCx) {
            c.clipped(Rect::new(0.0, 0.0, 100.0, 50.0), &mut |cc| cc.hit(Rect::new(0.0, 0.0, 100.0, 100.0), Hit::new(4, "Tall", Role::Button)));
        }
    }
    let mut h = Host::new(Clipped, Look::default(), Arrangement::single(200, 200), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    let mut g = Gfx::new(200, 200);
    let mut rc = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: 200.0, h: 200.0 }, 1.0).with_hover_probes(true);
    h.draw(&mut rc);
    h.set_last(rc.take_hits());
    h.mouse(10.0, 10.0, Phase::Move, 0);
    assert_eq!(h.hover().action, Some(4));
    h.mouse(10.0, 80.0, Phase::Move, 1);
    assert_eq!(h.hover().action, None, "the part below the clip is not there");
}
