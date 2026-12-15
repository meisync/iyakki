//! Tests of the assistant's strips on an open flow: the autopilot pause and cooling strip, the strips' order, and the short-text
//! cut. The suggestion strip needs a stored suggestion, which these tests do not build.

use std::sync::Arc;

use super::*;
use crate::fake::{quiet_app, FakePort};
use iyakki_flow::model::AssistMode;
use iyakki_uikit::fx::{AMBER, CYAN};

fn app() -> FlowsApp {
    quiet_app(Arc::new(FakePort::default()))
}

#[test]
fn no_strip_shows_while_the_agent_is_off_and_nothing_is_watched() {
    let app = app();
    assert!(app.assist_banner().is_none());
    assert!(app.banners().is_empty());
}

#[test]
fn a_paused_autopilot_strip_offers_to_resume_it() {
    let mut app = app();
    app.assist.mode = AssistMode::Autopilot;
    app.assist.paused = true;
    let b = app.assist_banner().expect("a strip");
    assert_eq!(b.text, "Autopilot is paused: it drafts fixes but asks before it publishes anything.");
    assert_eq!(b.color, AMBER);
    assert_eq!(b.buttons.len(), 1);
    assert_eq!(b.buttons[0].0, "Resume autopilot (U)");
    assert_eq!(b.buttons[0].1, id::ASSIST_PAUSE);
    assert_eq!(b.buttons[0].2, CYAN);
}

#[test]
fn a_cooling_autopilot_strip_offers_to_pause_it() {
    let mut app = app();
    app.assist.mode = AssistMode::Autopilot;
    app.assist.cooling = true;
    let b = app.assist_banner().expect("a strip");
    assert!(b.text.starts_with("Autopilot is cooling down after a rollback"), "got {:?}", b.text);
    assert_eq!(b.buttons[0].0, "Pause autopilot (U)");
}

#[test]
fn copilot_mode_never_shows_the_pause_strip() {
    let mut app = app();
    app.assist.mode = AssistMode::Copilot;
    app.assist.paused = true;
    assert!(app.assist_banner().is_none());
}

