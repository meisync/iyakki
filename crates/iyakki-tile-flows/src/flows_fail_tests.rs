//! Tests of the one-line key hint under the flow and of closing a flow: which hint each screen shows, what closing says, and when a
//! close asks first. The failure strip itself needs a failed run, which these tests do not build.

use std::sync::Arc;

use super::*;
use crate::fake::{quiet_app, FakePort};
use crate::flows::{Focus, Tab};

fn app_with_flows(flows: &[(&str, &str)]) -> FlowsApp {
    let mut port = Arc::new(FakePort::default());
    for (id, name) in flows {
        port = port.with_flow(id, name);
    }
    quiet_app(port)
}

#[test]
fn the_assistant_hint_shows_only_while_the_assistant_is_open() {
    let mut app = app_with_flows(&[]);
    app.focus = Focus::Chat;
    app.chat_open = true;
    assert_eq!(app.footer_hint(), "Enter send · Esc back to the flow · F6 switch · Ctrl+I hide the assistant");
    app.chat_open = false;
    assert!(app.footer_hint().starts_with("Enter open · n New"));
}

#[test]
fn the_search_text_hints_show_for_the_step_search_the_run_search_and_the_text_view() {
    let mut app = app_with_flows(&[]);
    app.focus = Focus::Search;
    assert_eq!(app.footer_hint(), "type to find a step · Enter add the first match · Esc cancel");
    app.focus = Focus::BoardSearch;
    assert_eq!(app.footer_hint(), "type to filter runs · Enter or Esc done");
    app.focus = Focus::Text;
    assert_eq!(app.footer_hint(), "edits apply when the text is a valid flow · Esc back to the canvas");
}

#[test]
fn the_flow_list_hint_lists_its_keys() {
    let app = app_with_flows(&[("a", "Alpha")]);
    assert_eq!(
        app.footer_hint(),
        "Enter open · n New · t Template · i Import · d Delete · o Agent help on failure · O for this flow · K stop all assist · Esc leave FLOWS · Ctrl+I assistant"
    );
}

#[test]
fn an_open_flow_with_nothing_selected_hints_run_publish_and_add() {
    let mut app = app_with_flows(&[("a", "Alpha")]);
    app.open_flow("a");
    assert_eq!(app.footer_hint(), "r Run · Esc Close · p Publish · a Add step · h History · Ctrl+Z Undo · f Fit · Ctrl+I assistant");
}

#[test]
fn an_open_flow_with_a_step_selected_hints_edit_test_and_delete() {
    let mut app = app_with_flows(&[("a", "Alpha")]);
    app.open_flow("a");
    app.sel = ["a".to_string()].into_iter().collect();
    assert_eq!(app.footer_hint(), "Enter edit settings · T test step · Del delete · r Run · Esc deselect · p Publish · Ctrl+I assistant");
}

#[test]
fn the_run_view_hint_lists_stop_log_and_retry() {
    let mut app = app_with_flows(&[("a", "Alpha")]);
    app.open_flow("a");
    app.tab = Tab::Run;
    assert_eq!(app.footer_hint(), "Esc Close · c Stop · a Run again · l Log · r Retry step · Left Right other runs · Ctrl+I assistant");
}

#[test]
fn closing_with_no_flow_open_does_nothing() {
    let mut app = app_with_flows(&[]);
    app.request_close();
    assert!(app.modal.is_none());
    assert_eq!(app.cur, None);
}

#[test]
fn closing_a_flow_with_nothing_refused_closes_at_once_and_says_so() {
    let mut app = app_with_flows(&[("a", "Alpha")]);
    app.open_flow("a");
    app.request_close();
    assert_eq!(app.cur, None);
    assert!(app.modal.is_none());
    let (text, ok) = app.status.clone().expect("a status line");
    assert!(ok);
    assert!(text.starts_with("Closed \"Alpha\". Your changes are saved in its draft"), "got {text:?}");
}

