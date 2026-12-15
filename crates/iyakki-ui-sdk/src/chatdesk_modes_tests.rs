//! F-SDK-3500 to F-SDK-3503: the approval modes, the agent switch (the made-up desk and assistant follow the core's rules).
use crate::assistant::*;
use crate::chatdesk::*;

fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec::new("note_add", "adds a note", "{\"type\":\"object\"}", true), ToolSpec::new("chat_approvals_set", "sets the mode", "{\"type\":\"object\"}", true), ToolSpec::new("peek", "reads", "{\"type\":\"object\"}", false)]
}

fn open(d: &mut MemChatDesk) -> Box<dyn AssistantPort> {
    let mut a = d.assistant("c1");
    a.open(&SessionConfig { conversation: "c1".into(), title: "t".into(), tools: tools(), ..Default::default() }).unwrap();
    a
}

fn asks(ev: &[ChatEvent], tool: &str) -> bool {
    ev.iter().any(|e| matches!(e, ChatEvent::Approval { tool: t, .. } if t == tool))
}

#[test]
fn the_approval_mode_words_cycle_and_a_host_that_does_not_offer_it_refuses() {
    assert_eq!(ApprovalMode::default(), ApprovalMode::AskFirst);
    assert_eq!(ApprovalMode::AskFirst.next().next().next(), ApprovalMode::AskFirst);
    for m in [ApprovalMode::AskFirst, ApprovalMode::AutoSession, ApprovalMode::AutoKept] {
        assert_eq!(ApprovalMode::from_word(m.word()), Some(m));
    }
    assert_eq!(ApprovalMode::from_word("everything"), None);
    assert!(!ApprovalMode::AskFirst.auto() && ApprovalMode::AutoKept.auto());
    let mut d = MemChatDesk::new();
    assert_eq!(d.set_approval_mode(ApprovalMode::AutoSession).unwrap_err().sentence(), "This window cannot do that.");
    assert_eq!(d.approval(), ApprovalMode::AskFirst);
    let mut none = NoDesk;
    assert!(none.set_approval_mode(ApprovalMode::AutoKept).is_err() && none.dictation().is_none());
}

#[test]
fn ask_first_shows_the_card_of_a_tool_that_changes_something() {
    let mut d = MemChatDesk::new();
    d.offer(&[SWITCH_APPROVALS]);
    d.script(vec![Turn::call("a", "note_add", "{}"), Turn::say("done")]);
    let mut a = open(&mut d);
    a.send("go").unwrap();
    assert!(asks(&a.poll(), "note_add"));
}

#[test]
fn auto_approve_skips_the_card_of_a_safe_tool_but_never_of_one_the_policy_asks_about_every_time() {
    let mut d = MemChatDesk::new();
    d.offer(&[SWITCH_APPROVALS]);
    d.set_approval_mode(ApprovalMode::AutoSession).unwrap();
    d.script(vec![Turn::call("a", "note_add", "{}"), Turn::call("b", "chat_approvals_set", "{}"), Turn::say("done")]);
    let mut a = open(&mut d);
    a.send("go").unwrap();
    let ev = a.poll();
    assert!(!asks(&ev, "note_add"), "no card for the safe tool: {ev:?}");
    assert!(ev.iter().any(|e| matches!(e, ChatEvent::Decision { approved: true, by, .. } if by == "auto-approve")), "{ev:?}");
    assert!(ev.iter().any(|e| matches!(e, ChatEvent::ToolCall { tool, .. } if tool == "note_add")));
    assert!(d.assistant_handle().borrow().audit.iter().any(|l| l.contains("note_add auto-approved")), "every skipped card leaves an audit line");
    a.answer("call-1", true, "noted").unwrap();
    assert!(asks(&a.poll(), "chat_approvals_set"), "the approval mode itself asks in every mode");
}

#[test]
fn a_tool_the_policy_names_as_ask_always_asks_in_auto_mode() {
    let mut d = MemChatDesk::new();
    d.offer(&[SWITCH_APPROVALS]);
    d.set_approval_mode(ApprovalMode::AutoKept).unwrap();
    d.assistant_handle().borrow_mut().ask_always.push("note_add".into());
    d.script(vec![Turn::call("a", "note_add", "{}")]);
    let mut a = open(&mut d);
    a.send("go").unwrap();
    assert!(asks(&a.poll(), "note_add"));
}

#[test]
fn a_mode_for_the_session_ends_with_it_and_the_kept_one_stays_and_a_refusal_changes_nothing() {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_APPROVALS]);
    let mut e = d.clone();
    e.set_approval_mode(ApprovalMode::AutoSession).unwrap();
    d.end_session();
    assert_eq!((d.approval(), d.assistant_handle().borrow().auto_safe), (ApprovalMode::AskFirst, false));
    e.set_approval_mode(ApprovalMode::AutoKept).unwrap();
    d.end_session();
    assert_eq!((d.approval(), d.assistant_handle().borrow().auto_safe), (ApprovalMode::AutoKept, true));
    d.refuse_approval(Some("An administrator keeps Ask first."));
    assert_eq!(e.set_approval_mode(ApprovalMode::AskFirst).unwrap_err().sentence(), "An administrator keeps Ask first.");
    assert_eq!(d.approval(), ApprovalMode::AutoKept);
}

