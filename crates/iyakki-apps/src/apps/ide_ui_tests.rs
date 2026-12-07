//! Tests of the IDE's pure drawing helpers: the words and colours that say what the assistant is doing.

use super::*;
use crate::apps::ide::Activity;
use crate::fx::{AMBER, CYAN};
use crate::ui::{ERR, OK};

#[test]
fn the_assistant_activity_words_are_plain() {
    assert_eq!(activity_text(Activity::Idle), "idle");
    assert_eq!(activity_text(Activity::Running), "assistant working");
    assert_eq!(activity_text(Activity::Waiting), "waiting for your approval");
    assert_eq!(activity_text(Activity::Done), "finished while you were away");
    assert_eq!(activity_text(Activity::Error), "assistant reported an error");
}

#[test]
fn an_idle_assistant_has_no_colour_and_each_other_state_has_one() {
    assert_eq!(activity_color(Activity::Idle), None);
    assert_eq!(activity_color(Activity::Running), Some(CYAN));
    assert_eq!(activity_color(Activity::Waiting), Some(AMBER));
    assert_eq!(activity_color(Activity::Done), Some(OK));
    assert_eq!(activity_color(Activity::Error), Some(ERR));
}

#[test]
fn an_approval_wait_is_amber_not_red() {
    assert_ne!(activity_color(Activity::Waiting), Some(ERR));
}

#[test]
fn a_finished_assistant_is_green_and_its_words_say_it_finished_while_away() {
    assert_eq!(activity_color(Activity::Done), Some(OK));
    assert!(activity_text(Activity::Done).contains("away"));
}
