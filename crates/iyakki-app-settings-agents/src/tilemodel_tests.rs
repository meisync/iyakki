//! The state of an agent on its tile (KI-8760): every row the port can give maps to exactly one of the seven states, each state has the colour, the word and the one
//! button it should, and Install and Sign in belong to one state each.

use crate::ports::*;
use crate::tiles::*;
use iyakki_ui_sdk::cards::Tone;

fn row(installed: bool, ready: bool, signin: Option<(bool, &str)>) -> AgentRow {
    AgentRow {
        id: "claude-code".into(),
        label: "Claude Code".into(),
        account: "default".into(),
        checked: true,
        installed,
        ready,
        version: "1.0".into(),
        fix: String::new(),
        model: String::new(),
        bridged: true,
        mode: "bridged".into(),
        auto: false,
        key: false,
        default: false,
        shown: true,
        pdf: false,
        custom: false,
        copilot: false,
        cli: Some("claude-code".into()),
        models: Vec::new(),
        models_source: String::new(),
        signin: signin.map(|(signed_out, text)| SignIn { signed_out, text: text.into() }),
    }
}

fn job(state: JobState, pct: Option<u8>) -> JobView {
    JobView { phase: "Download".into(), percent: pct, line: "line".into(), code: None, tail: Vec::new(), state, elapsed_secs: 0 }
}

#[test]
fn every_state_has_its_word_its_colour_and_its_one_button() {
    let p = |why: &str, retry| AgentState::Problem { why: why.into(), retry };
    let want = [
        (AgentState::Checking, "Checking", Tone::Neutral, None),
        (AgentState::NotInstalled, "Not installed", Tone::Neutral, Some(Primary::Install)),
        (AgentState::Installing(Some(40)), "Installing", Tone::Accent, Some(Primary::CancelInstall)),
        (AgentState::SignInNeeded, "Sign in needed", Tone::Warn, Some(Primary::SignIn)),
        (AgentState::SigningIn(None), "Signing in", Tone::Accent, Some(Primary::CancelSignIn)),
        (AgentState::Ready, "Ready", Tone::Ok, Some(Primary::Open)),
        (p("x", None), "Problem", Tone::Err, Some(Primary::Details)),
        (p("x", Some(Retry::Install)), "Problem", Tone::Err, Some(Primary::TryInstall)),
        (p("x", Some(Retry::SignIn)), "Problem", Tone::Err, Some(Primary::TrySignIn)),
    ];
    for (s, word, tone, primary) in want {
        assert_eq!((s.word(), s.tone(), s.primary(true, true)), (word, tone, primary), "{s:?}");
    }
    // a state that cannot be installed from here, and a ready one that cannot chat
    assert_eq!(AgentState::NotInstalled.primary(false, true), Some(Primary::Details));
    assert_eq!(AgentState::Ready.primary(true, false), Some(Primary::Test));
    assert_eq!(AgentState::Installing(Some(40)).progress(), Some(0.4));
    assert_eq!(AgentState::Ready.progress(), None);
}

#[test]
fn install_and_sign_in_belong_to_one_state_each() {
    let all = [AgentState::Checking, AgentState::NotInstalled, AgentState::Installing(None), AgentState::SignInNeeded, AgentState::SigningIn(None), AgentState::Ready, AgentState::Problem { why: "x".into(), retry: None }];
    for s in &all {
        assert_eq!(s.shows_install(), *s == AgentState::NotInstalled, "{s:?}");
        assert_eq!(s.shows_sign_in(), *s == AgentState::SignInNeeded, "{s:?}");
        assert_eq!(s.shows_sign_out(), *s == AgentState::Ready, "{s:?}");
    }
}

