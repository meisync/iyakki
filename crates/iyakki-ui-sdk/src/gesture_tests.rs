use super::*;
use crate::event::{Dir, Gesture, Phase, Pointer};

fn p(id: u32, x: f32, y: f32, phase: Phase, t_ms: u64) -> Pointer {
    Pointer { id, x, y, phase, t_ms }
}

fn down(r: &mut Recognizer, id: u32, x: f32, y: f32, t: u64) -> Vec<Gesture> {
    r.feed(&p(id, x, y, Phase::Down, t))
}

fn mv(r: &mut Recognizer, id: u32, x: f32, y: f32, t: u64) -> Vec<Gesture> {
    r.feed(&p(id, x, y, Phase::Move, t))
}

fn up(r: &mut Recognizer, id: u32, x: f32, y: f32, t: u64) -> Vec<Gesture> {
    r.feed(&p(id, x, y, Phase::Up, t))
}

#[test]
fn a_quick_touch_that_stays_put_is_a_tap_at_the_place_it_went_down() {
    let mut r = Recognizer::new();
    assert!(down(&mut r, 0, 5.0, 7.0, 0).is_empty());
    assert_eq!(up(&mut r, 0, 6.0, 8.0, 100), vec![Gesture::Tap { x: 5.0, y: 7.0 }]);
}

#[test]
fn a_finger_held_for_long_press_ms_is_a_long_press_once() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 3.0, 4.0, 0);
    assert!(r.tick(499).is_empty());
    assert_eq!(r.tick(500), vec![Gesture::LongPress { x: 3.0, y: 4.0 }]);
    assert!(r.tick(900).is_empty());
}

#[test]
fn lifting_after_a_long_press_gives_no_tap() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 0.0, 0.0, 0);
    assert_eq!(r.tick(600).len(), 1);
    assert!(up(&mut r, 0, 0.0, 0.0, 610).is_empty());
}

#[test]
fn a_move_of_exactly_slop_is_not_a_drag_and_one_more_unit_is() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 0.0, 0.0, 0);
    assert!(mv(&mut r, 0, 10.0, 0.0, 10).is_empty());
    assert_eq!(mv(&mut r, 0, 10.5, 0.0, 20), vec![Gesture::DragStart { x: 0.0, y: 0.0 }, Gesture::Drag { dx: 10.5, dy: 0.0 }]);
}

#[test]
fn a_fast_long_drag_ends_as_a_right_swipe() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 0.0, 0.0, 0);
    assert_eq!(mv(&mut r, 0, 30.0, 0.0, 50), vec![Gesture::DragStart { x: 0.0, y: 0.0 }, Gesture::Drag { dx: 30.0, dy: 0.0 }]);
    assert_eq!(up(&mut r, 0, 100.0, 0.0, 200), vec![Gesture::DragEnd { dx: 100.0, dy: 0.0 }, Gesture::Swipe(Dir::Right)]);
}

#[test]
fn a_short_fast_drag_is_not_a_swipe_below_swipe_min() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 0.0, 0.0, 0);
    mv(&mut r, 0, 20.0, 0.0, 10);
    // (a lift this quick also leaves a fling, F-SDK-740: only the swipe is looked at here)
    let no_fling = |v: Vec<Gesture>| v.into_iter().filter(|g| !matches!(g, Gesture::Fling { .. })).collect::<Vec<_>>();
    assert_eq!(no_fling(up(&mut r, 0, 50.0, 0.0, 20)), vec![Gesture::DragEnd { dx: 50.0, dy: 0.0 }]);
    down(&mut r, 0, 0.0, 0.0, 100);
    mv(&mut r, 0, 20.0, 0.0, 110);
    assert_eq!(no_fling(up(&mut r, 0, 20.0, 0.0, 120)), vec![Gesture::DragEnd { dx: 20.0, dy: 0.0 }]);
}

