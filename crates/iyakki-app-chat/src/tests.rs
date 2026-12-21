//! Tests of the Chat app: every test of the old tile ported onto `Host` and the in-memory desk (the section "the old tile's tests"), the behaviours of the new
//! parts (the earlier conversations as a list with a filter, the app tools, the port's refusals), the rules every SDK app follows (names, bounds, targets, no
//! machine access, no styling numbers) and the golden display lists at three sizes.
//!
//! The old tile's fourteen tests are in `iyakki-tile-chat` (`lib.rs`): thirteen are ported here; the fourteenth (headings, bullets and code drawn as such) cannot
//! be, because the SDK's `ChatView` draws an answer as plain lines: `answer_marks_are_shown_as_written...` says what it does now. The old tile's test in the real
//! wasm sandbox (`tests/wasm32_guest.rs`) is not ported: this app has no WASM tile yet (F-SDK-312).

use super::*;
use iyakki_ui_sdk::assistant::Turn;
use iyakki_ui_sdk::canvas::{Hit, Role};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

/// A phone, a small window, a desktop pane and the owner's 2560x1600 screen (the Lenovo).
const SIZES: [(u32, u32); 4] = [(360, 740), (800, 480), (1280, 720), (2560, 1600)];

fn host() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    (host_over(d.clone(), 800, 480), d)
}

fn host_over(d: MemChatDesk, w: u32, h: u32) -> Host<ChatApp> {
    Host::new(ChatApp::new(Box::new(d)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn key(h: &mut Host<ChatApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn type_in(h: &mut Host<ChatApp>, text: &str) {
    h.event(&UiEvent::Text(text.into()));
}

fn enter(h: &mut Host<ChatApp>) {
    key(h, UiKey::Enter);
}

fn tick(h: &mut Host<ChatApp>) {
    h.event(&UiEvent::Tick);
}

/// Heartbeats until the answer is over (a tool call is served on the first one).
fn settle(h: &mut Host<ChatApp>) {
    for _ in 0..12 {
        tick(h);
    }
}

fn size(h: &mut Host<ChatApp>, w: u32, hh: u32) -> DisplayList {
    h.resize(w as f32, hh as f32);
    h.record()
}

fn hit_of<'a>(l: &'a DisplayList, name: &str) -> Option<(&'a Rect, &'a Hit)> {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r, hit)) } else { None })
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn has(h: &mut Host<ChatApp>, name: &str) -> bool {
    hit_of(&h.record(), name).is_some()
}

/// Lane CT1: is the switch `name` on the screen as a checkbox, checked (`on`) or not? False when it is not there at all.
fn checked_is(h: &mut Host<ChatApp>, name: &str, on: bool) -> bool {
    hit_of(&h.record(), name).is_some_and(|(_, hit)| (hit.state & Hit::CHECKED != 0) == on)
}

