//! F-SDK-3500 to F-SDK-3503: the approval modes, the agent switch, Edit (open a file in the editor) and Dictate, each only where the desk offers it, each with
//! a chat tool that asks. The made-up desk and assistant follow the core's rules; nothing here ran against the real core.

use super::*;
use iyakki_ui_sdk::chatdesk::{ApprovalMode, SWITCH_AGENT, SWITCH_APPROVALS, SWITCH_DICTATE, SWITCH_EDIT};
use iyakki_ui_sdk::dictation::MemDictation;

fn chord(h: &mut Host<ChatApp>, c: char) {
    h.key(UiKey::Char(c), Mods::CTRL);
}

fn offering() -> (Host<ChatApp>, MemChatDesk, MemDictation) {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_APPROVALS, SWITCH_AGENT, SWITCH_EDIT, SWITCH_DICTATE]);
    let m = MemDictation::demo();
    d.set_dictation(Some(m.clone()));
    (host_over(d.clone(), 1280, 720), d, m)
}

fn typed(h: &Host<ChatApp>) -> String {
    h.app.chat().input.clone()
}

#[test]
fn the_four_chips_are_drawn_only_where_the_host_offers_them() {
    let (mut h, _) = host();
    let l = h.record();
    for n in ["Approvals: Ask first", "Agent: on", "Edit", "Dictate: off"] {
        assert!(hit_of(&l, n).is_none(), "no chip for what cannot work: {n}: {:?}", names(&l));
    }
    let (mut o, _, _) = offering();
    let l = o.record();
    for n in ["Approvals: Ask first", "Agent: on", "Edit", "Dictate: off"] {
        assert!(hit_of(&l, n).is_some(), "{n}: {:?}", names(&l));
    }
}

#[test]
fn the_mode_badge_names_what_is_answered_without_asking_and_is_gone_in_ask_first() {
    assert_eq!(ApprovalMode::AskFirst.badge(), None);
    assert_eq!(ApprovalMode::AutoSession.badge(), Some("Auto: answers safe tools without asking"));
    assert_eq!(ApprovalMode::AutoKept.badge(), Some("Auto (kept): answers safe tools without asking"));
    let (mut h, _, _) = offering();
    assert!(!shows(&mut h, "without asking"), "Ask first answers nothing by itself");
    tap(&mut h, "Approvals: Ask first");
    assert!(shows(&mut h, "Auto: answers safe tools without asking"), "{:?}", h.record().texts());
    tap(&mut h, "Approvals: Auto-approve safe (this session)");
    assert!(shows(&mut h, "Auto (kept): answers safe tools without asking"));
    assert!(!shows(&mut h, "Auto: answers"), "one badge at a time");
    tap(&mut h, "Approvals: Auto-approve safe (kept)");
    assert!(!shows(&mut h, "without asking"), "back in Ask first the badge is gone");
    // a window that does not offer the mode has neither chip nor badge
    let (mut plain, _) = host();
    assert!(!shows(&mut plain, "without asking"));
}

#[test]
fn the_approvals_chip_goes_through_the_three_modes_and_the_desk_keeps_it() {
    let (mut h, d, _) = offering();
    tap(&mut h, "Approvals: Ask first");
    assert_eq!((h.app.approvals(), d.approval()), (ApprovalMode::AutoSession, ApprovalMode::AutoSession));
    tap(&mut h, "Approvals: Auto-approve safe (this session)");
    assert_eq!(d.approval(), ApprovalMode::AutoKept);
    assert!(has(&mut h, "Approvals: Auto-approve safe (kept)"));
    // a new run of the app finds the kept mode; a session mode would be gone
    let again = ChatApp::new(Box::new(d.clone()));
    assert_eq!(again.approvals(), ApprovalMode::AutoKept);
    tap(&mut h, "Approvals: Auto-approve safe (kept)");
    assert_eq!(d.approval(), ApprovalMode::AskFirst);
    tap(&mut h, "Approvals: Ask first");
    d.end_session();
    assert_eq!(ChatApp::new(Box::new(d.clone())).approvals(), ApprovalMode::AskFirst, "the session mode ended with the session");
    // a core that refuses says why and the chip keeps its words
    d.refuse_approval(Some("An administrator keeps Ask first."));
    tap(&mut h, "Approvals: Auto-approve safe (this session)");
    assert_eq!(h.app.error(), "An administrator keeps Ask first.");
    assert_eq!(h.app.approvals(), ApprovalMode::AutoSession, "the app still shows the mode it had when it asked");
}

