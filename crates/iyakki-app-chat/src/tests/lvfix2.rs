//! Lane lvfix2 (2026-12-17; KI-32002, from the Lenovo run of lane lvchat on pack 1216e). Written before the code (TDD-RULE). To remove: delete this file and its `mod` line.
//! The transcript is shaped like the one on the device: a user line, several finished tool lines (long, so they fold), a red problem line and an answer with a numbered
//! list and bullets.

use super::*;
use iyakki_ui_sdk::chatview::{Entry, ToolState};

const LIST_ANSWER: &str = "Here are ten fruits:\n\n1. Apple\n2. Banana\n3. Mango\n4. Orange\n5. Pear\n6. Plum\n7. Kiwi\n8. Lemon\n9. Peach\n10. Grape\n\n- Fresh\n- Sweet\n\nEnjoy them.";

fn device_shaped(w: u32, hh: u32) -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    let mut h = host_over(d.clone(), w, hh);
    d.script(vec![Turn::say(LIST_ANSWER)]);
    type_in(&mut h, "List ten fruits");
    enter(&mut h);
    settle(&mut h);
    // the tool lines and the red line of a Claude Code run, before the answer
    let long = "Showing \"Mira and the Moonseed\" in the chat (saved as /var/lib/iyakki/work/admin/chat-1797507032-1/drawing-20261217-033121.svg, 3 KB)\nIMAGE: /var/lib/iyakki/work/admin/chat-1797507032-1/drawing-20261217-033121.svg";
    let at = h.app.chat.entries.len() - 1;
    for (i, (tool, state)) in [("list_files", ToolState::Done), ("read_file", ToolState::Done), ("run_command", ToolState::Failed)].into_iter().enumerate() {
        h.app.chat.entries.insert(at + i, Entry::Tool { call: format!("t{i}"), tool: tool.into(), state, text: long.into() });
    }
    h.app.chat.entries.insert(at + 3, Entry::Error("Claude Code stopped with an error: error_during_execution".into()));
    (h, d)
}

fn texts(l: &DisplayList) -> Vec<(f32, f32, String)> {
    l.ops.iter().filter_map(|o| if let Op::Text { x, y, text, .. } = o { Some((*x, *y, text.clone())) } else { None }).collect()
}

fn find(l: &DisplayList, needle: &str) -> (f32, f32) {
    texts(l).into_iter().find(|(_, _, t)| t.contains(needle)).map(|(x, y, _)| (x, y)).unwrap_or_else(|| panic!("{needle:?} is not drawn: {:?}", l.texts()))
}

/// The filled rectangles of the highlight: the accent colour at the selection's alpha.
fn lit(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Rect(_, c) if c[3] == 110)).count()
}

#[test]
fn a_drag_inside_the_list_of_a_device_shaped_transcript_lights_the_words() {
    for (w, hh) in [(1920, 1200), (2560, 1600)] {
        let (mut h, d) = device_shaped(w, hh);
        let l = h.record();
        assert_eq!(lit(&l), 0, "nothing is lit before the drag");
        let (a, b) = (find(&l, "Apple"), find(&l, "Grape"));
        h.mouse(a.0 + 1.0, a.1 + 4.0, Phase::Down, 0);
        h.mouse((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, Phase::Move, 40);
        h.mouse(b.0 + 400.0, b.1 + 4.0, Phase::Move, 80);
        assert!(lit(&h.record()) >= 3, "{w}x{hh}: the words are lit while the button is down");
        h.mouse(b.0 + 400.0, b.1 + 4.0, Phase::Up, 120);
        assert!(lit(&h.record()) >= 3, "{w}x{hh}: the words stay lit after the lift");
        h.key(UiKey::Char('c'), Mods::CTRL);
        let got = d.clipboard().unwrap_or_default();
        assert!(got.contains("Apple") && got.contains("Grape"), "{got:?}");
    }
}

fn answered(w: u32, hh: u32) -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    let mut h = host_over(d.clone(), w, hh);
    d.script(vec![Turn::say(LIST_ANSWER)]);
    type_in(&mut h, "List ten fruits");
    enter(&mut h);
    settle(&mut h);
    (h, d)
}

// KI-32002b: the copy of an answer has one newline per line break and a blank line between paragraphs; what is pasted into the message keeps them.
#[test]
fn the_copy_of_a_list_answer_keeps_its_line_breaks_exactly_and_the_paste_into_the_message_keeps_them_too() {
    let (mut h, d) = answered(1280, 720);
    assert_eq!(h.app.copy_answer(), Ok(true));
    assert_eq!(d.clipboard().unwrap(), LIST_ANSWER, "the copy slot holds the answer as it was written");
    h.app.paste_into_message().unwrap();
    assert_eq!(h.app.chat.input, LIST_ANSWER, "the message line keeps every line break");
    // the field draws one line: a line break shows as a pilcrow, never as a raw control character
    let l = h.record();
    assert!(texts(&l).iter().all(|(_, _, t)| !t.contains('\n')), "no raw line break in a drawn run");
    assert!(texts(&l).iter().any(|(_, _, t)| t.contains("Enjoy them.") && t.contains('\u{b6}')), "the field shows the line breaks as a pilcrow");
}

#[test]
fn a_pasted_text_event_keeps_inner_line_breaks_turns_carriage_returns_into_them_and_a_lone_enter_is_not_text() {
    let (mut h, _d) = answered(1280, 720);
    h.event(&UiEvent::Text("1. Apple\r\n2. Banana\r3. Mango\n\n".into()));
    assert_eq!(h.app.chat.input, "1. Apple\n2. Banana\n3. Mango", "inner breaks kept, trailing ones dropped");
    h.app.chat.input.clear();
    h.event(&UiEvent::Text("\n".into()));
    assert_eq!(h.app.chat.input, "", "an Enter that comes as text is not a line break of the message");
    // the message goes with its line breaks
    h.event(&UiEvent::Text("a\nb".into()));
    enter(&mut h);
    settle(&mut h);
    assert!(h.app.chat.entries.iter().any(|e| matches!(e, Entry::User(t) if t == "a\nb")), "{:?}", h.app.chat.entries);
}

// the selection across blocks: a blank line between paragraphs, a newline between the items of a list
#[test]
fn the_selection_of_a_whole_list_reply_copies_one_newline_per_item_and_a_blank_line_between_paragraphs() {
    let (mut h, d) = answered(1280, 720);
    h.key(UiKey::Char('a'), Mods::CTRL);
    h.key(UiKey::Char('c'), Mods::CTRL);
    let got = d.clipboard().unwrap_or_default();
    let want = "Here are ten fruits:\n\n1. Apple\n2. Banana\n3. Mango\n4. Orange\n5. Pear\n6. Plum\n7. Kiwi\n8. Lemon\n9. Peach\n10. Grape\n\n- Fresh\n- Sweet\n\nEnjoy them.";
    assert!(got.ends_with(want), "{got:?}");
}