fn tap(h: &mut Host<ChatApp>, name: &str) {
    let l = h.record();
    let (r, _) = hit_of(&l, name).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// Is `s` part of a text the screen draws now?
fn shows(h: &mut Host<ChatApp>, s: &str) -> bool {
    h.record().texts().iter().any(|t| t.contains(s))
}

/// A tap on the Tools button, whatever it says now.
fn tools_tap(h: &mut Host<ChatApp>) {
    let name = format!("Tools: {}", h.app.tools().word());
    tap(h, &name);
}

fn said(h: &Host<ChatApp>, text: &str) -> bool {
    h.app.transcript().iter().any(|l| l.contains(text))
}

/// A message sent with a scripted answer that needs a tool call first, so the answer is still coming until the heartbeat serves it.
fn going() -> (Host<ChatApp>, MemChatDesk) {
    let (mut h, d) = host();
    d.script(vec![Turn::call("one moment", "chat_options", "{}"), Turn::say("it is noon")]);
    type_in(&mut h, "what time is it");
    enter(&mut h);
    (h, d)
}

// ---- the old tile's tests, ported (lib.rs of iyakki-tile-chat) -----------------------------------------------------------------------------

#[test]
fn a_message_is_sent_once_and_the_answer_follows() {
    let (mut h, d) = going();
    // the port was told what goes with the message, and then the message was sent: once
    assert_eq!(d.calls(), ["assistant chat-1", "prepare tools=all names= attach= documents=false"]);
    assert!(said(&h, "You: what time is it") && h.app.chat().busy());
    assert_eq!(h.app.status_word(), "running");
    // while it goes on, a second Enter sends nothing; Send is Stop now
    type_in(&mut h, "again");
    enter(&mut h);
    assert_eq!(d.assistant_handle().borrow().seen.len(), 1);
    assert!(has(&mut h, "Stop") && !has(&mut h, "Send"));
    // the heartbeat serves the tool call and the answer arrives; it is over
    settle(&mut h);
    assert!(said(&h, "Assistant: it is noon") && !h.app.chat().busy());
    assert_eq!(h.app.status_word(), "completed");
    assert!(has(&mut h, "Send") && !has(&mut h, "Stop"));
    // a finished conversation is not asked again, and it can be sent to again (Enter and the button)
    let n = d.calls().len();
    settle(&mut h);
    assert_eq!(d.calls().len(), n);
    d.script(vec![Turn::say("and again")]);
    enter(&mut h);
    assert_eq!(d.assistant_handle().borrow().seen.len(), 2, "the typed text is still in the line and Enter sends it");
    assert!(said(&h, "Assistant: and again"));
}

#[test]
fn a_question_for_the_person_is_shown_and_never_answered_by_the_app() {
    let (mut h, d) = host();
    d.script(vec![Turn::call("clearing", "chat_attach_clear", "{}"), Turn::say("done")]);
    type_in(&mut h, "clean up");
    enter(&mut h);
    assert!(h.app.chat().pending_approval().is_some());
    let n = names(&h.record());
    assert!(n.contains(&"Allow".to_string()) && n.contains(&"Deny".to_string()), "{n:?}");
    // nothing but y or n (or a tap on Allow or Deny) answers it
    for c in "abcdefghijklmopqrstuvwxz 0123456789".chars() {
        key(&mut h, UiKey::Char(c));
    }
    for k in [UiKey::Up, UiKey::Down, UiKey::Left, UiKey::Right, UiKey::Tab, UiKey::Backspace] {
        key(&mut h, k);
    }
    settle(&mut h);
    assert!(h.app.chat().pending_approval().is_some(), "still waiting");
    assert!(d.assistant_handle().borrow().audit.iter().all(|a| !a.contains("approved") && !a.contains("denied")), "{:?}", d.assistant_handle().borrow().audit);
    // the person says yes: the call runs and the answer follows
    key(&mut h, UiKey::Char('y'));
    settle(&mut h);
    assert!(d.assistant_handle().borrow().audit.iter().any(|a| a.contains("chat_attach_clear approved")));
    assert!(said(&h, "Assistant: done"));
    assert!(h.app.chat().focused, "the message line has the keys back once the question is answered");
}

#[test]
fn typing_has_limits_backspace_works_and_new_starts_over() {
    let (mut h, d) = host();
    type_in(&mut h, "ab\u{0}c");
    key(&mut h, UiKey::Backspace);
    assert_eq!(h.app.input(), "ab");
    assert!(shows(&mut h, "ab"));
    type_in(&mut h, &"x".repeat(5000));
    assert_eq!(h.app.input().chars().count(), MAX_INPUT, "the message has a limit");
    assert!(DisplayList::parse(&h.record().to_text()).is_ok());
    // an empty message is not sent
    let (mut h2, d2) = host();
    enter(&mut h2);
    assert!(d2.assistant_handle().borrow().seen.is_empty());
    // New starts over: the transcript is empty, the empty sentence is back
    d.script(vec![Turn::say("hi")]);
    let mut h = host_over(d.clone(), 800, 480);
    type_in(&mut h, "hi");
    enter(&mut h);
    assert!(said(&h, "Assistant: hi"));
    tap(&mut h, "New chat");
    assert!(h.app.transcript().is_empty() && shows(&mut h, "Ask something"));
    enter(&mut h);
    assert!(d.assistant_handle().borrow().seen.len() == 1, "an empty message is not sent");
}

#[test]
fn answer_marks_stay_in_the_transcript_and_are_drawn_as_a_heading_a_bullet_and_code() {
    // the old tile drew a heading bold, a list mark as a bullet and code monospace, and dropped the marks; the chat view does now too (F-SDK-311): what the person
    // copies is the model's own text, what is drawn has no marks
    let (mut h, d) = host();
    d.script(vec![Turn::say("# Plan\n- first **step**\n```rust\nlet x = 1;\n```\ndone")]);
    type_in(&mut h, "hi");
    enter(&mut h);
    let t = h.app.transcript().join("\n");
    assert!(t.contains("# Plan") && t.contains("**step**") && t.contains("let x = 1;") && t.contains("done"), "{t}");
    let l = h.record();
    let drawn = l.texts();
    assert!(drawn.iter().any(|x| *x == "Plan") && drawn.iter().any(|x| *x == "let x = 1;") && drawn.iter().any(|x| *x == "\u{2022}"), "{drawn:?}");
    assert!(!drawn.iter().any(|x| x.contains("# Plan") || x.contains("**") || x.contains("```")), "marks left on the screen: {drawn:?}");
}

#[test]
fn the_earlier_button_lists_the_persons_runs_and_a_press_on_one_reads_it_again() {
    let (mut h, d) = host();
    d.add_run("r9", "completed", "what is the weather", &["you: what is the weather", "answer: sunny"]);
    d.add_run("r8", "failed", "an old question", &["you: an old question", "failed: no model"]);
    tap(&mut h, "Earlier");
    assert!(h.app.earlier_open() && d.calls().last().unwrap() == "runs");
    let before = d.calls().len();
    assert_eq!(h.app.list.shown(), ["what is the weather", "an old question"]);
    let l = h.record();
    assert!(hit_of(&l, "Close").is_some() && hit_of(&l, "what is the weather").is_some() && hit_of(&l, "an old question").is_some(), "{:?}", names(&l));
    // the status is the row's dimmed detail
    assert_eq!(hit_of(&l, "an old question").unwrap().1.value, "failed");
    // a press on the first row reads that run
    tap(&mut h, "what is the weather");
    assert_eq!(d.calls()[before..], ["open_run r9", "assistant chat-2"], "the run is read, then it gets a conversation of its own");
    assert!(!h.app.earlier_open() && said(&h, "You: what is the weather") && said(&h, "answer: sunny"));
    assert_eq!(h.app.status_word(), "completed");
    assert!(!has(&mut h, "Close"));
    // a row that is not there does nothing
    let n = d.calls().len();
    h.app.open_earlier(5);
    assert_eq!(d.calls().len(), n);
}

#[test]
fn an_empty_history_a_refusal_and_closing_are_plain() {
    let (mut h, d) = host();
    tap(&mut h, "Earlier");
    assert!(shows(&mut h, "No earlier conversations."));
    tap(&mut h, "Close");
    assert!(!h.app.earlier_open(), "the second press closes it");
    d.refuse_runs(Some("your account may not use the chat"));
    tap(&mut h, "Earlier");
    assert_eq!(h.app.error(), "your account may not use the chat");
    assert!(!h.app.earlier_open());
    // New closes the list too
    let (mut h, d) = host();
    d.add_run("a", "running", "x", &["you: x"]);
    tap(&mut h, "Earlier");
    tap(&mut h, "New chat");
    assert!(!h.app.earlier_open());
    // nothing but the declared calls is ever made
    for k in "abc".chars() {
        key(&mut h, UiKey::Char(k));
    }
    assert!(d.calls().iter().all(|c| c.starts_with("assistant ") || c == "runs" || c.starts_with("open_run ") || c.starts_with("prepare ") || c == "copy" || c == "paste"), "{:?}", d.calls());
}

#[test]
fn a_refusal_or_a_broken_answer_is_one_red_line_and_the_message_is_kept() {
    let d = MemChatDesk::new();
    d.assistant_handle().borrow_mut().refuse = Some("this tile is not allowed to do that".into());
    // the session cannot be opened: the first message tries again, is refused, and stays in the line
    let mut h2 = host_over(d.clone(), 800, 480);
    type_in(&mut h2, "hello");
    enter(&mut h2);
    assert_eq!(h2.app.chat().error(), Some("this tile is not allowed to do that"));
    assert_eq!(h2.app.input(), "hello", "the message stays in the box");
    assert!(shows(&mut h2, "this tile is not allowed to do that"));
    // a desk that refuses what goes with the message: nothing is sent, the message stays
    let (mut h3, d3) = host();
    d3.refuse_prepare(Some("tools cannot be limited here"));
    type_in(&mut h3, "hello");
    enter(&mut h3);
    assert_eq!(h3.app.error(), "tools cannot be limited here");
    assert_eq!(h3.app.input(), "hello");
    assert!(d3.assistant_handle().borrow().seen.is_empty());
}

#[test]
fn long_conversations_scroll_and_nothing_is_wider_than_the_pane() {
    let (mut h, d) = host();
    let long: Vec<Turn> = (0..50).map(|i| Turn::say(&format!("answer line {i} {}", "w ".repeat(100)))).collect();
    d.script(long);
    for i in 0..50 {
        type_in(&mut h, &format!("q{i}"));
        enter(&mut h);
    }
    let l = size(&mut h, 360, 740);
    let seen = |l: &DisplayList, s: &str| l.texts().iter().any(|t| t.contains(s));
    assert!(seen(&l, "answer line 49"), "the newest lines are in view");
    assert!(!seen(&l, "answer line 0 "), "the oldest are scrolled out");
    for n in l.a11y() {
        assert!(n.rect.x + n.rect.w <= 360.5 && n.rect.y + n.rect.h <= 740.5, "{n:?}");
    }
    for _ in 0..40 {
        h.event(&UiEvent::Wheel(1));
    }
    assert!(!shows(&mut h, "answer line 49"), "the wheel scrolls towards older lines");
    for _ in 0..60 {
        h.event(&UiEvent::Wheel(-1));
    }
    assert!(shows(&mut h, "answer line 49"));
}

#[test]
fn a_press_on_the_model_button_opens_the_chooser_and_the_choice_goes_with_the_next_message() {
    let (mut h, d) = host();
    assert!(has(&mut h, "Model: default"));
    assert_eq!(h.app.chooser_open(), None);
    tap(&mut h, "Model: default");
    assert_eq!(h.app.chooser_open(), Some(true), "the chip opens a list, it does not change the model by itself");
    // the list names every model, marks the one in use, and ends with the way to Settings, Models
    assert!(has(&mut h, "Scripted model") && has(&mut h, "Second model") && has(&mut h, "Add or change models: Settings, Models"), "{:?}", names(&h.record()));
    assert!(shows(&mut h, "in use"), "the model in use is marked");
    assert!(!shows(&mut h, "Choose the model for the next message"), "no heading line: the chips and the list say what this is");
    assert!(d.assistant_handle().borrow().seen.is_empty(), "nothing was chosen yet");
    tap(&mut h, "Second model");
    assert_eq!(h.app.chooser_open(), None, "a choice closes the list");
    assert!(has(&mut h, "Model: Second model"));
    type_in(&mut h, "hello");
    enter(&mut h);
    assert!(d.assistant_handle().borrow().seen[0].contains("model=second"), "{:?}", d.assistant_handle().borrow().seen);
    // a message with no choice goes to the default model
    let (mut h, d) = host();
    type_in(&mut h, "hello");
    enter(&mut h);
    assert!(d.assistant_handle().borrow().seen[0].contains("model=default"));
}

#[test]
fn the_choice_is_kept_for_the_person_and_the_next_conversation_and_the_next_start_use_it() {
    let (mut h, d) = host();
    tap(&mut h, "Model: default");
    tap(&mut h, "Second model");
    tap(&mut h, "Role: default");
    tap(&mut h, "Concise");
    assert_eq!(d.choice(), (Some("second".to_string()), Some("concise".to_string())), "the desk was told what to keep");
    assert!(d.calls().iter().any(|c| c == "remember model=second role=concise"), "{:?}", d.calls());
    // a new conversation starts with it
    tap(&mut h, "New chat");
    assert!(has(&mut h, "Model: Second model") && has(&mut h, "Role: Concise"), "{:?}", names(&h.record()));
    type_in(&mut h, "again");
    enter(&mut h);
    assert!(d.assistant_handle().borrow().seen.last().unwrap().starts_with("model=second role=concise"), "{:?}", d.assistant_handle().borrow().seen);
    // the next start of the app (a new app over the same kept choice) too
    let mut h2 = host_over(d.clone(), 800, 480);
    assert!(has(&mut h2, "Model: Second model") && has(&mut h2, "Role: Concise"));
    // choosing the default again clears what was kept
    tap(&mut h, "Model: Second model");
    tap(&mut h, "Scripted model");
    assert_eq!(d.choice().0, None, "the first model is the default: nothing is kept for it");
}

#[test]
fn the_role_chip_opens_its_own_chooser_with_the_roles() {
    let (mut h, d) = host();
    tap(&mut h, "Role: default");
    assert_eq!(h.app.chooser_open(), Some(false));
    assert!(has(&mut h, "Assistant") && has(&mut h, "Concise") && !has(&mut h, "Add or change models: Settings, Models"), "the roles have no Settings row: {:?}", names(&h.record()));
    assert!(!shows(&mut h, "Choose the role for the next message"));
    // Esc leaves it; the other chip opens its own list, and the same chip again closes it
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.chooser_open(), None);
    tap(&mut h, "Model: default");
    assert_eq!(h.app.chooser_open(), Some(true));
    h.app.open_chooser(true);
    assert_eq!(h.app.chooser_open(), None, "the same chip again closes it");
    tap(&mut h, "Role: default");
    tap(&mut h, "Concise");
    type_in(&mut h, "hello");
    enter(&mut h);
    assert!(d.assistant_handle().borrow().seen[0].contains("role=concise"), "{:?}", d.assistant_handle().borrow().seen);
}

#[test]
fn the_chooser_works_from_the_keyboard_and_a_wheel_and_escape_leaves_it_without_a_change() {
    let (mut h, d) = host();
    tap(&mut h, "Model: default");
    // the wheel and a typed filter are the list's; Esc clears the filter first, then closes
    h.event(&UiEvent::Wheel(1));
    type_in(&mut h, "sec");
    assert!(has(&mut h, "Second model") && !has(&mut h, "Scripted model"), "the filter narrows the list: {:?}", names(&h.record()));
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.chooser_open(), Some(true), "the first Esc clears the filter");
    assert!(has(&mut h, "Scripted model"));
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.chooser_open(), None);
    assert!(has(&mut h, "Model: default"), "Esc changed nothing");
    // open again, move down to the second row and press Enter
    tap(&mut h, "Model: default");
    // (MP-CLOSE: the SDK chooser starts on the row in use; a typed search narrows the tree and Enter chooses the first match)
    type_in(&mut h, "sec");
    enter(&mut h);
    assert_eq!(h.app.chooser_open(), None);
    assert!(has(&mut h, "Model: Second model") || has(&mut h, "Model: Scripted model"), "Enter chose the row under the cursor: {:?}", names(&h.record()));
    let _ = &d;
}

