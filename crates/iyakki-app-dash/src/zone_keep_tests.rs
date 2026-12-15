//! F-SDK-9300 (lane Y4, 2026-12-02): the person's time zone is kept per account. The chat tool `dash_set_zone` asks, then asks the port to keep the zone
//! (the port writes a file under the account's home root); the open board's axis follows at once. An unknown zone is refused in words and a clear call goes
//! back to the machine's zone. To remove: delete this file, its `mod` line, the tool `dash_set_zone` and `DashPort::zone_name`/`set_zone_name`.
//! Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::dash::DashPort;

use super::edit_tests::{app, asked};

#[test]
fn the_zone_tool_asks_and_the_port_keeps_the_zone_and_the_open_board_follows_at_once() {
    let (mut a, mem) = app();
    let spec = crate::chat_tools::tool_specs().into_iter().find(|t| t.name == "dash_set_zone").expect("the tool exists");
    assert!(spec.ask, "keeping a zone changes the account's settings, so it asks");
    a.open("this-computer");
    assert_eq!(a.zone, 0);
    let said = a.run_tool("dash_set_zone", r#"{"zone":"Asia/Kolkata"}"#).unwrap();
    assert!(said.contains("Asia/Kolkata"), "{said}");
    assert_eq!(asked(&mem, "set_zone"), vec!["set_zone Asia/Kolkata".to_string()]);
    assert_eq!(a.zone, 330, "the axis follows without opening the board again");
    assert_eq!(mem.clone().zone_name().as_deref(), Some("Asia/Kolkata"));
}

#[test]
fn an_unknown_zone_is_refused_in_words_and_an_empty_name_goes_back_to_the_machines_zone() {
    let (mut a, mem) = app();
    let e = a.run_tool("dash_set_zone", r#"{"zone":"Mars/Olympus"}"#).unwrap_err();
    assert!(e.contains("Mars/Olympus"), "{e}");
    assert_eq!(mem.clone().zone_name(), None, "nothing was kept");
    a.run_tool("dash_set_zone", r#"{"zone":"Europe/Paris"}"#).unwrap();
    let back = a.run_tool("dash_set_zone", r#"{"zone":""}"#).unwrap();
    assert!(back.contains("machine"), "{back}");
    assert_eq!(mem.clone().zone_name(), None);
}
