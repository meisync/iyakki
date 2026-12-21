//! Row F-LAB-07, written before the code (TDD-RULE): the split view at three sizes. Wide and medium put the controls in 30% on the left and the result in 70% on
//! the right; narrow stacks them, controls first.

use crate::geom::Rect;
use crate::splitview::{fit_picture, split_view, CONTROLS_SHARE, STACK_BELOW};

const GAP: f32 = 16.0;
const SIZES: [(&str, f32, f32); 3] = [("wide 1280x720", 1280.0, 720.0), ("medium 800x480", 800.0, 480.0), ("narrow 360x740", 360.0, 740.0)];
const EDGE: f32 = 0.5;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < EDGE
}

#[test]
fn wide_and_medium_give_the_controls_thirty_percent_and_the_picture_seventy() {
    for (name, w, h) in &SIZES[..2] {
        let l = split_view(Rect::new(0.0, 0.0, *w, *h), GAP, 100.0);
        assert!(!l.stacked, "{name}");
        let room = w - GAP;
        assert!(near(l.controls.w, room * CONTROLS_SHARE), "{name}: controls {:?}", l.controls);
        assert!(near(l.media.w, room * (1.0 - CONTROLS_SHARE)), "{name}: media {:?}", l.media);
        assert!(l.media.w > 2.0 * l.controls.w, "{name}: the picture area is the bigger one");
        assert!(near(l.controls.x, 0.0) && near(l.media.x, l.controls.right() + GAP) && near(l.media.right(), *w), "{name}: left to right, nothing lost");
        assert!(near(l.controls.h, *h) && near(l.media.h, *h) && near(l.controls.y, l.media.y), "{name}: both as tall as the area");
    }
}

#[test]
fn narrow_stacks_the_two_with_the_controls_on_top() {
    let (name, w, h) = SIZES[2];
    let l = split_view(Rect::new(0.0, 0.0, w, h), GAP, 300.0);
    assert!(l.stacked, "{name}");
    assert!(near(l.controls.w, w) && near(l.media.w, w), "{name}: each as wide as the window");
    assert!(l.controls.y < l.media.y, "{name}: controls above the picture");
    assert!(near(l.controls.h, 300.0) && near(l.media.y, l.controls.bottom() + GAP), "{name}: the picture follows the controls");
    assert!(l.media.bottom() <= h + EDGE, "{name}: inside the area");
}

#[test]
fn the_switch_to_stacked_is_at_about_seven_hundred_logical_pixels() {
    assert!(!split_view(Rect::new(0.0, 0.0, STACK_BELOW, 480.0), GAP, 100.0).stacked);
    assert!(split_view(Rect::new(0.0, 0.0, STACK_BELOW - 1.0, 480.0), GAP, 100.0).stacked);
}

#[test]
fn the_area_keeps_its_own_origin() {
    let l = split_view(Rect::new(20.0, 30.0, 1000.0, 500.0), GAP, 100.0);
    assert!(near(l.controls.x, 20.0) && near(l.controls.y, 30.0) && near(l.media.right(), 1020.0));
}

#[test]
fn a_picture_keeps_its_proportions_inside_the_seventy_percent() {
    for (name, w, h) in &SIZES[..2] {
        let l = split_view(Rect::new(0.0, 0.0, *w, *h), GAP, 100.0);
        for (pw, ph) in [(1024u32, 1024u32), (1920, 1080), (512, 1024)] {
            let r = fit_picture(l.media, pw, ph);
            assert!(r.x >= l.media.x - EDGE && r.right() <= l.media.right() + EDGE && r.y >= l.media.y - EDGE && r.bottom() <= l.media.bottom() + EDGE, "{name} {pw}x{ph}: {r:?} outside {:?}", l.media);
            assert!(near(r.w / r.h, pw as f32 / ph as f32), "{name} {pw}x{ph}: stretched {r:?}");
            assert!(near(r.w, l.media.w) || near(r.h, l.media.h), "{name} {pw}x{ph}: not as big as the area allows");
        }
    }
}
