//! Tests of the keyboard owner rules: which screen takes a key, the assistant pane's toggle and F6, the tab digits, the flow list's
//! moves and its own keys, and the board's flow filter. Keys are sent through `FlowsApp::key` against the fake port.

use std::sync::Arc;

use super::*;
use crate::fake::{quiet_app, FakePort, NoShell};
use crate::flows::{Confirmed, Focus, Modal, NameFor, Tab};
use crate::port::AppFlow;
use iyakki_uikit::ui::{Event, Key};

fn app_with_flows(flows: &[(&str, &str)]) -> FlowsApp {
    let mut port = Arc::new(FakePort::default());
    for (id, name) in flows {
        port = port.with_flow(id, name);
    }
    quiet_app(port)
}

fn press(app: &mut FlowsApp, k: Key) -> AppFlow {
    let ev = Event::Key(k.clone());
    app.key(&k, &ev, &NoShell)
}

#[test]
fn ctrl_i_opens_the_assistant_and_gives_it_the_keyboard_then_closes_it_again() {
    let mut app = app_with_flows(&[]);
    assert_eq!(press(&mut app, Key::Ctrl('i')), AppFlow::Stay);
    assert!(app.chat_open);
    assert_eq!(app.focus, Focus::Chat);
    press(&mut app, Key::Ctrl('i'));
    assert!(!app.chat_open);
    assert_eq!(app.focus, Focus::Canvas);
}

#[test]
fn f6_moves_the_keyboard_between_the_canvas_and_an_open_assistant() {
    let mut app = app_with_flows(&[]);
    app.chat_open = true;
    press(&mut app, Key::F(6));
    assert_eq!(app.focus, Focus::Chat);
    press(&mut app, Key::F(6));
    assert_eq!(app.focus, Focus::Canvas);
}

#[test]
fn the_digits_1_to_3_switch_to_design_run_and_board() {
    let mut app = app_with_flows(&[]);
    press(&mut app, Key::Char('2'));
    assert_eq!(app.tab, Tab::Run);
    press(&mut app, Key::Char('3'));
    assert_eq!(app.tab, Tab::Board);
    press(&mut app, Key::Char('1'));
    assert_eq!(app.tab, Tab::Design);
}

#[test]
fn slash_on_the_board_searches_the_runs() {
    let mut app = app_with_flows(&[]);
    app.set_tab(Tab::Board);
    press(&mut app, Key::Char('/'));
    assert_eq!(app.focus, Focus::BoardSearch);
}

#[test]
fn slash_in_an_open_flow_searches_for_a_step_and_escape_cancels_it() {
    let mut app = app_with_flows(&[("a", "Alpha")]);
    app.open_flow("a");
    press(&mut app, Key::Char('/'));
    assert_eq!(app.focus, Focus::Search);
    press(&mut app, Key::Esc);
    assert_eq!(app.focus, Focus::Canvas);
}

#[test]
fn the_arrow_keys_move_the_flow_list_selection_and_stop_at_both_ends() {
    let mut app = app_with_flows(&[("a", "Alpha"), ("b", "Beta")]);
    press(&mut app, Key::Down);
    assert_eq!(app.list_sel, 1);
    press(&mut app, Key::Down);
    assert_eq!(app.list_sel, 1);
    press(&mut app, Key::Up);
    assert_eq!(app.list_sel, 0);
    press(&mut app, Key::Up);
    assert_eq!(app.list_sel, 0);
}

#[test]
fn enter_on_the_list_opens_the_selected_flow() {
    let mut app = app_with_flows(&[("a", "Alpha"), ("b", "Beta")]);
    press(&mut app, Key::Down);
    press(&mut app, Key::Enter);
    assert_eq!(app.cur.as_deref(), Some("b"));
    assert_eq!(app.tab, Tab::Design);
    assert_eq!(app.focus, Focus::Canvas);
}

#[test]
fn n_t_and_i_on_the_list_open_the_name_template_and_import_dialogs() {
    let mut app = app_with_flows(&[]);
    press(&mut app, Key::Char('n'));
    assert!(matches!(app.modal, Some(Modal::Name(_, NameFor::NewFlow))));
    app.modal = None;
    press(&mut app, Key::Char('t'));
    assert!(matches!(app.modal, Some(Modal::Templates(..))));
    app.modal = None;
    press(&mut app, Key::Char('i'));
    assert!(matches!(app.modal, Some(Modal::Import(_))));
}

#[test]
fn d_on_the_list_asks_before_deleting_the_selected_flow() {
    let mut app = app_with_flows(&[("a", "Alpha")]);
    press(&mut app, Key::Char('d'));
    let Some(Modal::Confirm(text, Confirmed::DeleteFlow(id))) = &app.modal else { panic!("no confirmation") };
    assert_eq!(id, "a");
    assert!(text.starts_with("Delete the flow \"Alpha\" (a)?"), "got {text:?}");
    assert!(text.contains("Its draft and 0 published version(s) are lost"));
}

#[test]
fn the_board_flow_filter_cycles_through_each_flow_then_to_all() {
    let mut app = app_with_flows(&[("a", "Alpha"), ("b", "Beta")]);
    assert_eq!(app.board.flow_filter, None);
    app.cycle_flow_filter();
    assert_eq!(app.board.flow_filter.as_deref(), Some("a"));
    app.cycle_flow_filter();
    assert_eq!(app.board.flow_filter.as_deref(), Some("b"));
    app.cycle_flow_filter();
    assert_eq!(app.board.flow_filter, None);
}
