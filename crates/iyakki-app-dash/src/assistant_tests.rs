//! F-SDK-3031 (added 2026-12-02, lane A2): the assistant beside the open board (ask for a panel, explain a number), as a page with the SDK's chat view, given the board's
//! title, panels and numbers. To remove the feature: delete this file, its `mod` line in lib.rs and the code marked F-SDK-3031. Written first and seen to fail before
//! the code existed (TDD-RULE.md).

use iyakki_ui_sdk::assistant::{SharedAssistant, Turn};
use iyakki_ui_sdk::dash::MemDash;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;

use super::edit_tests::{has_control, has_text, host, press, tap};
use super::*;

fn with_assistant(mem: &MemDash, turns: Vec<Turn>) -> (Host<DashApp>, std::rc::Rc<std::cell::RefCell<iyakki_ui_sdk::assistant::ScriptedAssistant>>) {
    let (port, script) = SharedAssistant::new(turns);
    let app = DashApp::new(Box::new(mem.clone())).with_assistant(Box::new(port));
    (Host::new(app, Look::default(), Arrangement::single(1280, 900), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), script)
}

#[test]
fn the_assistant_button_is_on_the_open_board_only_when_the_host_gave_an_assistant() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open("this-computer");
    assert!(!has_control(&h.record(), "Assistant"));
    let (mut h, _) = with_assistant(&mem, vec![]);
    assert!(!has_control(&h.record(), "Assistant"), "not on the list of boards");
    h.app.open("this-computer");
    assert!(has_control(&h.record(), "Assistant"));
}

#[test]
fn the_assistant_page_is_given_the_board_its_panels_and_their_numbers_and_a_reply_shows_and_esc_returns_to_the_board() {
    let mem = MemDash::demo();
    let (mut h, script) = with_assistant(&mem, vec![Turn::say("The CPU stays under half; the spike at 14:05 was one backup job.")]);
    h.app.open("this-computer");
    tap(&mut h, "Assistant");
    assert_eq!(h.app.page(), Page::Assist);
    h.event(&UiEvent::Tick);
    h.app.assistant_focus();
    h.event(&UiEvent::Text("explain the spike".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    for _ in 0..6 {
        h.event(&UiEvent::Tick);
    }
    let seen = script.borrow().seen.join("\n");
    assert!(seen.contains("This computer"), "the model saw the board: {seen}");
    assert!(seen.contains("CPU") && seen.contains("user 10.0"), "and a panel with its number: {seen}");
    assert!(has_text(&h.record(), "The CPU stays under half"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc); // the first Esc takes the input's keys back
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Board);
}

#[test]
fn a_tap_on_back_returns_to_the_board_and_the_assistant_does_not_change_the_board_by_itself() {
    let mem = MemDash::demo();
    let (mut h, _) = with_assistant(&mem, vec![]);
    h.app.open("this-computer");
    let before = mem.asked().len();
    tap(&mut h, "Assistant");
    tap(&mut h, "Back");
    assert_eq!(h.app.page(), Page::Board);
    assert!(mem.asked().iter().skip(before).all(|a| !a.starts_with("save")), "opening the assistant writes nothing: {:?}", mem.asked());
}
