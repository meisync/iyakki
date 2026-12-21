//! F-SDK-8303 (the buttons and the count chip of the pending messages on the screen) and F-SDK-8302 (prompt compression behind a switch). Lane J,
//! 2026-12-02; written before the code (TDD-RULE). To remove: delete this file and its `mod` line in tests.rs.

use super::*;
use iyakki_ui_sdk::chatdesk::SWITCH_COMPRESS;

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

fn call(h: &mut Host<ChatApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(&ToolInvocation { call: "1".into(), tool: tool.into(), args: args.into() })
}

// ---- F-SDK-8303 ----

#[test]
fn each_pending_message_has_edit_and_drop_buttons_and_a_count_chip() {
    let (mut h, _d) = offline();
    assert!(!has(&mut h, "Not sent: 1") && !has(&mut h, "Drop 1"), "nothing pending: no strip");
    send_text(&mut h, "first");
    send_text(&mut h, "second");
    for name in ["Not sent: 2", "Edit 1", "Drop 1", "Edit 2", "Drop 2"] {
        assert!(has(&mut h, name), "no control {name}: {:?}", names(&h.record()));
    }
    tap(&mut h, "Drop 1");
    assert_eq!(h.app.pending(), vec!["second".to_string()]);
    assert!(has(&mut h, "Not sent: 1") && !has(&mut h, "Drop 2"));
    tap(&mut h, "Edit 1");
    assert_eq!(h.app.input(), "second", "Edit takes the message back into the line");
    assert!(h.app.pending().is_empty());
    assert!(!has(&mut h, "Not sent: 1"), "the strip goes with the last pending message");
}

#[test]
fn edit_with_text_in_the_line_says_so_on_screen_and_loses_nothing() {
    let (mut h, _d) = offline();
    send_text(&mut h, "keep me");
    type_in(&mut h, "being typed");
    tap(&mut h, "Edit 1");
    assert_eq!(h.app.pending(), vec!["keep me".to_string()]);
    assert_eq!(h.app.input(), "being typed");
    assert!(shows(&mut h, "Send or clear the message in the line first."), "{:?}", h.record().texts());
}

#[test]
fn the_pending_buttons_are_finger_sized_and_inside_the_pane_at_three_sizes_and_text_sizes() {
    for (w, hh) in [(360.0f32, 740.0f32), (800.0, 480.0), (1280.0, 720.0)] {
        for scale in [1.0f32, 3.0] {
            let (mut h, _d) = offline();
            h.resize(w, hh);
            h.touch = true;
            h.text_scale = scale;
            send_text(&mut h, "first");
            let l = h.record();
            for name in ["Not sent: 1", "Edit 1", "Drop 1"] {
                let (r, _) = hit_of(&l, name).unwrap_or_else(|| panic!("no control {name} at {w}x{hh} x{scale}: {:?}", names(&l)));
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w + 0.5 && r.y + r.h <= hh + 0.5, "{name} leaves the pane at {w}x{hh} x{scale}: {r:?}");
                if name != "Not sent: 1" {
                    assert!(r.h >= 43.5 && r.w >= 43.5, "{name} is {}x{} at {w}x{hh} x{scale}", r.w, r.h);
                }
            }
        }
    }
}

// ---- F-SDK-8302 ----

fn compressing() -> (Host<ChatApp>, MemChatDesk) {
    // the desk's offers are read when the app is made, so they are set first
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_COMPRESS]);
    d.set_offline(Some("No model is answering."));
    (host_over(d.clone(), 800, 480), d)
}

#[test]
fn the_compress_switch_is_drawn_only_when_the_desk_offers_it_and_starts_off() {
    let (mut h, _d) = offline();
    assert!(!has(&mut h, "Compress"), "no switch for what the host cannot do");
    let (mut h, _d) = compressing();
    assert!(checked_is(&mut h, "Compress", false), "never on by itself: {:?}", names(&h.record()));
    assert!(!shows(&mut h, "Shortening sends"), "the privacy sentence shows once it is on");
    tap(&mut h, "Compress");
    assert!(checked_is(&mut h, "Compress", true));
    assert!(h.app.chat().toasts().iter().any(|t| t == "Shortening sends your pending messages to the model you picked for it."), "a toast, not a line: {:?}", h.app.chat().toasts());
}

