use super::*;
use crate::fake_tests::FakePort;

fn tile(tag: &str) -> (FakePort, StoryApp) {
    let port = FakePort::new(tag, "");
    let app = StoryApp::with_port(&port);
    (port, app)
}

fn snap(status: st::Status, chunk: usize, chunks: usize) -> st::Snapshot {
    st::Snapshot { status, chunk, unit: 0, range: (0, 0), chunks, fraction: 0.0, ready: 0, word: None, word_exact: false, timing: Default::default() }
}

#[test]
fn a_failure_is_shown_in_the_error_colour_with_its_own_words() {
    let (_port, app) = tile("view-status-fail");
    let (text, colour) = app.status_line(&snap(st::Status::Failed("the voice stopped".into()), 0, 1));
    assert_eq!(text, "the voice stopped");
    assert_eq!(colour, ERR);
}

#[test]
fn a_finished_story_says_so_in_the_ok_colour() {
    let (_port, app) = tile("view-status-done");
    let (text, colour) = app.status_line(&snap(st::Status::Done, 2, 3));
    assert_eq!(text, "Finished. Press play to listen again.");
    assert_eq!(colour, OK);
}

#[test]
fn a_paused_story_counts_its_parts_from_one() {
    let (_port, app) = tile("view-status-paused");
    let (text, colour) = app.status_line(&snap(st::Status::Paused, 1, 3));
    assert_eq!(text, "Paused at part 2 of 3");
    assert_eq!(colour, MUTED);
}

#[test]
fn a_playing_story_says_which_part_is_being_read() {
    let (_port, app) = tile("view-status-playing");
    let (text, colour) = app.status_line(&snap(st::Status::Playing, 2, 4));
    assert_eq!(text, "Reading part 3 of 4");
    assert_eq!(colour, CYAN);
}

#[test]
fn with_no_voice_the_status_says_reading_aloud_is_off() {
    let (_port, app) = tile("view-status-no-voice");
    let (text, _) = app.status_line(&snap(st::Status::Idle, 0, 0));
    assert_eq!(text, "Text only: reading aloud is off. Use Turn on reading aloud under the player.");
}

#[test]
fn a_story_being_fetched_without_a_live_voice_is_also_text_only() {
    let (_port, app) = tile("view-status-buffering");
    let (text, _) = app.status_line(&snap(st::Status::Buffering, 0, 2));
    assert_eq!(text, "Text only: reading aloud is off. Use Turn on reading aloud under the player.");
}
