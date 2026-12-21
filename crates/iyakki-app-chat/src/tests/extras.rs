//! F-SDK-311, F-SDK-312, F-SDK-313 and F-SDK-1704: the keys of the CHAT screen (Ctrl+C, Ctrl+V and the rest), the hover on the list of chats, the switches My
//! documents and Read aloud (offered only where the desk can do them), the age and the tool calls of an earlier conversation, an earlier conversation that is
//! still running, and the tile's first-heartbeat opening.

use super::*;
use iyakki_ui_sdk::chatdesk::{SWITCH_DOCUMENTS, SWITCH_READ_ALOUD};
use iyakki_ui_sdk::voice::MemVoice;

fn chord(h: &mut Host<ChatApp>, c: char) {
    h.key(UiKey::Char(c), Mods::CTRL);
}

fn offering() -> (Host<ChatApp>, MemChatDesk, MemVoice) {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_DOCUMENTS, SWITCH_READ_ALOUD]);
    let v = MemVoice::demo();
    d.set_voice(Some(v.clone()));
    (host_over(d.clone(), 1280, 720), d, v)
}

fn answered(h: &mut Host<ChatApp>, d: &MemChatDesk, text: &str) {
    d.script(vec![Turn::say(text)]);
    type_in(h, "tell me");
    enter(h);
    settle(h);
}

// ---- F-SDK-313: the keys

#[test]
fn the_app_asks_for_every_key_and_for_the_pointer_over_its_list() {
    let (h, _) = host();
    assert!(h.app.wants_all_keys() && h.app.wants_hover());
}

#[test]
fn ctrl_c_copies_the_answer_and_ctrl_v_pastes_the_copy_slot_into_the_message() {
    let (mut h, d) = host();
    answered(&mut h, &d, "it is noon");
    // the line has the keys: the chord is still the chord, not a letter typed into the line
    chord(&mut h, 'c');
    assert_eq!(d.clipboard().as_deref(), Some("it is noon"));
    assert!(h.app.copied() && h.app.input().is_empty());
    d.set_clipboard(Some("from the slot"));
    chord(&mut h, 'v');
    assert_eq!(h.app.input(), "from the slot");
    assert!(h.app.chat().wants_keyboard(), "the line has the keys after a paste");
    // the clipboard refuses: one red line, nothing lost
    d.refuse_clipboard(Some("The copy slot is locked."));
    chord(&mut h, 'v');
    assert_eq!(h.app.error(), "The copy slot is locked.");
    assert_eq!(h.app.input(), "from the slot");
    // Ctrl+C with no answer yet copies nothing and says nothing
    let (mut fresh, fd) = host();
    chord(&mut fresh, 'c');
    assert!(fd.clipboard().is_none() && fresh.app.error().is_empty());
}

#[test]
fn ctrl_n_p_w_and_d_do_what_their_buttons_do_and_a_letter_with_alt_is_not_a_chord() {
    let (mut h, d, _) = offering();
    answered(&mut h, &d, "hello");
    chord(&mut h, 'n');
    assert_eq!(d.conversations(), ["chat-1", "chat-2"], "a new conversation of its own name");
    assert!(h.app.chat().entries.is_empty());
    chord(&mut h, 'p');
    assert_eq!(h.app.chooser_open(), Some(true), "the model chooser opens");
    key(&mut h, UiKey::Esc);
    assert!(h.app.chats_shown());
    chord(&mut h, 'w');
    assert!(!h.app.chats_shown());
    assert!(!h.app.documents_on());
    chord(&mut h, 'd');
    assert!(h.app.documents_on() && d.switches_on() == [SWITCH_DOCUMENTS], "kept through the desk");
    // Alt with a letter is not ours, and neither is an unknown chord
    h.key(UiKey::Char('n'), Mods { alt: true, ..Mods::NONE });
    chord(&mut h, 'z');
    assert_eq!(d.conversations().len(), 2);
    // a host without documents ignores Ctrl+D
    let (mut plain, pd) = host();
    chord(&mut plain, 'd');
    assert!(!plain.app.documents_on() && pd.switches_on().is_empty());
}

