//! F-SDK-8305: the Chat app shows the status line too (the one the editor's assistant shows, F-SDK-7500) and a free chat tool `chat_status`
//! says it in words. Written before the code, lane I 2026-12-02.

use super::*;

fn call(h: &mut Host<ChatApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(&ToolInvocation { call: "1".into(), tool: tool.into(), args: args.into() })
}

#[test]
fn the_chat_app_draws_the_status_line() {
    let (mut h, _d) = host();
    assert!(h.record().texts().iter().any(|t| *t == "Idle"), "{:?}", h.record().texts());
}

/// F-SDK-8800: the key at the right end of the input row (Send, then Stop) and the message field stay where they are when the answer starts, while it
/// runs and when it is over, with the status line on, at four sizes and at text 1x and 3x. A stand-in for the device check: the layout is the part
/// that can jump (the real font only changes the measured widths, which these two text sizes already vary).
#[test]
fn the_stop_key_stays_where_send_was_while_the_status_line_changes() {
    for (w, hh) in [(360.0f32, 740.0f32), (800.0, 480.0), (1280.0, 720.0), (2560.0, 1600.0)] {
        for scale in [1.0f32, 3.0] {
            let (mut h, d) = host();
            h.resize(w, hh);
            h.text_scale = scale;
            d.script(vec![Turn::call("one moment", "chat_options", "{}"), Turn::say("noon")]);
            let idle = h.record();
            let (send, field) = (*hit_of(&idle, "Send").expect("Send").0, *hit_of(&idle, "Ask the assistant").expect("field").0);
            type_in(&mut h, "what time is it");
            enter(&mut h);
            let busy = h.record();
            // (at text 3x on a phone the pane is too low for the line, and the line is then skipped: the transcript has first claim)
            assert!(scale > 1.0 || busy.texts().iter().any(|t| t.starts_with("Thinking")), "the run shows its status line at {w}x{hh} x{scale}");
            assert_eq!(*hit_of(&busy, "Stop").expect("Stop").0, send, "Stop is Send's place at {w}x{hh} x{scale}");
            assert_eq!(*hit_of(&busy, "Ask the assistant").expect("field").0, field, "the field stays at {w}x{hh} x{scale}");
            settle(&mut h);
            let after = h.record();
            assert_eq!(*hit_of(&after, "Send").expect("Send").0, send, "Send is back in place at {w}x{hh} x{scale}");
        }
    }
}

#[test]
fn chat_status_is_a_free_read_that_says_the_status_line_and_what_is_waiting() {
    let (mut h, d) = host();
    let spec = tool_specs().into_iter().find(|t| t.name == "chat_status").expect("the tool is listed");
    assert!(!spec.ask, "a read needs no approval");
    assert_eq!(call(&mut h, "chat_status", "{}").unwrap(), "Idle");
    d.set_offline(Some("No model is answering."));
    type_in(&mut h, "first");
    enter(&mut h);
    let say = call(&mut h, "chat_status", "{}").unwrap();
    assert!(say.starts_with("Idle") && say.contains("1 message is waiting to be sent"), "{say}");
}
