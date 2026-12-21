use crate::assistant::*;
use crate::chatview::*;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

fn notes_tool() -> ToolSpec {
    ToolSpec::new("add_note", "Add a note to the list", "{\"type\":\"object\",\"properties\":{\"text\":{\"type\":\"string\"}},\"required\":[\"text\"]}", true)
}

fn peek_tool() -> ToolSpec {
    ToolSpec::new("count_notes", "How many notes there are", "{\"type\":\"object\"}", false)
}

fn cfg() -> SessionConfig {
    SessionConfig { conversation: "main".into(), title: "Notes".into(), tools: vec![notes_tool(), peek_tool()], ..Default::default() }
}

fn view(script: Vec<Turn>) -> (ChatView, std::rc::Rc<std::cell::RefCell<ScriptedAssistant>>) {
    let (port, handle) = SharedAssistant::new(script);
    (ChatView::new(Box::new(port), cfg(), 500), handle)
}

fn draw(v: &mut ChatView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

#[test]
fn a_plain_answer_streams_into_the_transcript() {
    let (mut v, _) = view(vec![Turn::say("Hello there")]);
    assert!(v.send("hi"));
    assert_eq!(v.transcript(), vec!["You: hi".to_string(), "Assistant: Hello there".to_string()]);
    assert!(!v.busy(), "the turn ended with the final answer");
    assert!(!v.send("   "), "an empty message is not sent");
}

#[test]
fn an_app_tool_that_asks_waits_for_the_person_then_runs_in_the_app_and_the_model_sees_the_result() {
    let (mut v, h) = view(vec![Turn::call("I will add it.", "add_note", "{\"text\":\"milk\"}"), Turn::say("Added milk.")]);
    v.send("add milk to my notes");
    assert!(v.busy());
    let a = v.pending_approval().expect("a card is waiting").clone();
    assert_eq!(a.tool, "add_note");
    assert!(v.pump().is_empty(), "nothing runs before the person decides");
    // the card is on screen with two named buttons
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    let allow = action_named(&l, "Allow");
    action_named(&l, "Deny");
    assert!(v.action(allow));
    let calls = v.pump();
    assert_eq!(calls.len(), 1);
    assert_eq!((calls[0].tool.as_str(), calls[0].args.as_str()), ("add_note", "{\"text\":\"milk\"}"));
    v.answer(&calls[0], Ok("Added \"milk\"".into()));
    assert!(!v.busy());
    let t = v.transcript().join("\n");
    assert!(t.contains("Tool add_note done: Added \"milk\"") && t.ends_with("Assistant: Added milk."), "{t}");
    assert_eq!(h.borrow().audit, vec!["assistant.open main", "assistant.tool add_note approved", "assistant.tool add_note ran ok"]);
}

/// F-SDK-7501: the card says how long is left before it times out into denied.
#[test]
fn the_approval_card_counts_down_to_the_time_it_is_denied() {
    assert_eq!(countdown_words(272), "Times out in 4:32, then it is denied.");
    assert_eq!(countdown_words(59), "Times out in 0:59, then it is denied.");
    assert_eq!(countdown_words(600), "Times out in 10:00, then it is denied.");
    assert_eq!(countdown_words(0), "Timed out: it is denied.");
    let (mut v, h) = view(vec![Turn::call("", "add_note", "{\"text\":\"milk\"}"), Turn::say("ok")]);
    v.send("add milk");
    assert!(v.pending_approval().is_some());
    assert_eq!(v.approval_countdown(), None, "a port that says nothing about time gets no countdown");
    assert!(!draw(&mut v, 800.0, 480.0, false, 1.0).texts().iter().any(|t| t.contains("Times out")));
    h.borrow_mut().approval_left = Some(272);
    v.tick();
    assert_eq!(v.approval_countdown().as_deref(), Some("Times out in 4:32, then it is denied."));
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    assert!(l.texts().iter().any(|t| t.contains("Times out in 4:32, then it is denied.")), "{:?}", l.texts());
    action_named(&l, "Allow");
    action_named(&l, "Deny");
    h.borrow_mut().approval_left = Some(271);
    v.tick();
    assert_eq!(v.approval_countdown().as_deref(), Some("Times out in 4:31, then it is denied."), "the line follows the clock");
    // narrow and large text: the card and its two buttons still fit
    let l = draw(&mut v, 360.0, 740.0, true, 3.0);
    action_named(&l, "Allow");
    action_named(&l, "Deny");
    // once the card is answered the countdown is gone
    v.key(UiKey::Char('n'));
    assert_eq!(v.approval_countdown(), None);
}

#[test]
fn a_card_that_timed_out_is_denied_by_the_core_and_the_view_drops_it() {
    let (mut v, h) = view(vec![Turn::call("", "add_note", "{\"text\":\"x\"}"), Turn::say("ok")]);
    v.send("add x");
    h.borrow_mut().approval_left = Some(0);
    v.tick();
    assert_eq!(v.approval_countdown().as_deref(), Some("Timed out: it is denied."));
    h.borrow_mut().push_event(ChatEvent::Decision { call: "call-1".into(), tool: "add_note".into(), approved: false, by: "system".into() });
    v.pump();
    assert!(v.pending_approval().is_none() && v.approval_countdown().is_none());
}

#[test]
fn a_denied_tool_never_reaches_the_app() {
    let (mut v, h) = view(vec![Turn::call("", "add_note", "{\"text\":\"x\"}"), Turn::say("Understood, I did not add it.")]);
    v.send("add x");
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    v.action(action_named(&l, "Deny"));
    assert!(v.pump().is_empty());
    assert!(v.transcript().join("\n").contains("Tool add_note failed: the person did not allow it"));
    assert!(h.borrow().audit.iter().any(|l| l == "assistant.tool add_note denied"));
    assert!(!v.busy());
}

#[test]
fn a_safe_tool_runs_without_a_card_and_y_and_n_decide_only_while_a_card_shows() {
    let (mut v, _) = view(vec![Turn::call("", "count_notes", "{}"), Turn::say("You have 2 notes.")]);
    v.send("how many notes?");
    assert!(v.pending_approval().is_none(), "a read-only tool asks nothing");
    let calls = v.pump();
    assert_eq!(calls.len(), 1, "the call is ready for the app at once");
    v.answer(&calls[0], Ok("2 notes".into()));
    assert!(v.transcript().last().unwrap().ends_with("You have 2 notes."));
    let (mut v2, _) = view(vec![Turn::call("", "add_note", "{\"text\":\"a\"}"), Turn::say("ok")]);
    assert!(!v2.key(UiKey::Char('y')), "no card: y is not the view's");
    v2.send("add a");
    assert!(v2.key(UiKey::Char('n')), "a card is showing: n denies");
    assert!(v2.pending_approval().is_none());
}

#[test]
fn tick_hands_the_app_its_tool_calls_and_does_nothing_before_the_session_is_open() {
    let (mut v, _) = view(vec![Turn::call("", "count_notes", "{}"), Turn::say("Two.")]);
    assert!(v.tick().is_empty(), "nothing is open yet");
    v.send("count");
    let calls = v.tick();
    assert_eq!(calls.len(), 1);
    assert!(v.tick().is_empty(), "a call is handed out once");
}

#[test]
fn the_context_the_app_attaches_is_what_the_model_is_shown_and_it_can_change() {
    let (mut v, h) = view(vec![Turn::say("a"), Turn::say("b")]);
    v.set_context(vec![ContextItem::new(ContextKind::Document, "Shopping", "milk, eggs")]);
    v.send("what is on my list?");
    v.set_context(vec![ContextItem::new(ContextKind::Selection, "Selected note", "eggs")]);
    v.send("and this?");
    let seen = h.borrow().seen.clone();
    assert!(seen[0].contains("Document Shopping: milk, eggs"), "{seen:?}");
    assert!(seen[1].contains("Selection Selected note: eggs") && !seen[1].contains("milk"), "{seen:?}");
}

#[test]
fn model_and_role_are_chosen_through_the_port_and_a_refusal_is_a_sentence_in_the_view() {
    let (mut v, h) = view(vec![Turn::say("a")]);
    v.send("hi");
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    v.action(action_named(&l, "Model: default"));
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    v.action(action_named(&l, "Role: default"));
    v.send("again");
    assert!(h.borrow().seen[1].starts_with("model=scripted role=assistant"), "{:?}", h.borrow().seen);
    let (mut bad, hb) = view(vec![]);
    hb.borrow_mut().refuse = Some("The assistant needs a model: open Settings, Models.".into());
    assert!(!bad.send("hi"));
    assert_eq!(bad.error(), Some("The assistant needs a model: open Settings, Models."));
    let l = draw(&mut bad, 800.0, 480.0, false, 1.0);
    assert!(l.texts().iter().any(|t| t.contains("needs a model")));
}

#[test]
fn stop_cancels_a_waiting_turn_and_the_same_conversation_comes_back_with_its_history() {
    let (mut v, h) = view(vec![Turn::call("", "add_note", "{\"text\":\"x\"}")]);
    v.send("add x");
    assert!(v.busy());
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    v.action(action_named(&l, "Stop"));
    assert!(!v.busy() && v.pending_approval().is_none());
    assert!(v.transcript().last().unwrap().contains("stopped by the person"));
    // a second view over the same port and the same conversation name gets the history back
    h.borrow_mut().push_script(vec![Turn::say("fine")]);
    let mut again = ChatView::new(Box::new(SharedAssistant(h.clone())), cfg(), 500);
    again.send("one more");
    assert!(again.transcript().iter().any(|l| l == "You: add x"), "{:?}", again.transcript());
}

// F-SDK-7495 (docs/development/TAB-BEHAVIOUR-2026-12-03.md, CHAT): Tab used to take the focus off the message field, and with no walk on
// CHAT no key gave it back (only Ctrl+V or a tap did), so typing stopped. Tab is now the app's in the field and the field keeps the keyboard.
#[test]
fn tab_does_not_take_the_focus_off_the_message_field() {
    let (mut v, _) = view(vec![Turn::say("pong")]);
    v.focused = true;
    assert!(!v.key(UiKey::Tab), "Tab in the field is the app's, the field does not use it");
    assert!(v.wants_keyboard(), "the field keeps the keyboard after Tab");
    assert!(v.key(UiKey::Char('a')), "the next letter is typed into the field");
}

#[test]
fn typing_in_the_field_sends_with_enter_and_keys_are_the_fields_only_while_it_has_focus() {
    let (mut v, _) = view(vec![Turn::say("pong")]);
    assert!(!v.key(UiKey::Char('a')), "not focused: the app keeps its keys");
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    v.action(action_named(&l, "Ask the assistant"));
    assert!(v.wants_keyboard());
    for c in "ping".chars() {
        assert!(v.key(UiKey::Char(c)));
    }
    assert!(v.text(" pong"));
    assert_eq!(v.input, "ping pong");
    v.key(UiKey::Enter);
    assert_eq!(v.input, "");
    assert!(v.transcript().contains(&"You: ping pong".to_string()));
    assert!(v.key(UiKey::Esc) && !v.wants_keyboard());
}

#[test]
fn the_view_stays_inside_its_rectangle_with_named_targets_at_every_size_and_text_size() {
    for (w, h, touch) in [(360.0, 740.0, true), (800.0, 480.0, false), (1280.0, 720.0, false)] {
        for scale in [1.0f32, 3.0] {
            let (mut v, _) = view(vec![Turn::call("Adding it now, this is a long sentence so that the card has to wrap onto more than one line of text", "add_note", "{\"text\":\"a very long note text that goes on and on\"}")]);
            v.send("add a very long note with many many words in it so that the transcript wraps around the narrow pane");
            let l = draw(&mut v, w, h, touch, scale);
            let area = Rect::new(0.0, 0.0, w, h);
            for n in l.a11y() {
                assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.right() <= area.right() + 0.5 && n.rect.bottom() <= area.bottom() + 0.5, "{} sticks out at {w}x{h} x{scale}: {:?}", n.name, n.rect);
                if touch {
                    assert!(n.rect.h >= 44.0 - 0.1, "{} is smaller than a touch target at {w}x{h}", n.name);
                }
            }
            let names: Vec<String> = l.a11y().iter().map(|n| n.name.clone()).collect();
            for want in ["Ask the assistant", "Stop"] {
                assert!(names.iter().any(|n| n == want), "{want} missing at {w}x{h} x{scale}: {names:?}");
            }
            // the newest lines are the ones in view (at 3x text a narrow pane shows only the last few)
            assert!(l.texts().len() > 4, "the transcript is drawn at {w}x{h} x{scale}: {:?}", l.texts());
            if scale == 1.0 && w > 700.0 {
                assert!(l.texts().iter().any(|t| t.starts_with("add a very long note")), "the message is drawn at {w}x{h}");
            }
        }
    }
}

