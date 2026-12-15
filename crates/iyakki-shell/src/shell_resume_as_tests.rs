//! F-SDK-9100 (lane X2): a screen, connector or web session that knows whose it is asks the core to put THAT person back (`Shell::resume_as`): only a person the
//! restart handed over, never a signed-in session, never when the core does not allow it; nobody is signed in by a refusal. How to remove: delete this file, its `mod`
//! line in `shell_resume_tests.rs` and `Shell::resume_as`.

use super::*;

#[test]
fn a_session_that_names_a_person_the_restart_handed_over_is_put_back_for_that_person_only_and_it_is_audited() {
    let (mut sh, core) = rig("resume-as", true, true);
    login(&mut sh, "alice", "alicepass1");
    core.resume_fake().hand_over_for_test(&["alice", "oscar"]);
    // a second session (a connector or a web session) for oscar: not the person the ticket first named
    let mut other = Shell::new(sh.env.share());
    other.set_core_for_test(core.clone());
    other.set_remote(true); // a connector or web session, as `websessions.rs` makes it: it never writes the machine screen's ticket
    assert_eq!(other.screen_name(), "login");
    other.resume_as("oscar").expect("oscar was handed over");
    assert_eq!(other.session.as_ref().map(|s| s.user.as_str()), Some("oscar"));
    // the ticket BY ACCOUNT moves nothing: alice's screen keeps her ticket, and oscar came back to the home screen only (no apps of alice's ticket)
    assert_eq!(iyakki_core_api::SessionResume::who(core.resume_fake()).as_deref(), Some("alice"), "the one ticket stayed with the first person");
    assert!(matches!(other.screen, Screen::Launcher), "{}", other.screen_name());
    assert!(other.env.audit.recent(60).iter().any(|l| l.contains("oscar") && l.contains("login.resumed")), "audited");
}

#[test]
fn a_person_nobody_handed_over_and_a_session_that_is_already_signed_in_are_refused_in_words_and_stay_as_they_were() {
    let (mut sh, core) = rig("resume-as-no", true, true);
    login(&mut sh, "alice", "alicepass1");
    core.resume_fake().hand_over_for_test(&["alice"]);
    let mut other = Shell::new(sh.env.share());
    other.set_core_for_test(core.clone());
    let e = other.resume_as("gus").unwrap_err();
    assert!(e.contains("not handed over"), "{e}");
    assert_eq!(other.screen_name(), "login", "a refusal signs nobody in");
    assert!(other.session.is_none());
    // not allowed at all (developer mode off): the same refusal, nobody is put back
    core.resume_fake().dev.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(other.resume_as("alice").is_err() && other.session.is_none());
    // somebody signed in already is never switched
    assert!(sh.resume_as("alice").unwrap_err().contains("already"));
}
