//! D-CHAT-PICK-1 (lane chatpick, 2026-12-07, written before the code): the owner looked at the Chat app on the HP. It showed the chats the AI IDE started,
//! a long model description as a permanent line, and an Approvals chip and badge in the top row. These tests say what the screen does now: the list holds the
//! chats started here (the AI IDE's only on request, and no chat is lost), the model is one short label on its chip with the long words said once in a toast,
//! the Strategy picker sits at the bottom, and the top row has no repeated text. HOW TO REMOVE: delete this file and its `mod` line, `RunRow::origin`,
//! `ChatApp::show_ide`, the `strategy` picker and `view_pane`'s bottom row.

use super::*;
use iyakki_ui_sdk::assistant::Choice;

const NOW: u64 = 10_000_000;
/// The height of the pane the Strategy test draws in, and the share of it the bottom row starts below.
const PANE_H: f32 = 480.0;
const BOTTOM_SHARE: f32 = 0.8;

fn desk_with_ide() -> MemChatDesk {
    let d = MemChatDesk::new();
    d.set_now(NOW);
    d.add_run_from("c1", "completed", "what is the weather", "chat");
    d.add_run_from("c2", "completed", "plan my week", "");
    d.add_run_from("i1", "completed", "Build a small web page", "ide:shop");
    d.add_run_from("i2", "failed", "Run python3 tests", "ide:shop");
    d
}

fn wide(d: &MemChatDesk) -> Host<ChatApp> {
    material_host(d, 1280, 720)
}

fn call(h: &mut Host<ChatApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(&ToolInvocation { call: "1".into(), tool: tool.into(), args: args.into() })
}

fn all_shown(h: &mut Host<ChatApp>, words: &[&str]) -> bool {
    words.iter().all(|w| has(h, w))
}

#[test]
fn the_list_holds_the_chats_started_here_and_not_the_ai_ide_ones() {
    let d = desk_with_ide();
    let mut h = wide(&d);
    h.record();
    assert!(all_shown(&mut h, &["what is the weather", "plan my week"]), "{:?}", names(&h.record()));
    assert!(!has(&mut h, "Build a small web page") && !has(&mut h, "Run python3 tests"), "the AI IDE's chats are not in this list: {:?}", names(&h.record()));
    // an older record with no origin at all is a chat started here: no chat is lost
    assert!(has(&mut h, "plan my week"));
}

#[test]
fn the_plain_word_check_lists_the_ai_ide_chats_too_and_nothing_is_deleted() {
    let d = desk_with_ide();
    let mut h = wide(&d);
    assert!(checked_is(&mut h, "AI IDE chats", false), "off by default: {:?}", names(&h.record()));
    tap(&mut h, "AI IDE chats");
    h.record();
    h.record();
    assert!(checked_is(&mut h, "AI IDE chats", true));
    assert!(all_shown(&mut h, &["Build a small web page", "Run python3 tests", "what is the weather"]), "{:?}", names(&h.record()));
    tap(&mut h, "AI IDE chats");
    assert!(!has(&mut h, "Build a small web page"));
    // the desk still holds all four (this app never deleted or hid anything in the AI IDE)
    assert_eq!(d.clone().runs().unwrap().len(), 4);
}

#[test]
fn a_tool_shows_the_ai_ide_chats_and_asks_first_and_the_earlier_list_follows_it() {
    let d = desk_with_ide();
    let mut h = wide(&d);
    let ask = tool_specs().into_iter().find(|t| t.name == "chat_ide_chats_set").expect("the tool exists");
    assert!(ask.ask, "it changes what the screen shows, so it asks");
    assert!(call(&mut h, "chat_earlier_list", "{}").unwrap().contains("plan my week") && !call(&mut h, "chat_earlier_list", "{}").unwrap().contains("Build a small"));
    call(&mut h, "chat_ide_chats_set", "{\"on\":true}").unwrap();
    assert!(h.app.ide_chats_shown());
    assert!(call(&mut h, "chat_earlier_list", "{}").unwrap().contains("Build a small web page"));
    call(&mut h, "chat_ide_chats_set", "{\"on\":false}").unwrap();
    assert!(!call(&mut h, "chat_earlier_list", "{}").unwrap().contains("Build a small"));
}