#[test]
fn a_chord_inside_the_line_for_names_or_a_file_is_not_a_command_and_page_keys_scroll() {
    let (mut h, d) = host();
    tap(&mut h, "File");
    assert!(h.app.attach_focused());
    chord(&mut h, 'n');
    assert_eq!(d.conversations().len(), 1, "no new chat from inside a line");
    key(&mut h, UiKey::Esc);
    // page keys: with the line focused and without it
    d.script((0..20).map(|i| Turn::say(&format!("answer {i}"))).collect());
    for i in 0..20 {
        type_in(&mut h, &format!("q{i}"));
        enter(&mut h);
    }
    key(&mut h, UiKey::PageUp);
    assert!(h.app.chat().scroll_back_lines() >= 10, "a page back");
    key(&mut h, UiKey::PageDown);
    assert_eq!(h.app.chat().scroll_back_lines(), 0);
    key(&mut h, UiKey::PageUp);
    key(&mut h, UiKey::End);
    assert_eq!(h.app.chat().scroll_back_lines(), 0, "End is the newest line");
}

// ---- F-SDK-1704: My documents and Read aloud

#[test]
fn a_switch_has_a_chip_only_where_the_host_offers_it() {
    let (mut h, _) = host();
    let l = h.record();
    assert!(hit_of(&l, "My documents").is_none() && hit_of(&l, "Read aloud").is_none(), "no chip for what cannot work: {:?}", names(&l));
    let (mut o, _, _) = offering();
    let l = o.record();
    assert!(hit_of(&l, "My documents").is_some() && hit_of(&l, "Read aloud").is_some(), "{:?}", names(&l));
}

#[test]
fn my_documents_is_kept_through_the_desk_and_goes_with_the_message_and_what_was_asked() {
    let (mut h, d, _) = offering();
    tap(&mut h, "My documents");
    assert!(checked_is(&mut h, "My documents", true) && d.switches_on() == [SWITCH_DOCUMENTS]);
    type_in(&mut h, "what is the deploy key");
    enter(&mut h);
    let p = d.prepared().unwrap();
    assert!(p.documents && p.question == "what is the deploy key", "{p:?}");
    // a desk that refuses says why and the chip keeps its state
    d.refuse_switch(Some("Documents are locked."));
    tap(&mut h, "My documents");
    assert_eq!(h.app.error(), "Documents are locked.");
    assert!(h.app.documents_on());
}

#[test]
fn the_start_of_the_app_finds_the_switches_the_person_kept() {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_DOCUMENTS, SWITCH_READ_ALOUD]);
    let mut desk = d.clone();
    desk.set_switch(SWITCH_READ_ALOUD, true).unwrap();
    let h = host_over(d, 800, 480);
    assert!(h.app.read_aloud_on() && !h.app.documents_on());
}

#[test]
fn read_aloud_reads_each_finished_answer_stops_when_a_message_goes_or_it_is_turned_off() {
    let (mut h, d, v) = offering();
    tap(&mut h, "Read aloud");
    assert!(h.app.read_aloud_on());
    answered(&mut h, &d, "It is noon. It is sunny.");
    let calls = v.calls();
    assert!(calls.iter().any(|c| c.starts_with("read_start 24 chars local 1.00 from 0")), "{calls:?}");
    assert!(v.audit().iter().any(|(a, _)| a == "voice.read"), "the port wrote the audit line");
    // the next message stops what is being read
    type_in(&mut h, "and tomorrow");
    enter(&mut h);
    assert!(v.calls().iter().any(|c| c == "read_stop"), "{:?}", v.calls());
    settle(&mut h);
    // turned off: what is being read stops, and the next answer is not read
    let before = v.calls().iter().filter(|c| c.starts_with("read_start")).count();
    tap(&mut h, "Read aloud");
    assert!(!h.app.read_aloud_on());
    answered(&mut h, &d, "Something else.");
    assert_eq!(v.calls().iter().filter(|c| c.starts_with("read_start")).count(), before, "off: nothing is read");
}

#[test]
fn read_aloud_says_why_it_cannot_read_and_never_reads_what_failed() {
    // no sound output
    let (mut h, d, v) = offering();
    v.set_output(Err("There is no sound output."));
    tap(&mut h, "Read aloud");
    answered(&mut h, &d, "Hello there.");
    assert_eq!(h.app.error(), "There is no sound output.");
    assert!(!v.calls().iter().any(|c| c.starts_with("read_start")));
    // no voice set up
    let (mut h, d, _) = offering();
    d.set_voice(Some(MemVoice::no_voices()));
    tap(&mut h, "Read aloud");
    answered(&mut h, &d, "Hello there.");
    assert!(h.app.error().contains("No reading voice"), "{}", h.app.error());
    // the person has no right to the voice: the port's audit line says so
    let (mut h, d, v) = offering();
    v.set_allowed(false);
    tap(&mut h, "Read aloud");
    answered(&mut h, &d, "Hello there.");
    assert_eq!(h.app.error(), "Your account may not use the voice.");
    assert!(v.audit().iter().any(|(a, _)| a == "voice.denied"));
    // a desk with no voice at all
    let (mut h, d, _) = offering();
    d.set_voice(None);
    tap(&mut h, "Read aloud");
    answered(&mut h, &d, "Hello there.");
    assert_eq!(h.app.error(), "This window has no voice to read with.");
}

