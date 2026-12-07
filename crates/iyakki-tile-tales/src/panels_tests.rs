use super::*;
use crate::fake_tests::FakePort;

fn tile(tag: &str) -> (FakePort, StoryApp) {
    let port = FakePort::new(tag, "");
    let app = StoryApp::with_port(&port);
    (port, app)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn a_picture_slot_is_at_most_520_wide_at_scale_one_and_three_fifths_as_tall() {
    let (w, h) = StoryApp::pic_slot(1000.0, 1.0);
    assert!(close(w, 520.0) && close(h, 312.0), "{w} {h}");
    let (w, h) = StoryApp::pic_slot(300.0, 1.0);
    assert!(close(w, 300.0) && close(h, 180.0), "{w} {h}");
}

#[test]
fn a_picture_slot_grows_with_the_interface_scale_before_it_is_capped() {
    let (w, h) = StoryApp::pic_slot(2000.0, 2.0);
    assert!(close(w, 1040.0) && close(h, 624.0), "{w} {h}");
    let (w, _) = StoryApp::pic_slot(100.0, 1.5);
    assert!(close(w, 100.0), "a narrow space is used whole");
}

#[test]
fn the_title_of_a_new_tile_is_empty() {
    let (_port, app) = tile("panels-title-empty");
    assert_eq!(app.display_title(), "");
}

#[test]
fn the_title_is_the_story_s_own_title_when_it_has_one() {
    let (_port, mut app) = tile("panels-title-story");
    app.story.title = "The Brave Little Fox".into();
    assert_eq!(app.display_title(), "The Brave Little Fox");
}
