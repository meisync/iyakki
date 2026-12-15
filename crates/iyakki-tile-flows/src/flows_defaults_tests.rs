//! Tests of the Assist and messages dialog: the pages and their rows, the number keys and Tab, the selection kept in range, and the
//! outside-message policy shown from the fake port. Nothing is drawn and no clock is read.

use std::sync::Arc;

use super::*;
use crate::fake::{quiet_app, FakePort};
use iyakki_flows_model::channel::Policy as MsgPolicy;

fn app_with_flows(flows: &[(&str, &str)]) -> (FlowsApp, Arc<FakePort>) {
    let mut port = Arc::new(FakePort::default());
    for (id, name) in flows {
        port = port.with_flow(id, name);
    }
    let app = quiet_app(port.clone());
    (app, port)
}

fn blank(tab: DefTab) -> DefView {
    DefView { tab, sel: 0, rows: vec![], edit: None, note: String::new(), note_ok: true, flow_i: 0, lines: vec![], scroll: 0, trying: false }
}

fn keys_of(rows: &[Row]) -> Vec<RowKey> {
    rows.iter().map(|r| r.key.clone()).collect()
}

#[test]
fn the_defaults_page_has_the_switch_the_cap_the_matrix_switch_and_room_in_order() {
    let (app, _port) = app_with_flows(&[]);
    let rows = app.def_rows(DefTab::Assist);
    assert_eq!(keys_of(&rows), vec![RowKey::Enabled, RowKey::Cap, RowKey::Matrix, RowKey::MatrixRoom, RowKey::Info]);
    assert_eq!(rows[1].kind, RowKind::Step);
    assert_eq!(rows[4].label, "Each flow's own setting");
}

#[test]
fn the_messages_page_lists_one_switch_per_flow_after_the_policy_rows() {
    let (app, _port) = app_with_flows(&[("a", "Alpha"), ("b", "Beta")]);
    let rows = app.def_rows(DefTab::Messages);
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[4].key, RowKey::FlowSwitch("a".into()));
    assert_eq!(rows[4].label, "Outside messages: Alpha");
    assert_eq!(rows[4].value, "may send");
    assert_eq!(rows[5].key, RowKey::FlowSwitch("b".into()));
    assert_eq!(rows[5].label, "Outside messages: Beta");
}

#[test]
fn with_no_quiet_hours_the_messages_page_says_off_and_shows_no_hour_rows() {
    let (app, _port) = app_with_flows(&[]);
    let rows = app.def_rows(DefTab::Messages);
    assert_eq!(keys_of(&rows), vec![RowKey::QuietOn, RowKey::EscAfter, RowKey::EscRoom, RowKey::Info]);
    assert_eq!(rows[0].value, "off");
    assert_eq!(rows[1].value, "off");
    assert_eq!(rows[2].value, "the main room");
    assert_eq!(rows[3].value, "0 held for quiet hours, 0 waiting for an answer");
}

#[test]
fn quiet_hours_add_a_start_and_an_end_row_in_clock_time() {
    let (app, port) = app_with_flows(&[]);
    port.st().policy = MsgPolicy { quiet: Some((22 * 60, 7 * 60)), escalate_after_secs: Some(1800), ..Default::default() };
    let rows = app.def_rows(DefTab::Messages);
    assert_eq!(rows[0].value, "22:00 to 07:00");
    assert_eq!(rows[1].key, RowKey::QuietStart);
    assert_eq!(rows[1].value, "22:00");
    assert_eq!(rows[2].key, RowKey::QuietEnd);
    assert_eq!(rows[2].value, "07:00");
    assert_eq!(rows[3].key, RowKey::EscAfter);
    assert_eq!(rows[3].value, "after 30 min");
}

#[test]
fn refreshing_keeps_the_selection_inside_the_rows() {
    let (app, _port) = app_with_flows(&[]);
    let mut v = blank(DefTab::Assist);
    v.sel = 99;
    app.def_refresh(&mut v);
    assert_eq!(v.rows.len(), 5);
    assert_eq!(v.sel, 4);
}

#[test]
fn the_number_keys_switch_pages_and_start_on_the_first_row() {
    let (mut app, _port) = app_with_flows(&[]);
    app.open_defaults(DefTab::Assist);
    let Some(Modal::Defaults(v)) = app.modal.take() else { panic!("no defaults dialog") };
    app.defaults_event(v, &Event::Key(Key::Char('3')));
    let Some(Modal::Defaults(v)) = &app.modal else { panic!("dialog closed") };
    assert_eq!(v.tab, DefTab::Messages);
    assert_eq!(v.sel, 0);
}

#[test]
fn tab_moves_to_the_next_page_and_wraps_after_the_last() {
    let (mut app, _port) = app_with_flows(&[]);
    app.open_defaults(DefTab::Activity);
    let Some(Modal::Defaults(v)) = app.modal.take() else { panic!("no defaults dialog") };
    app.defaults_event(v, &Event::Key(Key::Tab));
    let Some(Modal::Defaults(v)) = app.modal.take() else { panic!("dialog closed") };
    assert_eq!(v.tab, DefTab::Assist);
}

#[test]
fn escape_closes_the_dialog() {
    let (mut app, _port) = app_with_flows(&[]);
    app.open_defaults(DefTab::Assist);
    let Some(Modal::Defaults(v)) = app.modal.take() else { panic!("no defaults dialog") };
    app.defaults_event(v, &Event::Key(Key::Esc));
    assert!(app.modal.is_none());
}