#[test]
fn with_the_switch_on_the_group_goes_shortened_and_the_text_before_and_after_is_shown() {
    let (mut h, d) = compressing();
    tap(&mut h, "Compress");
    send_text(&mut h, "please fix the very ugly bug");
    send_text(&mut h, "just add a test");
    d.script(vec![Turn::say("done")]);
    d.set_offline(None);
    settle(&mut h);
    let seen = d.assistant_handle().borrow().seen.clone();
    assert_eq!(seen.len(), 1, "one turn: {seen:?}");
    let t = h.app.transcript();
    assert!(t.iter().any(|l| l == "You: fix the ugly bug\n\nadd a test"), "the shortened text went: {t:?}");
    assert!(t.iter().any(|l| l == "Note: Before: please fix the very ugly bug\n\njust add a test"), "{t:?}");
    assert!(t.iter().any(|l| l == "Note: After: fix the ugly bug\n\nadd a test"), "{t:?}");
}

#[test]
fn with_the_switch_off_the_group_goes_as_written_and_nothing_is_shortened() {
    let (mut h, d) = compressing();
    send_text(&mut h, "please fix it");
    d.script(vec![Turn::say("ok")]);
    d.set_offline(None);
    settle(&mut h);
    assert!(h.app.transcript().iter().any(|l| l == "You: please fix it"), "{:?}", h.app.transcript());
    assert!(!d.calls().iter().any(|c| c == "compress"), "the shortener was never asked");
    assert!(!h.app.transcript().iter().any(|l| l.starts_with("Note: Before:")));
}

#[test]
fn a_shortener_that_refuses_sends_the_group_as_written_and_says_so() {
    let (mut h, d) = compressing();
    tap(&mut h, "Compress");
    send_text(&mut h, "please fix it");
    d.refuse_compress(Some("No small model is set up."));
    d.script(vec![Turn::say("ok")]);
    d.set_offline(None);
    settle(&mut h);
    assert!(h.app.transcript().iter().any(|l| l == "You: please fix it"), "sent as written: {:?}", h.app.transcript());
    assert!(h.app.transcript().iter().any(|l| l.contains("Not shortened: No small model is set up.")), "{:?}", h.app.transcript());
}

#[test]
fn a_chat_tool_sets_the_switch_and_asks_first() {
    let (mut h, _d) = compressing();
    let spec = tool_specs().into_iter().find(|t| t.name == "chat_compress_set").expect("the tool is listed");
    assert!(spec.ask, "turning on a switch that sends text to a model asks the person");
    call(&mut h, "chat_compress_set", "{\"on\":true}").unwrap();
    assert!(checked_is(&mut h, "Compress", true));
    call(&mut h, "chat_compress_set", "{\"on\":false}").unwrap();
    assert!(checked_is(&mut h, "Compress", false));
}

// ---- KI-37600 (lane chatpending, 2026-12-17): a message nobody can answer is pending with a small warning icon, not a long line ----

#[test]
fn a_pending_message_comes_with_a_small_warning_icon_whose_tooltip_says_why_and_no_long_line() {
    let (mut h, d) = host();
    d.set_offline(Some("No chat model is chosen. Open Settings, Models to choose one."));
    send_text(&mut h, "who can answer");
    for name in ["Not sent: 1", "Edit 1", "Drop 1"] {
        assert!(has(&mut h, name), "no control {name}: {:?}", names(&h.record()));
    }
    let l = h.record();
    let (r, hit) = hit_of(&l, "Warning: No chat model is chosen. Open Settings, Models to choose one.").unwrap_or_else(|| panic!("no warning icon: {:?}", names(&l)));
    assert!(r.w <= 60.0 && r.h <= 60.0, "a small icon, not a line: {r:?} {hit:?}");
    assert!(!shows(&mut h, "No chat model is chosen"), "the sentence is not drawn in the bar: {:?}", h.record().texts());
    // the pointer rests on the icon: the tooltip carries the sentence
    h.mouse(r.x + r.w / 2.0, r.y + r.h / 2.0, Phase::Move, 1);
    for _ in 0..40 {
        tick(&mut h);
        h.record();
    }
    let texts = h.record().texts().join(" ");
    assert!(texts.contains("No chat model is chosen. Open Settings, Models to choose one."), "{texts}");
    // a model comes: the group goes and the icon with it
    d.set_offline(None);
    for _ in 0..40 {
        tick(&mut h);
    }
    assert!(h.app.pending().is_empty() && !names(&h.record()).iter().any(|n| n.starts_with("Warning")), "{:?}", names(&h.record()));
}
