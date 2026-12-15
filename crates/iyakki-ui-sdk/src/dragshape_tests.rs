// Tests of `DragShape` (F-SDK-7906): drawing a rectangle on a picture by dragging. Written before the widget (red first).
use crate::dragshape::*;
use crate::event::{Phase, Pointer};
use crate::geom::Rect;

fn p(x: f32, y: f32, phase: Phase) -> Pointer {
    Pointer { id: 0, x, y, phase, t_ms: 0 }
}

/// The picture: 200 wide, 100 high, at (10, 20).
fn pic() -> Rect {
    Rect::new(10.0, 20.0, 200.0, 100.0)
}

#[test]
fn a_drag_from_a_corner_of_the_picture_to_the_middle_gives_the_quarter_of_it_in_picture_shares() {
    let mut d = DragShape::new();
    assert_eq!(d.feed(&p(10.0, 20.0, Phase::Down), pic()), DragEvent::Started);
    assert!(d.is_drawing());
    assert_eq!(d.feed(&p(110.0, 70.0, Phase::Move), pic()), DragEvent::Moved);
    assert_eq!(d.feed(&p(110.0, 70.0, Phase::Up), pic()), DragEvent::Done(Shape { x0: 0.0, y0: 0.0, x1: 0.5, y1: 0.5 }));
    assert!(!d.is_drawing());
}

#[test]
fn a_drag_backwards_gives_the_same_rectangle_with_its_corners_in_order() {
    let mut d = DragShape::new();
    d.feed(&p(110.0, 70.0, Phase::Down), pic());
    assert_eq!(d.feed(&p(10.0, 20.0, Phase::Up), pic()), DragEvent::Done(Shape { x0: 0.0, y0: 0.0, x1: 0.5, y1: 0.5 }));
}

#[test]
fn a_drag_that_leaves_the_picture_is_held_at_its_edge() {
    let mut d = DragShape::new();
    d.feed(&p(60.0, 45.0, Phase::Down), pic());
    let done = d.feed(&p(900.0, -50.0, Phase::Up), pic());
    assert_eq!(done, DragEvent::Done(Shape { x0: 0.25, y0: 0.0, x1: 1.0, y1: 0.25 }));
}

#[test]
fn a_press_outside_the_picture_a_second_button_or_a_tiny_drag_draws_nothing() {
    let mut d = DragShape::new();
    assert_eq!(d.feed(&p(5.0, 5.0, Phase::Down), pic()), DragEvent::None, "outside");
    assert!(!d.is_drawing());
    let right = Pointer { id: crate::event::SECONDARY, ..p(50.0, 50.0, Phase::Down) };
    assert_eq!(d.feed(&right, pic()), DragEvent::None, "right button");
    d.feed(&p(50.0, 50.0, Phase::Down), pic());
    assert_eq!(d.feed(&p(51.0, 51.0, Phase::Up), pic()), DragEvent::TooSmall, "a tap is not a shape");
    assert!(!d.is_drawing());
}

#[test]
fn a_cancelled_touch_or_cancel_call_throws_the_drawing_away() {
    let mut d = DragShape::new();
    d.feed(&p(50.0, 50.0, Phase::Down), pic());
    assert_eq!(d.feed(&p(80.0, 80.0, Phase::Cancel), pic()), DragEvent::Cancelled);
    assert!(!d.is_drawing());
    d.feed(&p(50.0, 50.0, Phase::Down), pic());
    d.cancel();
    assert_eq!(d.preview(pic()), None);
}

#[test]
fn the_rubber_band_follows_the_pointer_and_is_gone_after_the_lift() {
    let mut d = DragShape::new();
    assert_eq!(d.preview(pic()), None);
    d.feed(&p(30.0, 40.0, Phase::Down), pic());
    d.feed(&p(130.0, 90.0, Phase::Move), pic());
    assert_eq!(d.preview(pic()), Some(Rect::new(30.0, 40.0, 100.0, 50.0)));
    d.feed(&p(130.0, 90.0, Phase::Up), pic());
    assert_eq!(d.preview(pic()), None);
}

#[test]
fn a_shape_gives_its_four_corners_clockwise_from_the_top_left_for_the_cameras_zone_list() {
    let s = Shape { x0: 0.25, y0: 0.5, x1: 0.75, y1: 1.0 };
    assert_eq!(s.corners(), [(0.25, 0.5), (0.75, 0.5), (0.75, 1.0), (0.25, 1.0)]);
}

#[test]
fn the_band_is_drawn_over_the_picture_and_the_picture_is_one_named_pointer_region() {
    use crate::list::{ListCanvas, Op};
    let th = crate::look::Look::default().theme;
    let mut d = DragShape::new();
    d.feed(&p(30.0, 40.0, Phase::Down), pic());
    d.feed(&p(130.0, 90.0, Phase::Move), pic());
    let mut c = ListCanvas::with_measure(300.0, 200.0, Box::new(|s, t, _| t.chars().count() as f32 * s));
    d.draw(&mut c, &th, pic(), "Draw on the picture");
    let l = c.finish();
    assert!(l.ops.iter().any(|o| matches!(o, Op::Outline(r, _, _, _) if *r == Rect::new(30.0, 40.0, 100.0, 50.0))), "the band");
    assert!(l.ops.iter().any(|o| matches!(o, Op::Hit(r, h) if *r == pic() && h.name == "Draw on the picture" && h.role == crate::canvas::Role::Image)), "the picture takes the pointer");
}