#[test]
fn the_tools_for_the_two_switches_ask_first_and_say_what_this_window_offers() {
    let specs = tool_specs();
    for name in ["chat_documents_set", "chat_read_aloud_set"] {
        assert!(specs.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no tool {name}")).ask, "{name} changes something, so it asks");
    }
    assert!(!specs.iter().find(|t| t.name == "chat_switches").unwrap().ask, "the read tool does not ask");
    let (mut h, d, _) = offering();
    call_tool(&mut h, &d, "chat_documents_set", "{\"on\":true}", false);
    assert!(!h.app.documents_on(), "denied: nothing changed");
    call_tool(&mut h, &d, "chat_documents_set", "{\"on\":true}", true);
    assert!(h.app.documents_on() && checked_is(&mut h, "My documents", true), "the screen shows what the tool did");
    call_tool(&mut h, &d, "chat_read_aloud_set", "{\"on\":true}", true);
    assert!(h.app.read_aloud_on());
    call_tool(&mut h, &d, "chat_switches", "{}", false);
    assert!(said(&h, "My documents: on; Read aloud: on"), "{:?}", h.app.transcript());
    // where the window does not offer them, the tool says so and changes nothing
    let (mut plain, pd) = host();
    call_tool(&mut plain, &pd, "chat_documents_set", "{\"on\":true}", true);
    assert!(said(&plain, "This window cannot do that."), "{:?}", plain.app.transcript());
    assert!(!plain.app.documents_on() && pd.switches_on().is_empty());
    call_tool(&mut plain, &pd, "chat_switches", "{}", false);
    assert!(said(&plain, "not offered in this window"), "{:?}", plain.app.transcript());
}

// ---- F-SDK-1704: the list of chats with age and tool calls; hover

#[test]
fn an_earlier_conversation_says_how_long_ago_and_how_many_tool_calls_when_the_host_knows() {
    let d = MemChatDesk::new();
    d.set_now(100_000);
    d.add_run_at("r2", "completed", "an hour old", 100_000 - 3_700, 2, &["you: an hour old"]);
    d.add_run_at("r1", "failed", "a day old", 100_000 - 90_000, 1, &["you: a day old"]);
    d.add_run("r0", "completed", "no date", &["you: no date"]);
    let mut h = host_over(d.clone(), 1280, 720);
    // F-SDK-5701: a row of the tree is one line; the chat under the cursor is written out in full under the tree (the filter field has the keys first)
    tap(&mut h, "Filter chats");
    key(&mut h, UiKey::Down);
    key(&mut h, UiKey::Down); // the chat "an hour old", under the group Completed
    assert!(shows(&mut h, "completed \u{b7} 1 h ago"), "{:?}", h.record().texts());
    key(&mut h, UiKey::Down);
    key(&mut h, UiKey::Down);
    key(&mut h, UiKey::Down); // "a day old", under Failed
    assert!(shows(&mut h, "failed \u{b7} 1 day ago \u{b7} 1 tool call"), "singular for one: {:?}", h.record().texts());
    assert!(h.record().texts().iter().any(|t| *t == "completed"), "no date and no calls: the status alone");
    // the same words for the assistant's list tool (Esc gives the keys back to the message line first)
    key(&mut h, UiKey::Esc);
    call_tool(&mut h, &d, "chat_earlier_list", "{}", false);
    assert!(said(&h, "r2: completed: an hour old \u{b7} 1 h ago \u{b7} 2 tool calls"), "{:?}", h.app.transcript());
    // a host that does not say the date shows no age
    let e = MemChatDesk::new();
    e.add_run_at("r9", "completed", "undated", 5, 0, &["you: undated"]);
    let mut g = host_over(e, 1280, 720);
    assert!(!shows(&mut g, "ago") && shows(&mut g, "completed"));
}

#[test]
fn the_list_of_chats_lights_the_row_under_the_pointer() {
    let d = MemChatDesk::new();
    d.add_run("r1", "completed", "first question", &["you: first question"]);
    let mut h = host_over(d, 1280, 720);
    let hover = Look::default().theme.card_hover;
    let lit = |l: &DisplayList| l.ops.iter().filter(|o| matches!(o, Op::RoundRect(_, _, c) if *c == hover)).count();
    let l = h.record();
    assert_eq!(lit(&l), 0, "no pointer yet");
    let (r, _) = hit_of(&l, "first question").expect("the row");
    h.mouse(r.x + r.w / 2.0, r.y + r.h / 2.0, Phase::Move, 1);
    assert_eq!(lit(&h.record()), 1, "the row under the pointer is lit");
    h.pointer_left();
    assert_eq!(lit(&h.record()), 0);
}

// ---- F-SDK-311: an earlier conversation that is still running

#[test]
fn an_earlier_conversation_that_is_still_running_is_read_again_until_it_ends() {
    let d = MemChatDesk::new();
    d.add_run("r1", "running", "a long job", &["you: a long job", "working on it"]);
    let mut h = host_over(d.clone(), 800, 480);
    tap(&mut h, "Earlier");
    tap(&mut h, "a long job");
    assert_eq!(h.app.status_word(), "running");
    assert!(said(&h, "working on it") && !said(&h, "all done"));
    // the run goes on: its lines grow, and the screen follows without a tap
    d.update_run("r1", "running", &["you: a long job", "working on it", "halfway"]);
    for _ in 0..20 {
        tick(&mut h);
    }
    assert!(said(&h, "halfway") && h.app.status_word() == "running");
    // it ends: the last lines come and the word is how it ended
    d.update_run("r1", "completed", &["you: a long job", "working on it", "halfway", "all done"]);
    for _ in 0..20 {
        tick(&mut h);
    }
    assert!(said(&h, "all done"));
    assert_eq!(h.app.status_word(), "completed");
    // and it is not read again after that
    let reads = d.calls().iter().filter(|c| *c == "open_run r1").count();
    for _ in 0..60 {
        tick(&mut h);
    }
    assert_eq!(d.calls().iter().filter(|c| *c == "open_run r1").count(), reads);
    // a conversation that had ended when it was opened is never followed
    let e = MemChatDesk::new();
    e.add_run("r2", "completed", "old", &["you: old", "done"]);
    let mut g = host_over(e.clone(), 800, 480);
    tap(&mut g, "Earlier");
    tap(&mut g, "old");
    let before = e.calls().len();
    for _ in 0..60 {
        tick(&mut g);
    }
    assert!(e.calls()[before..].iter().all(|c| !c.starts_with("open_run")), "{:?}", e.calls());
}

// ---- F-SDK-312: the tile opens its conversation at the first heartbeat

#[test]
fn a_deferred_app_asks_the_desk_what_it_offers_at_the_first_heartbeat_not_while_it_is_made() {
    use iyakki_ui_sdk::chatdesk::{SWITCH_AGENT, SWITCH_APPROVALS};
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_APPROVALS, SWITCH_AGENT]);
    let app = ChatApp::deferred(Box::new(d.clone()));
    assert!(app.offered().is_empty(), "a tile asks nothing of its host while the module is made: {:?}", app.offered());
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    tick(&mut h);
    assert_eq!(h.app.offered(), [SWITCH_APPROVALS, SWITCH_AGENT], "the offers are read with the first heartbeat");
}

