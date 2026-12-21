//! F-ASK-1: the assistant's typed question in the CHAT app: the card under the question, the person's pick as the reply, and the two chat tools `chat_question`
//! (a free read) and `chat_question_answer` (answers as the person would, for a dev client). Written before the code.

use super::*;
use iyakki_ui_sdk::askquestion::{AskKind, AskQuestion};

fn call(h: &mut Host<ChatApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(&ToolInvocation { call: "1".into(), tool: tool.into(), args: args.into() })
}

fn ask(h: &mut Host<ChatApp>, d: &MemChatDesk, q: AskQuestion) {
    d.script(vec![Turn::say("Let me ask you something.")]);
    type_in(h, "generate a learning plan 21 days yoga");
    enter(h);
    {
        let handle = d.assistant_handle();
        let mut a = handle.borrow_mut();
        a.push_script(vec![Turn::say("Added them to your calendar.")]);
        a.push_question("q1", q);
    }
    for _ in 0..80 {
        tick(h);
    }
}

fn weekly() -> AskQuestion {
    AskQuestion::with_options("How often?", AskKind::Choice, &[("d", "Daily"), ("w", "Weekly")])
}

#[test]
fn the_question_is_drawn_with_a_button_per_answer_and_a_press_is_the_reply() {
    for (w, hh) in SIZES {
        let (mut h, d) = host();
        h.resize(w as f32, hh as f32);
        ask(&mut h, &d, AskQuestion::yes_no("Want me to add the 21 sessions to your calendar?"));
        let l = h.record();
        let yes = hit_of(&l, "Yes").unwrap_or_else(|| panic!("{w}x{hh}: no Yes button")).0.clone();
        assert!(hit_of(&l, "No").is_some() && hit_of(&l, "Skip").is_some(), "{w}x{hh}");
        assert!(yes.h >= 24.0 && yes.right() <= w as f32 + 0.5 && yes.bottom() <= hh as f32 + 0.5, "{w}x{hh}: {yes:?}");
        let a = hit_of(&l, "Yes").unwrap().1.action;
        h.event(&UiEvent::Action(a));
        settle(&mut h);
        let t = h.record().texts().join(" ");
        assert!(t.contains("Want me to add the 21 sessions to your calendar?") && t.contains("Yes") && t.contains("Added them to your calendar."), "{w}x{hh}: {t}");
    }
}

#[test]
fn chat_question_reads_the_waiting_question_and_chat_question_answer_answers_it() {
    let (mut h, d) = host();
    for t in ["chat_question", "chat_question_answer"] {
        let spec = tool_specs().into_iter().find(|s| s.name == t).unwrap_or_else(|| panic!("{t} is listed"));
        assert!(!spec.ask, "{t} needs no card: it is the person's own answer, and the model waits on its question");
    }
    assert_eq!(call(&mut h, "chat_question", "{}").unwrap(), "No question is waiting.");
    assert!(call(&mut h, "chat_question_answer", "{\"ids\":\"d\"}").unwrap_err().contains("no question is waiting"));
    ask(&mut h, &d, weekly());
    let say = call(&mut h, "chat_question", "{}").unwrap();
    assert!(say.contains("How often?") && say.contains("d: Daily") && say.contains("w: Weekly") && say.contains("or skip"), "{say}");
    assert!(call(&mut h, "chat_question_answer", "{\"ids\":\"zzz\"}").unwrap_err().contains("not one of the options"));
    assert!(call(&mut h, "chat_question_answer", "{\"text\":\"hourly\"}").unwrap_err().contains("no typed answer"));
    assert_eq!(call(&mut h, "chat_question_answer", "{\"ids\":\"w\"}").unwrap(), "Answered: Weekly.");
    assert_eq!(d.assistant_handle().borrow().answers[0].2, "id:w\n");
    settle(&mut h);
    assert!(h.record().texts().iter().any(|t| t.contains("Added them to your calendar.")));
    // a skip
    ask(&mut h, &d, weekly());
    assert_eq!(call(&mut h, "chat_question_answer", "{\"skip\":true}").unwrap(), "Answered: Skipped.");
    assert!(!d.assistant_handle().borrow().answers[1].1);
}

#[test]
fn the_status_line_says_it_waits_for_the_answer() {
    let (mut h, d) = host();
    ask(&mut h, &d, weekly());
    assert!(call(&mut h, "chat_status", "{}").unwrap().starts_with("Waiting for your answer"));
}
