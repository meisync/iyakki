//! F-SDK-441: raw finger sequences through `Host` into a `ListView` and a `TreeView`: a tap selects or opens, the search field is reachable, a drag scrolls
//! and never selects, a drag that starts on a row is not a tap of it, a long press is not a tap, a gap between rows does nothing; at the five sizes with
//! touch metrics and text 1x and 3x.

use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::event::{Gesture, UiEvent};
use crate::geom::Rect;
use crate::listview::*;
use crate::touch_support_tests::*;
use crate::treeview::{Node, TreeView};

const BASE: u32 = 900;

struct L {
    list: ListView,
    /// The app raised the keyboard because the search field was tapped (the widget names the tap, the app owns the focus).
    search: bool,
}

fn items(n: usize) -> Vec<Item> {
    (0..n).map(|i| Item::new(&format!("i{i:02}"), &format!("Item {i:02}")).with_detail("1 KB")).collect()
}

fn l_on(s: &mut L, ev: &UiEvent) {
    match ev {
        UiEvent::Action(a) => {
            if *a == BASE {
                s.search = true;
            }
            s.list.action(*a);
        }
        UiEvent::Gesture(g) => {
            s.list.gesture(g);
        }
        _ => {}
    }
}

fn l_paint(s: &mut L, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    s.list.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
}

fn l_rig(mode: Select, n: usize, cfg: (f32, f32, f32)) -> Rig<L> {
    let mut list = ListView::new(BASE, mode);
    list.set_items(items(n));
    Rig::new(L { list, search: false }, l_on, l_paint, |s| s.search, cfg)
}

fn first_row(r: &Rig<L>) -> (String, (f32, f32)) {
    let name = r.s().list.shown()[r.s().list.pick.scroll].clone();
    let at = r.at(&name);
    (name, at)
}

#[test]
fn a_tap_on_a_row_chooses_and_activates_it_and_needs_no_hover() {
    for cfg in configs() {
        let mut r = l_rig(Select::Single, 30, cfg);
        let (name, (x, y)) = first_row(&r);
        assert!(r.h.hover().at.is_none(), "a touch host has no hover");
        r.tap(x, y);
        let id = r.s().list.cursor_id().map(str::to_string);
        assert_eq!(r.s().list.selection(), id.iter().cloned().collect::<Vec<_>>(), "{name} at {cfg:?}");
        assert_eq!(r.s().list.selection().len(), 1, "{name} at {cfg:?}");
        assert_eq!(r.h.app.s.list.take_activated(), id, "{cfg:?}");
        assert!(r.h.app.s.list.take_changed(), "{cfg:?}");
        assert_eq!(r.actions().len(), 1, "one tap, one action {cfg:?}");
        assert!(r.h.hover().at.is_none());
    }
}

#[test]
fn in_a_many_choice_list_a_tap_flips_the_row_and_the_all_and_none_buttons_work() {
    for cfg in configs() {
        let mut r = l_rig(Select::Multi, 12, cfg);
        let (_, (x, y)) = first_row(&r);
        r.tap(x, y);
        assert_eq!(r.s().list.selection().len(), 1, "{cfg:?}");
        r.tap(x, y);
        assert!(r.s().list.selection().is_empty(), "a second tap flips it back {cfg:?}");
        r.tap_named("All");
        assert_eq!(r.s().list.selection().len(), 12, "{cfg:?}");
        r.tap_named("None");
        assert!(r.s().list.selection().is_empty(), "{cfg:?}");
    }
}

#[test]
fn a_tap_on_the_search_field_reaches_the_app_which_raises_the_keyboard_and_chooses_nothing() {
    for cfg in configs() {
        let mut r = l_rig(Select::Single, 30, cfg);
        assert!(!r.h.wants_keyboard());
        r.tap_named("Search");
        assert_eq!(r.actions(), [BASE], "{cfg:?}");
        assert!(r.h.wants_keyboard(), "the keyboard flag is up after the tap {cfg:?}");
        assert!(r.s().list.selection().is_empty());
        assert_eq!(r.h.app.s.list.take_activated(), None);
        // typed text (the on-screen keyboard) filters, and the Clear button is reachable by a finger
        r.h.app.s.list.text("item 0");
        r.redraw();
        assert!(r.s().list.shown().len() < 30);
        r.tap_named("Clear");
        assert_eq!(r.s().list.shown().len(), 30, "{cfg:?}");
    }
}

