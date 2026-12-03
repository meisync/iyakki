use super::*;
use crate::fake_tests::FakePort;
use iyakki_story_kit::storyillus::{MAX_STORY_BYTES, MAX_TOTAL_BYTES};

fn tile(tag: &str) -> (FakePort, StoryApp) {
    let port = FakePort::new(tag, "");
    let app = StoryApp::with_port(&port);
    (port, app)
}

#[test]
fn seconds_are_written_as_seconds_up_to_two_minutes_and_then_as_minutes() {
    assert_eq!(StoryApp::secs_text(Duration::from_secs(0)), "0 s");
    assert_eq!(StoryApp::secs_text(Duration::from_secs(59)), "59 s");
    assert_eq!(StoryApp::secs_text(Duration::from_secs(119)), "119 s");
    assert_eq!(StoryApp::secs_text(Duration::from_secs(120)), "2 min 0 s");
    assert_eq!(StoryApp::secs_text(Duration::from_secs(135)), "2 min 15 s");
    assert_eq!(StoryApp::secs_text(Duration::from_secs(3600)), "60 min 0 s");
}

#[test]
fn a_test_timing_replaces_the_picture_time_limits_exactly() {
    let (_port, mut app) = tile("pictures-timing-set");
    app.test_timing = Some((Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(3)));
    assert_eq!(app.timing(), (Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(3)));
}

#[test]
fn without_a_test_timing_the_wait_checks_are_every_five_seconds_and_the_limit_is_thirty() {
    let (_port, app) = tile("pictures-timing-default");
    let (_, every, limit) = app.timing();
    assert_eq!(every, Duration::from_secs(5));
    assert_eq!(limit, Duration::from_secs(30));
}

#[test]
fn a_picture_that_fits_the_story_limit_is_kept_and_one_that_passes_it_is_refused() {
    let (_port, app) = tile("pictures-cap-fit");
    assert!(app.cap_error_alt(1024).is_ok());
    assert!(app.cap_error_alt(MAX_STORY_BYTES).is_ok(), "exactly the limit is allowed");
    let err = app.cap_error_alt(MAX_STORY_BYTES + 1).unwrap_err();
    assert!(err.contains("limit of 24 MB"), "{err}");
}

#[test]
fn the_all_stories_limit_is_512_mb() {
    assert_eq!(MAX_TOTAL_BYTES, 512 << 20);
}

#[test]
fn a_story_with_no_pictures_holds_no_picture_bytes() {
    let (_port, app) = tile("pictures-bytes-none");
    assert_eq!(app.story_pic_bytes(None), 0);
    assert_eq!(app.story_pic_bytes(Some(0)), 0);
}
