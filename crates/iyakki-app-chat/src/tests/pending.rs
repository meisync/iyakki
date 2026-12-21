//! F-SDK-7496: a message that cannot be sent now (the desk says it is not ready: no model answering, offline) is NOT lost and NOT one red line. It stays in
//! the transcript as a PENDING message in the "not processed" colour, later ones join the same group, and when sending works again the group goes TOGETHER
//! as one turn. The person may edit or drop a pending message first. Prompt compression (slice 3 of the row) is NOT here: see F-SDK-8301.

use super::*;

/// A host whose desk is offline from the start.
fn offline() -> (Host<ChatApp>, MemChatDesk) {
    let (h, d) = host();
    d.set_offline(Some("No model is answering."));
    (h, d)
}

fn send_text(h: &mut Host<ChatApp>, t: &str) {
    type_in(h, t);
    enter(h);
}

/// The colour a drawn text has (the first one that contains `s`).
fn ink(h: &mut Host<ChatApp>, s: &str) -> [u8; 4] {
    h.record().ops.iter().find_map(|o| if let Op::Text { text, color, .. } = o { text.contains(s).then_some(*color) } else { None }).unwrap_or_else(|| panic!("{s} is not drawn"))
}

fn call(h: &mut Host<ChatApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(&ToolInvocation { call: "1".into(), tool: tool.into(), args: args.into() })
}

#[test]
fn a_message_that_cannot_go_now_is_kept_as_pending_and_not_shown_as_a_red_line() {
    let (mut h, d) = offline();
    send_text(&mut h, "first");
    assert_eq!(h.app.pending(), vec!["first".to_string()]);
    assert!(h.app.input().is_empty(), "the line is free for the next message");
    assert!(h.app.error().is_empty() && h.app.chat().error().is_none(), "no red line");
    assert!(d.assistant_handle().borrow().seen.is_empty(), "nothing was sent");
    assert!(h.app.transcript().iter().any(|l| l == "Not sent yet: first"), "{:?}", h.app.transcript());
    assert!(shows(&mut h, "Not sent yet: first"));
}

#[test]
fn pending_messages_are_in_a_colour_of_their_own_and_later_ones_join_the_group() {
    let (mut h, d) = host();
    d.script(vec![Turn::say("ok")]);
    send_text(&mut h, "hello");
    settle(&mut h);
    d.set_offline(Some("No model is answering."));
    send_text(&mut h, "later");
    send_text(&mut h, "latest");
    assert_eq!(h.app.pending(), vec!["later".to_string(), "latest".to_string()]);
    let (a, b) = (ink(&mut h, "Not sent yet: later"), ink(&mut h, "Not sent yet: latest"));
    assert_eq!(a, b, "one colour for the whole group");
    assert_ne!(a, ink(&mut h, "ok"), "not the colour of an answer");
    assert_ne!(a, ink(&mut h, "hello"), "not the colour of the person's own message");
}

#[test]
fn when_the_desk_is_ready_again_the_whole_group_goes_together_as_one_turn() {
    let (mut h, d) = offline();
    d.script(vec![Turn::say("got both")]);
    send_text(&mut h, "first");
    send_text(&mut h, "second");
    settle(&mut h);
    assert_eq!(h.app.pending().len(), 2, "still offline: still waiting");
    d.set_offline(None);
    settle(&mut h);
    assert!(h.app.pending().is_empty());
    let seen = d.assistant_handle().borrow().seen.clone();
    assert_eq!(seen.len(), 1, "one turn, not two: {seen:?}");
    assert!(h.app.transcript().iter().any(|l| l == "You: first\n\nsecond"), "{:?}", h.app.transcript());
    assert!(h.app.answer_text().contains("got both"));
}

#[test]
fn a_pending_message_can_be_dropped_or_taken_back_into_the_line_before_it_goes() {
    let (mut h, d) = offline();
    send_text(&mut h, "keep");
    send_text(&mut h, "drop me");
    send_text(&mut h, "change me");
    h.app.drop_pending(1).unwrap();
    assert_eq!(h.app.pending(), vec!["keep".to_string(), "change me".to_string()]);
    h.app.edit_pending(1).unwrap();
    assert_eq!(h.app.input(), "change me");
    assert_eq!(h.app.pending(), vec!["keep".to_string()]);
    assert!(h.app.drop_pending(5).is_err() && h.app.edit_pending(5).is_err(), "a number nobody has is a sentence");
    // the line holds text: taking another one back would lose it, so it says so and changes nothing
    assert!(h.app.edit_pending(0).is_err() && h.app.pending().len() == 1);
    h.app.chat_mut().input.clear();
    d.set_offline(None);
    d.script(vec![Turn::say("fine")]);
    settle(&mut h);
    let seen = d.assistant_handle().borrow().seen.clone();
    assert_eq!(seen.len(), 1);
    let t = h.app.transcript();
    assert!(t.iter().any(|l| l == "You: keep") && !t.iter().any(|l| l.contains("drop me")), "{t:?}");
}

#[test]
fn the_chat_tools_list_and_drop_pending_messages_and_the_drop_asks() {
    let (mut h, _d) = offline();
    send_text(&mut h, "one");
    send_text(&mut h, "two");
    let specs = tool_specs();
    assert!(!specs.iter().find(|t| t.name == "chat_pending").unwrap().ask);
    assert!(specs.iter().find(|t| t.name == "chat_pending_drop").unwrap().ask);
    let say = call(&mut h, "chat_pending", "{}").unwrap();
    assert!(say.contains("0: one") && say.contains("1: two"), "{say}");
    call(&mut h, "chat_pending_drop", "{\"index\":0}").unwrap();
    assert_eq!(h.app.pending(), vec!["two".to_string()]);
    assert!(call(&mut h, "chat_pending_drop", "{\"index\":9}").is_err());
}

#[test]
fn a_refusal_that_is_not_about_being_ready_stays_a_red_line_and_the_text_stays_in_the_line() {
    let (mut h, d) = host();
    d.refuse_prepare(Some("tools cannot be limited here"));
    send_text(&mut h, "hello");
    assert_eq!(h.app.error(), "tools cannot be limited here");
    assert_eq!(h.app.input(), "hello");
    assert!(h.app.pending().is_empty());
}

// KI-40602 (written before the fix): a pending group of two messages goes as one turn with a blank line between; the chat is titled from the words of
// the first message and never glues the second onto it.
#[test]
fn a_pending_group_is_titled_with_a_space_between_its_messages_and_never_glued() {
    let (mut h, d) = offline();
    send_text(&mut h, "First question: alpha");
    send_text(&mut h, "Second question: beta");
    d.set_offline(None);
    d.script(vec![Turn::say("fine")]);
    settle(&mut h);
    let t = h.app.title_words();
    assert!(t.starts_with("First question: alpha"), "{t}");
    assert!(!t.contains("alphaSecond"), "{t}");
    assert_eq!(super::super::title_of("one\n\ntwo"), "one two");
    assert_eq!(super::super::title_of("  a \t b\nc "), "a b c");
}