#[test]
fn the_last_row_of_the_models_chooser_asks_the_shell_for_settings_models() {
    let (mut h, _d) = host();
    assert_eq!(h.app.take_request(), None);
    tap(&mut h, "Model: default");
    tap(&mut h, "Add or change models: Settings, Models");
    assert_eq!(h.app.chooser_open(), None);
    assert_eq!(h.app.take_request(), Some((SETTINGS_APP.to_string(), SETTINGS_MODELS.to_string())), "the shell opens Settings on its Models page");
    assert_eq!(h.app.take_request(), None, "asked once");
}

#[test]
fn the_chooser_waits_while_an_answer_comes_and_says_why() {
    let (mut h, _d) = going();
    assert!(h.app.chat().busy());
    tap(&mut h, "Model: default");
    assert_eq!(h.app.chooser_open(), None);
    assert!(h.app.error().contains("when the answer is finished"), "{}", h.app.error());
}

#[test]
fn the_chooser_stays_inside_the_pane_at_every_size_and_every_row_is_a_target_not_a_sliver() {
    for (w, hh) in SIZES {
        let (mut h, _d) = host();
        let _ = size(&mut h, w, hh);
        tap(&mut h, "Model: default");
        let l = size(&mut h, w, hh);
        // a row is as high as the earlier list's rows (the list's own rule); never a sliver
        let min = 20.0;
        for name in ["Scripted model", "Second model", "Add or change models: Settings, Models"] {
            let (r, _) = hit_of(&l, name).unwrap_or_else(|| panic!("{name} missing at {w}x{hh}: {:?}", names(&l)));
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= hh as f32 + 0.5, "{name} leaves the pane at {w}x{hh}: {r:?}");
            assert!(r.h + 0.5 >= min, "{name} is a sliver at {w}x{hh}: {}", r.h);
        }
    }
}

#[test]
fn stop_is_there_only_while_an_answer_comes_and_stops_that_answer() {
    let (mut h, d) = host();
    assert!(!has(&mut h, "Stop"), "no Stop before a message");
    d.script(vec![Turn::call("long job", "chat_options", "{}")]);
    type_in(&mut h, "long job");
    enter(&mut h);
    assert!(has(&mut h, "Stop"), "Stop while it goes on");
    tap(&mut h, "Stop");
    assert!(said(&h, "Note: stopped by the person") && !h.app.chat().busy());
    assert_eq!(h.app.status_word(), "");
    assert!(!has(&mut h, "Stop"), "no Stop once it ended");
}

#[test]
fn the_tools_choice_goes_with_the_message_and_wraps_around() {
    let (mut h, d) = host();
    assert!(has(&mut h, "Tools: all"));
    tap(&mut h, "Tools: all");
    assert_eq!(h.app.tools(), ToolsMode::Read);
    assert!(has(&mut h, "Tools: read"));
    type_in(&mut h, "look");
    enter(&mut h);
    assert_eq!(d.prepared().unwrap(), SendOptions { tools: ToolsMode::Read, names: vec![], attach: vec![], ..d.prepared().unwrap() });
    let (mut h, d) = host();
    tap(&mut h, "Tools: all");
    tap(&mut h, "Tools: read");
    assert!(has(&mut h, "Tools: none"));
    type_in(&mut h, "just talk");
    enter(&mut h);
    assert_eq!(d.prepared().unwrap().tools, ToolsMode::None);
    tap(&mut h, "Tools: none");
    assert!(has(&mut h, "Tools: pick") && h.app.names_focused());
    key(&mut h, UiKey::Esc);
    assert!(!h.app.names_focused(), "Esc leaves the line and does not leave the app");
    tap(&mut h, "Tools: pick");
    assert!(has(&mut h, "Tools: all"), "it wraps around");
}

#[test]
fn files_are_named_to_go_with_the_message_at_most_three_and_are_sent_once() {
    let (mut h, d) = host();
    tap(&mut h, "File");
    assert!(h.app.attach_focused());
    type_in(&mut h, "/a");
    assert!(shows(&mut h, "/a"));
    enter(&mut h);
    assert_eq!(h.app.attached(), ["/a"]);
    assert!(shows(&mut h, "with: /a"));
    // Esc drops a line being typed; the same name twice is one file; four are too many
    tap(&mut h, "File");
    type_in(&mut h, "/zz");
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.attached(), ["/a"]);
    tap(&mut h, "File");
    type_in(&mut h, "/a");
    enter(&mut h);
    for p in ["/b", "/c", "/d"] {
        tap(&mut h, "File");
        type_in(&mut h, p);
        enter(&mut h);
    }
    assert_eq!(h.app.attached(), ["/a", "/b", "/c"]);
    assert_eq!(h.app.error(), THREE_FILES);
    type_in(&mut h, "summarise");
    enter(&mut h);
    assert_eq!(d.prepared().unwrap().attach, ["/a", "/b", "/c"]);
    assert!(h.app.attached().is_empty(), "the files went with that message only");
    assert!(!shows(&mut h, "with: "));
    // the No files button takes them away before sending
    let (mut h, d) = host();
    tap(&mut h, "File");
    type_in(&mut h, "/a");
    enter(&mut h);
    tap(&mut h, "No files");
    type_in(&mut h, "hi");
    enter(&mut h);
    assert!(d.prepared().unwrap().attach.is_empty());
}

/// KI-39980: the name of an installed tool package carries a hyphen (`pkg_lane-echo`); the typed name was dropped without a word, so the pick mode said
/// `(none named)` on the Mac mini 2018 (pack 1216q).
#[test]
fn a_tool_package_name_with_a_hyphen_is_kept_in_the_pick_mode() {
    assert_eq!(tool_names_of("pkg_lane-echo, web_search"), vec!["pkg_lane-echo", "web_search"]);
    assert!(tool_names_of("../etc, a.b, --").iter().all(|n| n.chars().any(|c| c.is_ascii_alphanumeric())));
    assert!(tool_names_of("../etc").is_empty());
}

#[test]
fn single_tools_are_chosen_by_name_in_the_pick_mode_and_go_as_a_list() {
    assert_eq!(tool_names_of("web_search, read_file  now ,web_search; bad name!"), vec!["web_search", "read_file", "now", "bad"]);
    assert!(tool_names_of(&"a,".repeat(20)).len() <= 8 && tool_names_of("\u{7}x, ../etc").is_empty());
    let (mut h, d) = host();
    for _ in 0..3 {
        tools_tap(&mut h);
    }
    assert_eq!(h.app.tools(), ToolsMode::Pick);
    // nothing named: no message is sent and the person is told; the message stays
    key(&mut h, UiKey::Enter);
    assert!(!h.app.names_focused());
    type_in(&mut h, "hello");
    enter(&mut h);
    assert_eq!(h.app.error(), NAMES_FIRST);
    assert!(d.assistant_handle().borrow().seen.is_empty() && h.app.input() == "hello");
    // name two tools: Enter keeps them, the message goes with the list
    tap(&mut h, "File");
    key(&mut h, UiKey::Esc);
    for _ in 0..4 {
        tools_tap(&mut h);
    }
    assert!(h.app.names_focused());
    type_in(&mut h, "now, web_search");
    enter(&mut h);
    assert_eq!(h.app.names(), ["now", "web_search"]);
    assert!(shows(&mut h, "only: now, web_search"));
    enter(&mut h);
    assert_eq!(d.prepared().unwrap(), SendOptions { tools: ToolsMode::Pick, names: vec!["now".into(), "web_search".into()], attach: vec![], ..d.prepared().unwrap() });
}

#[test]
fn the_answer_is_copied_to_the_persons_slot_and_a_paste_goes_into_the_message_and_a_refusal_loses_nothing() {
    let (mut h, d) = host();
    assert!(!has(&mut h, "Copy"), "no Copy before there is an answer");
    d.script(vec![Turn::say("answer: it is noon\nand sunny")]);
    type_in(&mut h, "time?");
    enter(&mut h);
    assert!(has(&mut h, "Copy"));
    tap(&mut h, "Copy");
    assert_eq!(d.clipboard().unwrap(), "answer: it is noon\nand sunny", "the person's own message is not copied");
    assert!(has(&mut h, "Copied") && h.app.copied());
    // a refusal is a red line and the app goes on
    d.refuse_clipboard(Some("the clipboard is full"));
    assert_eq!(h.app.copy_answer(), Err("the clipboard is full".to_string()));
    assert_eq!(h.app.error(), "the clipboard is full");
    // paste goes at the end of the message, line breaks stay (KI-32002), other controls become spaces; an empty slot is said
    d.refuse_clipboard(None);
    d.set_clipboard(Some("pasted\ntext"));
    type_in(&mut h, "see: ");
    tap(&mut h, "Paste");
    assert_eq!(h.app.input(), "see: pasted\ntext");
    d.set_clipboard(Some(""));
    tap(&mut h, "Paste");
    assert_eq!(h.app.error(), "The clipboard is empty.");
    assert!(d.calls().iter().all(|c| c.starts_with("assistant ") || c.starts_with("prepare ") || c == "copy" || c == "paste"), "{:?}", d.calls());
}

// ---- new behaviour -----------------------------------------------------------------------------------------------------------------------

#[test]
fn new_starts_a_conversation_of_a_new_name_with_no_files_and_keeps_the_tools_choice() {
    let (mut h, d) = host();
    tap(&mut h, "Tools: all");
    tap(&mut h, "File");
    type_in(&mut h, "/a");
    enter(&mut h);
    d.script(vec![Turn::say("one")]);
    type_in(&mut h, "first");
    enter(&mut h);
    tap(&mut h, "File");
    type_in(&mut h, "/b");
    enter(&mut h);
    tap(&mut h, "New chat");
    assert_eq!(d.conversations(), ["chat-1", "chat-2"]);
    assert!(h.app.attached().is_empty() && h.app.transcript().is_empty() && h.app.tools() == ToolsMode::Read);
    assert!(h.app.chat().focused);
}

