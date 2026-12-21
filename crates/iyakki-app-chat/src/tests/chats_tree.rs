//! F-SDK-5701: the list of chats at the left of the Chat is a tree on the SDK `TreeView` with a filter: chats grouped by state (Running, Completed, Failed,
//! Other) or by day (Today, Yesterday, This week, Earlier), the groups fold and unfold, a count on each group, a filter field that narrows by the words of
//! the title and by the state, the open chat stays marked and its group stays open, and the chat tool `chat_earlier_list` takes a `filter`. Lane J,
//! 2026-12-02; written before the code (TDD-RULE). NOT here: the person's own folders and tags (the desk gives none): F-SDK-8905. To remove: delete this
//! file and its `mod` line in tests.rs.

use super::*;

const NOW: u64 = 10_000_000;
const DAY: u64 = 86_400;

fn desk() -> MemChatDesk {
    let d = MemChatDesk::new();
    d.set_now(NOW);
    d.add_run_at("r1", "completed", "what is the weather", NOW - 3600, 0, &["you: what is the weather", "sunny"]);
    d.add_run_at("r2", "failed", "fix the build error", NOW - DAY - 600, 2, &["you: fix the build error"]);
    d.add_run_at("r3", "running", "index my notes", NOW - 120, 1, &["you: index my notes"]);
    d.add_run_at("r4", "completed", "translate the menu", NOW - 20 * DAY, 0, &["you: translate the menu"]);
    d
}

fn wide() -> (Host<ChatApp>, MemChatDesk) {
    let d = desk();
    (material_host(&d, 1280, 720), d)
}

/// Tap the LAST control with this name (a group row can share its name with a chip).
fn tap_last(h: &mut Host<ChatApp>, name: &str) {
    let l = h.record();
    let (r, _) = l.ops.iter().rev().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r, hit)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_chats_are_groups_by_state_with_a_count_each_and_the_groups_are_open() {
    let (mut h, _d) = wide();
    let l = h.record();
    for group in ["Running", "Completed", "Failed"] {
        let (_, hit) = hit_of(&l, group).unwrap_or_else(|| panic!("no group {group}: {:?}", names(&l)));
        assert_eq!(hit.role, Role::ListItem);
    }
    let (_, completed) = hit_of(&l, "Completed").unwrap();
    assert_eq!(completed.value, "2", "the count is on the group row");
    for chat in ["what is the weather", "fix the build error", "index my notes", "translate the menu"] {
        assert!(hit_of(&l, chat).is_some(), "{chat} is a row under its group: {:?}", names(&l));
    }
}

#[test]
fn a_group_folds_and_unfolds_with_a_tap() {
    let (mut h, _d) = wide();
    tap_last(&mut h, "Failed");
    assert!(!has(&mut h, "fix the build error"), "folded: the chat under it is not drawn");
    assert!(has(&mut h, "Failed"), "the group row stays");
    tap_last(&mut h, "Failed");
    assert!(has(&mut h, "fix the build error"));
}

#[test]
fn a_tap_on_a_chat_opens_it_marks_it_and_keeps_its_group_open() {
    let (mut h, _d) = wide();
    tap_last(&mut h, "Failed");
    tap_last(&mut h, "Failed");
    tap_last(&mut h, "fix the build error");
    assert!(said(&h, "You: fix the build error"));
    let l = h.record();
    let (_, hit) = hit_of(&l, "fix the build error").expect("the open chat's group is open");
    assert!(hit.state & Hit::SELECTED != 0, "the open chat is marked");
}

#[test]
fn group_by_day_is_a_chip_and_names_the_days() {
    let (mut h, _d) = wide();
    assert!(has(&mut h, "Group: state"));
    tap(&mut h, "Group: state");
    assert!(has(&mut h, "Group: day"));
    let l = h.record();
    for group in ["Today", "Yesterday", "Earlier"] {
        assert!(hit_of(&l, group).is_some(), "no group {group}: {:?}", names(&l));
    }
    assert!(hit_of(&l, "Running").is_none(), "the state groups are gone");
    let (_, today) = hit_of(&l, "Today").unwrap();
    assert_eq!(today.value, "2", "the weather chat (1 h ago) and the notes chat (2 min ago)");
    // F-SDK-8902: the chip now goes on to the person's folders (labels.rs), and from there back to the state
    tap(&mut h, "Group: day");
    assert!(has(&mut h, "Group: folder"));
    tap(&mut h, "Group: folder");
    assert!(has(&mut h, "Group: state"));
}

#[test]
fn the_filter_field_narrows_by_the_words_of_the_title_and_by_the_state() {
    let (mut h, _d) = wide();
    tap(&mut h, "Filter chats");
    type_in(&mut h, "build");
    assert!(has(&mut h, "fix the build error") && !has(&mut h, "what is the weather"), "{:?}", names(&h.record()));
    assert!(!has(&mut h, "Completed"), "a group with nothing left goes");
    key(&mut h, UiKey::Esc);
    type_in(&mut h, "completed");
    let l = h.record();
    assert!(hit_of(&l, "what is the weather").is_some() && hit_of(&l, "translate the menu").is_some() && hit_of(&l, "fix the build error").is_none(), "{:?}", names(&l));
}

#[test]
fn typing_goes_to_the_message_line_until_the_filter_field_is_tapped() {
    let (mut h, _d) = wide();
    type_in(&mut h, "hello");
    assert_eq!(h.app.input(), "hello", "the text went to the message line");
    assert!(has(&mut h, "what is the weather"), "the list was not filtered");
}

