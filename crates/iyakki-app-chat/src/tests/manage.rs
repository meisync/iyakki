//! F-SDK-7490o (test first): the Chat app hands the Manage models dialog a port, so the chooser's dialog works (Agents buttons, the Models tab) and, after a
//! change and Back, the chooser asks the core for its models again.

use super::*;
use iyakki_ui_sdk::assistant::Choice;
use iyakki_ui_sdk::modelmanage::MemManage;

fn with_port() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    let mut h = host_over(d.clone(), 800, 480);
    h.app.set_manage_port(Box::new(MemManage::sample()));
    (h, d)
}

#[test]
fn the_dialog_in_the_chat_works_and_a_change_makes_the_chooser_ask_for_its_models_again() {
    let (mut h, d) = with_port();
    tap(&mut h, "Model: default");
    tap(&mut h, "Manage models");
    assert!(has(&mut h, "Install GitHub Copilot"), "{:?}", names(&h.record()));
    // the agent became ready on the core's side while the dialog was open
    d.assistant_handle().borrow_mut().extra_models = vec![Choice { id: "m0".into(), label: "Local fresh model".into(), provider: "Local".into(), name: "fresh model".into(), ..Default::default() }];
    tap(&mut h, "Sign in Claude Code");
    tap(&mut h, "Back to the models");
    assert_eq!(h.app.chooser_open(), Some(true));
    tap(&mut h, "Local");
    assert!(shows(&mut h, "fresh model"), "the list was built again: {:?}", h.record().texts());
}

#[test]
fn without_a_port_the_dialog_stays_the_read_only_one() {
    let d = MemChatDesk::new();
    let mut h = host_over(d, 800, 480);
    tap(&mut h, "Model: default");
    tap(&mut h, "Manage models");
    assert!(!has(&mut h, "Install GitHub Copilot") && has(&mut h, "Open Settings, Agents"));
}
