use super::*;



#[test]
fn assist_standard_sets_fast_reasoning_correctly() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    let expected = std::env::var("IYAKKI_THINK").is_err();
    assert_eq!(assist.fast_reasoning, expected);
}

#[test]
fn assist_off_sets_think_limit_correctly() {
    let assist = Assist::off();
    assert_eq!(assist.think_limit, Duration::from_secs(60));
}

#[test]
fn assist_off_sets_silence_limit_correctly() {
    let assist = Assist::off();
    assert_eq!(assist.silence_limit, Duration::from_secs(120));
}

#[test]
fn assist_standard_sets_context_groups_to_empty() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    assert_eq!(assist.context_groups, BTreeSet::new());
}

#[test]
fn assist_standard_sets_tool_timeout_cap_to_none() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    assert_eq!(assist.tool_timeout_cap, None);
}

#[test]
fn assist_off_creates_empty_context_groups() {
    let assist = Assist::off();
    assert_eq!(assist.context_groups.len(), 0);
}

#[test]
fn assist_standard_creates_empty_context_groups() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    assert_eq!(assist.context_groups.len(), 0);
}





#[test]
fn assist_off_has_zero_cap_tokens() {
    let assist = Assist::off();
    assert_eq!(assist.cap_tokens, 0);
}

#[test]
fn assist_standard_has_six_thousand_cap_tokens() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    assert_eq!(assist.cap_tokens, 6000);
}

#[test]
fn history_prompt_is_a_record_of_the_chat_then_the_new_message_with_the_tool_steps_clipped() {
    use crate::chat::Message;
    let h = vec![Message::system("SYSTEM TEXT"), Message::user("create a story"), Message::assistant("done, saved"), Message::user("retry")];
    let p = super::history_prompt(&h, "retry");
    assert!(p.contains("Person: create a story") && p.contains("Assistant: done, saved"), "{p}");
    assert!(!p.contains("SYSTEM TEXT"));
    assert_eq!(p.matches("retry").count(), 1, "the new message is not repeated: {p}");
    assert!(p.ends_with("retry"));
    assert_eq!(super::history_prompt(&[Message::user("hi")], "hi"), "hi", "nothing earlier: the message itself");
    let long: Vec<Message> = (0..200).map(|i| Message::user(&format!("{i} {}", "x".repeat(3000)))).collect();
    let p = super::history_prompt(&long, "now");
    assert!(p.chars().count() < 62_000 + 1000 && p.contains("199 xxx") && !p.contains("\nPerson: 0 xxx"), "the latest part is kept, the oldest is cut");
}

/// KI-50901 (Pi 5, 2026-12-20): a turn failed after six tool steps ("kilo took too long"), the person typed "continue" and the model had switched to Claude Code, which
/// answered "this chat has no earlier messages". Two causes: the agent got the chat's record only when its OLD session was lost (a new agent has none to lose), and the
/// record left out the tool traffic. Now the first prompt of a run that resumes nothing is the record, and the record names the tool steps and their results (clipped).
#[test]
fn a_run_that_resumes_nothing_starts_from_the_chat_record_including_the_tool_results() {
    use crate::chat::{Message, ToolCall};
    let call = ToolCall { id: "c1".into(), name: "web_search".into(), args: serde_json::json!({"query": "top 10 news"}) };
    let h = vec![
        Message::system("SYSTEM TEXT"),
        Message::user("top 10 news"),
        Message::assistant_calls("", vec![call.clone()]),
        Message::tool_result(&call, format!("1. Headline one about the harbour\n{}", "z".repeat(5000))),
    ];
    let fresh = || super::history_prompt(&h, "continue");
    // the first prompt: the record (a new agent, or one whose session is gone), not the bare word
    let first = super::first_prompt("continue", None, Some(&fresh));
    assert!(first.contains("Person: top 10 news") && first.contains("web_search") && first.contains("Headline one about the harbour") && first.ends_with("continue"), "{first}");
    assert!(first.contains("Tool result") && !first.contains(&"z".repeat(1500)), "the result is clipped: {}", first.len());
    assert!(!first.contains("SYSTEM TEXT"));
    // a run that resumes its own session sends the message alone; no record when nothing was kept
    assert_eq!(super::first_prompt("continue", Some("sess-1"), Some(&fresh)), "continue");
    assert_eq!(super::first_prompt("continue", None, None), "continue");
}
