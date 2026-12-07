//! F-SDK-442: fingers on a `TabStrip` (tabs and segmented), on chips and on the button of an empty-state card, through `Host`: a tap switches or fires,
//! a drag or a long press or a cancelled touch does not, a tap needs no hover; five sizes with touch metrics, text 1x and 3x.

use crate::canvas::Canvas;
use crate::cards::{chip, empty_state};
use crate::cx::UiCx;
use crate::event::{Gesture, UiEvent};
use crate::geom::Rect;
use crate::tabs::TabStrip;
use crate::touch_support_tests::*;

const TABS: u32 = 300;
const SEG: u32 = 340;
const CHIP: u32 = 500;
const EMPTY: u32 = 600;

struct S {
    tabs: TabStrip,
    seg: TabStrip,
    chips: [bool; 2],
}

fn on(s: &mut S, ev: &UiEvent) {
    if let UiEvent::Action(a) = ev {
        s.tabs.action(*a);
        s.seg.action(*a);
        if (CHIP..CHIP + 2).contains(a) {
            s.chips[(*a - CHIP) as usize] ^= true;
        }
    }
}

fn paint(s: &mut S, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    let (th, m) = (cx.colors().clone(), cx.metrics());
    let mut y = s.tabs.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h)) + 8.0;
    y += s.seg.draw(c, &th, &m, Rect::new(0.0, y, w, h - y)) + 8.0;
    let r = chip(c, &th, &m, (0.0, y), w, "Only mine", s.chips[0], CHIP);
    let r2 = chip(c, &th, &m, (0.0, r.bottom() + 8.0), w, "Recent", s.chips[1], CHIP + 1);
    let y = r2.bottom() + 8.0;
    empty_state(c, &th, &m, Rect::new(0.0, y, w, (h - y).max(0.0)), "Nothing yet", "Add the first one.", Some(("Add one", EMPTY)));
}

fn rig(cfg: (f32, f32, f32)) -> Rig<S> {
    Rig::new(S { tabs: TabStrip::tabs(TABS, &["Overview", "Network", "Sound"]), seg: TabStrip::segmented(SEG, &["Day", "Week", "Month"]), chips: [false; 2] }, on, paint, |_| false, cfg)
}

#[test]
fn a_tap_on_a_tab_or_a_segment_switches_to_it_and_needs_no_hover() {
    for cfg in configs() {
        let mut r = rig(cfg);
        assert!(r.h.hover().at.is_none());
        r.tap_named("Sound");
        assert_eq!((r.h.app.s.tabs.selected(), r.h.app.s.tabs.take_changed()), (2, Some(2)), "{cfg:?}");
        r.tap_named("Week");
        assert_eq!((r.h.app.s.seg.selected(), r.h.app.s.seg.take_changed()), (1, Some(1)), "{cfg:?}");
        assert_eq!(r.s().tabs.selected(), 2, "the other strip is untouched {cfg:?}");
        r.tap_named("Overview");
        assert_eq!(r.s().tabs.selected(), 0, "{cfg:?}");
    }
}

#[test]
fn a_tap_on_a_chip_or_the_card_button_fires_its_action_once() {
    for cfg in configs() {
        let mut r = rig(cfg);
        if !r.has("Only mine") || !r.has("Add one") {
            continue;
        }
        r.tap_named("Only mine");
        assert_eq!(r.actions(), [CHIP], "{cfg:?}");
        assert_eq!(r.s().chips, [true, false]);
        r.tap_named("Recent");
        assert_eq!(r.s().chips, [true, true], "{cfg:?}");
        r.clear_log();
        r.tap_named("Add one");
        assert_eq!(r.actions(), [EMPTY], "{cfg:?}");
    }
}

#[test]
fn a_drag_a_long_press_a_cancel_and_a_pinch_on_a_tab_do_not_switch_it() {
    for cfg in configs() {
        let mut r = rig(cfg);
        let (x, y) = r.at("Sound");
        r.drag((x, y), (x + 40.0, y + 5.0));
        assert_eq!(r.s().tabs.selected(), 0, "a drag is not a tap {cfg:?}");
        r.long_press(x, y);
        assert_eq!(r.s().tabs.selected(), 0, "{cfg:?}");
        r.down(x, y);
        r.cancel(x, y);
        assert_eq!(r.s().tabs.selected(), 0, "{cfg:?}");
        r.pinch((x, y));
        assert_eq!(r.s().tabs.selected(), 0, "{cfg:?}");
        assert!(r.actions().is_empty(), "{:?} {cfg:?}", r.actions());
        assert!(!r.gestures().iter().any(|g| matches!(g, Gesture::Tap { .. })), "{cfg:?}");
        // after all that a tap still works
        r.tap(x, y);
        assert_eq!(r.s().tabs.selected(), 2, "{cfg:?}");
    }
}

#[test]
fn nine_units_of_wobble_still_switch_the_tab_and_eleven_do_not() {
    for cfg in configs() {
        let mut r = rig(cfg);
        let (x, y) = r.at("Network");
        // the wobble goes up so it never leaves the tab for the next one
        r.down(x, y);
        r.mv(x, y - 9.0);
        r.up(x, y - 9.0);
        assert_eq!(r.s().tabs.selected(), 1, "{cfg:?}");
        r.tap_named("Overview");
        r.down(x, y);
        r.mv(x, y - 11.0);
        r.up(x, y - 11.0);
        assert_eq!(r.s().tabs.selected(), 0, "{cfg:?}");
    }
}
