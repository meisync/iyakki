//! F-SDK-740 (2026-12-03, lane W6-1): a fling after the finger lifts. The recogniser measures how fast the finger left (`Gesture::Fling`, units per second, after
//! the `DragEnd`), and the host keeps a finger's vertical drag going on the heartbeat with a speed that dies away, so every scroll area, list and view that follows
//! a drag coasts without any change of its own. Written before the code (TDD-RULE). To remove: this file, its `mod` line in lib.rs, `Gesture::Fling`, the
//! velocity fields of the recogniser and the `coast` code of `Host` (`finger`, `tick`).

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role, TextStyle};
use crate::cx::UiCx;
use crate::event::{Gesture, Phase, Pointer, UiEvent};
use crate::gesture::Recognizer;
use crate::geom::Rect;
use crate::scrollarea::ScrollArea;
use crate::scrolltest::host_for;
use crate::size::TypeRole;

fn p(phase: Phase, x: f32, y: f32, t: u64) -> Pointer {
    Pointer { id: 1, x, y, phase, t_ms: t }
}

/// A finger that goes up the screen `moves` steps of `step` units, one every `every` ms, and lifts `rest` ms after the last move.
fn lift(r: &mut Recognizer, moves: u32, step: f32, every: u64, rest: u64) -> Vec<Gesture> {
    let mut out = r.feed(&p(Phase::Down, 100.0, 500.0, 0));
    let mut y = 500.0;
    let mut t = 0;
    for _ in 0..moves {
        y -= step;
        t += every;
        out.extend(r.feed(&p(Phase::Move, 100.0, y, t)));
    }
    out.extend(r.feed(&p(Phase::Up, 100.0, y, t + rest)));
    out
}

fn fling_of(g: &[Gesture]) -> Option<(f32, f32)> {
    g.iter().find_map(|g| if let Gesture::Fling { vx, vy } = g { Some((*vx, *vy)) } else { None })
}

#[test]
fn a_quick_drag_that_lifts_while_moving_ends_with_a_fling_of_about_its_speed() {
    let mut r = Recognizer::new();
    // 40 units every 16 ms is 2500 units a second, upwards (negative)
    let g = lift(&mut r, 10, 40.0, 16, 8);
    let (vx, vy) = fling_of(&g).expect("a fling");
    assert!(vx.abs() < 1.0, "straight up: {vx}");
    assert!((vy + 2500.0).abs() < 300.0, "about 2500 up, got {vy}");
    let end = g.iter().position(|g| matches!(g, Gesture::DragEnd { .. })).expect("the drag still ends");
    let fl = g.iter().position(|g| matches!(g, Gesture::Fling { .. })).unwrap();
    assert!(end < fl, "the fling follows the drag's end");
}

#[test]
fn a_slow_drag_a_finger_that_stopped_and_a_tap_make_no_fling() {
    let mut r = Recognizer::new();
    assert!(fling_of(&lift(&mut r, 10, 5.0, 50, 10)).is_none(), "10 units in 50 ms is only 100 a second");
    assert!(fling_of(&lift(&mut r, 10, 40.0, 16, 300)).is_none(), "the finger rested 300 ms before it lifted");
    let mut t = Recognizer::new();
    let g = t.feed(&p(Phase::Down, 100.0, 100.0, 0));
    let h = t.feed(&p(Phase::Up, 100.0, 100.0, 80));
    assert!(fling_of(&g).is_none() && fling_of(&h).is_none());
    // a pinch is not a fling
    let mut q = Recognizer::new();
    q.feed(&p(Phase::Down, 100.0, 300.0, 0));
    q.feed(&Pointer { id: 2, x: 200.0, y: 300.0, phase: Phase::Down, t_ms: 5 });
    let mut all = Vec::new();
    for i in 1..8 {
        all.extend(q.feed(&p(Phase::Move, 100.0, 300.0 - 40.0 * i as f32, 5 + 16 * i)));
    }
    all.extend(q.feed(&p(Phase::Up, 100.0, 20.0, 140)));
    assert!(fling_of(&all).is_none());
}

