// Tests of `PolyShape` (F-SDK-9301): drawing a zone or a mask as a free polygon, point by point. Written before the widget (red first).
use crate::event::{Phase, Pointer};
use crate::geom::Rect;
use crate::polyshape::*;

fn p(x: f32, y: f32, phase: Phase) -> Pointer {
    Pointer { id: 0, x, y, phase, t_ms: 0 }
}
/// A tap is a press and a lift in the same place.
fn tap(d: &mut PolyShape, x: f32, y: f32) -> PolyEvent {
    d.feed(&p(x, y, Phase::Down), pic());
    d.feed(&p(x, y, Phase::Up), pic())
}
/// The picture: 200 wide, 100 high, at (10, 20).
fn pic() -> Rect {
    Rect::new(10.0, 20.0, 200.0, 100.0)
}

#[test]
fn each_tap_adds_a_point_in_picture_shares_and_a_tap_outside_adds_none() {
    let mut d = PolyShape::new();
    assert_eq!(tap(&mut d, 10.0, 20.0), PolyEvent::Added);
    assert_eq!(tap(&mut d, 110.0, 70.0), PolyEvent::Added);
    assert_eq!(d.points(), &[(0.0, 0.0), (0.5, 0.5)]);
    assert_eq!(d.feed(&p(5.0, 5.0, Phase::Down), pic()), PolyEvent::None, "outside the picture");
    assert_eq!(d.points().len(), 2);
}

#[test]
fn a_tap_on_the_first_point_closes_a_shape_of_three_or_more_and_gives_its_corners() {
    let mut d = PolyShape::new();
    tap(&mut d, 10.0, 20.0);
    tap(&mut d, 210.0, 20.0);
    tap(&mut d, 110.0, 120.0);
    let done = tap(&mut d, 11.0, 21.0); // close to the first point
    assert_eq!(done, PolyEvent::Closed(vec![(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)]));
    assert!(d.points().is_empty(), "the widget starts again");
}

#[test]
fn a_tap_on_the_first_point_of_fewer_than_three_does_not_close() {
    let mut d = PolyShape::new();
    tap(&mut d, 10.0, 20.0);
    tap(&mut d, 210.0, 20.0);
    assert_eq!(tap(&mut d, 10.0, 20.0), PolyEvent::TooFew);
    assert_eq!(d.points().len(), 2, "the points are kept");
}

#[test]
fn a_corner_is_dragged_to_a_new_place_and_the_pointer_is_held_inside_the_picture() {
    let mut d = PolyShape::new();
    tap(&mut d, 10.0, 20.0);
    tap(&mut d, 210.0, 20.0);
    tap(&mut d, 110.0, 120.0);
    assert_eq!(d.feed(&p(110.0, 120.0, Phase::Down), pic()), PolyEvent::Picked(2));
    assert_eq!(d.feed(&p(60.0, 70.0, Phase::Move), pic()), PolyEvent::Moved(2));
    assert_eq!(d.feed(&p(900.0, 70.0, Phase::Up), pic()), PolyEvent::Moved(2));
    assert_eq!(d.points().len(), 3, "a move adds no point");
    assert_eq!(d.points()[2], (1.0, 0.5));
}

#[test]
fn undo_takes_the_last_point_back_and_cancel_throws_all_away() {
    let mut d = PolyShape::new();
    tap(&mut d, 10.0, 20.0);
    tap(&mut d, 60.0, 70.0);
    d.undo();
    assert_eq!(d.points().len(), 1);
    d.cancel();
    assert!(d.points().is_empty() && !d.is_drawing());
}

#[test]
fn a_system_cancel_while_dragging_a_corner_puts_the_corner_back() {
    let mut d = PolyShape::new();
    tap(&mut d, 10.0, 20.0);
    tap(&mut d, 210.0, 20.0);
    d.feed(&p(210.0, 20.0, Phase::Down), pic());
    d.feed(&p(100.0, 60.0, Phase::Move), pic());
    assert_eq!(d.feed(&p(100.0, 60.0, Phase::Cancel), pic()), PolyEvent::None);
    assert_eq!(d.points()[1], (1.0, 0.0));
}

// F-SDK-9301, the part that edits a saved shape: `PolyShape::editing` holds a closed polygon whose corners can be carried but never added to or closed.
#[test]
fn an_editing_polygon_moves_a_corner_and_never_adds_a_point_or_closes() {
    let mut d = PolyShape::editing(vec![(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)]);
    assert!(d.is_editing() && d.is_drawing());
    // a tap on empty picture adds nothing
    assert_eq!(tap(&mut d, 110.0, 70.0), PolyEvent::None);
    assert_eq!(d.points().len(), 3);
    // a tap on the first corner does not close it
    assert_eq!(tap(&mut d, 10.0, 20.0), PolyEvent::Picked(0));
    assert_eq!(d.points().len(), 3);
    // dragging the second corner (at 210, 20) to the middle moves it and the lift says so
    assert_eq!(d.feed(&p(210.0, 20.0, Phase::Down), pic()), PolyEvent::Picked(1));
    assert_eq!(d.feed(&p(110.0, 70.0, Phase::Move), pic()), PolyEvent::Moved(1));
    assert_eq!(d.feed(&p(110.0, 70.0, Phase::Up), pic()), PolyEvent::Moved(1));
    assert_eq!(d.points(), &[(0.0, 0.0), (0.5, 0.5), (0.5, 1.0)]);
}

#[test]
fn an_editing_polygon_keeps_its_corner_inside_the_picture_and_a_cancel_puts_it_back() {
    let mut d = PolyShape::editing(vec![(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)]);
    d.feed(&p(210.0, 20.0, Phase::Down), pic());
    d.feed(&p(900.0, -50.0, Phase::Move), pic());
    assert_eq!(d.points()[1], (1.0, 0.0), "held inside");
    d.feed(&p(110.0, 70.0, Phase::Move), pic());
    d.feed(&p(0.0, 0.0, Phase::Cancel), pic());
    assert_eq!(d.points()[1], (1.0, 0.0), "a cancel puts the corner back");
}
