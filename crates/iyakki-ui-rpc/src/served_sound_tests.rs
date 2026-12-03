//! Unit tests for the sound kind and status words the socket carries (the names must read back to the same kind or status).

use super::*;

#[test]
fn every_sound_kind_name_reads_back_to_the_same_name() {
    for name in ["radio", "media", "notification", "speech", "alarm"] {
        let kind = kind_of(name).expect("a known kind");
        assert_eq!(kind_name(kind), name);
    }
}

#[test]
fn an_unknown_sound_kind_is_refused_by_name() {
    assert_eq!(kind_of("loud").err(), Some("loud is not a kind of sound".to_string()));
}

#[test]
fn the_status_words_are_running_attention_and_setup() {
    assert_eq!(status_word(StatusKind::Running), "running");
    assert_eq!(status_word(StatusKind::Attention), "attention");
    assert_eq!(status_word(StatusKind::Setup), "setup");
}

#[test]
fn a_status_word_reads_back_and_an_unknown_one_is_attention() {
    assert_eq!(status_word(status_kind("running")), "running");
    assert_eq!(status_word(status_kind("setup")), "setup");
    assert_eq!(status_word(status_kind("attention")), "attention");
    assert_eq!(status_word(status_kind("nonsense")), "attention");
}
