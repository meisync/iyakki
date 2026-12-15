//! R-2 (D-BETA-R2, D-SECR-2): the chat "Allow once" card is answered ALLOW only by a press at the screen. A key sent by `dev input`, a
//! resume-ticket session or a fleet master is refused with a plain sentence while the person's "Trusted dev computer" switch is off, and
//! answered as before while it is on. Deny is taken from anywhere. The routes are driven the way the shell wraps them: `dev input` is
//! `synthetic_input` around `dispatch_trusted`, a resume ticket or a fleet master is `synthetic_input` alone, the screen is `dispatch`.
//! Written before the code (red).

use super::tests::{agent_cx, ask, run_until, turn};
use super::*;
use crate::card_gate::{take_refusals, with_os_trust, NEEDS_SCREEN};
use iyakki_core_api::broker::synthetic_input;
use iyakki_core_api::guarded::GestureCard;
use serde_json::json;

fn waiting(tag: &str) -> (ChatApp, AppCx) {
    let (cx, _home) = agent_cx(tag, |h| vec![turn("", vec![("w1", "write_file", json!({"path": h.join("a.txt").display().to_string(), "content": "x"}))]), turn("Saved.", vec![])]);
    let mut app = ChatApp::new();
    app.handle(&Event::Key(Key::Ctrl('g')), &cx);
    ask(&mut app, &cx, "save a");
    run_until(&mut app, &cx, |a| a.pending_approval().is_some());
    let _ = take_refusals();
    (app, cx)
}

fn press(app: &mut ChatApp, cx: &AppCx, k: Key) {
    app.handle(&Event::Key(k), cx);
}

fn stays_up(app: &ChatApp) {
    assert!(app.pending_approval().is_some(), "the card is still waiting for the person");
    assert!(app.info.as_deref() == Some(NEEDS_SCREEN), "the sentence is plain: {:?}", app.info);
    let lines = take_refusals();
    assert_eq!(lines.len(), 1, "one audit line, never silent: {lines:?}");
    assert!(!lines[0].contains("a.txt"), "names only");
}

fn answered(app: &mut ChatApp, cx: &AppCx) {
    run_until(app, cx, |a| !a.is_running());
    assert!(take_refusals().is_empty());
}

#[test]
fn dev_input_ctrl_y_and_a_click_on_allow_once_are_refused_with_the_switch_off_and_taken_with_it_on() {
    let (mut app, cx) = waiting("gate-dev");
    let card = GestureCard::new(std::time::Duration::from_secs(1));
    synthetic_input(|| card.dispatch_trusted("laptop", || with_os_trust(false, || press(&mut app, &cx, Key::Ctrl('y')))));
    stays_up(&app);
    // `dev click "Allow once (Ctrl+Y)"` is the same event the button makes; the session grant (Ctrl+U) and "remember" are ALLOW too
    synthetic_input(|| card.dispatch_trusted("laptop", || with_os_trust(false, || press(&mut app, &cx, Key::Ctrl('u')))));
    stays_up(&app);
    synthetic_input(|| card.dispatch_trusted("laptop", || with_os_trust(true, || press(&mut app, &cx, Key::Ctrl('y')))));
    answered(&mut app, &cx);
}

#[test]
fn a_resume_ticket_session_and_a_fleet_master_cannot_allow_but_can_deny() {
    for tag in ["gate-resume", "gate-fleet"] {
        let (mut app, cx) = waiting(tag);
        // handle_limited and handle_remote: input from elsewhere, no press ticket, no switch
        synthetic_input(|| press(&mut app, &cx, Key::Ctrl('y')));
        stays_up(&app);
        synthetic_input(|| press(&mut app, &cx, Key::Ctrl('n')));
        answered(&mut app, &cx);
    }
}

#[test]
fn a_press_at_the_screen_allows_either_way_and_deny_is_taken_from_the_dev_door_too() {
    let (mut app, cx) = waiting("gate-screen");
    let card = GestureCard::new(std::time::Duration::from_secs(1));
    card.dispatch(|| press(&mut app, &cx, Key::Ctrl('y')));
    answered(&mut app, &cx);
    let (mut app, cx) = waiting("gate-deny");
    synthetic_input(|| card.dispatch_trusted("laptop", || with_os_trust(false, || press(&mut app, &cx, Key::Ctrl('n')))));
    answered(&mut app, &cx);
}
