//! KI-9998 (mini2012, no model installed): the first open made a failed "New chat" with only the transport's sentence ("Broken pipe"), and
//! Delete chat did nothing. Written before the fix (TDD-RULE). To remove: delete this file and its `mod` line in tests.rs.

use super::*;

fn failed_host() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    {
        let a = d.assistant_handle();
        let mut a = a.borrow_mut();
        a.no_model_set_up = true;
        a.refuse = Some("The machine did not answer: Broken pipe (os error 32).".into());
    }
    (host_over(d.clone(), 800, 700), d)
}

#[test]
fn a_failed_first_open_with_no_model_says_that_in_words() {
    let (mut h, _d) = failed_host();
    assert!(shows(&mut h, "No model is set up yet"), "{:?}", h.record().texts());
}

#[test]
fn a_failed_new_chat_can_be_deleted() {
    let (mut h, d) = failed_host();
    let _ = shows(&mut h, "x");
    let state = hit_of(&h.record(), "Delete chat").map(|(_, x)| x.state).expect("the button is there");
    assert!(state & Hit::DISABLED == 0, "a failed chat is deletable");
    // the fresh conversation opens again: with the refusal gone (a model was added) it opens clean
    d.assistant_handle().borrow_mut().refuse = None;
    tap(&mut h, "Delete chat");
    // nothing was saved, so there is nothing to ask twice about: the screen is a fresh conversation
    assert!(h.app.error().is_empty() && h.app.chat().error().is_none(), "{:?}", h.app.chat().error());
    assert!(!d.calls().iter().any(|c| c.starts_with("delete_run")), "nothing saved, nothing deleted on the machine");
}