#[test]
fn the_mode_changes_nothing_when_the_core_refuses() {
    let (mut h, d, _) = offering();
    d.refuse_approval(Some("An administrator keeps Ask first."));
    tap(&mut h, "Approvals: Ask first");
    assert_eq!((h.app.approvals(), d.approval()), (ApprovalMode::AskFirst, ApprovalMode::AskFirst));
    assert_eq!(h.app.error(), "An administrator keeps Ask first.");
}

#[test]
fn auto_approve_skips_the_card_of_a_safe_tool_but_the_approval_tool_the_agent_tool_and_the_microphone_still_ask() {
    let (mut h, d, m) = offering();
    call_tool(&mut h, &d, "chat_approvals_set", "{\"mode\":\"session\"}", true);
    assert_eq!(h.app.approvals(), ApprovalMode::AutoSession);
    // a safe tool that asks in Ask first runs with no card
    d.script(vec![Turn::call("pasting", "chat_paste", "{}"), Turn::say("ok")]);
    d.set_clipboard(Some("slot"));
    type_in(&mut h, "paste please");
    enter(&mut h);
    assert!(h.app.chat().pending_approval().is_none(), "no card in Auto-approve safe");
    settle(&mut h);
    assert!(typed(&h).contains("slot"), "the tool ran: {:?}", typed(&h));
    assert!(d.assistant_handle().borrow().audit.iter().any(|l| l.contains("chat_paste auto-approved")), "the skipped card is audited");
    // the three that change what the app may do ask in every mode
    for (tool, args) in [("chat_approvals_set", "{\"mode\":\"kept\"}"), ("chat_agent_set", "{\"on\":false}"), ("chat_dictate", "{\"on\":true}")] {
        d.script(vec![Turn::call("changing", tool, args), Turn::say("ok")]);
        type_in(&mut h, "please");
        enter(&mut h);
        assert!(h.app.chat().pending_approval().is_some(), "{tool} asks in every mode");
        key(&mut h, UiKey::Char('n'));
        settle(&mut h);
    }
    assert_eq!((h.app.approvals(), h.app.agent_on(), h.app.dictating(), m.listening()), (ApprovalMode::AutoSession, true, false, false), "denied: nothing changed");
}

#[test]
fn the_approvals_tool_asks_names_the_mode_and_refuses_a_word_it_does_not_know() {
    let (mut h, d, _) = offering();
    assert!(tool_specs().iter().find(|t| t.name == "chat_approvals_set").unwrap().ask);
    call_tool(&mut h, &d, "chat_approvals_set", "{\"mode\":\"kept\"}", false);
    assert_eq!(h.app.approvals(), ApprovalMode::AskFirst, "denied: nothing changed");
    call_tool(&mut h, &d, "chat_approvals_set", "{\"mode\":\"kept\"}", true);
    assert_eq!(d.approval(), ApprovalMode::AutoKept);
    call_tool(&mut h, &d, "chat_approvals_set", "{\"mode\":\"everything\"}", true);
    assert!(said(&h, "the mode is ask, session or kept"), "{:?}", h.app.transcript());
    assert_eq!(d.approval(), ApprovalMode::AutoKept);
    // where the window cannot, the tool says so
    let (mut plain, pd) = host();
    call_tool(&mut plain, &pd, "chat_approvals_set", "{\"mode\":\"session\"}", true);
    assert!(said(&plain, "This window cannot do that.") && pd.approval() == ApprovalMode::AskFirst);
}

#[test]
fn the_agent_chip_and_tool_switch_it_and_an_off_agent_uses_no_tool() {
    let (mut h, d, _) = offering();
    tap(&mut h, "Agent: on");
    assert!(!h.app.agent_on() && !d.switches_on().contains(&SWITCH_AGENT.to_string()));
    assert!(has(&mut h, "Agent: off"));
    d.script(vec![Turn::call("looking", "chat_options", "{}"), Turn::say("I only talk")]);
    type_in(&mut h, "what is on");
    enter(&mut h);
    settle(&mut h);
    assert!(said(&h, "the agent is off"), "{:?}", h.app.transcript());
    // with the agent off the assistant cannot turn it on again: only the person's tap does
    call_tool(&mut h, &d, "chat_agent_set", "{\"on\":true}", true);
    assert!(!h.app.agent_on(), "the assistant has no tools while the agent is off, this one included");
    tap(&mut h, "Agent: off");
    assert!(h.app.agent_on() && d.switches_on().contains(&SWITCH_AGENT.to_string()));
    // the tool asks and turns it off
    assert!(tool_specs().iter().find(|t| t.name == "chat_agent_set").unwrap().ask);
    call_tool(&mut h, &d, "chat_agent_set", "{\"on\":false}", false);
    assert!(h.app.agent_on(), "denied: nothing changed");
    call_tool(&mut h, &d, "chat_agent_set", "{\"on\":false}", true);
    assert!(!h.app.agent_on());
    let (mut plain, pd) = host();
    call_tool(&mut plain, &pd, "chat_agent_set", "{\"on\":false}", true);
    assert!(said(&plain, "This window cannot do that.") && plain.app.agent_on(), "no agent chip, no change");
}