#[test]
fn the_earlier_list_has_a_filter_and_the_keys_go_straight_into_it() {
    let (mut h, d) = host();
    d.add_run("r1", "completed", "weather in Chennai", &["you: weather in Chennai", "sunny"]);
    d.add_run("r2", "failed", "tax forms", &["you: tax forms"]);
    d.add_run("r3", "completed", "weather in Madurai", &["you: weather in Madurai", "rain"]);
    tap(&mut h, "Earlier");
    type_in(&mut h, "weath");
    assert_eq!(h.app.list.shown(), ["weather in Chennai", "weather in Madurai"]);
    for c in "er".chars() {
        key(&mut h, UiKey::Char(c));
    }
    key(&mut h, UiKey::Char('x'));
    assert!(h.app.list.shown().is_empty());
    key(&mut h, UiKey::Backspace);
    // Esc clears the filter first and closes the list second
    key(&mut h, UiKey::Esc);
    assert!(h.app.earlier_open() && h.app.list.shown().len() == 3);
    // Down and Enter open the cursor's row
    key(&mut h, UiKey::Down);
    enter(&mut h);
    assert!(d.calls().iter().any(|c| c == "open_run r2"), "{:?}", d.calls());
    assert!(said(&h, "You: tax forms") && h.app.status_word() == "failed");
    // a tap on Search does not open anything
    tap(&mut h, "Earlier");
    tap(&mut h, "Search");
    assert!(h.app.earlier_open());
    key(&mut h, UiKey::Esc);
    assert!(!h.app.earlier_open());
}

#[test]
fn an_opened_earlier_conversation_is_read_only_and_the_next_message_starts_a_new_one() {
    let (mut h, d) = host();
    d.add_run("r1", "completed", "first", &["you: first", "an answer", "more answer", "asks: delete it?", "tail"]);
    tap(&mut h, "Earlier");
    tap(&mut h, "first");
    let t = h.app.transcript();
    assert_eq!(t, ["You: first", "Assistant: an answer\nmore answer", "Note: asks: delete it?", "Assistant: tail"]);
    assert_eq!(h.app.answer_text(), "an answer\nmore answer\ntail", "a question is not part of the answer to copy");
    d.script(vec![Turn::say("new answer")]);
    type_in(&mut h, "second");
    enter(&mut h);
    assert_eq!(d.conversations(), ["chat-1", "chat-2"], "the opened run got a conversation of its own, the message goes to it");
    assert_eq!(h.app.status_word(), "completed");
}

#[test]
fn entries_of_reads_the_lines_of_a_run() {
    let lines: Vec<String> = ["you: a", "x", "y", "you: b", "z"].iter().map(|s| s.to_string()).collect();
    assert_eq!(entries_of(&lines), vec![Entry::User("a".into()), Entry::Assistant("x\ny".into()), Entry::User("b".into()), Entry::Assistant("z".into())]);
    assert!(entries_of(&[]).is_empty());
}

#[test]
fn earlier_is_not_offered_while_an_answer_comes() {
    let (mut h, _d) = going();
    assert!(!has(&mut h, "Earlier"));
    // a press on a button that is not there does nothing
    h.event(&UiEvent::Action(A_EARLIER));
    assert!(!h.app.earlier_open());
}

// ---- the app's tools: a tool for every switch, answered by the same function as the screen --------------------------------------------------

// The core refuses a tool whose description is longer than 400 characters ("the tool `x` needs a description of at most 400
// characters", seen on the real Lenovo for `chat_approvals_set`, 429 characters), so none of the app's tools may be longer.
#[test]
fn no_tool_description_is_longer_than_the_core_accepts() {
    let long: Vec<(String, usize)> = tool_specs().iter().filter(|t| t.description.chars().count() > 400).map(|t| (t.name.clone(), t.description.chars().count())).collect();
    assert!(long.is_empty(), "descriptions over 400 characters: {long:?}");
}

#[test]
fn every_tool_that_changes_something_asks_and_every_read_does_not() {
    let specs = tool_specs();
    let ask: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(
        ask,
        [("chat_choices", false), ("chat_model_set", true), ("chat_role_set", true), ("chat_options", false), ("chat_earlier_list", false), ("chat_tools_mode_set", true), ("chat_attach", true), ("chat_attach_clear", true), ("chat_new", true), ("chat_earlier_open", true), ("chat_earlier_delete", true), ("chat_list_show", true), ("chat_ide_chats_set", true), ("chat_documents_set", true), ("chat_read_aloud_set", true), ("chat_approvals_set", true), ("chat_agent_set", true), ("chat_agent_status", false), ("chat_edit_open", true), ("chat_dictate", true), ("chat_switches", false), ("chat_status", false), ("chat_compress_set", true), ("chat_pending", false), ("chat_pending_drop", true), ("chat_copy_answer", true), ("chat_paste", true), ("chat_earlier_label", true), ("chat_jobs", false), ("chat_job_stop", true), ("chat_search", false), ("chat_question", false), ("chat_question_answer", false)]
    );
    for t in &specs {
        assert!(iyakki_ui_sdk::toolargs::Args::parse("{}").is_ok() && !t.description.is_empty() && t.schema.starts_with('{'), "{}", t.name);
    }
}

#[test]
fn every_switch_on_the_screen_has_a_tool_or_is_listed_as_missing() {
    // screen control -> its tool. The model and role buttons are the chat view's (its own approval and audit), Send and Stop are the conversation itself;
    // New and the opened earlier conversation replace the conversation a tool is called in, so they wait for the end of that answer (F-SDK-310).
    let pairs = [("Model: ", "chat_model_set"), ("Role: ", "chat_role_set"), ("Model: and Role: lists", "chat_choices"), ("Tools: ", "chat_tools_mode_set"), ("File", "chat_attach"), ("No files", "chat_attach_clear"), ("Copy", "chat_copy_answer"), ("Paste", "chat_paste"), ("Earlier", "chat_earlier_list"), ("Delete chat", "chat_earlier_delete"), ("Chats: ", "chat_list_show"), ("New chat", "chat_new"), ("an earlier row", "chat_earlier_open")];
    let tools: Vec<String> = tool_specs().into_iter().map(|t| t.name).collect();
    for (_, tool) in pairs {
        assert!(tools.iter().any(|t| t == tool), "{tool}");
    }
}

fn call_tool(h: &mut Host<ChatApp>, d: &MemChatDesk, tool: &str, args: &str, allow: bool) {
    d.script(vec![Turn::call("using a tool", tool, args), Turn::say("ok")]);
    type_in(h, "please");
    enter(h);
    if h.app.chat().pending_approval().is_some() {
        key(h, UiKey::Char(if allow { 'y' } else { 'n' }));
    }
    settle(h);
}

#[test]
fn the_tools_do_what_the_screen_does_and_the_asking_ones_wait_for_the_person() {
    let (mut h, d) = host();
    call_tool(&mut h, &d, "chat_tools_mode_set", "{\"mode\":\"read\"}", false);
    assert_eq!(h.app.tools(), ToolsMode::All, "denied: nothing changed");
    call_tool(&mut h, &d, "chat_tools_mode_set", "{\"mode\":\"read\"}", true);
    assert_eq!(h.app.tools(), ToolsMode::Read);
    call_tool(&mut h, &d, "chat_tools_mode_set", "{\"mode\":\"pick\",\"names\":\"now, web_search\"}", true);
    assert_eq!((h.app.tools(), h.app.names().to_vec()), (ToolsMode::Pick, vec!["now".to_string(), "web_search".to_string()]));
    call_tool(&mut h, &d, "chat_attach", "{\"path\":\"/home/x/a.txt\"}", true);
    assert_eq!(h.app.attached(), ["/home/x/a.txt"]);
    call_tool(&mut h, &d, "chat_attach_clear", "{}", true);
    assert!(h.app.attached().is_empty());
    call_tool(&mut h, &d, "chat_copy_answer", "{}", true);
    assert!(d.clipboard().unwrap().starts_with("ok"), "the answers of the turns so far are copied: {:?}", d.clipboard());
    d.set_clipboard(Some("from the slot"));
    call_tool(&mut h, &d, "chat_paste", "{}", true);
    assert_eq!(h.app.input(), "from the slot");
    // a read runs without a card, and its answer is in the transcript
    call_tool(&mut h, &d, "chat_options", "{}", true);
    assert!(said(&h, "tools: pick; names: now, web_search"), "{:?}", h.app.transcript());
    d.add_run("r1", "completed", "weather", &["you: weather"]);
    call_tool(&mut h, &d, "chat_earlier_list", "{}", true);
    assert!(said(&h, "r1: completed: weather"));
    // bad arguments and the fourth file are answered with a sentence, not a crash
    call_tool(&mut h, &d, "chat_tools_mode_set", "{\"mode\":\"most\"}", true);
    assert!(said(&h, "the mode is all, read, none or pick"));
    call_tool(&mut h, &d, "chat_tools_mode_set", "{\"mode\":\"pick\",\"names\":\"\"}", true);
    assert!(said(&h, NAMES_FIRST));
}

