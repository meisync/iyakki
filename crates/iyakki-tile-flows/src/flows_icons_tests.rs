//! Tests of the node-kind icon table and the run-state words and colours. Nothing is drawn: the icons are checked by their table only.

use super::*;
use iyakki_flow::kinds::Registry;
use iyakki_uikit::fx::AMBER;
use iyakki_uikit::gfx::rgb;
use iyakki_uikit::ui::{ERR, MUTED, OK};

#[test]
fn has_icon_is_true_only_for_a_listed_kind() {
    assert!(has_icon("http"));
    assert!(has_icon("br_compare"));
    assert!(!has_icon("no_such_kind"));
    assert!(!has_icon(""));
}

#[test]
fn every_kind_the_registry_knows_has_an_icon() {
    let missing: Vec<String> = Registry::builtin().ids().into_iter().filter(|id| !has_icon(id)).collect();
    assert!(missing.is_empty(), "kinds without an icon: {missing:?}");
}

#[test]
fn each_run_state_has_the_words_its_badge_says_when_hovered() {
    assert_eq!(state_words(NodeState::Succeeded), "Done");
    assert_eq!(state_words(NodeState::Failed), "Failed");
    assert_eq!(state_words(NodeState::Running), "Running now");
    assert_eq!(state_words(NodeState::Retrying), "Waiting to try again");
    assert_eq!(state_words(NodeState::Waiting), "Waiting for you");
    assert_eq!(state_words(NodeState::Interrupted), "Interrupted by a restart");
    assert_eq!(state_words(NodeState::Pending), "Not started yet");
    assert_eq!(state_words(NodeState::Skipped), "Skipped");
    assert_eq!(state_words(NodeState::Cancelled), "Stopped");
}

#[test]
fn a_badge_colour_follows_its_state() {
    assert_eq!(state_badge_color(NodeState::Succeeded), OK);
    assert_eq!(state_badge_color(NodeState::Failed), ERR);
    assert_eq!(state_badge_color(NodeState::Running), rgb(90, 170, 255));
    assert_eq!(state_badge_color(NodeState::Retrying), AMBER);
    assert_eq!(state_badge_color(NodeState::Pending), MUTED);
    assert_eq!(state_badge_color(NodeState::Skipped), MUTED);
    assert_eq!(state_badge_color(NodeState::Cancelled), MUTED);
}