#[test]
fn a_desk_that_refuses_the_agent_switch_says_why_and_nothing_changes() {
    let (mut h, d, _) = offering();
    d.refuse_switch(Some("Your administrator keeps the agent on."));
    tap(&mut h, "Agent: on");
    assert_eq!(h.app.error(), "Your administrator keeps the agent on.");
    assert!(h.app.agent_on());
}

#[test]
fn edit_asks_the_shell_to_open_the_file_through_a_request_and_a_bad_path_never_leaves_the_app() {
    let (mut h, _, _) = offering();
    tap(&mut h, "Edit");
    assert!(h.app.attach_focused() && shows(&mut h, "File to open in the editor"));
    type_in(&mut h, "notes/a.txt");
    tap(&mut h, "Open this file");
    assert_eq!(h.app.take_request(), Some(("edit".to_string(), "open:notes/a.txt".to_string())));
    assert!(h.app.attached().is_empty(), "the file was opened, not attached to the message");
    // Ctrl+E starts the same line, Esc leaves it with nothing asked
    chord(&mut h, 'e');
    assert!(h.app.attach_focused());
    type_in(&mut h, "x.txt");
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.take_request(), None);
    // the File chip afterwards is for the message again
    tap(&mut h, "File");
    assert!(shows(&mut h, "File to send with the message"));
    key(&mut h, UiKey::Esc);
    // a path that climbs out, an empty one and one with a control character are refused with a sentence
    for bad in ["../secret", "a/../../b", "  "] {
        assert!(h.app.open_in_editor(bad).is_err(), "{bad}");
        assert_eq!(h.app.take_request(), None, "{bad}");
    }
    assert!(h.app.open_in_editor("bad\u{7}name").is_err());
    assert!(h.app.open_in_editor(&"x".repeat(400)).is_err());
}

/// F-SDK-8300: where the desk asks the editor itself (the browser tile's `app` door), the app makes NO request for the shell, says what the host answered and
/// shows a refusal as its sentence.
#[test]
fn a_desk_that_asks_the_editor_itself_makes_no_shell_request_and_says_the_answer_or_the_refusal() {
    let (mut h, d, _) = offering();
    d.answer_app(Some(Ok("The editor will open notes/a.txt.".into())));
    tap(&mut h, "Edit");
    type_in(&mut h, "notes/a.txt");
    tap(&mut h, "Open this file");
    assert_eq!(h.app.take_request(), None, "the desk took it");
    assert_eq!(d.asked_apps(), vec![("edit".to_string(), "open:notes/a.txt".to_string())]);
    assert_eq!(h.app.edit_note(), "The editor will open notes/a.txt.");
    assert!(shows(&mut h, "The editor will open notes/a.txt."));
    // a refusal of the host is the red line and no note stays
    d.answer_app(Some(Err("Your account may not use the editor.".into())));
    assert!(h.app.open_in_editor("b.txt").is_err());
    assert_eq!(h.app.error(), "Your account may not use the editor.");
    assert_eq!(h.app.edit_note(), "");
    // a bad path never leaves the app, with or without the desk
    let before = d.asked_apps().len();
    assert!(h.app.open_in_editor("a/../x").is_err());
    assert_eq!(d.asked_apps().len(), before);
}

#[test]
fn the_edit_tool_asks_and_opens_only_where_the_window_can() {
    let (mut h, d, _) = offering();
    assert!(tool_specs().iter().find(|t| t.name == "chat_edit_open").unwrap().ask);
    call_tool(&mut h, &d, "chat_edit_open", "{\"path\":\"/home/x/a.txt\"}", false);
    assert_eq!(h.app.take_request(), None, "denied: nothing asked of the shell");
    call_tool(&mut h, &d, "chat_edit_open", "{\"path\":\"/home/x/a.txt\"}", true);
    assert_eq!(h.app.take_request(), Some(("edit".to_string(), "open:/home/x/a.txt".to_string())));
    let (mut plain, pd) = host();
    call_tool(&mut plain, &pd, "chat_edit_open", "{\"path\":\"a.txt\"}", true);
    assert!(said(&plain, "This window cannot do that.") && plain.app.take_request().is_none());
    chord(&mut plain, 'e');
    assert!(!plain.app.attach_focused(), "no Ctrl+E where there is no Edit");
}