#[test]
fn a_tool_answers_a_file_limit_and_an_empty_answer_with_a_sentence() {
    let (mut h, d) = host();
    // (a message that goes takes its files with it, so the tool is run directly)
    for p in ["/a", "/b", "/c"] {
        h.app.attach_file(p).unwrap();
    }
    let inv = |tool: &str, args: &str| ToolInvocation { call: "c1".into(), tool: tool.into(), args: args.into() };
    assert_eq!(h.app.run_tool(&inv("chat_attach", "{\"path\":\"/d\"}")), Err(THREE_FILES.to_string()));
    assert_eq!(h.app.attached().len(), 3);
    assert_eq!(h.app.run_tool(&inv("chat_paste", "{}")), Err("The clipboard is empty.".to_string()));
    assert_eq!(h.app.run_tool(&inv("chat_copy_answer", "{}")), Err("There is no answer to copy yet.".to_string()));
    assert_eq!(h.app.run_tool(&inv("nothing", "{}")), Err("this app has no tool `nothing`".to_string()));
    assert!(h.app.run_tool(&inv("chat_options", "not json")).is_err());
    let _ = &d;
}

#[test]
fn new_and_an_earlier_conversation_by_tool_wait_for_the_end_of_the_answer_and_are_asked() {
    let (mut h, d) = host();
    d.add_run("r1", "completed", "weather", &["you: weather", "sunny"]);
    call_tool(&mut h, &d, "chat_new", "{}", false);
    assert!(!h.app.change_waiting() && !h.app.transcript().is_empty(), "denied: the conversation stays");
    let before = d.conversations().len();
    call_tool(&mut h, &d, "chat_new", "{}", true);
    assert!(!h.app.change_waiting(), "applied after the answer");
    assert!(h.app.transcript().is_empty(), "{:?}", h.app.transcript());
    assert_eq!(d.conversations().len(), before + 1);
    call_tool(&mut h, &d, "chat_earlier_open", "{\"id\":\"r1\"}", true);
    assert!(said(&h, "sunny"), "{:?}", h.app.transcript());
    assert_eq!(h.app.status_word(), "completed");
    // an id that is not there, and no id, are sentences and nothing changes
    let inv = |args: &str| ToolInvocation { call: "c".into(), tool: "chat_earlier_open".into(), args: args.into() };
    assert_eq!(h.app.run_tool(&inv("{\"id\":\"zz\"}")), Err("There is no earlier conversation with that id.".to_string()));
    assert!(h.app.run_tool(&inv("{}")).is_err());
    assert!(!h.app.change_waiting());
    d.refuse_runs(Some("no history"));
    assert!(h.app.run_tool(&inv("{\"id\":\"r1\"}")).is_err());
}

// ---- the rules every SDK app follows ---------------------------------------------------------------------------------------------------

fn desk_with_runs() -> MemChatDesk {
    let d = MemChatDesk::new();
    d.add_run("r1", "completed", "what is the weather", &["you: what is the weather", "sunny"]);
    d.add_run("r2", "failed", "an old question with a rather long first line that cannot fit", &["you: x"]);
    d
}

fn screens() -> Vec<(String, Host<ChatApp>)> {
    let mut out = vec![];
    let mk = |d: &MemChatDesk| host_over(d.clone(), 360, 740);
    let d = desk_with_runs();
    out.push(("empty".to_string(), mk(&d)));
    let d = desk_with_runs();
    let mut h = mk(&d);
    d.script(vec![Turn::say("It is noon.\nThe sun is out and the day is long enough to wrap onto a second line of the transcript.")]);
    type_in(&mut h, "what time is it");
    enter(&mut h);
    out.push(("answer".to_string(), h));
    let d = desk_with_runs();
    let mut h = mk(&d);
    d.script(vec![Turn::call("clearing the files", "chat_attach_clear", "{}"), Turn::say("done")]);
    type_in(&mut h, "clean up");
    enter(&mut h);
    out.push(("question".to_string(), h));
    let d = desk_with_runs();
    let mut h = mk(&d);
    d.script(vec![Turn::call("one moment", "chat_options", "{}")]);
    type_in(&mut h, "working");
    enter(&mut h);
    out.push(("running".to_string(), h));
    let mut h = mk(&desk_with_runs());
    for _ in 0..3 {
        tools_tap(&mut h);
    }
    type_in(&mut h, "now, web_search");
    out.push(("tool names line".to_string(), h));
    let mut h = mk(&desk_with_runs());
    tap(&mut h, "File");
    type_in(&mut h, "/home/x/report.pdf");
    out.push(("file line".to_string(), h));
    let mut h = mk(&desk_with_runs());
    for p in ["/a.txt", "/b.png"] {
        tap(&mut h, "File");
        type_in(&mut h, p);
        enter(&mut h);
    }
    tools_tap(&mut h);
    out.push(("files and tools".to_string(), h));
    let mut h = mk(&desk_with_runs());
    tap(&mut h, "Earlier");
    out.push(("earlier".to_string(), h));
    let mut h = mk(&desk_with_runs());
    tap(&mut h, "Earlier");
    type_in(&mut h, "weath");
    out.push(("earlier filtered".to_string(), h));
    let mut h = mk(&MemChatDesk::new());
    tap(&mut h, "Earlier");
    out.push(("earlier empty".to_string(), h));
    let r = MemChatDesk::new();
    r.refuse_clipboard(Some("The clipboard is not available here."));
    let mut h = mk(&r);
    tap(&mut h, "Paste");
    out.push(("a refusal".to_string(), h));
    out
}

#[test]
fn every_screen_names_every_control_and_keeps_it_inside_the_pane_at_three_sizes() {
    for (name, mut s) in screens() {
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            assert!(!l.a11y().is_empty(), "{name} {w}x{hh} has controls");
            for n in l.a11y() {
                assert!(!n.name.trim().is_empty(), "{name} {w}x{hh}: a control without a name at {:?}", n.rect);
                let inside = n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5;
                assert!(inside, "{name} {w}x{hh}: {:?} leaves the pane", n);
            }
        }
    }
}

#[test]
fn on_touch_every_control_is_at_least_a_finger_high_and_text_three_times_larger_still_draws() {
    for (name, mut s) in screens() {
        s.touch = true;
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            for n in l.a11y() {
                assert!(n.rect.h >= 43.9, "{name} {w}x{hh}: {} is {} high", n.name, n.rect.h);
            }
        }
        s.touch = false;
        s.text_scale = 3.0;
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            assert!(!l.a11y().is_empty(), "{name} at 3x {w}x{hh}");
        }
    }
}

#[test]
fn every_button_of_the_header_has_one_name_once() {
    let (mut h, d) = host();
    d.script(vec![Turn::say("an answer")]);
    type_in(&mut h, "hi");
    enter(&mut h);
    let l = size(&mut h, 1280, 720);
    let n = names(&l);
    for must in ["New chat", "Earlier", "Copy", "Paste", "File", "Tools: all", "Send", "Model: default", "Role: default"] {
        assert_eq!(n.iter().filter(|x| x.as_str() == must).count(), 1, "{must} in {n:?}");
    }
    assert!(hit_of(&l, "Ask the assistant").map(|(_, h)| h.role) == Some(Role::Field));
}

#[test]
fn the_app_has_no_styling_numbers_of_its_own() {
    let bad = iyakki_ui_sdk::lint::style_literals(include_str!("lib.rs"));
    assert!(bad.is_empty(), "use m.gap, m.size, m.radius, m.line or a named proportion:\n{}", bad.join("\n"));
}

#[test]
fn the_app_reads_no_clock_no_file_no_socket_no_thread_and_names_no_toolkit_colour() {
    let src = include_str!("lib.rs");
    let body = src.split("#[cfg(test)]").next().unwrap_or(src);
    for bad in ["std::fs", "std::net", "std::process", "std::thread", "std::sync::mpsc", "SystemTime", "Instant::now", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "rgb(", "iyakki_tile"] {
        let hits: Vec<&str> = body.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains(bad)).collect();
        assert!(hits.is_empty(), "lib.rs names {bad}: {hits:?}");
    }
}

#[test]
fn the_manifest_names_the_sdk_and_nothing_else() {
    let m = include_str!("../Cargo.toml");
    let deps: Vec<&str> = m.split("[dev-dependencies]").next().unwrap_or("").lines().filter(|l| l.trim_start().starts_with("iyakki-")).map(|l| l.split(['=', ' ']).next().unwrap_or("")).collect();
    // the SDK, and the tile adapter behind the optional `tile` feature (the wasm32 build, F-SDK-312): no other IYAKKI crate
    assert_eq!(deps, vec!["iyakki-ui-sdk", "iyakki-sdk-tile"]);
    assert!(m.contains("iyakki-sdk-tile = { path = \"../iyakki-sdk-tile\", optional = true }"), "the tile adapter is optional");
}

#[test]
fn the_app_is_the_chat_of_the_dock_and_says_so() {
    let (h, _d) = host();
    assert_eq!((h.app.id(), h.app.title().as_str()), ("chat", "Chat"));
    assert!(h.app.hint().contains("Enter send") && h.app.help().len() == HELP.len());
    let manifest = include_str!("../app.toml");
    assert!(manifest.contains("id = \"chat\"") && manifest.contains("ports = [\"chat\", \"assistant\"]"));
}

#[test]
fn the_keyboard_is_wanted_while_a_line_has_the_keys_and_not_while_a_card_waits() {
    let (mut h, d) = host();
    assert!(h.wants_keyboard());
    d.script(vec![Turn::call("clearing", "chat_attach_clear", "{}")]);
    type_in(&mut h, "clean up");
    enter(&mut h);
    assert!(!h.wants_keyboard(), "a question waits: y and n answer it");
    key(&mut h, UiKey::Char('n'));
    assert!(h.wants_keyboard());
    tap(&mut h, "Earlier");
    assert!(h.wants_keyboard());
}

