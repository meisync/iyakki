use super::*;
use iyakki_shared::aiprofile::Vis;
use crate::facets_b3::ComputerPage;
use iyakki_shared::agent::Tools;
use iyakki_shared::soundhold::HoldRegistry;
use iyakki_shared::voiceassist::{Speaker, Stt};
use iyakki_shared::wakelisten::Mic;

#[test]
fn the_b1_unavailable_text_is_the_shared_sentence() {
    assert_eq!(B1_UNAVAILABLE, "unavailable: this core does not serve this call");
}

#[test]
fn no_holds_finds_nobody_and_remembers_nothing() {
    let h = NoHolds;
    h.forget("k");
    assert!(h.holds("k").is_none());
    assert!(h.find("pat", None, &|_| false).is_none());
    assert!(h.conflict_for_new_player("pat", false).is_none());
}

#[test]
fn no_microphone_is_never_open_never_hears_and_drains_nothing() {
    let mut m = NoMic;
    assert_eq!(m.open().err(), Some(B1_UNAVAILABLE.to_string()));
    assert!(!m.is_open());
    assert!(m.drain().is_empty());
    assert!(!m.alive());
    m.close();
}

#[test]
fn no_speaker_refuses_to_say_and_is_never_busy() {
    let mut s = NoSpeaker;
    assert_eq!(s.say("hi").err(), Some(B1_UNAVAILABLE.to_string()));
    assert!(!s.busy());
    assert_eq!(s.level(), 0.0);
    s.stop();
    s.louder();
    s.quieter();
}

#[test]
fn no_speech_recogniser_hears_nothing() {
    let mut stt = NoStt;
    assert_eq!(stt.hear(&[0, 1, 2]).err(), Some(B1_UNAVAILABLE.to_string()));
}

#[test]
fn no_tools_offers_nothing_and_names_the_unknown_call() {
    let t = NoTools;
    assert!(t.defs().is_empty());
    assert_eq!(t.call("open_file", &serde_json::json!({})).err(), Some("unknown tool open_file".to_string()));
    assert_eq!(t.describe("open_file", &serde_json::json!({})), "open_file");
}

#[test]
fn the_fake_machine_shows_every_tool_when_nothing_is_listed() {
    let m = FakeAiMachine::default();
    assert_eq!(m.visibility("anything", false), Vis::Show);
    assert_eq!(m.visibility("anything", true), Vis::Show);
    assert!(m.hidden_items().is_empty());
}

#[test]
fn the_fake_machine_hides_a_listed_tool_and_shows_it_as_not_recommended_when_asked_to_show_all() {
    let m = FakeAiMachine {
        vis: vec![("gpu-model".to_string(), Vis::Hidden("no GPU here".to_string()))],
        ..Default::default()
    };
    assert_eq!(m.visibility("gpu-model", false), Vis::Hidden("no GPU here".to_string()));
    assert_eq!(m.visibility("gpu-model", true), Vis::NotRecommended("no GPU here".to_string()));
    assert_eq!(m.hidden_items(), vec![("gpu-model".to_string(), "no GPU here".to_string())]);
}

#[test]
fn the_fake_machine_returns_its_canned_summary_fit_and_flags() {
    let m = FakeAiMachine { summary: "8 GB".into(), capable: true, unknown: false, fits: "fits".into(), vis: vec![] };
    assert_eq!(m.summary(), "8 GB");
    assert_eq!(m.fits_line(), "fits");
    assert!(m.capable());
    assert!(!m.unknown());
}

#[test]
fn the_computer_page_lists_the_other_computers_only() {
    let page = ComputerPage {
        me_id: "a".into(),
        me_label: "A".into(),
        all: vec![("a".into(), "A".into(), 1), ("b".into(), "B".into(), 2)],
        ..Default::default()
    };
    assert_eq!(page.others(), vec![("b".to_string(), "B".to_string())]);
}

#[test]
fn an_empty_computer_page_serialises_its_unset_profile_as_null() {
    let json = serde_json::to_string(&ComputerPage::default()).unwrap();
    assert!(json.contains("\"me_seen\":null"));
    assert!(json.contains("\"all\":[]"));
}

#[test]
fn a_matrix_account_round_trips_through_json() {
    let a = MatrixAccount {
        id: "m1".into(),
        label: "Work".into(),
        user_id: "@pat:192.0.2.1".into(),
        homeserver: "https://192.0.2.1".into(),
    };
    let json = serde_json::to_string(&a).unwrap();
    let back: MatrixAccount = serde_json::from_str(&json).unwrap();
    assert_eq!(back, a);
}

#[test]
fn a_matrix_room_defaults_to_no_mirror() {
    let r = MatrixRoom::default();
    assert_eq!(r.name, "");
    assert!(!r.mirror);
}

#[test]
fn a_matrix_token_sign_in_serialises_as_a_tagged_token() {
    let json = serde_json::to_string(&MatrixAuth::Token("t0k".into())).unwrap();
    assert_eq!(json, "{\"Token\":\"t0k\"}");
}

#[test]
fn a_matrix_password_sign_in_serialises_its_user_and_password_fields() {
    let json = serde_json::to_string(&MatrixAuth::Password { user: "pat".into(), password: "pw".into() }).unwrap();
    assert_eq!(json, "{\"Password\":{\"user\":\"pat\",\"password\":\"pw\"}}");
}