#[test]
fn dictation_puts_what_is_heard_into_the_message_line_through_the_core_and_stops_with_the_chat() {
    let (mut h, _, m) = offering();
    type_in(&mut h, "hello");
    tap(&mut h, "Dictate: off");
    assert!(h.app.dictating() && m.listening() && has(&mut h, "Dictate: on"));
    m.hear("good");
    m.hear("morning");
    tick(&mut h);
    assert_eq!(typed(&h), "hello good morning", "the words come with a space between, after what was typed");
    tick(&mut h);
    assert_eq!(typed(&h), "hello good morning", "heard once");
    assert_eq!(m.audit().iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["dictation.start"]);
    tap(&mut h, "Dictate: on");
    assert!(!h.app.dictating() && !m.listening());
    m.hear("lost");
    tick(&mut h);
    assert!(!typed(&h).contains("lost"));
    // a new chat closes the microphone
    tap(&mut h, "Dictate: off");
    assert!(m.listening());
    h.app.new_conversation();
    assert!(!h.app.dictating() && !m.listening());
}

#[test]
fn dictation_refused_or_failed_says_why_and_nothing_listens() {
    let (mut h, _, m) = offering();
    m.set_allowed(false);
    tap(&mut h, "Dictate: off");
    assert_eq!(h.app.error(), "You have not allowed the microphone for this account.");
    assert!(!h.app.dictating() && !m.listening());
    assert_eq!(m.audit()[0].0, "dictation.denied", "the refusal is audited by the port");
    m.set_allowed(true);
    tap(&mut h, "Dictate: off");
    assert!(h.app.dictating());
    m.fail("The microphone was unplugged.");
    tick(&mut h);
    assert!(!h.app.dictating());
    assert_eq!(h.app.error(), "The microphone was unplugged.");
    // a host that offers dictation but has no port
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_DICTATE]);
    let mut bare = host_over(d, 1280, 720);
    tap(&mut bare, "Dictate: off");
    assert_eq!(bare.app.error(), "This window has no microphone to listen with.");
}

#[test]
fn the_dictate_tool_asks_every_time_and_only_where_the_window_has_a_microphone() {
    let (mut h, d, m) = offering();
    assert!(tool_specs().iter().find(|t| t.name == "chat_dictate").unwrap().ask);
    call_tool(&mut h, &d, "chat_dictate", "{\"on\":true}", false);
    assert!(!m.listening(), "denied: the microphone stays closed");
    call_tool(&mut h, &d, "chat_dictate", "{\"on\":true}", true);
    assert!(m.listening() && h.app.dictating());
    call_tool(&mut h, &d, "chat_dictate", "{\"on\":false}", true);
    assert!(!m.listening());
    let (mut plain, pd) = host();
    call_tool(&mut plain, &pd, "chat_dictate", "{\"on\":true}", true);
    assert!(said(&plain, "This window cannot do that."));
}

#[test]
fn the_switches_tool_says_how_each_of_the_four_stands() {
    let (mut h, d, _) = offering();
    call_tool(&mut h, &d, "chat_switches", "{}", false);
    assert!(said(&h, "Approvals: Ask first; Agent: on; Edit: can open a file; Dictate: off"), "{:?}", h.app.transcript());
    let (mut plain, pd) = host();
    call_tool(&mut plain, &pd, "chat_switches", "{}", false);
    assert!(said(&plain, "Approvals: not offered in this window; Agent: not offered in this window; Edit: not offered in this window; Dictate: not offered in this window"), "{:?}", plain.app.transcript());
}

// ---- F-SDK-3500 to 3503 at three sizes: the four chips are finger-sized and inside the pane, and the offered screen has a golden frame ----------

const CHIPS: [&str; 4] = ["Approvals: Ask first", "Agent: on", "Edit", "Dictate: off"];
const THREE: [(u32, u32); 3] = [(360, 740), (800, 480), (1280, 720)];

#[test]
fn the_four_chips_are_finger_sized_and_inside_the_pane_at_three_sizes_and_text_sizes() {
    for (w, hh) in THREE {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let (mut h, _, _) = offering();
                h.resize(w as f32, hh as f32);
                h.touch = touch;
                h.text_scale = scale;
                let l = h.record();
                for n in CHIPS {
                    let (r, _) = hit_of(&l, n).unwrap_or_else(|| panic!("{n} missing at {w}x{hh}, text x{scale}, touch {touch}: {:?}", names(&l)));
                    assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= hh as f32 + 0.5, "{n} leaves the pane at {w}x{hh}, text x{scale}: {r:?}");
                    if touch {
                        assert!(r.h >= 44.0 - 0.5 && r.w >= 44.0 - 0.5, "{n} is {}x{} on touch at {w}x{hh}, text x{scale}", r.w, r.h);
                    }
                }
            }
        }
    }
}