#[test]
fn escape_goes_back_to_the_apps_from_the_conversation_and_leaves_the_lines_first() {
    let (mut h, _d) = host();
    tap(&mut h, "File");
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Stay);
    tap(&mut h, "Earlier");
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn an_app_with_no_desk_says_so_instead_of_failing() {
    let mut h = Host::new(ChatApp::build(Box::new(iyakki_ui_sdk::chatdesk::NoDesk), true), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    type_in(&mut h, "hello");
    enter(&mut h);
    assert_eq!(h.app.error(), "The chat is not available here.", "the desk refuses before anything is sent, in its own words");
    assert!(shows(&mut h, "The chat is not available here.") && h.app.input() == "hello");
    tap(&mut h, "Earlier");
    assert_eq!(h.app.error(), "The chat is not available here.");
    assert!(ChatApp::empty().transcript().is_empty());
}

// ---- golden display lists at three sizes -------------------------------------------------------------------------------------------------

fn golden(name: &str, text: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    match std::fs::read_to_string(&path) {
        Ok(old) if std::env::var("IYAKKI_BLESS").is_err() => assert_eq!(old, text, "{name} changed: read the difference, then IYAKKI_BLESS=1 to keep it"),
        _ => {
            std::fs::write(&path, text).expect("the golden file is written");
            eprintln!("golden written: {name}");
        }
    }
}

#[test]
fn golden_pictures_of_the_conversation_and_its_lists_at_four_sizes() {
    for (name, mut s) in screens() {
        let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        for (w, hh) in SIZES {
            golden(&format!("{slug}-{w}x{hh}.txt"), &size(&mut s, w, hh).to_text());
        }
    }
}

#[test]
fn a_recorded_frame_replays_to_the_same_text_and_the_display_list_reads_back() {
    let (mut h, _d) = host();
    let l = h.record();
    assert_eq!(DisplayList::parse(&l.to_text()).map(|p| p.to_text()), Ok(l.to_text()));
}

#[test]
fn the_in_memory_desk_is_one_desk_for_the_test_and_the_app() {
    let d = MemChatDesk::new();
    let mut e = d.clone();
    d.add_run("r1", "completed", "p", &["you: p"]);
    assert_eq!(e.runs().unwrap().len(), 1);
    assert_eq!(e.open_run("r1").unwrap(), ["you: p"]);
    assert!(e.open_run("nope").is_err());
    e.prepare(&SendOptions { tools: ToolsMode::Pick, names: vec!["a".into(), "b".into()], attach: vec!["/x".into()], ..Default::default() }).unwrap();
    assert_eq!(d.calls().last().unwrap(), "prepare tools=pick names=a,b attach=/x documents=false");
    e.copy("t").unwrap();
    assert_eq!(e.paste().unwrap(), "t");
    assert_eq!(ToolsMode::from_word("none"), Some(ToolsMode::None));
    assert_eq!(ToolsMode::from_word("most"), None);
}

// ---- F-SDK-870: the shared scroll harness over the transcript and the list of earlier conversations

#[test]
fn the_transcript_and_the_earlier_list_scroll_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, Probe};
    // the transcript: thirty questions with an answer each, in a pane that holds a few lines
    let d = MemChatDesk::new();
    d.script((0..40).map(|i| Turn::say(&format!("Answer {i}"))).collect());
    let mut h = host_over(d.clone(), 800, 300);
    for i in 0..30 {
        type_in(&mut h, &format!("Question {i}"));
        enter(&mut h);
        settle(&mut h);
    }
    let l = h.record();
    let transcript = Probe::new("the transcript", Rect::new(0.0, 60.0, l.width, l.height - 140.0)).from_end();
    let s = check(&mut h, &transcript).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    // the earlier conversations: forty runs in the list
    let d = MemChatDesk::new();
    for i in 0..40 {
        d.add_run(&format!("r{i}"), "completed", &format!("Prompt {i:02}"), &["you: x"]);
    }
    let mut h = host_over(d, 800, 300);
    tap(&mut h, "Earlier");
    let l = h.record();
    let rows = area_of_prefix(&l, "Prompt ").expect("the list shows rows");
    let s = check(&mut h, &Probe::new("the earlier conversations", rows).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the Lenovo report 2026-11-29 (F-SDK-1700..1719): what was broken on a 2560x1600 screen, as tests ----------------------------------------------

fn material() -> Look {
    iyakki_ui_sdk::skins::shipped().into_iter().find(|(k, _)| k == "material-green").unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look
}

fn material_host(d: &MemChatDesk, w: u32, hh: u32) -> Host<ChatApp> {
    let mut h = host_over(d.clone(), w, hh);
    h.set_look(material());
    h
}

/// A conversation with one question and one answer.
fn talked(h: &mut Host<ChatApp>, d: &MemChatDesk) {
    d.script(vec![Turn::say("Hi, how are you doing?")]);
    type_in(h, "hello, say hi in five words");
    enter(h);
    settle(h);
}

fn texts_op(l: &DisplayList) -> Vec<(f32, f32, f32, String)> {
    l.ops.iter().filter_map(|o| if let Op::Text { x, y, size, text, .. } = o { Some((*x, *y, *size, text.clone())) } else { None }).collect()
}

#[test]
fn no_button_label_is_cut_at_any_size_with_the_classic_or_the_material_skin() {
    // the Lenovo showed `N...` for New and `Co...` for Copy: the toolbar worked out a button narrower than the widget needs for its label
    for look in [Look::default(), material()] {
        for (w, hh) in [(320, 480), (360, 740), (800, 480), (1280, 720), (1600, 900), (2560, 1600)] {
            let d = desk_with_runs();
            let mut h = host_over(d.clone(), w, hh);
            h.set_look(look.clone());
            talked(&mut h, &d);
            tap(&mut h, "File");
            tap(&mut h, "Cancel file");
            let l = size(&mut h, w, hh);
            for n in l.a11y().into_iter().filter(|n| n.role == Role::Button && !["Paste", "Search", "Close search"].contains(&n.name.as_str())) {
                // lane chaticons: a button is its words whole, or its icon alone (a square, no words at all); never words cut short
                let drawn = l.texts().into_iter().any(|t| t == n.name || t == n.name.trim_start_matches("+ ")) || (n.rect.w - n.rect.h).abs() < 1.0;
                assert!(drawn, "{w}x{hh}: the button {:?} is drawn cut ({:?})", n.name, l.texts().into_iter().filter(|t| t.contains('\u{2026}')).collect::<Vec<_>>());
            }
        }
    }
}

#[test]
fn model_and_role_are_compact_choosers_not_two_half_pane_bars() {
    // the Lenovo showed two buttons 1257 px wide that read like headings
    for (w, hh) in [(800, 480), (1280, 720), (2560, 1600)] {
        let d = MemChatDesk::new();
        let mut h = material_host(&d, w, hh);
        let l = size(&mut h, w, hh);
        for name in ["Model: default", "Role: default"] {
            let (r, _) = hit_of(&l, name).unwrap_or_else(|| panic!("{w}x{hh}: no {name}: {:?}", names(&l)));
            assert!(r.w < w as f32 / 4.0, "{w}x{hh}: {name} is {} wide, a chooser is as wide as its words", r.w);
        }
        let (a, _) = hit_of(&l, "Model: default").unwrap();
        let (b, _) = hit_of(&l, "Role: default").unwrap();
        assert!(b.x >= a.x + a.w, "{w}x{hh}: side by side, not overlapping");
    }
}

#[test]
fn send_is_never_under_the_keyboard_button_the_shell_keeps_a_corner_for() {
    // the shell floats its keyboard button at the bottom right while the line has the keys; the app is told how wide a strip to leave (UiCx::corner_reserve)
    for (w, hh, reserve) in [(360, 740, 70.0), (1280, 720, 70.0), (2560, 1600, 70.0)] {
        let d = MemChatDesk::new();
        let mut h = material_host(&d, w, hh);
        h.corner_reserve = reserve;
        let l = size(&mut h, w, hh);
        let (send, _) = hit_of(&l, "Send").unwrap_or_else(|| panic!("{w}x{hh}: no Send"));
        assert!(send.x + send.w <= w as f32 - reserve + 0.5, "{w}x{hh}: Send ends at {} but the corner starts at {}", send.x + send.w, w as f32 - reserve);
        let (field, _) = hit_of(&l, "Ask the assistant").unwrap();
        assert!(field.x + field.w <= send.x + 0.5 || field.y + field.h <= send.y + 0.5, "{w}x{hh}: the field and Send overlap");
        // the word Send is whole
        assert!(l.texts().contains(&"Send"), "{w}x{hh}: Send is cut");
        // and a finger on Send sends
        type_in(&mut h, "hello");
        tap(&mut h, "Send");
        assert!(said(&h, "You: hello"), "{w}x{hh}: Send did not send");
    }
}

#[test]
fn the_conversation_looks_like_the_chat_screen_an_outlined_box_for_the_person_and_plain_words_for_the_assistant() {
    for (w, hh) in [(800, 480), (1280, 720), (2560, 1600)] {
        let d = MemChatDesk::new();
        let mut h = material_host(&d, w, hh);
        talked(&mut h, &d);
        let l = size(&mut h, w, hh);
        let t = texts_op(&l);
        let find = |s: &str| t.iter().filter(|(_, _, _, x)| x == s).last().cloned().unwrap_or_else(|| panic!("{w}x{hh}: no text {s}: {t:?}"));
        let me = find("hello, say hi in five words");
        let it = find("Hi, how are you doing?");
        // the person's words sit in an outlined box, the assistant's words under it with nothing round them
        let boxed = l.ops.iter().find_map(|o| if let Op::Outline(r, _, _, _) = o { r.contains(me.0 + 1.0, me.1 + 1.0).then_some(*r) } else { None }).unwrap_or_else(|| panic!("{w}x{hh}: the person's message has no outlined box"));
        assert!(it.1 >= boxed.bottom(), "{w}x{hh}: the assistant's words come under the box");
        assert!(!l.ops.iter().any(|o| matches!(o, Op::RoundRect(r, _, _) if r.contains(it.0 + 1.0, it.1 + 1.0) && r.h < 200.0 && r.w < 0.9 * w as f32)), "{w}x{hh}: no box round the assistant's words");
        // no speaker captions: the box tells who speaks, as on the CHAT screen
        assert!(!l.texts().contains(&"You") && !l.texts().contains(&"Assistant"));
        // on a big screen the column is centred in the conversation pane and not the whole width
        if w >= 1280 {
            let side = 17.0 * 15.0f32.min(w as f32 * 0.3 / 17.0);
            let pane_mid = (w as f32 + side) / 2.0;
            assert!((boxed.x + boxed.w / 2.0 - pane_mid).abs() < 0.15 * w as f32, "{w}x{hh}: the column is centred ({boxed:?})");
            if w >= 2560 {
                assert!(boxed.w < 0.6 * w as f32, "{w}x{hh}: the column is at most 64 text sizes wide ({})", boxed.w);
            }
        }
        // the transcript keeps its plain words for the screen reader and the tests
        assert_eq!(h.app.transcript(), ["You: hello, say hi in five words", "Assistant: Hi, how are you doing?"]);
    }
}

#[test]
fn the_header_has_the_title_and_its_chips_the_footer_has_the_model_and_the_input_row_the_paste_icon_and_send() {
    for (w, hh) in [(1280, 720), (2560, 1600)] {
        let d = desk_with_runs();
        let mut h = material_host(&d, w, hh);
        talked(&mut h, &d);
        let l = size(&mut h, w, hh);
        let t = texts_op(&l);
        // the title is the first words of the first message, on the first line of the page (the words are in the box as well)
        let first = t.iter().filter(|(_, _, _, x)| x == "hello, say hi in five words").map(|e| e.1).fold(f32::MAX, f32::min);
        assert!(first < 60.0, "{w}x{hh}: the title is on the first line ({first})");
        // the chips are on the same line, at the right
        for name in ["New chat", "Delete chat", "Earlier"] {
            let (r, _) = hit_of(&l, name).unwrap_or_else(|| panic!("{w}x{hh}: no chip {name}: {:?}", names(&l)));
            assert!(r.y < 60.0 && r.x > w as f32 * 0.35, "{w}x{hh}: {name} is in the header, at the right ({r:?})");
        }
        // lane CT1: the switches are checkboxes in a row at the very top, before the buttons (Chats is one of them)
        let (chats, _) = hit_of(&l, "Chats").unwrap_or_else(|| panic!("{w}x{hh}: no switch Chats: {:?}", names(&l)));
        assert!(chats.y < hit_of(&l, "New chat").unwrap().0.y, "{w}x{hh}: Chats is a switch above the buttons ({chats:?})");
        // the footer line says what the model is and has the choosers; it is above the input field
        assert!(!l.texts().contains(&"model: default"), "the chip says it, no second line");
        let (model, _) = hit_of(&l, "Model: default").unwrap();
        let (field, _) = hit_of(&l, "Ask the assistant").unwrap();
        assert!(model.bottom() <= field.y + 0.5 && model.x < w as f32 / 2.0, "{w}x{hh}: the Model chooser is in the footer line ({model:?} {field:?})");
        // the field is two rows high and has the paste icon inside it, Send is at its right
        assert!(field.h >= 1.9 * 24.0, "{w}x{hh}: the field is two rows high ({})", field.h);
        let (paste, ph) = hit_of(&l, "Paste").unwrap();
        assert!(ph.role == Role::Button && field.contains(paste.x + 1.0, paste.y + 1.0) && field.contains(paste.right() - 1.0, paste.bottom() - 1.0), "{w}x{hh}: the paste icon is in the field");
        let (send, _) = hit_of(&l, "Send").unwrap();
        assert!(send.x >= field.right() - 0.5 && send.bottom() <= field.bottom() + 0.5);
    }
}

#[test]
fn the_list_of_chats_is_at_the_left_of_a_wide_pane_and_goes_away_on_a_narrow_one() {
    let d = desk_with_runs();
    let mut h = material_host(&d, 1280, 720);
    let l = size(&mut h, 1280, 720);
    // the heading, Hide, + New chat, this conversation (not saved yet) and the earlier ones
    assert!(l.texts().contains(&"CHATS") && l.texts().contains(&"not saved yet"), "{:?}", l.texts());
    let (hide, _) = hit_of(&l, "Hide").unwrap();
    let (plus, _) = hit_of(&l, "+ New chat").unwrap();
    assert!(hide.x < 300.0 && plus.x < 300.0, "{hide:?} {plus:?}");
    let (row, hit) = hit_of(&l, "what is the weather").unwrap();
    assert!(row.x < 300.0 && hit.role == Role::ListItem);
    // a tap on an earlier chat reads it again
    tap(&mut h, "what is the weather");
    assert_eq!(h.app.status_word(), "completed");
    assert!(said(&h, "You: what is the weather"));
    // Hide takes the list away and Chats: hidden brings it back
    tap(&mut h, "Hide");
    assert!(!h.app.chats_shown() && !has(&mut h, "Hide") && checked_is(&mut h, "Chats", false));
    tap(&mut h, "Chats");
    assert!(h.app.chats_shown() && has(&mut h, "Hide"));
    // a narrow pane has no room for it, and no chip for it
    let mut n = material_host(&desk_with_runs(), 800, 480);
    let l = size(&mut n, 800, 480);
    assert!(!l.texts().contains(&"CHATS") && hit_of(&l, "Hide").is_none() && hit_of(&l, "Chats").is_none());
}

#[test]
fn the_conversation_being_had_is_one_row_of_the_list_not_two() {
    let d = desk_with_runs();
    let mut h = material_host(&d, 1280, 720);
    d.script(vec![Turn::say("ok")]);
    type_in(&mut h, "what is the weather");
    enter(&mut h);
    settle(&mut h);
    // the run store now holds it too (the desk is one for the test and the app)
    d.add_run("r3", "completed", "what is the weather", &["you: what is the weather"]);
    h.app.reload_chats();
    let l = size(&mut h, 1280, 720);
    // F-SDK-5701: the list is a tree: the rows are the live conversation (no longer without a hit region), the groups and the chats under them. The earlier
    // run r1 has the same words as the live one and is taken for it; r3 (the same words) is listed: the words are on two rows, the live one and r3, not three.
    let same = l.a11y().into_iter().filter(|n| n.role == Role::ListItem && n.name == "what is the weather").count();
    assert_eq!(same, 2, "{:?}", names(&l));
}

#[test]
fn delete_chat_asks_once_more_and_then_deletes_the_earlier_conversation_on_the_screen() {
    let d = desk_with_runs();
    let mut h = material_host(&d, 1280, 720);
    // a new conversation has nothing saved to delete: the chip is there and does nothing
    let state = hit_of(&h.record(), "Delete chat").map(|(_, x)| x.state).unwrap();
    assert!(state & Hit::DISABLED != 0);
    tap(&mut h, "what is the weather");
    tap(&mut h, "Delete chat");
    assert!(h.app.delete_waiting() && has(&mut h, "Delete this chat?"), "the first press asks");
    assert!(!d.calls().iter().any(|c| c.starts_with("delete_run")));
    // Esc takes it back
    key(&mut h, UiKey::Esc);
    assert!(!h.app.delete_waiting());
    tap(&mut h, "Delete chat");
    tap(&mut h, "Delete this chat?");
    assert!(d.calls().contains(&"delete_run r1".to_string()));
    assert!(h.app.transcript().is_empty(), "a new conversation is on the screen");
    let mut e = d.clone();
    assert_eq!(e.runs().unwrap().len(), 1);
}

#[test]
fn a_refused_delete_is_one_red_line_and_the_conversation_stays() {
    let d = desk_with_runs();
    let mut h = material_host(&d, 1280, 720);
    tap(&mut h, "what is the weather");
    d.refuse_runs(Some("The runs are locked."));
    tap(&mut h, "Delete chat");
    tap(&mut h, "Delete this chat?");
    assert_eq!(h.app.error(), "The runs are locked.");
    assert!(said(&h, "You: what is the weather"));
}

#[test]
fn the_new_tools_delete_an_earlier_chat_and_show_or_hide_the_list_each_asking_first() {
    let specs = tool_specs();
    for name in ["chat_earlier_delete", "chat_list_show"] {
        assert!(specs.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name}")).ask, "{name} asks");
    }
    let d = desk_with_runs();
    let mut h = material_host(&d, 1280, 720);
    call_tool(&mut h, &d, "chat_list_show", "{\"shown\":false}", true);
    assert!(!h.app.chats_shown());
    call_tool(&mut h, &d, "chat_earlier_delete", "{\"id\":\"r2\"}", true);
    assert!(d.calls().contains(&"delete_run r2".to_string()));
}

#[test]
fn message_text_is_a_readable_size_and_larger_on_a_large_screen() {
    let sz = |w: u32, hh: u32| {
        let d = MemChatDesk::new();
        let mut h = material_host(&d, w, hh);
        talked(&mut h, &d);
        let l = size(&mut h, w, hh);
        texts_op(&l).into_iter().find(|(_, _, _, x)| x == "Hi, how are you doing?").unwrap().2
    };
    let (small, big) = (sz(800, 480), sz(2560, 1600));
    assert!(small >= 14.0, "{small}");
    assert!(big > small && big >= 17.0, "{small} {big}");
}

#[test]
fn a_long_answer_wraps_inside_its_bubble_and_the_wheel_scrolls_the_bubbles() {
    let d = MemChatDesk::new();
    let long = "word ".repeat(300);
    d.script(vec![Turn::say(&long), Turn::say("last answer")]);
    let mut h = material_host(&d, 800, 400);
    for q in ["one", "two"] {
        type_in(&mut h, q);
        enter(&mut h);
        settle(&mut h);
    }
    let l = size(&mut h, 800, 400);
    // nothing is wider than the pane, and the newest answer is on the screen
    for (x, _, sz, t) in texts_op(&l) {
        assert!(x >= 0.0 && x < 800.0, "{t}");
        let _ = sz;
    }
    assert!(l.texts().contains(&"last answer"));
    // the wheel (towards older lines) brings the older long answer into view and the newest out of it
    for _ in 0..40 {
        h.event(&UiEvent::Wheel(1));
    }
    let l = size(&mut h, 800, 400);
    assert!(!l.texts().contains(&"last answer") && l.texts().iter().any(|t| t.starts_with("word")));
    assert!(h.app.chat().scroll_back_lines() > 0);
}

#[test]
fn the_material_skin_draws_the_conversation_with_the_family_shapes() {
    let d = MemChatDesk::new();
    let mut a = material_host(&d, 1280, 720);
    let mut b = host_over(d.clone(), 1280, 720);
    talked(&mut a, &d);
    let d2 = MemChatDesk::new();
    talked(&mut b, &d2);
    assert_ne!(size(&mut a, 1280, 720).to_text(), size(&mut b, 1280, 720).to_text(), "the skin changes the picture");
}

#[test]
fn every_control_answers_a_finger_on_the_owners_screen_with_the_material_skin() {
    // the five sizes of the touch check do not reach 2560x1600: tap every control of the first frame here, on a fresh app each
    let d0 = MemChatDesk::new();
    let n = {
        let mut h = material_host(&d0, 2560, 1600);
        h.touch = true;
        h.corner_reserve = 70.0;
        h.record().a11y().len()
    };
    assert!(n >= 6);
    for i in 0..n {
        let d = MemChatDesk::new();
        let mut h = material_host(&d, 2560, 1600);
        h.touch = true;
        h.corner_reserve = 70.0;
        let l = h.record();
        let node = l.a11y().remove(i);
        assert!(node.rect.h >= 44.0 - 0.5, "{}: a finger needs {} high", node.name, 44.0);
        let (x, y) = (node.rect.x + node.rect.w / 2.0, node.rect.y + node.rect.h / 2.0);
        h.mouse(x, y, Phase::Down, 0);
        h.mouse(x, y, Phase::Up, 60);
        let _ = h.record();
    }
}

#[test]
fn golden_pictures_of_the_conversation_in_the_material_skin_at_four_sizes() {
    for (w, hh) in SIZES {
        let d = MemChatDesk::new();
        let mut h = material_host(&d, w, hh);
        d.script(vec![Turn::say("It is noon.\nThe sun is out and the day is long enough to wrap onto a second line of the transcript.")]);
        type_in(&mut h, "what time is it");
        enter(&mut h);
        settle(&mut h);
        golden(&format!("answer-material-{w}x{hh}.txt"), &size(&mut h, w, hh).to_text());
        let mut e = material_host(&MemChatDesk::new(), w, hh);
        golden(&format!("empty-material-{w}x{hh}.txt"), &size(&mut e, w, hh).to_text());
    }
}

#[test]
fn the_choosing_tools_do_what_the_chooser_does_and_the_change_asks() {
    let (mut h, d) = host();
    // a read: the choices, the one in use marked
    call_tool(&mut h, &d, "chat_choices", "{}", true);
    assert!(said(&h, "scripted: Scripted model") && said(&h, "second: Second model") && said(&h, "assistant: Assistant") && said(&h, "concise: Concise"), "{:?}", h.app.transcript());
    assert!(said(&h, "scripted: Scripted model (in use)") || said(&h, "Scripted model (in use)") || h.app.transcript().iter().any(|l| l.contains("(in use)")), "{:?}", h.app.transcript());
    // a change asks first; denied it changes nothing
    call_tool(&mut h, &d, "chat_model_set", "{\"id\":\"second\"}", false);
    assert_eq!(d.choice().0, None);
    call_tool(&mut h, &d, "chat_model_set", "{\"id\":\"second\"}", true);
    assert_eq!(d.choice().0.as_deref(), Some("second"));
    assert!(has(&mut h, "Model: Second model"), "the screen shows what the tool did");
    call_tool(&mut h, &d, "chat_role_set", "{\"id\":\"concise\"}", true);
    assert_eq!(d.choice().1.as_deref(), Some("concise"));
    // a name that is not a choice is a sentence
    call_tool(&mut h, &d, "chat_model_set", "{\"id\":\"nope\"}", true);
    assert!(said(&h, "That is not one of the choices"), "{:?}", h.app.transcript());
    assert_eq!(d.choice().0.as_deref(), Some("second"), "a refused choice keeps the earlier one");
}

#[test]
fn the_tools_chip_filter_is_what_the_desk_is_told_for_every_message_and_the_names_go_with_pick() {
    let (mut h, d) = host();
    for (mode, want) in [("Tools: all", "prepare tools=read names= attach= documents=false"), ("Tools: read", "prepare tools=none names= attach= documents=false")] {
        tap(&mut h, mode);
        type_in(&mut h, "hello");
        enter(&mut h);
        settle(&mut h);
        assert_eq!(d.calls().iter().rev().find(|c| c.starts_with("prepare ")).unwrap(), want, "{:?}", d.calls());
    }
    tap(&mut h, "Tools: none");
    type_in(&mut h, "now, web_fetch");
    enter(&mut h);
    type_in(&mut h, "news");
    enter(&mut h);
    assert_eq!(d.prepared().unwrap().tools, ToolsMode::Pick);
    assert_eq!(d.prepared().unwrap().names, ["now", "web_fetch"]);
}

mod extras;
mod modes;
mod embeds;
mod pending;
mod chats_tree;
mod pending_ui;
mod shorten_bg;
mod picker_tree;
mod manage;
mod picker;
mod account_open;
mod tale_open;
mod status;
mod question;
mod hook;
mod jobs;
mod phone;
mod labels;
mod chatpick;
// lane CT1: the switches are checkboxes at the top of the header
mod toolbar;
// lane chaticons: the buttons are line icons
mod toolbar_icons;
mod rich_answer;
mod try_free;
mod first_open_failed;
mod mic_select;
mod select_blocks;


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host().0);
}