#[test]
fn wrapping_cuts_a_long_word_and_keeps_every_line_inside_the_width() {
    let mut c = ListCanvas::new(100.0, 100.0);
    let lines = wrap(&mut c, 14.0, crate::canvas::TextStyle::Regular, "a verylongwordwithoutanyspacesatall and short\nnext", 90.0);
    assert!(lines.len() >= 3);
    for l in &lines {
        use crate::canvas::Canvas;
        assert!(c.measure(14.0, l, crate::canvas::TextStyle::Regular) <= 90.0 + 0.1, "{l}");
    }
    assert_eq!(lines.last().unwrap(), "next");
}

#[test]
fn the_choices_are_listed_with_the_one_in_use_and_choosing_one_goes_to_the_port() {
    let (mut v, h) = view(vec![Turn::say("a")]);
    let (models, at) = v.choices(true);
    assert_eq!(models.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["scripted", "second"]);
    assert_eq!(at, 0, "the first one is the default and is in use until another is chosen");
    v.choose(true, "second");
    assert_eq!(v.choices(true).1, 1);
    assert_eq!(v.model_word(), "Second model");
    v.choose(false, "concise");
    assert_eq!(v.choices(false).1, 1);
    v.send("hi");
    assert!(h.borrow().seen[0].starts_with("model=second role=concise"), "{:?}", h.borrow().seen);
    // an id that is not a choice is a sentence in the transcript and changes nothing
    v.choose(true, "gone");
    assert_eq!(v.choices(true).1, 1);
    assert!(v.error().unwrap().contains("not one of the choices"));
}