#[test]
fn the_offered_screen_matches_its_golden_file_at_three_sizes() {
    for (w, hh) in THREE {
        let (mut h, _, _) = offering();
        let text = size(&mut h, w, hh).to_text();
        golden(&format!("modes-offered-{w}x{hh}.txt"), &text);
    }
}

// F-IDE-40: Hands-off on the chip of the chat screen, only where the core says the computer is a trusted dev computer.
fn chip_name(h: &Host<ChatApp>) -> String {
    format!("Approvals: {}", h.app.approvals().label())
}

#[test]
fn the_chip_steps_to_hands_off_only_on_a_trusted_dev_computer_and_the_badge_names_what_it_answers() {
    let (mut h, d, _) = offering();
    // not a trusted dev computer: the three words of before, and no badge
    let mut seen = Vec::new();
    for _ in 0..3 {
        seen.push(h.app.approvals());
        let n = chip_name(&h);
        tap(&mut h, &n);
    }
    assert_eq!((seen, h.app.approvals()), (vec![ApprovalMode::AskFirst, ApprovalMode::AutoSession, ApprovalMode::AutoKept], ApprovalMode::AskFirst), "three words, then back to Ask first");
    assert!(!shows(&mut h, "Answers by itself"), "no badge outside Hands-off");
    // a trusted dev computer: Hands-off follows Auto-approve safe and the cycle ends at Ask first
    d.offer_hands_off(true);
    let mut seen = Vec::new();
    for _ in 0..5 {
        seen.push(h.app.approvals());
        let n = chip_name(&h);
        tap(&mut h, &n);
    }
    assert_eq!(seen, [ApprovalMode::AskFirst, ApprovalMode::AutoSession, ApprovalMode::AutoKept, ApprovalMode::HandsOff, ApprovalMode::AskFirst]);
    // in Hands-off the badge is on the screen, naming what it answers
    for _ in 0..2 {
        let n = chip_name(&h);
        tap(&mut h, &n);
    }
    assert_eq!(h.app.approvals(), ApprovalMode::HandsOff);
    assert!(has(&mut h, "Approvals: Hands-off"));
    assert!(shows(&mut h, "Answers by itself: its secrets, its namespace, files inside the workspace"), "{:?}", names(&h.record()));
}

#[test]
fn the_approvals_tool_takes_handsoff_only_on_a_trusted_dev_computer_and_still_asks() {
    let (mut h, d, _) = offering();
    // asks like the other words; a computer that is not trusted refuses in words and nothing changes
    call_tool(&mut h, &d, "chat_approvals_set", "{\"mode\":\"handsoff\"}", true);
    assert!(said(&h, "Hands-off needs a trusted dev computer."), "{:?}", h.app.transcript());
    assert_eq!(h.app.approvals(), ApprovalMode::AskFirst);
    // denied on a trusted computer: nothing changes
    d.offer_hands_off(true);
    call_tool(&mut h, &d, "chat_approvals_set", "{\"mode\":\"handsoff\"}", false);
    assert_eq!(h.app.approvals(), ApprovalMode::AskFirst, "denied: nothing changed");
    call_tool(&mut h, &d, "chat_approvals_set", "{\"mode\":\"handsoff\"}", true);
    assert_eq!((h.app.approvals(), d.approval()), (ApprovalMode::HandsOff, ApprovalMode::HandsOff));
    assert!(said(&h, "Approvals: Hands-off") && said(&h, "everything else asks"), "the answer names what it covers: {:?}", h.app.transcript());
    // chat_approvals_set itself still asks in Hands-off: the mode is the person's choice
    d.script(vec![Turn::call("again", "chat_approvals_set", "{\"mode\":\"ask\"}"), Turn::say("ok")]);
    type_in(&mut h, "please");
    enter(&mut h);
    assert!(h.app.chat().pending_approval().is_some(), "the approval tool asks in Hands-off too");
    key(&mut h, UiKey::Char('n'));
    settle(&mut h);
    assert_eq!(h.app.approvals(), ApprovalMode::HandsOff);
    // the tool's list names the word
    assert!(tool_specs().iter().find(|t| t.name == "chat_approvals_set").unwrap().description.contains("handsoff"));
}