#[test]
fn a_row_maps_to_exactly_one_state() {
    let none = None;
    assert_eq!(state_of(&row(false, false, None), none, none, None, false), AgentState::NotInstalled);
    let mut r = row(false, false, None);
    r.checked = false;
    assert_eq!(state_of(&r, none, none, None, false), AgentState::Checking, "not looked at yet");
    assert_eq!(state_of(&row(false, false, None), none, none, None, true), AgentState::Checking, "an install just ended, the row is old");
    assert_eq!(state_of(&row(true, true, Some((true, "not signed in"))), none, none, None, false), AgentState::SignInNeeded, "signed out wins over ready");
    assert_eq!(state_of(&row(true, true, Some((true, "not signed in"))), none, none, None, true), AgentState::Checking, "a sign-in just ended, the row is old");
    assert_eq!(state_of(&row(true, true, Some((false, "signed in as maria"))), none, none, None, false), AgentState::Ready);
    assert_eq!(state_of(&row(true, true, Some((false, "checking\u{2026}"))), none, none, None, false), AgentState::Checking);
    assert_eq!(state_of(&row(true, true, None), none, none, None, false), AgentState::Ready, "no vendor sign-in to read");
    let unknown = row(true, true, Some((false, "sign-in cannot be checked from here")));
    assert_eq!(state_of(&unknown, none, none, Some("Claude Code login: none"), false), AgentState::SignInNeeded, "cannot read, nothing kept");
    assert_eq!(state_of(&unknown, none, none, Some("Claude Code login: in the vault"), false), AgentState::Ready, "cannot read, a login is kept");
    assert_eq!(state_of(&unknown, none, none, None, false), AgentState::Ready, "cannot read, nothing known about storage");
    let mut keyed = unknown.clone();
    keyed.key = true;
    assert_eq!(state_of(&keyed, none, none, Some("Claude Code login: none"), false), AgentState::Ready, "an API key from the vault is a sign-in");
    let mut broken = row(true, false, Some((false, "signed in as maria")));
    broken.fix = "The program does not start.".into();
    assert_eq!(state_of(&broken, none, none, None, false), AgentState::Problem { why: "The program does not start.".into(), retry: None });
    let mut custom = row(true, true, None);
    custom.custom = true;
    assert_eq!(state_of(&custom, none, none, None, false), AgentState::Ready);
    custom.ready = false;
    assert!(matches!(state_of(&custom, none, none, None, false), AgentState::Problem { .. }));
}

#[test]
fn a_job_decides_the_state_while_it_runs_and_a_failed_one_is_a_problem_with_a_retry() {
    let r = row(false, false, None);
    let run = job(JobState::Running, Some(40));
    assert_eq!(state_of(&r, Some(&run), None, None, false), AgentState::Installing(Some(40)));
    let ri = row(true, true, Some((true, "not signed in")));
    assert_eq!(state_of(&ri, None, Some(&run), None, false), AgentState::SigningIn(Some(40)));
    let failed = job(JobState::Failed("no space".into()), None);
    assert_eq!(state_of(&r, Some(&failed), None, None, false), AgentState::Problem { why: "Install failed: no space".into(), retry: Some(Retry::Install) });
    assert_eq!(state_of(&ri, None, Some(&failed), None, false), AgentState::Problem { why: "Sign-in failed: no space".into(), retry: Some(Retry::SignIn) });
    // a finished job is not a state of its own (the port drops it)
    assert_eq!(state_of(&r, Some(&job(JobState::Done, None)), None, None, false), AgentState::NotInstalled);
}

#[test]
fn the_words_of_the_sign_in_are_read_into_four_kinds_and_the_storage_words_into_none_or_kept() {
    assert_eq!(signin_kind(&row(true, true, None)), SignInKind::None);
    assert_eq!(signin_kind(&row(true, true, Some((true, "x")))), SignInKind::Out);
    assert_eq!(signin_kind(&row(true, true, Some((false, "Checking\u{2026}")))), SignInKind::Looking);
    assert_eq!(signin_kind(&row(true, true, Some((false, "sign-in cannot be checked from here")))), SignInKind::Unknown);
    assert_eq!(signin_kind(&row(true, true, Some((false, "signed in as maria")))), SignInKind::In);
    assert!(no_login_kept(Some("GitHub Copilot login: none")) && no_login_kept(Some("GitHub Copilot login: none.")));
    assert!(!no_login_kept(Some("Claude Code login: in the vault")) && !no_login_kept(None));
    assert_eq!(control_name("Sign in", "Claude Code"), "Sign in Claude Code");
    assert_eq!(AgentState::SignInNeeded.sentence(), "installed, not signed in");
}