#[test]
fn the_chip_actions_are_the_apps_to_answer_when_it_has_a_chooser_of_its_own() {
    let (mut v, _) = view(vec![]);
    v.open();
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    let (m, r) = v.chooser_actions();
    assert_eq!((action_named(&l, "Model: default"), action_named(&l, "Role: default")), (m, r));
    assert!(v.owns(m) && v.owns(r));
}

struct Picky {
    inner: ScriptedAssistant,
    opened_with: std::rc::Rc<std::cell::RefCell<Vec<Option<String>>>>,
}

impl AssistantPort for Picky {
    fn models(&mut self) -> Vec<Choice> {
        self.inner.models()
    }
    fn roles(&mut self) -> Vec<Choice> {
        self.inner.roles()
    }
    fn open(&mut self, cfg: &SessionConfig) -> AssistResult<bool> {
        self.opened_with.borrow_mut().push(cfg.model.clone());
        if cfg.model.as_deref() == Some("gone") {
            return Err(AssistError::Refused("that model is not one of the choices".into()));
        }
        self.inner.open(cfg)
    }
    fn send(&mut self, text: &str) -> AssistResult<()> {
        self.inner.send(text)
    }
    fn poll(&mut self) -> Vec<ChatEvent> {
        self.inner.poll()
    }
}