#[test]
fn the_tree_keeps_the_conversation_being_had_as_its_own_row_on_top() {
    let (mut h, _d) = wide();
    let l = h.record();
    assert!(l.texts().contains(&"not saved yet"), "{:?}", l.texts());
    let (first, _) = hit_of(&l, "Filter chats").unwrap();
    let (running, _) = hit_of(&l, "Running").unwrap();
    assert!(first.y < running.y, "the filter field is above the groups");
}

#[test]
fn the_list_stays_inside_the_pane_and_finger_sized_at_three_sizes_and_text_sizes() {
    for (w, hh) in [(1280.0f32, 720.0f32), (1600.0, 900.0)] {
        for scale in [1.0f32, 3.0] {
            let d = desk();
            let mut h = material_host(&d, w as u32, hh as u32);
            h.touch = true;
            h.text_scale = scale;
            let l = h.record();
            for name in ["Group: state", "Filter chats", "Running"] {
                let (r, _) = hit_of(&l, name).unwrap_or_else(|| panic!("no control {name} at {w}x{hh} x{scale}: {:?}", names(&l)));
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w + 0.5 && r.y + r.h <= hh + 0.5, "{name} leaves the pane at {w}x{hh} x{scale}: {r:?}");
                assert!(r.h >= 43.5, "{name} is {} high at {w}x{hh} x{scale}", r.h);
            }
        }
    }
}

#[test]
fn the_chat_tool_that_lists_the_chats_takes_a_filter() {
    let (mut h, _d) = wide();
    let all = h.app.run_tool(&ToolInvocation { call: "1".into(), tool: "chat_earlier_list".into(), args: "{}".into() }).unwrap();
    assert!(all.contains("fix the build error") && all.contains("what is the weather"));
    let some = h.app.run_tool(&ToolInvocation { call: "2".into(), tool: "chat_earlier_list".into(), args: "{\"filter\":\"failed\"}".into() }).unwrap();
    assert!(some.contains("fix the build error") && !some.contains("what is the weather"), "{some}");
    let none = h.app.run_tool(&ToolInvocation { call: "3".into(), tool: "chat_earlier_list".into(), args: "{\"filter\":\"zzz\"}".into() }).unwrap();
    assert!(none.to_lowercase().contains("no"), "{none}");
}

// F-SDK-8902 (written before the routing): while the keys are in the message line the wheel scrolled the conversation even with the pointer over the list of
// chats. The pointer is already in `UiCx::hover` while a `Wheel` is handled, so the list takes the wheel when the pointer is over it, and the conversation
// takes it everywhere else.
#[test]
fn the_wheel_scrolls_the_list_of_chats_when_the_pointer_is_over_it_even_while_the_keys_are_in_the_message_line() {
    let d = MemChatDesk::new();
    d.set_now(NOW);
    for i in 0..40 {
        d.add_run_at(&format!("r{i}"), "completed", &format!("chat number {i:02}"), NOW - 60 * (i as u64 + 1), 0, &["you: x"]);
    }
    let mut h = material_host(&d, 1280, 420);
    assert!(has(&mut h, "chat number 00") && !has(&mut h, "chat number 39"), "the list is longer than its pane");
    let l = h.record();
    let (r, _) = hit_of(&l, "chat number 00").expect("a row of the list");
    h.mouse(r.x + r.w / 2.0, r.y + r.h / 2.0, Phase::Move, 0);
    h.event(&UiEvent::Wheel(-60));
    assert!(has(&mut h, "chat number 39"), "the list scrolled under the pointer: {:?}", names(&h.record()));
}

/// KI-50904 (Pi 5, 2026-12-20): the "Filter chats" box kept the keys whatever was pressed outside it. A press anywhere that is not a text box (the list, its empty
/// area, the chat page) lets go of it; Tab moves on; the ring is drawn only while the box has the keys. The rule is the SDK host's (`UiApp::blur_text`).
#[test]
fn a_press_outside_the_filter_box_gives_the_keys_back_to_the_message_line() {
    for (x, y, what) in [(60.0, 690.0, "the empty area of the list"), (900.0, 300.0, "the chat page"), (1000.0, 80.0, "the top of the chat page")] {
        let (mut h, _d) = wide();
        tap(&mut h, "Filter chats");
        type_in(&mut h, "bu");
        assert_eq!(h.app.input(), "", "the box has the keys: {what}");
        h.mouse(x, y, Phase::Down, 500);
        h.mouse(x, y, Phase::Up, 560);
        type_in(&mut h, "hello");
        assert_eq!(h.app.input(), "hello", "{what}: the text went to the message line");
        assert_eq!(h.app.ctree.pick.filter(), "bu", "the words typed in the box stay");
        assert!(!h.app.ctree.pick.filter_ring, "{what}: the box is drawn without its ring");
    }
}

#[test]
fn tab_and_a_press_on_a_chat_row_also_let_go_of_the_filter_box() {
    let (mut h, _d) = wide();
    tap(&mut h, "Filter chats");
    assert!(h.app.ctree.pick.filter_ring || h.app.filter_focus);
    key(&mut h, UiKey::Tab);
    type_in(&mut h, "x");
    assert_eq!(h.app.ctree.pick.filter(), "", "after Tab the box no longer takes text");
    tap(&mut h, "Filter chats");
    tap(&mut h, "Group: state");
    type_in(&mut h, "y");
    assert_eq!(h.app.ctree.pick.filter(), "", "a press on a chip let go of the box");
}
