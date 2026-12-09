use super::trusted::*;

#[test]
fn the_warning_card_names_the_rules() {
    let t = FULL_TRUST_WARNING.to_lowercase();
    for w in ["dedicated", "sensitive", "personal", "audit", "switch it off", "sign out", "valuable"] {
        assert!(t.contains(w), "{w}");
    }
    assert_eq!((FULL_TRUST_ON, FULL_TRUST_OFF), ("Turn on full trust", "Keep it off"));
    assert!(FULL_TRUST_LINE.contains("dedicated machine only") && FULL_TRUST_LINE.contains("sensitive") && FULL_TRUST_LINE.contains("personal"));
}

#[test]
fn full_trust_is_not_on_until_a_person_presses_turn_on() {
    let mut w = TrustWarning::default();
    assert_eq!(w.request(TrustLevel::Everything, "laptop"), Some(FULL_TRUST_WARNING));
    assert!(w.is_pending(), "asking does not switch anything on");
    assert_eq!(w.answer(true, false), Some("laptop".to_string()));
    assert!(!w.is_pending() && w.answer(true, false).is_none(), "one answer, then nothing is left to answer");
}

#[test]
fn keep_it_off_and_a_dismissal_leave_it_off() {
    let mut w = TrustWarning::default();
    w.request(TrustLevel::Everything, "laptop");
    assert_eq!(w.answer(false, false), None);
    assert!(!w.is_pending());
}

#[test]
fn a_paired_computer_cannot_answer_the_warning() {
    let mut w = TrustWarning::default();
    w.request(TrustLevel::Everything, "laptop");
    assert_eq!(w.answer(true, true), None, "a press sent from a paired computer never turns it on");
}

#[test]
fn the_app_level_and_patches_show_no_warning_card() {
    let mut w = TrustWarning::default();
    assert_eq!(w.request(TrustLevel::App, "laptop"), None);
    assert_eq!(w.request(TrustLevel::Patches, "laptop"), None);
    assert!(!w.is_pending());
    assert!(APP_TRUST_LINE.contains("manage the apps it installs"));
}

#[test]
fn the_levels_cover_what_they_should() {
    assert!(TrustLevel::Everything.covers("card") && !TrustLevel::App.covers("card") && !TrustLevel::App.covers("shell") && !TrustLevel::App.covers("power"));
    assert!(TrustLevel::App.covers("app") && TrustLevel::App.covers("patch") && !TrustLevel::Patches.covers("app"));
    use iyakki_core_api::devtrust::DevLevel;
    assert_eq!((TrustLevel::Everything.dev_level(), TrustLevel::App.dev_level(), TrustLevel::Patches.dev_level()), (DevLevel::Os, DevLevel::App, DevLevel::Default));
}