#[test]
fn a_remembered_model_that_is_gone_opens_the_session_with_the_default_instead_of_failing() {
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut c = cfg();
    c.model = Some("gone".into());
    let mut inner = ScriptedAssistant::default();
    inner.push_script(vec![Turn::say("hi there")]);
    let mut v = ChatView::new(Box::new(Picky { inner, opened_with: opened.clone() }), c, 500);
    assert!(v.send("hello"), "the message goes");
    assert_eq!(*opened.borrow(), vec![Some("gone".to_string()), None], "the second open has no model");
    assert_eq!(v.choices(true).1, 0);
    assert!(v.transcript().iter().any(|l| l.contains("hi there")));
}

#[test]
fn a_remembered_choice_that_is_still_there_is_the_one_in_use_when_the_session_opens() {
    let mut c = cfg();
    c.model = Some("second".into());
    c.role = Some("concise".into());
    let (port, _) = SharedAssistant::new(vec![]);
    let mut v = ChatView::new(Box::new(port), c, 500);
    v.open();
    assert_eq!((v.model_word(), v.role_word()), ("Second model".to_string(), "Concise".to_string()));
}

// ---- F-SDK-7500: the status line and the buttons that never move ------------------------------------------------------------------------------

fn texts_of(l: &DisplayList) -> Vec<String> {
    l.texts().iter().map(|s| s.to_string()).collect()
}