#[test]
fn the_speed_is_capped_and_a_cancel_makes_no_fling() {
    let mut r = Recognizer::new();
    let g = lift(&mut r, 6, 4000.0, 16, 4);
    let (_, vy) = fling_of(&g).expect("a very quick one is still a fling");
    assert!(vy.abs() <= 8000.0 + 0.5, "capped: {vy}");
    let mut c = Recognizer::new();
    c.feed(&p(Phase::Down, 100.0, 500.0, 0));
    let mut g = Vec::new();
    for i in 1..8 {
        g.extend(c.feed(&p(Phase::Move, 100.0, 500.0 - 40.0 * i as f32, 16 * i)));
    }
    g.extend(c.feed(&p(Phase::Cancel, 100.0, 200.0, 130)));
    assert!(fling_of(&g).is_none());
}

const ROWS: usize = 400;

/// A page of rows in a `ScrollArea` that asks for fingers, as the settings pages do.
struct Page {
    area: ScrollArea,
    fling: bool,
}

impl UiApp for Page {
    fn id(&self) -> &'static str {
        "flingpage"
    }
    fn title(&self) -> String {
        "Page".into()
    }
    fn wants_touch(&self) -> bool {
        true
    }
    fn wants_fling(&self) -> bool {
        self.fling
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        self.area.event(ev);
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (*cx.colors(), cx.metrics());
        self.area.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h), &mut |c, v| {
            let rh = m.min_target();
            for i in 0..ROWS {
                let r = Rect::new(0.0, i as f32 * rh, v.w, rh);
                c.text(r.x, r.y, m.size(TypeRole::Body), th.text, &format!("Row {i}"), TextStyle::Regular);
                c.hit(r, Hit::new(10 + i as u32, format!("Row {i}"), Role::ListItem));
            }
            ROWS as f32 * rh
        });
    }
}

fn page() -> crate::host::Host<Page> {
    let mut h = host_for(Page { area: ScrollArea::new(1), fling: true }, 400, 600);
    h.record();
    h
}

/// The finger goes up 400 units in 160 ms (2500 a second) and lifts at `t`; returns the host and the offset at the lift.
fn flick(h: &mut crate::host::Host<Page>) -> (u64, f32) {
    h.finger(100.0, 500.0, Phase::Down, 0);
    for i in 1..=10u64 {
        h.finger(100.0, 500.0 - 40.0 * i as f32, Phase::Move, 16 * i);
        h.tick(16 * i);
    }
    h.finger(100.0, 100.0, Phase::Up, 168);
    h.record();
    (168, h.app.area.offset())
}

#[test]
fn a_flick_keeps_the_page_going_after_the_lift_and_it_settles() {
    let mut h = page();
    let (t0, at_lift) = flick(&mut h);
    assert!(at_lift > 300.0, "the drag itself moved the page: {at_lift}");
    let mut last = at_lift;
    let mut t = t0;
    let mut grew = 0;
    for _ in 0..200 {
        t += 16;
        h.tick(t);
        h.record();
        let now = h.app.area.offset();
        assert!(now >= last - 0.01, "it never goes back: {now} after {last}");
        if now > last + 0.5 {
            grew += 1;
        }
        last = now;
    }
    assert!(grew >= 8, "it coasted for several beats: {grew}");
    // the distance is about the speed times the time constant (2500 * 0.325 = 812), within a wide band
    let extra = last - at_lift;
    assert!(extra > 400.0 && extra < 1200.0, "coasted {extra}");
    // and it has stopped: more beats change nothing
    let settled = h.app.area.offset();
    for _ in 0..20 {
        t += 16;
        h.tick(t);
    }
    h.record();
    assert!((h.app.area.offset() - settled).abs() < 0.01, "it came to rest");
}