#[test]
fn a_swipe_takes_its_direction_from_the_larger_axis() {
    let cases: [(f32, f32, Dir); 4] = [(-100.0, 0.0, Dir::Left), (0.0, 100.0, Dir::Down), (0.0, -100.0, Dir::Up), (100.0, 0.0, Dir::Right)];
    for (dx, dy, want) in cases {
        let mut r = Recognizer::new();
        down(&mut r, 0, 0.0, 0.0, 0);
        mv(&mut r, 0, dx / 2.0, dy / 2.0, 10);
        let out = up(&mut r, 0, dx, dy, 100);
        assert_eq!(out.last(), Some(&Gesture::Swipe(want)), "direction for ({dx}, {dy})");
    }
}

#[test]
fn a_moving_finger_of_another_id_is_ignored() {
    let mut r = Recognizer::new();
    down(&mut r, 1, 0.0, 0.0, 0);
    assert!(mv(&mut r, 2, 200.0, 0.0, 10).is_empty());
    assert!(up(&mut r, 2, 200.0, 0.0, 20).is_empty());
    // the first finger is still down: a long press still comes out of it
    assert_eq!(r.tick(500), vec![Gesture::LongPress { x: 0.0, y: 0.0 }]);
}

#[test]
fn a_cancelled_touch_makes_no_tap_and_no_long_press() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 0.0, 0.0, 0);
    assert!(r.feed(&p(0, 0.0, 0.0, Phase::Cancel, 10)).is_empty());
    assert!(up(&mut r, 0, 0.0, 0.0, 20).is_empty());
    assert!(r.tick(1000).is_empty());
}

#[test]
fn a_second_finger_ends_a_drag_in_progress_and_starts_a_pinch() {
    let mut r = Recognizer::new();
    down(&mut r, 1, 0.0, 0.0, 0);
    mv(&mut r, 1, 20.0, 0.0, 10);
    assert_eq!(down(&mut r, 2, 50.0, 0.0, 20), vec![Gesture::DragEnd { dx: 0.0, dy: 0.0 }]);
}

#[test]
fn spreading_two_fingers_reports_the_scale_and_the_midpoint() {
    let mut r = Recognizer::new();
    down(&mut r, 1, 0.0, 0.0, 0);
    down(&mut r, 2, 100.0, 0.0, 0);
    assert_eq!(mv(&mut r, 2, 200.0, 0.0, 10), vec![Gesture::Pinch { scale: 2.0, x: 100.0, y: 0.0 }]);
}

#[test]
fn a_pinch_step_smaller_than_pinch_step_is_not_reported() {
    let mut r = Recognizer::new();
    down(&mut r, 1, 0.0, 0.0, 0);
    down(&mut r, 2, 100.0, 0.0, 0);
    assert!(mv(&mut r, 2, 100.5, 0.0, 10).is_empty());
    assert_eq!(mv(&mut r, 2, 102.0, 0.0, 20), vec![Gesture::Pinch { scale: 1.02, x: 51.0, y: 0.0 }]);
}

#[test]
fn moving_the_first_finger_of_a_pinch_moves_the_midpoint() {
    let mut r = Recognizer::new();
    down(&mut r, 1, 0.0, 0.0, 0);
    down(&mut r, 2, 100.0, 0.0, 0);
    // second finger stays at 100, first moves to 50: distance 50, scale 0.5, midpoint 75
    assert_eq!(mv(&mut r, 1, 50.0, 0.0, 10), vec![Gesture::Pinch { scale: 0.5, x: 75.0, y: 0.0 }]);
}

#[test]
fn lifting_a_pinch_finger_reports_the_last_scale_and_the_other_finger_makes_nothing() {
    let mut r = Recognizer::new();
    down(&mut r, 1, 0.0, 0.0, 0);
    down(&mut r, 2, 100.0, 0.0, 0);
    mv(&mut r, 2, 200.0, 0.0, 10);
    assert_eq!(up(&mut r, 2, 200.0, 0.0, 20), vec![Gesture::PinchEnd { scale: 2.0 }]);
    assert!(up(&mut r, 1, 0.0, 0.0, 30).is_empty());
}