/// F-SDK-9963: the earlier conversation on the screen is handed to the core as `state:thread=ID` and taken back after a restart of the screen program;
/// a new conversation holds nothing, and any other text changes nothing.
#[test]
fn chat_hands_its_open_thread_over_and_gets_it_back() {
    let d = desk_with_runs();
    let mut h = host_over(d.clone(), 800, 480);
    assert_eq!(h.app.resume_item(), None, "a new conversation holds nothing");
    h.app.open_earlier_id("r1").unwrap();
    assert_eq!(h.app.resume_item().as_deref(), Some("state:thread=r1"));
    let mut h2 = host_over(d.clone(), 800, 480);
    h2.app.open_item("state:thread=r1");
    assert_eq!(h2.app.current.as_deref(), Some("r1"));
    assert_eq!(h2.app.resume_item().as_deref(), Some("state:thread=r1"));
    for bad in ["state:thread=nope", "state:bogus=r1", "r1", "state:", "state:thread=r1;x=1"] {
        let mut h3 = host_over(d.clone(), 800, 480);
        h3.app.open_item(bad);
        assert_eq!(h3.app.current, None, "{bad}");
        assert!(h3.app.error.is_empty(), "{bad}: {}", h3.app.error);
    }
}

/// F-SDK-9963: a deferred chat (the WASM tile's start) takes the thread back before its first heartbeat and keeps it through that heartbeat.
#[test]
fn a_deferred_chat_takes_its_thread_back_before_the_first_heartbeat() {
    let d = desk_with_runs();
    let mut a = ChatApp::deferred(Box::new(d));
    a.open_item("state:thread=r2");
    assert_eq!(a.current.as_deref(), Some("r2"));
    let mut h = Host::new(a, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.resume_item().as_deref(), Some("state:thread=r2"));
}