#[test]
fn a_new_finger_stops_the_coasting_and_a_slow_drag_does_not_coast() {
    let mut h = page();
    let (t0, _) = flick(&mut h);
    let mut t = t0;
    for _ in 0..5 {
        t += 16;
        h.tick(t);
    }
    h.record();
    let before = h.app.area.offset();
    h.finger(100.0, 300.0, Phase::Down, t + 4);
    for _ in 0..30 {
        t += 16;
        h.tick(t);
    }
    h.record();
    assert!((h.app.area.offset() - before).abs() < 2.0, "the finger down stopped it: {before} then {}", h.app.area.offset());
    h.finger(100.0, 300.0, Phase::Up, t + 10);
    // a slow drag
    let mut s = page();
    s.finger(100.0, 500.0, Phase::Down, 0);
    for i in 1..=10u64 {
        s.finger(100.0, 500.0 - 10.0 * i as f32, Phase::Move, 100 * i);
        s.tick(100 * i);
    }
    s.finger(100.0, 400.0, Phase::Up, 1005);
    s.record();
    let at = s.app.area.offset();
    for i in 0..30u64 {
        s.tick(1005 + 16 * i);
    }
    s.record();
    assert!((s.app.area.offset() - at).abs() < 0.01, "a slow drag leaves the page where it is");
}

#[test]
fn a_flick_at_the_end_of_the_content_stops_there_and_a_flick_back_returns_to_the_top() {
    let mut h = page();
    // fling to the very end with many flicks
    let mut t = 0u64;
    for round in 0..40u64 {
        h.finger(100.0, 500.0, Phase::Down, t);
        for i in 1..=10u64 {
            h.finger(100.0, 500.0 - 45.0 * i as f32, Phase::Move, t + 16 * i);
            h.tick(t + 16 * i);
        }
        h.finger(100.0, 50.0, Phase::Up, t + 168);
        t += 168;
        for _ in 0..60 {
            t += 16;
            h.tick(t);
        }
        h.record();
        let _ = round;
    }
    let max = h.app.area.max_offset();
    assert!(h.app.area.offset() <= max + 0.01 && h.app.area.offset() > max - 1.0, "at the end: {} of {max}", h.app.area.offset());
    // now flick the other way: the page goes back towards the top and stops at 0
    for _ in 0..60 {
        h.finger(100.0, 100.0, Phase::Down, t);
        for i in 1..=10u64 {
            h.finger(100.0, 100.0 + 45.0 * i as f32, Phase::Move, t + 16 * i);
            h.tick(t + 16 * i);
        }
        h.finger(100.0, 550.0, Phase::Up, t + 168);
        t += 168;
        for _ in 0..60 {
            t += 16;
            h.tick(t);
        }
    }
    h.record();
    assert!(h.app.area.offset() >= 0.0 && h.app.area.offset() < 1.0, "back at the top: {}", h.app.area.offset());
}

#[test]
fn an_app_that_did_not_ask_for_a_fling_is_not_given_one() {
    let mut h = page();
    h.app.fling = false;
    let (t0, at_lift) = flick(&mut h);
    for i in 1..40u64 {
        h.tick(t0 + 16 * i);
    }
    h.record();
    assert!((h.app.area.offset() - at_lift).abs() < 0.01, "a box dragged by a finger must not slide away: {at_lift} then {}", h.app.area.offset());
}

#[test]
fn the_coasting_is_not_a_drop_and_a_mouse_drag_does_not_coast() {
    // a mouse drag with the same speed leaves the page where the drag ended (a desktop drag is a selection or a drop, never a flick)
    let mut h = page();
    h.mouse(100.0, 500.0, Phase::Down, 0);
    for i in 1..=10u64 {
        h.mouse(100.0, 500.0 - 40.0 * i as f32, Phase::Move, 16 * i);
        h.tick(16 * i);
    }
    h.mouse(100.0, 100.0, Phase::Up, 168);
    h.record();
    let at = h.app.area.offset();
    for i in 0..40u64 {
        h.tick(168 + 16 * i);
    }
    h.record();
    assert!((h.app.area.offset() - at).abs() < 0.01, "the mouse does not fling");
    let _ = UiEvent::Tick;
}