fn long_model_desk() -> MemChatDesk {
    let d = MemChatDesk::new();
    d.assistant_handle().borrow_mut().extra_models.push(Choice {
        id: "long/kilo".into(),
        label: "Try without a key \u{b7} Kilo AI Gateway \u{b7} free, limited, 200 of 200 requests left this hour".into(),
        provider: "Try without a key".into(),
        name: "Kilo AI Gateway".into(),
        ..Default::default()
    });
    d
}

#[test]
fn the_model_chip_is_one_short_label_and_the_long_words_are_not_on_the_screen() {
    let d = long_model_desk();
    let mut h = host_over(d.clone(), 800, 480);
    h.event(&UiEvent::Tick);
    tap(&mut h, "Model: default");
    tap(&mut h, "Second model");
    assert!(has(&mut h, "Model: Second model"));
    assert!(!shows(&mut h, "model: Second model"), "no second line that says it again");
    let l = h.record();
    assert!(!l.texts().iter().any(|t| t.contains("requests left")), "the limits are never a permanent line");
}

#[test]
fn a_pick_raises_one_toast_with_the_full_words_and_a_redraw_raises_no_more() {
    let d = long_model_desk();
    let mut h = host_over(d.clone(), 800, 480);
    for _ in 0..3 {
        h.event(&UiEvent::Tick);
    }
    assert!(h.app.chat().toasts().is_empty(), "opening the chat says nothing about the model: {:?}", h.app.chat().toasts());
    tap(&mut h, "Model: default");
    tap(&mut h, "Second model");
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.chat().toasts(), vec!["Model: Second model".to_string()]);
    for _ in 0..10 {
        h.record();
        h.event(&UiEvent::Tick);
    }
    assert_eq!(h.app.chat().toasts().len(), 1, "one toast for one pick, not one per frame: {:?}", h.app.chat().toasts());
    h.event(&UiEvent::Tick);
    assert!(h.app.chat().toasts().len() == 1);
}

#[test]
fn the_keyless_pick_shows_the_service_name_on_the_chip_and_says_the_limits_once() {
    let d = long_model_desk();
    let mut h = host_over(d.clone(), 800, 480);
    h.event(&UiEvent::Tick);
    h.app.choose_id(true, "long/kilo").expect("the pick is taken");
    h.event(&UiEvent::Tick);
    h.event(&UiEvent::Tick);
    let chip = names(&h.record()).into_iter().find(|n| n.starts_with("Model: ")).expect("the Model chip");
    assert!(!chip.contains("requests left") && !chip.contains("free, limited"), "{chip}");
    let toasts = h.app.chat().toasts();
    assert_eq!(toasts.iter().filter(|t| t.contains("requests left")).count(), 1, "{toasts:?}");
}

fn offering() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_APPROVALS, SWITCH_AGENT]);
    (material_host(&d, 800, 480), d)
}

#[test]
fn the_strategy_picker_is_at_the_bottom_with_manual_and_auto_and_the_old_chip_and_badge_are_gone() {
    let (mut h, _d) = offering();
    let l = h.record();
    let (r, hit) = hit_of(&l, "Strategy").expect("the Strategy field");
    assert_eq!(hit.value, "Manual", "today's Ask first");
    assert!(r.y > PANE_H * BOTTOM_SHARE, "at the bottom of the pane: {r:?}");
    assert!(!names(&l).iter().any(|n| n.starts_with("Approvals:") || n.contains("Answers by itself") || n.contains("answers safe tools")), "{:?}", names(&l));
    tap(&mut h, "Strategy");
    let l = h.record();
    for row in ["Manual", "Auto", "Auto (kept)"] {
        assert!(hit_of(&l, row).is_some(), "{row}: {:?}", names(&l));
    }
    assert!(hit_of(&l, "Hands-off").is_none(), "Hands-off is not offered on this desk");
    assert!(hit_of(&l, "Plan").is_none() && hit_of(&l, "Accept edits").is_none(), "those belong to the AI IDE");
}

