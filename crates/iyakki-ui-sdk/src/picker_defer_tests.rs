//! F-SDK-1260: the open panel of a `Picker` is drawn through `Canvas::defer` like a dialog: last, on the whole surface, outside every clip, so it is the
//! top layer for a tap even when the page draws more controls after the picker. The list is shared with that closure and `options()` is a copy.
use crate::canvas::{Canvas, Hit, Role};
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::listview::Item;
use crate::picker::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 700;
const W: f32 = 640.0;
const H: f32 = 480.0;

fn picker(n: usize) -> Picker {
    let mut p = Picker::new(BASE, "Model");
    p.set_options((0..n).map(|i| Item::new(&format!("m{i:02}"), &format!("Model {i:02}"))).collect());
    p
}

/// A page whose picker sits in a clipped pane and whose later content (a control over the whole page) is drawn AFTER the picker.
fn page(p: &mut Picker) -> DisplayList {
    record(W, H, false, 1.0, &mut |c, th, m, whole| {
        c.clipped(Rect::new(10.0, 10.0, 300.0, 100.0), &mut |c| {
            p.draw(c, th, m, Rect::new(16.0, 16.0, 280.0, 40.0), whole);
        });
        // content drawn after the picker, over the page
        c.hit(whole, Hit::new(999, "Later page control", Role::Button));
    })
}

#[test]
fn the_open_panel_is_the_top_layer_the_cancel_button_and_the_backdrop_get_the_tap_not_a_control_drawn_later() {
    let mut p = picker(12);
    p.open();
    let d = page(&mut p);
    let cancel = hit_named(&d, "Cancel").0;
    let at = d.hit_test(cancel.x + cancel.w / 2.0, cancel.y + cancel.h / 2.0).expect("a hit at Cancel");
    assert_eq!(at.action, BASE + 2, "the tap on Cancel reaches the picker, it is {:?}", at.name);
    // a corner of the page outside the panel: the backdrop, not the later page control
    let corner = d.hit_test(W - 3.0, H - 3.0).expect("a hit in the corner");
    assert_eq!(corner.action, BASE + 1, "the backdrop covers the page, it is {:?}", corner.name);
    // and the clipped pane's own corner (outside the 300 x 100 clip) is covered as well
    let far = d.hit_test(5.0, H - 5.0).expect("a hit far from the field");
    assert_eq!(far.action, BASE + 1);
}

#[test]
fn a_closed_picker_leaves_the_later_control_on_top_and_a_pane_that_is_not_the_whole_canvas_still_draws_in_place() {
    let mut p = picker(12);
    let d = page(&mut p);
    assert_eq!(d.hit_test(W - 3.0, H - 3.0).map(|h| h.action), Some(999));
    // a part of the canvas: drawn in place, inside it (no deferral)
    let mut q = picker(12);
    q.open();
    let part = Rect::new(100.0, 100.0, 300.0, 300.0);
    let d = record(W, H, false, 1.0, &mut |c, th, m, _| {
        q.draw(c, th, m, Rect::new(110.0, 110.0, 200.0, 40.0), part);
    });
    let cancel = hit_named(&d, "Cancel").0;
    assert!(cancel.x >= part.x && cancel.right() <= part.right() && cancel.y >= part.y && cancel.bottom() <= part.bottom());
}

#[test]
fn a_tap_on_an_option_in_the_deferred_panel_chooses_it_and_the_scroll_the_draw_clamped_is_kept_in_the_shared_list() {
    let mut p = picker(40);
    p.open();
    let d = page(&mut p);
    let row = hit_named(&d, "Model 03");
    assert_eq!(d.hit_test(row.0.x + 4.0, row.0.y + row.0.h / 2.0).map(|h| h.action), Some(row.1.action));
    assert_eq!(p.action(row.1.action), PickerEvent::Chosen("m03".into()));
    assert_eq!(p.value(), Some("m03"));
    // the wheel moves the shared list and the next frame draws the new window
    p.open();
    p.wheel(-5);
    let d2 = page(&mut p);
    assert!(!d2.a11y().iter().any(|n| n.name == "Model 00"), "scrolled past the first row");
}

#[test]
fn options_is_a_copy_and_changing_it_does_not_change_the_picker() {
    let mut p = picker(3);
    let mut copy = p.options();
    copy.clear();
    assert_eq!(p.options().len(), 3);
    p.set_options(copy);
    assert!(p.options().is_empty());
}