#[test]
fn a_deferred_app_opens_its_conversation_at_the_first_heartbeat_not_while_it_is_made() {
    let d = MemChatDesk::new();
    let app = ChatApp::deferred(Box::new(d.clone()));
    assert!(d.assistant_handle().borrow().audit.is_empty(), "nothing is asked of the core while the module is made");
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    tick(&mut h);
    assert_eq!(d.assistant_handle().borrow().audit, ["assistant.open chat-1"]);
    tick(&mut h);
    assert_eq!(d.assistant_handle().borrow().audit.len(), 1, "once");
    assert!(has(&mut h, "Model: default"), "the model and role chips show after the first heartbeat");
}

// ---- KI-40301 (F-SDK-8996): Esc closes the Find bar first and does not leave the chat

#[test]
fn esc_with_the_find_bar_open_closes_only_the_bar_and_a_second_esc_leaves_the_chat() {
    let (mut h, d) = host();
    answered(&mut h, &d, "the quick brown fox");
    // the bar open and empty
    chord(&mut h, 'f');
    assert!(h.app.chat().search_open());
    assert!(matches!(key(&mut h, UiKey::Esc), Flow::Stay), "Esc with the bar open stays in the chat");
    assert!(!h.app.chat().search_open(), "and closes the bar");
    // the bar open with a query and matches lit
    chord(&mut h, 'f');
    type_in(&mut h, "fox");
    assert!(h.app.chat().search_open());
    assert!(matches!(key(&mut h, UiKey::Esc), Flow::Stay));
    assert!(!h.app.chat().search_open());
    // no bar open: Esc does what it did
    assert!(matches!(key(&mut h, UiKey::Esc), Flow::Back), "an Esc with no bar open leaves the chat");
}
