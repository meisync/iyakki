//! Things that stand in a scene: each is drawn with the parts it should have, and its own colour when one is given.

use super::super::art::{Art, Time};
use iyakki_story_model::PictureStyle;

fn comic() -> Art {
    Art::new(PictureStyle::Comic, Time::Day, 1)
}

fn count(s: &str, needle: &str) -> usize {
    s.matches(needle).count()
}

#[test]
fn a_fence_is_two_rails_and_seven_posts_on_a_shadow() {
    let mut a = comic();
    a.fence();
    assert_eq!(count(&a.out, "<rect "), 2);
    assert_eq!(count(&a.out, "<path "), 7);
    assert_eq!(count(&a.out, "<ellipse "), 2);
    assert!(a.out.contains("fill=\"#c49664\""));
}

#[test]
fn a_flock_of_birds_is_three_wing_strokes() {
    let mut a = comic();
    a.birds(None);
    assert_eq!(count(&a.out, "<path "), 3);
    assert!(a.out.contains("stroke=\"#38364a\""));
}

#[test]
fn a_lake_is_an_ellipse_at_its_size_with_three_ripples() {
    let mut a = comic();
    a.lake(60.0, 17.0, None);
    assert!(a.out.contains("<ellipse cx=\"0\" cy=\"0\" rx=\"60\" ry=\"17\""));
    assert_eq!(count(&a.out, "<path "), 3);
}