#[test]
fn a_drag_over_the_rows_scrolls_them_and_selects_nothing() {
    for cfg in configs() {
        let mut r = l_rig(Select::Single, 30, cfg);
        let (before, (x, y)) = first_row(&r);
        let pitch = r.s().list.pick.pitch;
        r.drag((x, y), (x, y - 3.0 * pitch));
        assert!(r.s().list.pick.scroll > 0, "the rows followed the finger {cfg:?}");
        let (after, _) = first_row(&r);
        assert_ne!(before, after, "{cfg:?}");
        assert!(r.s().list.selection().is_empty(), "a drag chooses nothing {cfg:?}");
        assert_eq!(r.h.app.s.list.take_activated(), None, "{cfg:?}");
        assert!(r.actions().is_empty(), "a drag that starts on a row is not a tap of it: {:?} {cfg:?}", r.actions());
        assert!(!r.gestures().iter().any(|g| matches!(g, Gesture::Tap { .. })), "{cfg:?}");
        // and down again brings the first rows back
        let (_, (x, y)) = first_row(&r);
        r.drag((x, y), (x, y + 10.0 * pitch));
        assert_eq!(r.s().list.pick.scroll, 0, "{cfg:?}");
        // a tap after the drags still works
        let (_, (x, y)) = first_row(&r);
        r.tap(x, y);
        assert_eq!(r.s().list.selection().len(), 1, "{cfg:?}");
    }
}

#[test]
fn a_long_press_on_a_row_is_not_a_tap() {
    for cfg in configs() {
        let mut r = l_rig(Select::Single, 30, cfg);
        let (_, (x, y)) = first_row(&r);
        r.long_press(x, y);
        assert!(r.gestures().iter().any(|g| matches!(g, Gesture::LongPress { .. })), "{cfg:?}");
        assert!(r.actions().is_empty() && r.s().list.selection().is_empty(), "{cfg:?}");
    }
}

#[test]
fn a_tap_in_the_gap_between_two_rows_does_nothing() {
    for cfg in configs() {
        let mut r = l_rig(Select::Single, 30, cfg);
        let n = r.s().list.pick.scroll;
        let a = r.s().list.shown()[n].clone();
        let (x, y) = r.at(&a);
        let rect = r.frame.ops.iter().find_map(|o| if let crate::list::Op::Hit(rc, h) = o { (h.name == a).then_some(*rc) } else { None }).unwrap();
        let _ = y;
        let gap_y = rect.bottom() + 0.5;
        if r.frame.hit_test(x, gap_y).is_some() {
            continue;
        }
        r.tap(x, gap_y);
        assert!(r.actions().is_empty() && r.s().list.selection().is_empty(), "{cfg:?}");
    }
}

#[test]
fn the_slop_decides_between_a_tap_and_a_drag_nine_units_taps_eleven_drags() {
    for cfg in configs() {
        let mut r = l_rig(Select::Single, 30, cfg);
        let (_, (x, y)) = first_row(&r);
        r.tap_with_slop(x, y, 9.0);
        assert_eq!(r.s().list.selection().len(), 1, "9 units of wobble is still a tap {cfg:?}");
        let mut r = l_rig(Select::Single, 30, cfg);
        let (_, (x, y)) = first_row(&r);
        r.tap_with_slop(x, y, 11.0);
        assert!(r.s().list.selection().is_empty() && r.actions().is_empty(), "11 units is a drag: no tap {cfg:?}");
    }
}

