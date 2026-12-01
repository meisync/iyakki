//! F-SDK-445: fingers on a `ScrollArea` through `Host`: a drag moves the content with the finger and stops when the finger lifts (no fling), a drag that
//! starts on a row is not a tap of it, a tap on a row reaches it, the bar is held by a finger, a long press, a cancel and a pinch do nothing; five
//! sizes with touch metrics, text 1x and 3x. (There is no pull-to-refresh widget in the SDK: `Refresher` is the host's port timer, tested in
//! refresh_tests.rs.)

use crate::canvas::{Canvas, Hit, Role, TextStyle};
use crate::cx::UiCx;
use crate::event::{Gesture, UiEvent};
use crate::geom::Rect;
use crate::scrollarea::*;
use crate::touch_support_tests::*;

const BASE: u32 = 900;
const ROW0: u32 = 10;
const ROWS: u32 = 60;

fn on(s: &mut ScrollArea, ev: &UiEvent) {
    s.event(ev);
}

fn paint(s: &mut ScrollArea, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    let (th, m) = (cx.colors().clone(), cx.metrics());
    s.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h), &mut |c, v| {
        let rh = m.min_target();
        for i in 0..ROWS {
            let r = Rect::new(0.0, i as f32 * rh, v.w, rh);
            c.rect(r, th.card);
            c.text(r.x, r.y, m.font(14.0), th.text, &format!("Row {i}"), TextStyle::Regular);
            c.hit(r, Hit::new(ROW0 + i, format!("Row {i}"), Role::ListItem));
        }
        ROWS as f32 * rh
    });
}

/// Drawn twice, so the area knows its content height and has made room for the bar.
fn rig(cfg: (f32, f32, f32)) -> Rig<ScrollArea> {
    let mut r = Rig::new(ScrollArea::new(BASE), on, paint, |_| false, cfg);
    r.redraw();
    r.redraw();
    r
}

#[test]
fn a_drag_moves_the_content_with_the_finger_and_it_stops_when_the_finger_lifts() {
    for cfg in configs() {
        let mut r = rig(cfg);
        assert!(r.s().overflows(), "sixty rows overflow every pane {cfg:?}");
        let (x, y) = r.at("Row 2");
        r.drag((x, y), (x, y - 100.0));
        let off = r.s().offset();
        assert!((off - 100.0).abs() < 1.0 || off == r.s().max_offset(), "the content followed the finger by 100: {off} {cfg:?}");
        // no fling: time passing does not move it
        for i in 1..20 {
            r.h.tick(r.t + i * 50);
        }
        assert_eq!(r.s().offset(), off, "{cfg:?}");
        assert!(r.actions().is_empty(), "a drag that starts on a row is not a tap of it: {:?} {cfg:?}", r.actions());
        assert!(!r.gestures().iter().any(|g| matches!(g, Gesture::Tap { .. })), "{cfg:?}");
        // and back
        let (x, y) = (x, 10.0);
        r.drag((x, y), (x, y + 500.0));
        assert_eq!(r.s().offset(), 0.0, "{cfg:?}");
    }
}

#[test]
fn a_tap_on_a_row_reaches_it_before_and_after_a_scroll() {
    for cfg in configs() {
        let mut r = rig(cfg);
        let a = r.action_of("Row 1");
        r.tap_named("Row 1");
        assert_eq!(r.actions(), [a], "{cfg:?}");
        let (x, y) = r.at("Row 2");
        r.drag((x, y), (x, y - 150.0));
        r.clear_log();
        let name = r.frame.ops.iter().find_map(|o| if let crate::list::Op::Hit(rc, h) = o { (rc.y >= 0.0 && rc.bottom() <= r.hgt && h.role == Role::ListItem).then(|| h.name.clone()) } else { None }).expect("a row in view");
        let a = r.action_of(&name);
        r.tap_named(&name);
        assert_eq!(r.actions(), [a], "{name} {cfg:?}");
    }
}

#[test]
fn a_finger_on_the_bar_drags_the_thumb_and_a_tap_on_the_track_pages() {
    for cfg in configs() {
        let mut r = rig(cfg);
        // the bar is at the right edge of the pane
        let x = r.w - 2.0;
        r.down(x, 5.0);
        r.mv(x, r.hgt / 2.0);
        r.up(x, r.hgt / 2.0);
        assert!(r.s().offset() > 0.0, "the thumb followed the finger {cfg:?}");
        let before = r.s().offset();
        r.tap(x, r.hgt - 2.0);
        assert!(r.s().offset() > before, "a tap below the thumb pages down {cfg:?}");
    }
}

#[test]
fn a_long_press_a_cancel_and_a_pinch_move_nothing_and_choose_nothing() {
    for cfg in configs() {
        let mut r = rig(cfg);
        let (x, y) = r.at("Row 2");
        r.long_press(x, y);
        r.down(x, y);
        r.cancel(x, y);
        r.pinch((x, y));
        assert_eq!(r.s().offset(), 0.0, "{cfg:?}");
        assert!(r.actions().is_empty(), "{:?} {cfg:?}", r.actions());
        // nine units is a tap, eleven is a drag that scrolls and taps nothing
        r.tap_with_slop(x, y, 9.0);
        assert_eq!(r.actions().len(), 1, "{cfg:?}");
        r.clear_log();
        r.down(x, y);
        r.mv(x, y - 11.0);
        r.up(x, y - 11.0);
        assert!(r.actions().is_empty(), "eleven units is a drag {cfg:?}");
    }
}