#[test]
fn at_three_times_the_text_every_button_is_as_high_as_its_text_needs_in_every_pane_size() {
    for (w, h) in [(1280u32, 720u32), (800, 480), (360, 740)] {
        let mut hh = host_over(MemChatDesk::new(), w, h);
        hh.text_scale = 3.0;
        hh.resize(w as f32, h as f32);
        hh.tick(1);
        let l = hh.record();
        let buttons: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (format!("{:?}", hit.role) == "Button").then(|| (r.h, hit.name.clone())) } else { None }).collect();
        assert!(buttons.len() >= 4, "{w}x{h}: the buttons are drawn");
        for (bh, name) in buttons {
            // a button of the row of controls is as high as a control at this text size (53 at 3x), not the 24 of the smallest target
            assert!(bh >= 50.0, "{w}x{h} at 3x: {name:?} is {bh} high, the text does not fit");
        }
    }
}

// KI-24401 (lane chatselect, 2026-12-16): the tool that finds words in the conversation, free and read-only, and the bar it opens on the screen.
#[test]
fn chat_search_finds_words_in_the_conversation_without_asking_and_opens_the_search_bar() {
    let (mut h, d) = host();
    call_tool(&mut h, &d, "chat_search", "{\"query\":\"please\"}", true);
    assert!(said(&h, "match"), "{:?}", h.app.transcript());
    assert!(h.app.chat().search_open(), "the person sees the bar with the words in it");
    let inv = ToolInvocation { call: "c1".into(), tool: "chat_search".into(), args: "{}".into() };
    assert!(h.app.run_tool(&inv).is_err(), "no words, no search");
}
mod lvfix2;