#[test]
fn the_agent_switch_is_on_until_turned_off_and_an_off_agent_runs_no_tool() {
    let mut d = MemChatDesk::new();
    d.offer(&[SWITCH_AGENT]);
    assert!(d.switch_on(SWITCH_AGENT), "on until the person turns it off");
    d.set_switch(SWITCH_AGENT, false).unwrap();
    assert!(!d.switch_on(SWITCH_AGENT));
    d.script(vec![Turn::call("a", "peek", "{}"), Turn::say("no tools")]);
    let mut a = open(&mut d);
    a.send("go").unwrap();
    let ev = a.poll();
    assert!(ev.iter().any(|e| matches!(e, ChatEvent::ToolResult { ok: false, text, .. } if text.contains("agent is off"))), "{ev:?}");
    assert!(!ev.iter().any(|e| matches!(e, ChatEvent::ToolCall { .. })), "no tool ran: {ev:?}");
    d.set_switch(SWITCH_AGENT, true).unwrap();
    assert!(!d.assistant_handle().borrow().agent_off);
}

// F-IDE-40: Hands-off, the fourth word of the approval chip. It is chosen, never stepped into by the plain cycle, and offered only where the core says the computer is a
// trusted dev computer.
#[test]
fn hands_off_is_a_word_of_its_own_that_the_plain_cycle_never_reaches_and_the_chip_says_what_it_answers() {
    assert_eq!(ApprovalMode::from_word("handsoff"), Some(ApprovalMode::HandsOff));
    assert_eq!((ApprovalMode::HandsOff.word(), ApprovalMode::HandsOff.label()), ("handsoff", "Hands-off"));
    assert!(ApprovalMode::HandsOff.auto(), "it skips what Auto-approve safe skips, and more");
    // the plain cycle is unchanged: Ask first, Auto-approve safe (this session), (kept), back
    assert_eq!(ApprovalMode::AutoKept.next(), ApprovalMode::AskFirst);
    // where the host offers Hands-off it comes after Ask first and Auto-approve safe, and ends at Ask first
    assert_eq!(ApprovalMode::AutoKept.next_with(true), ApprovalMode::HandsOff);
    assert_eq!(ApprovalMode::HandsOff.next_with(true), ApprovalMode::AskFirst);
    assert_eq!(ApprovalMode::AutoKept.next_with(false), ApprovalMode::AskFirst);
    assert_eq!(ApprovalMode::HandsOff.next_with(false), ApprovalMode::AskFirst, "never stuck in it where it is not offered");
    // the badge names what it answers by itself, and what it does not
    let b = ApprovalMode::HandsOff.badge().unwrap();
    assert!(b.contains("secrets") && b.contains("namespace") && b.contains("files inside the workspace") && b.contains("everything else asks"), "{b}");
    assert_eq!(ApprovalMode::HandsOff.badge_short(), Some("its secrets, its namespace, files inside the workspace"));
    // F-SDK-7501: Ask first answers nothing by itself (no badge); the Auto words name what they answer without asking; only Hands-off has the short form
    assert!(ApprovalMode::AskFirst.badge().is_none() && ApprovalMode::AskFirst.badge_short().is_none());
    for m in [ApprovalMode::AutoSession, ApprovalMode::AutoKept] {
        assert!(m.badge().is_some_and(|b| b.contains("answers safe tools without asking")) && m.badge_short().is_none(), "{m:?}");
    }
}

#[test]
fn a_desk_that_is_not_a_trusted_dev_computer_refuses_hands_off_and_one_that_is_runs_it_like_auto_with_the_same_always_ask_tools() {
    let mut d = MemChatDesk::new();
    d.offer(&[SWITCH_APPROVALS]);
    assert!(!d.hands_off_offered());
    assert_eq!(d.set_approval_mode(ApprovalMode::HandsOff).unwrap_err().sentence(), "Hands-off needs a trusted dev computer.");
    assert_eq!(d.approval(), ApprovalMode::AskFirst);
    d.offer_hands_off(true);
    assert!(d.hands_off_offered());
    d.set_approval_mode(ApprovalMode::HandsOff).unwrap();
    assert!(d.assistant_handle().borrow().audit.iter().any(|l| l == "assistant.approvals handsoff"));
    d.script(vec![Turn::call("a", "note_add", "{}"), Turn::call("b", "chat_approvals_set", "{}"), Turn::say("done")]);
    let mut a = open(&mut d);
    a.send("go").unwrap();
    let ev = a.poll();
    assert!(!asks(&ev, "note_add"), "no card for the safe tool: {ev:?}");
    a.answer("call-1", true, "noted").unwrap();
    assert!(asks(&a.poll(), "chat_approvals_set"), "changing the mode asks in Hands-off too");
    // the trusted switch goes away: the desk drops back to Ask first at once
    d.offer_hands_off(false);
    assert_eq!(d.approval(), ApprovalMode::AskFirst, "Hands-off does not outlive the trusted dev computer switch");
}