#[test]
fn a_third_finger_during_a_pinch_is_ignored() {
    let mut r = Recognizer::new();
    down(&mut r, 1, 0.0, 0.0, 0);
    down(&mut r, 2, 100.0, 0.0, 0);
    assert!(down(&mut r, 3, 500.0, 0.0, 5).is_empty());
    assert!(mv(&mut r, 3, 900.0, 0.0, 10).is_empty());
    assert_eq!(mv(&mut r, 2, 200.0, 0.0, 20), vec![Gesture::Pinch { scale: 2.0, x: 100.0, y: 0.0 }]);
}

#[test]
fn a_pinch_started_with_zero_distance_uses_a_start_of_one_pixel() {
    let mut r = Recognizer::new();
    down(&mut r, 1, 0.0, 0.0, 0);
    down(&mut r, 2, 0.0, 0.0, 0);
    // start distance is max(0, 1) = 1, so moving the second finger to 5 gives scale 5
    assert_eq!(mv(&mut r, 2, 5.0, 0.0, 10), vec![Gesture::Pinch { scale: 5.0, x: 2.5, y: 0.0 }]);
}

#[test]
fn a_finger_that_moves_after_a_long_press_makes_held_drags_and_an_end_and_no_ordinary_drag_tap_or_swipe() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 10.0, 10.0, 0);
    assert_eq!(r.tick(600), vec![Gesture::LongPress { x: 10.0, y: 10.0 }]);
    // within the slop the finger is still held
    assert!(mv(&mut r, 0, 15.0, 10.0, 610).is_empty());
    assert_eq!(mv(&mut r, 0, 30.0, 40.0, 620), vec![Gesture::HeldDrag { dx: 20.0, dy: 30.0 }]);
    // once it moves it goes on reporting, even back inside the slop
    assert_eq!(mv(&mut r, 0, 12.0, 11.0, 630), vec![Gesture::HeldDrag { dx: 2.0, dy: 1.0 }]);
    // a fast, long lift is still no swipe, and it is not a tap
    assert_eq!(up(&mut r, 0, 110.0, 10.0, 640), vec![Gesture::HeldDragEnd { dx: 100.0, dy: 0.0 }]);
    // the next touch starts fresh: a plain tap
    down(&mut r, 0, 1.0, 2.0, 1000);
    assert_eq!(up(&mut r, 0, 1.0, 2.0, 1050), vec![Gesture::Tap { x: 1.0, y: 2.0 }]);
}

#[test]
fn a_move_before_the_long_press_is_an_ordinary_drag_and_a_held_finger_that_never_moves_gives_nothing_on_lifting() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 0.0, 0.0, 0);
    assert_eq!(mv(&mut r, 0, 30.0, 0.0, 100), vec![Gesture::DragStart { x: 0.0, y: 0.0 }, Gesture::Drag { dx: 30.0, dy: 0.0 }]);
    assert!(r.tick(900).is_empty(), "a dragging finger is never a long press");
    assert_eq!(up(&mut r, 0, 30.0, 0.0, 950), vec![Gesture::DragEnd { dx: 30.0, dy: 0.0 }]);
    down(&mut r, 0, 0.0, 0.0, 2000);
    assert_eq!(r.tick(2600).len(), 1);
    assert!(up(&mut r, 0, 0.0, 0.0, 2700).is_empty());
}

#[test]
fn a_second_finger_ends_a_held_drag_at_once_and_the_pinch_takes_over() {
    let mut r = Recognizer::new();
    down(&mut r, 0, 0.0, 0.0, 0);
    r.tick(600);
    mv(&mut r, 0, 0.0, 40.0, 610);
    assert_eq!(down(&mut r, 1, 100.0, 0.0, 620), vec![Gesture::HeldDragEnd { dx: 0.0, dy: 0.0 }]);
}
