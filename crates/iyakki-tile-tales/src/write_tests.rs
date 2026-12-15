use super::*;
use crate::fake_tests::FakePort;
use iyakki_chat_model::{Message, Role};

fn tile(tag: &str) -> (FakePort, StoryApp) {
    let port = FakePort::new(tag, "");
    let app = StoryApp::with_port(&port);
    (port, app)
}

#[test]
fn each_step_gets_the_next_id_and_the_prompt_as_its_argument() {
    let (_port, mut app) = tile("write-step");
    let before = app.step_seq;
    let c1 = app.step("Write", "a fox by the river");
    let c2 = app.step("Draw", "a red fox");
    assert_eq!(c1.id, format!("tales-{}", before + 1));
    assert_eq!(c2.id, format!("tales-{}", before + 2));
    assert_eq!(c1.name, "Write");
    assert_eq!(c1.args, serde_json::json!({ "prompt": "a fox by the river" }));
    assert_eq!(app.step_seq, before + 2);
}

#[test]
fn a_step_is_written_to_the_conversation_as_the_assistant_asking_for_it() {
    let (_port, mut app) = tile("write-step-convo");
    let n = app.convo.len();
    app.step("Write", "x");
    assert_eq!(app.convo.len(), n + 1);
    assert_eq!(app.convo.last().unwrap().role, Role::Assistant);
}

#[test]
fn a_finished_step_is_recorded_as_ok_with_its_text() {
    let (_port, mut app) = tile("write-done-ok");
    let c = app.step("Write", "x");
    app.step_done(&c, true, "the story is written");
    assert_eq!(app.tool_ok.get(&c.id), Some(&true));
    assert_eq!(app.convo.last().unwrap().content, "the story is written");
}

#[test]
fn a_failed_step_is_told_to_the_model_with_the_word_failed_in_front() {
    let (_port, mut app) = tile("write-done-fail");
    let c = app.step("Write", "x");
    app.step_done(&c, false, "no model is set");
    assert_eq!(app.tool_ok.get(&c.id), Some(&false));
    assert_eq!(app.convo.last().unwrap().content, "Failed: no model is set");
}

#[test]
fn the_person_s_own_requests_are_listed_oldest_first_and_nothing_else() {
    let (_port, mut app) = tile("write-requests");
    let before = app.user_requests().len();
    app.convo.push(Message::user("a fox"));
    app.step("Write", "the model's own step");
    app.convo.push(Message::user("make it shorter"));
    assert_eq!(app.user_requests()[before..], ["a fox".to_string(), "make it shorter".to_string()]);
}

#[test]
fn a_picture_result_for_a_picture_that_is_not_drawing_changes_nothing() {
    let (_port, mut app) = tile("write-pic-none");
    let n = app.convo.len();
    app.pic_result(3, true, "drawn");
    assert_eq!(app.convo.len(), n, "there is no picture 3 to answer for");
}

#[test]
fn without_a_hint_the_picture_style_is_the_automatic_one_for_the_audience_and_kind() {
    let (_port, app) = tile("write-style");
    assert_eq!(app.style_for("a fox in the snow", Audience::Kids, Genre::Bedtime), st::auto_style(Audience::Kids, Genre::Bedtime));
}