/// The rectangle of the hit named `name` (Send and Stop are one place).
fn rect_named(l: &DisplayList, name: &str) -> Rect {
    l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

#[test]
fn the_status_line_says_idle_thinking_waiting_for_you_and_stopped_with_the_elapsed_time() {
    // a tool that only reads runs without a card: the assistant is "thinking" until the app answers
    let (mut v, _) = view(vec![Turn::call("", "count_notes", "{}")]);
    assert_eq!(v.status_line(), "Idle");
    assert!(v.send("how many notes"));
    assert_eq!(v.status_line(), "Thinking, 0 s");
    for _ in 0..25 {
        v.tick();
    }
    assert_eq!(v.status_line(), "Thinking, 2 s", "ten heartbeats a second");
    v.cancel();
    assert_eq!(v.status_line(), "Stopped, 2 s", "the time stops with the run");
    for _ in 0..100 {
        v.tick();
    }
    assert_eq!(v.status_line(), "Stopped, 2 s");
    // a tool that asks: the card is the wait, and the line names the tool
    let (mut w, _) = view(vec![Turn::call("", "add_note", "{\"text\":\"x\"}"), Turn::say("done")]);
    w.send("add x");
    for _ in 0..10 {
        w.tick();
    }
    assert_eq!(w.status_line(), "Waiting for you: add_note, 1 s");
    // a finished answer is idle again
    let l = draw(&mut w, 800.0, 480.0, false, 1.0);
    w.action(action_named(&l, "Allow"));
    for c in w.pump() {
        w.answer(&c, Ok("ok".into()));
    }
    assert_eq!(w.status_line(), "Idle");
}

#[test]
fn the_status_line_is_drawn_only_where_the_app_asks_for_it_and_stays_inside_the_pane() {
    let (mut v, _) = view(vec![Turn::call("", "count_notes", "{}")]);
    v.send("go");
    assert!(!texts_of(&draw(&mut v, 800.0, 480.0, false, 1.0)).iter().any(|t| t.starts_with("Thinking")), "off by default: nothing moves for the apps that did not ask");
    v.status_line_shown = true;
    for (w, h, touch) in [(360.0, 740.0, true), (800.0, 480.0, false), (1280.0, 720.0, false)] {
        let l = draw(&mut v, w, h, touch, 1.0);
        assert!(texts_of(&l).iter().any(|t| t == "Thinking, 0 s"), "{w}x{h}: {:?}", texts_of(&l));
    }
}

#[test]
fn send_and_stop_are_one_place_and_the_field_does_not_change_width_when_the_assistant_works() {
    for (w, h, touch) in [(360.0, 740.0, true), (800.0, 480.0, false), (1280.0, 720.0, false)] {
        for shown in [false, true] {
            let (mut v, _) = view(vec![Turn::call("", "count_notes", "{}")]);
            v.status_line_shown = shown;
            let idle = draw(&mut v, w, h, touch, 1.0);
            let (send, field) = (rect_named(&idle, "Send"), rect_named(&idle, "Ask the assistant"));
            v.send("go");
            let busy = draw(&mut v, w, h, touch, 1.0);
            assert_eq!((rect_named(&busy, "Stop"), rect_named(&busy, "Ask the assistant")), (send, field), "{w}x{h} status line {shown}");
        }
    }
}

/// F-SDK-8601: a run that ended because the core restarted in place (the core says so in one sentence) offers a Resume button; pressing it opens the
/// conversation again, so the history the core kept comes back, once. An ordinary failure offers no Resume.
#[test]
fn a_run_ended_by_a_core_restart_offers_resume_and_resume_brings_the_kept_history_back_once() {
    let (mut v, h) = view(vec![Turn::say("first answer")]);
    assert!(v.send("hello"));
    h.borrow_mut().push_event(ChatEvent::Failed("The core was restarted, so this run ended. Press Resume to continue.".into()));
    v.pump();
    assert!(v.lost(), "the sentence of a lost session is told apart from any other failure");
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    let resume = action_named(&l, "Resume");
    assert!(v.owns(resume));
    assert!(v.action(resume));
    assert!(!v.lost(), "the conversation is open again");
    let t = v.transcript();
    assert_eq!(t.iter().filter(|l| *l == "You: hello").count(), 1, "the history came back once, not twice: {t:?}");
    assert!(t.iter().any(|l| l == "Assistant: first answer"), "{t:?}");
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    assert!(!l.a11y().iter().any(|n| n.name == "Resume"), "the button goes away once it was used");
}

#[test]
fn an_ordinary_failure_offers_no_resume_and_a_resume_the_core_refuses_keeps_the_button_and_the_words_on_screen() {
    let (mut v, h) = view(vec![Turn::say("a")]);
    v.send("hi");
    h.borrow_mut().push_event(ChatEvent::Failed("the model did not answer".into()));
    v.pump();
    assert!(!v.lost());
    assert!(!draw(&mut v, 800.0, 480.0, false, 1.0).a11y().iter().any(|n| n.name == "Resume"));
    // a restart, and the core refuses to open the conversation again
    h.borrow_mut().push_event(ChatEvent::Failed("The core was restarted, so this run ended. Press Resume to continue.".into()));
    v.pump();
    assert!(v.lost());
    h.borrow_mut().refuse = Some("nobody is signed in".into());
    let before = v.transcript();
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    v.action(action_named(&l, "Resume"));
    assert!(v.lost(), "still lost: the button stays");
    assert!(before.iter().all(|line| v.transcript().contains(line)), "what the person saw is still there");
    assert!(v.error().is_some_and(|e| e.contains("nobody is signed in")));
}

// ---- F-SDK-3505: the `ready` and `after_send` hooks (the app no longer wraps the send) ----------------------------------------------------

/// A message sent by Enter or by the Send button asks the ready hook first: not ready keeps it as pending (the line is emptied, no red line, the port is not
/// touched); ready sends it and calls the after-send hook once. A refusal of the before-send hook calls neither.
#[test]
fn the_ready_hook_holds_a_message_and_the_after_send_hook_runs_once_for_each_message_that_went() {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    let (mut v, h) = view(vec![Turn::say("one"), Turn::say("two"), Turn::say("three")]);
    let ready: Rc<RefCell<Result<(), String>>> = Rc::new(RefCell::new(Err("No model is answering yet.".into())));
    let sent = Rc::new(Cell::new(0u32));
    let (r2, s2) = (ready.clone(), sent.clone());
    v.set_ready_hook(Box::new(move || r2.borrow().clone()));
    v.set_after_send(Box::new(move || s2.set(s2.get() + 1)));
    // not ready: Enter holds it
    v.focused = true;
    v.input = "first".into();
    assert!(v.key(UiKey::Enter));
    assert_eq!(v.input, "", "the line is emptied");
    assert!(v.transcript().contains(&"Not sent yet: first".to_string()), "{:?}", v.transcript());
    assert!(v.error().is_none() && !v.busy() && sent.get() == 0, "no red line, nothing sent, no after hook");
    assert!(h.borrow().audit.iter().all(|a| !a.contains("send")), "the port was not touched: {:?}", h.borrow().audit);
    // not ready: the Send button holds it too
    v.input = "second".into();
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    v.action(action_named(&l, "Send"));
    assert_eq!(v.input, "");
    assert_eq!(v.transcript().iter().filter(|l| l.starts_with("Not sent yet")).count(), 2);
    // ready again: the next message goes; the pending group goes by release_pending without being held again
    *ready.borrow_mut() = Ok(());
    v.input = "third".into();
    assert!(v.key(UiKey::Enter));
    assert!(v.transcript().contains(&"You: third".to_string()) && sent.get() == 1, "{:?}", v.transcript());
    assert!(!v.busy());
    *ready.borrow_mut() = Err("offline".into());
    assert!(v.release_pending(), "the pending group is sent by the app's own call, never held by the hook");
    assert!(v.transcript().iter().any(|l| l == "You: first\n\nsecond"), "{:?}", v.transcript());
}

#[test]
fn a_refusal_of_the_before_send_hook_calls_neither_the_ready_nor_the_after_send_hook_side_effects() {
    use std::cell::Cell;
    use std::rc::Rc;
    let (mut v, _) = view(vec![Turn::say("x")]);
    let sent = Rc::new(Cell::new(0u32));
    let s2 = sent.clone();
    v.set_before_send(Box::new(|_| Err("Pick the files first.".into())));
    v.set_after_send(Box::new(move || s2.set(s2.get() + 1)));
    v.focused = true;
    v.input = "go".into();
    v.key(UiKey::Enter);
    assert_eq!((v.input.as_str(), sent.get()), ("go", 0), "the text stays in the box and nothing is told");
    assert_eq!(v.error(), Some("Pick the files first."));
}

#[test]
fn the_status_line_ends_with_the_tools_offered_and_the_request_parts_once_the_core_said_them() {
    // KI-44902: the footer of the old tile (`tools: N of M · request ~K (system, tools, chat, outputs)`) in the status line of the SDK Chat
    let (mut v, _) = view(vec![Turn::say("hi")]);
    assert_eq!(v.status_line(), "Idle", "no request yet: nothing to say");
    v.budget_event(74, 1272, 900, 3100, 1200, 1000);
    assert_eq!(v.status_line(), "Idle \u{b7} tools: 74 of 1272 \u{b7} request ~6.2k (system 900, tools 3.1k, chat 1.2k, outputs 1.0k)");
    v.budget_event(0, 1272, 900, 0, 50, 0);
    assert!(v.status_line().contains("tools: 0 of 1272"), "a request that was offered none says so");
}
