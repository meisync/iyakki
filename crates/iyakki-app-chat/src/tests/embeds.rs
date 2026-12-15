//! F-SDK-3501: the agent line. The host may say, in one line, whether the agent is on for the signed-in account and who changes it (Settings, never the
//! chat). The chat shows that line where the host gives one, and the read-only tool `chat_agent_status` says it; nothing in the chat changes the agent.
//! Ported from the unmerged lane-b2 branch onto the current `ChatDeskPort::agent_line`.

use super::*;
use iyakki_ui_sdk::chatdesk::SWITCH_AGENT;

const LINE: &str = "The agent is on for your account. Settings changes it.";

fn offering() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_AGENT]);
    (host_over(d.clone(), 1280, 720), d)
}

#[test]
fn the_agent_line_is_shown_where_the_host_says_it_and_the_chat_has_no_way_to_change_it() {
    // a host that says nothing: no line on the screen, and the tool says so in a sentence
    let (mut h, d) = offering();
    assert!(!shows(&mut h, LINE));
    call_tool(&mut h, &d, "chat_agent_status", "{}", true);
    assert!(said(&h, "does not say whether the agent is on"), "{:?}", h.app.transcript());
    // a host that says it: the line is drawn and the app hands it out
    d.set_agent_line(Some(LINE));
    let mut h2 = host_over(d.clone(), 1280, 720);
    assert!(!shows(&mut h2, LINE), "D-CHAT-PICK-1: not a line that stays");
    assert_eq!(h2.app.agent_line(), Some(LINE));
    tap(&mut h2, "Agent");
    assert!(h2.app.chat().toasts().iter().any(|t| t == LINE), "the sentence is a toast when the switch is used: {:?}", h2.app.chat().toasts());
    tap(&mut h2, "Agent");
    // asked of that host, the tool answers with the line
    call_tool(&mut h2, &d, "chat_agent_status", "{}", true);
    assert!(said(&h2, LINE), "{:?}", h2.app.transcript());
    // the status is a free read: it asks nothing
    let status = tool_specs().into_iter().find(|t| t.name == "chat_agent_status").unwrap();
    assert!(!status.ask, "a read asks nothing");
}