#[test]
fn a_cancelled_touch_does_nothing_and_a_second_finger_makes_a_pinch_not_a_tap() {
    for cfg in configs() {
        let mut r = l_rig(Select::Single, 30, cfg);
        let (_, (x, y)) = first_row(&r);
        r.down(x, y);
        r.cancel(x, y);
        assert!(r.actions().is_empty() && r.gestures().is_empty() && r.s().list.selection().is_empty(), "{cfg:?}");
        r.pinch((x, y));
        assert!(r.actions().is_empty() && r.s().list.selection().is_empty(), "a pinch is not a tap {cfg:?}");
        assert!(r.gestures().iter().any(|g| matches!(g, Gesture::Pinch { .. })));
        assert!(!r.gestures().iter().any(|g| matches!(g, Gesture::Tap { .. } | Gesture::LongPress { .. })));
        // the finger after it works as before
        let (_, (x, y)) = first_row(&r);
        r.tap(x, y);
        assert_eq!(r.s().list.selection().len(), 1, "{cfg:?}");
    }
}

// ---- the tree ----

struct T {
    tree: TreeView,
    search: bool,
}

fn t_on(s: &mut T, ev: &UiEvent) {
    match ev {
        UiEvent::Action(a) => {
            if *a == BASE {
                s.search = true;
            }
            s.tree.action(*a);
        }
        UiEvent::Gesture(g) => {
            s.tree.gesture(g);
        }
        _ => {}
    }
}

fn t_paint(s: &mut T, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    s.tree.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
}

fn t_rig(cfg: (f32, f32, f32)) -> Rig<T> {
    let mut tree = TreeView::new(BASE, Select::Single);
    let kids = |p: &str| (0..8).map(|i| Node::leaf(&format!("{p}-{i}"), &format!("{p} child {i}"))).collect::<Vec<_>>();
    tree.set_roots((0..6).map(|i| Node::branch(&format!("g{i}"), &format!("Group {i}"), kids(&format!("g{i}")))).collect());
    Rig::new(T { tree, search: false }, t_on, t_paint, |s| s.search, cfg)
}

#[test]
fn a_tap_on_a_branch_opens_it_and_a_tap_on_a_leaf_activates_it() {
    for cfg in configs() {
        let mut r = t_rig(cfg);
        r.tap_named("Group 0");
        assert!(r.s().tree.is_open("g0"), "{cfg:?}");
        r.tap_named("Group 0");
        assert!(!r.s().tree.is_open("g0"), "a second tap closes it {cfg:?}");
        r.tap_named("Group 0");
        if r.has("g0 child 0") {
            r.tap_named("g0 child 0");
            assert_eq!(r.h.app.s.tree.take_activated().as_deref(), Some("g0-0"), "{cfg:?}");
        }
        assert!(r.h.hover().at.is_none());
    }
}

#[test]
fn the_tree_search_field_is_reachable_by_a_finger() {
    for cfg in configs() {
        let mut r = t_rig(cfg);
        r.tap_named("Search");
        assert_eq!(r.actions(), [BASE], "{cfg:?}");
        assert!(r.h.wants_keyboard(), "{cfg:?}");
        assert!(r.s().tree.selection().is_empty());
    }
}

#[test]
fn a_drag_over_the_tree_scrolls_it_and_neither_opens_nor_selects_a_row() {
    for cfg in configs() {
        let mut r = t_rig(cfg);
        r.h.app.s.tree.expand_all();
        r.redraw();
        let name = r.s().tree.shown()[r.s().tree.pick.scroll].trim().to_string();
        let (x, y) = r.at(&name);
        let pitch = r.s().tree.pick.pitch;
        r.drag((x, y), (x, y - 4.0 * pitch));
        assert!(r.s().tree.pick.scroll > 0, "{cfg:?}");
        assert!(r.s().tree.selection().is_empty() && r.actions().is_empty(), "{cfg:?}");
        assert!(r.s().tree.is_open("g0"), "the branch the drag began on was open and stays so {cfg:?}");
        // a long press on a row is not a tap either
        let name = r.s().tree.shown()[r.s().tree.pick.scroll].trim().to_string();
        let (x, y) = r.at(&name);
        r.long_press(x, y);
        assert!(r.actions().is_empty() && r.s().tree.selection().is_empty(), "{cfg:?}");
    }
}