#[test]
fn enter_chooses_typing_searches_and_esc_closes_the_strategy_list() {
    let (mut h, d) = offering();
    tap(&mut h, "Strategy");
    key(&mut h, UiKey::Down);
    enter(&mut h);
    assert_eq!(h.app.approvals(), ApprovalMode::AutoSession, "Auto is the second row");
    assert_eq!(d.clone().approval_mode(), ApprovalMode::AutoSession, "the desk was told");
    assert_eq!(hit_of(&h.record(), "Strategy").unwrap().1.value, "Auto");
    tap(&mut h, "Strategy");
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.approvals(), ApprovalMode::AutoSession, "Esc closes and changes nothing");
    assert!(hit_of(&h.record(), "Auto (kept)").is_none(), "the list is closed");
    tap(&mut h, "Strategy");
    tap(&mut h, "Manual");
    assert_eq!(h.app.approvals(), ApprovalMode::AskFirst);
}

#[test]
fn the_strategy_has_its_chat_tool_the_one_that_was_there() {
    let (mut h, _d) = offering();
    let t = tool_specs().into_iter().find(|t| t.name == "chat_approvals_set").expect("reused, not a second tool");
    assert!(t.ask);
    call(&mut h, "chat_approvals_set", "{\"mode\":\"session\"}").unwrap();
    assert_eq!(hit_of(&h.record(), "Strategy").unwrap().1.value, "Auto");
}

#[test]
fn the_top_row_has_no_repeated_or_long_text_and_every_control_is_still_reachable() {
    let (mut h, _d) = offering();
    for (w, hh) in SIZES {
        let l = size(&mut h, w, hh);
        for n in ["New chat", "Delete chat", "Strategy"] {
            assert!(hit_of(&l, n).is_some(), "{n} at {w}x{hh}: {:?}", names(&l));
        }
        for t in l.texts() {
            assert!(!t.contains("Auto: answers safe tools") && !t.contains("Choose the model for the next message") && !t.contains("Type to search \u{b7} Enter"), "{t} at {w}x{hh}");
            assert!(t.chars().count() < 90, "a long text on the screen at {w}x{hh}: {t}");
        }
        for must in ["Tools: all", "Model: default", "Role: default", "Send"] {
            assert!(hit_of(&l, must).is_some(), "{must} at {w}x{hh}: {:?}", names(&l));
        }
    }
}

#[test]
fn the_agent_sentence_and_the_compress_sentence_are_toasts_when_the_switch_is_used_not_lines() {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_AGENT, SWITCH_COMPRESS]);
    let mut h = material_host(&d, 1280, 720);
    assert!(!shows(&mut h, COMPRESS_PRIVACY));
    tap(&mut h, "Compress");
    assert!(h.app.chat().toasts().iter().any(|t| t == COMPRESS_PRIVACY), "{:?}", h.app.chat().toasts());
    h.record();
    h.record();
    assert_eq!(h.app.chat().toasts().iter().filter(|t| t.as_str() == COMPRESS_PRIVACY).count(), 1);
}

#[test]
fn golden_pictures_of_the_strategy_picker_closed_and_open_at_three_sizes() {
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let (mut h, _d) = offering();
        h.resize(w as f32, hh as f32);
        golden(&format!("strategy-closed-{w}x{hh}.txt"), &h.record().to_text());
        tap(&mut h, "Strategy");
        golden(&format!("strategy-open-{w}x{hh}.txt"), &h.record().to_text());
    }
}

#[test]
fn a_model_toast_is_readable_at_three_sizes_and_stays_in_the_pane() {
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let d = long_model_desk();
        let mut h = host_over(d, w, hh);
        h.event(&UiEvent::Tick);
        h.app.choose_id(true, "long/kilo").expect("the pick is taken");
        h.event(&UiEvent::Tick);
        let l = h.record();
        assert!(l.texts().iter().any(|t| t.contains("requests left")), "the toast is drawn with the full words at {w}x{hh}: {:?}", l.texts());
        for o in &l.ops {
            if let Op::Hit(r, _) = o {
                assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5, "{w}x{hh}: {r:?} leaves the pane");
            }
        }
        golden(&format!("model-toast-{w}x{hh}.txt"), &l.to_text());
    }
}
