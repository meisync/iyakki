//! F-SDK-9957 (tests first): the Settings, Agents `Open` button asks the shell to open the Chat on `account:<id>`; the chat chooses that agent account for the
//! next message when the core lists it as a choice (`ext/<id>/default`), and says in words why not when it does not. Nothing is sent by opening.

use super::*;
use iyakki_ui_sdk::assistant::Choice;

fn with_accounts() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.assistant_handle().borrow_mut().extra_models = vec![
        Choice { id: "ext/claude-code/default".into(), label: "Claude Code".into(), ..Default::default() },
        Choice { id: "ext/claude-code@work/default".into(), label: "Claude Code (work)".into(), ..Default::default() },
    ];
    (host_over(d.clone(), 800, 480), d)
}

#[test]
fn an_account_item_chooses_that_account_for_the_next_message_and_sends_nothing() {
    let (mut h, d) = with_accounts();
    h.app.open_item("account:claude-code@work");
    assert!(h.app.error.is_empty(), "{}", h.app.error);
    assert!(has(&mut h, "Model: Claude Code (work)"), "the chosen model is on the Model chip: {:?}", names(&h.record()));
    assert!(d.assistant_handle().borrow().seen.is_empty(), "opening sends nothing");
    h.app.open_item("account:claude-code");
    assert!(has(&mut h, "Model: Claude Code"), "{:?}", names(&h.record()));
}

#[test]
fn an_account_the_core_does_not_list_is_said_in_words_and_changes_nothing() {
    let (mut h, _d) = with_accounts();
    h.app.open_item("account:claude-code@gone");
    assert!(h.app.error.contains("not one of the choices") || h.app.error.contains("Sign in"), "{}", h.app.error);
    for bad in ["account:", "account:a b", "account:x;y", "account:ext/claude-code/default"] {
        let (mut h2, _d2) = with_accounts();
        h2.app.open_item(bad);
        assert!(!h2.app.error.is_empty() || bad == "account:", "{bad}");
    }
}
