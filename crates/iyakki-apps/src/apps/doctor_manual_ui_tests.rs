//! Tests of the Manual tests tab's colour choices: a row's state and a verdict each have one colour.

use super::*;
use crate::fx::{AMBER, CYAN};
use crate::ui::{DIM, ERR, MUTED, OK};
use iyakki_shared::manualtest::{State, Verdict};

#[test]
fn a_row_not_started_is_dim_and_one_in_progress_is_cyan() {
    assert_eq!(state_color(State::NotStarted), DIM);
    assert_eq!(state_color(State::InProgress), CYAN);
}

#[test]
fn a_passed_row_is_green_and_a_failed_row_is_red() {
    assert_eq!(state_color(State::Pass), OK);
    assert_eq!(state_color(State::Fail), ERR);
}

#[test]
fn a_row_that_cannot_be_tested_is_amber() {
    assert_eq!(state_color(State::CannotTest), AMBER);
}

#[test]
fn verdict_colours_match_the_row_colours_for_pass_fail_and_cannot_test() {
    assert_eq!(verdict_color(Verdict::Pass), state_color(State::Pass));
    assert_eq!(verdict_color(Verdict::Fail), state_color(State::Fail));
    assert_eq!(verdict_color(Verdict::CannotTest), state_color(State::CannotTest));
}

#[test]
fn a_skipped_verdict_is_muted_so_it_does_not_look_like_a_failure() {
    assert_eq!(verdict_color(Verdict::Skip), MUTED);
    assert_ne!(verdict_color(Verdict::Skip), ERR);
}
