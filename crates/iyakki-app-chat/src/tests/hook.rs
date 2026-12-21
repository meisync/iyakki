//! F-SDK-3505: the Chat app uses the view's `before_send` hook (a detached prepare closure from the desk) instead of calling `prepare` itself. Written before
//! the code, lane C3 2026-12-02; the older path (a desk without the closure) is what every test outside this file runs.

use super::*;

fn hooked() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.offer_hook(true);
    (host_over(d.clone(), 800, 480), d)
}

#[test]
fn a_desk_with_the_closure_is_asked_through_the_hook_with_the_words_and_never_through_prepare() {
    let (mut h, d) = hooked();
    type_in(&mut h, "hello there");
    enter(&mut h);
    let calls = d.calls();
    assert!(calls.iter().any(|c| c.starts_with("hook ")), "{calls:?}");
    assert!(!calls.iter().any(|c| c.starts_with("prepare ")), "{calls:?}");
    assert_eq!(d.prepared().unwrap().question, "hello there");
    assert_eq!(d.assistant_handle().borrow().seen.len(), 1);
}

#[test]
fn a_refusal_of_the_closure_stops_the_message_and_it_stays_in_the_box() {
    let (mut h, d) = hooked();
    d.refuse_prepare(Some("tools cannot be limited here"));
    type_in(&mut h, "hello");
    enter(&mut h);
    assert_eq!(h.app.chat().error(), Some("tools cannot be limited here"));
    assert_eq!(h.app.input(), "hello");
    assert!(d.assistant_handle().borrow().seen.is_empty());
}

#[test]
fn the_pick_mode_without_names_is_still_told_before_anything_is_sent() {
    let (mut h, d) = hooked();
    for _ in 0..3 {
        tools_tap(&mut h);
    }
    key(&mut h, UiKey::Enter);
    type_in(&mut h, "hello");
    enter(&mut h);
    assert_eq!(h.app.error(), NAMES_FIRST);
    assert!(d.assistant_handle().borrow().seen.is_empty() && h.app.input() == "hello");
}

#[test]
fn a_new_conversation_keeps_the_hook() {
    let (mut h, d) = hooked();
    h.app.new_conversation();
    type_in(&mut h, "again");
    enter(&mut h);
    assert!(d.calls().iter().any(|c| c.starts_with("hook ")));
    assert_eq!(d.prepared().unwrap().question, "again");
}

/// F-SDK-3505 (the wrapper is gone): the app has no function that wraps the view's send, the view's three hooks do the work, and the order is the old one: a
/// desk that cannot take a message now keeps it as pending before the pick mode is asked for names.
#[test]
fn the_app_wraps_no_send_and_a_message_that_cannot_go_is_held_before_the_names_are_asked_for() {
    let code = include_str!("../lib.rs").split("#[cfg(test)]").next().unwrap();
    assert!(!code.contains("fn send_through_view") && !code.contains("fn after_send(") && !code.contains("fn before_send("), "the wrapper is removed");
    let (mut h, d) = hooked();
    d.set_offline(Some("No model is answering on this computer yet."));
    for _ in 0..3 {
        tools_tap(&mut h);
    }
    key(&mut h, UiKey::Enter);
    type_in(&mut h, "hello");
    enter(&mut h);
    assert!(h.app.transcript().iter().any(|l| l == "Not sent yet: hello"), "{:?}", h.app.transcript());
    assert_ne!(h.app.error(), NAMES_FIRST, "held first: the names are not asked for yet");
    assert!(d.assistant_handle().borrow().seen.is_empty());
}

// KI-37300 (lane modelpick, HP 2026-12-17): a chat left on an agent (Claude Code) could not go back to the local model, and New chat kept the agent. New chat starts on the
// person's own chat model (Settings, Models) again; a plain model the person picked is still kept for the next conversation. Written red first.
#[test]
fn a_new_conversation_leaves_an_agent_and_starts_on_the_settings_model_but_keeps_a_plain_pick() {
    let d = MemChatDesk::new();
    d.set_choice(Some("ext/claude-code/haiku"), Some("coder"));
    let mut h = host_over(d.clone(), 800, 480);
    h.app.new_conversation();
    assert_eq!(d.choice(), (None, Some("coder".to_string())), "the agent is not carried over, the role is");
    d.set_choice(Some("lemonade/qwen3-coder-30b"), None);
    h.app.new_conversation();
    assert_eq!(d.choice().0.as_deref(), Some("lemonade/qwen3-coder-30b"), "a plain model stays the person's pick");
}
