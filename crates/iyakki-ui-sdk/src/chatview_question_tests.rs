//! F-ASK-1: the assistant's typed question in the chat: Yes and No buttons, radio rows, checkbox rows with Confirm, a searchable list, the keys, the transcript,
//! the sizes from a phone to a large screen at 1x to 3x text, and the answer that goes back to the core as text.

use crate::askcard::{AskKind, AskQuestion, Outcome};
use crate::assistant::*;
use crate::chatview::*;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

type Handle = std::rc::Rc<std::cell::RefCell<ScriptedAssistant>>;

fn view_with(q: AskQuestion) -> (ChatView, Handle) {
    let (port, h) = SharedAssistant::new(vec![Turn::say("Let me ask you something.")]);
    let mut v = ChatView::new(Box::new(port), SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() }, 500);
    v.open();
    v.send("generate a learning plan 21 days yoga");
    {
        // the made-up model asks instead of saying anything: the turn waits for the person
        let mut s = h.borrow_mut();
        s.push_script(vec![Turn::say("Done, I added them.")]);
        s.push_question("q1", q);
    }
    v.pump();
    (v, h)
}

fn draw(v: &mut ChatView, w: f32, h: f32, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, true);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn named(l: &DisplayList, name: &str) -> Option<(u32, Rect)> {
    l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some((h.action, *r)) } else { None })
}

fn press(v: &mut ChatView, name: &str, w: f32, h: f32) {
    let l = draw(v, w, h, 1.0);
    let (a, _) = named(&l, name).unwrap_or_else(|| panic!("no control {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()));
    assert!(v.action(a));
}

fn calendar() -> AskQuestion {
    AskQuestion::yes_no("Want me to add the 21 sessions to your calendar?")
}

#[test]
fn a_yes_no_question_is_two_buttons_and_the_answer_is_the_persons_reply_in_the_transcript() {
    let (mut v, h) = view_with(calendar());
    assert!(v.busy() && v.pending_question().is_some());
    let l = draw(&mut v, 800.0, 480.0, 1.0);
    assert!(named(&l, "Yes").is_some() && named(&l, "No").is_some() && named(&l, "Skip").is_some());
    press(&mut v, "Yes", 800.0, 480.0);
    let t = v.transcript().join("\n");
    assert!(t.contains("Assistant: Want me to add the 21 sessions to your calendar?") && t.contains("You: Yes") && t.ends_with("Assistant: Done, I added them."), "{t}");
    assert_eq!(h.borrow().answers, vec![("q1".to_string(), true, "id:yes\n".to_string())]);
    assert!(h.borrow().audit.iter().any(|a| a == "assistant.question answered"));
    assert!(v.pending_question().is_none() && !v.busy());
}

#[test]
fn y_n_enter_and_escape_answer_a_yes_no_question_and_escape_skips() {
    for (key, want) in [(UiKey::Char('y'), "id:yes\n"), (UiKey::Char('n'), "id:no\n"), (UiKey::Enter, "id:yes\n"), (UiKey::Esc, "skip")] {
        let (mut v, h) = view_with(calendar());
        assert!(v.key(key));
        let a = h.borrow().answers.clone();
        assert_eq!(a.len(), 1, "{key:?}");
        assert_eq!((a[0].1, a[0].2.as_str()), (want != "skip", want), "{key:?}");
    }
    let (mut v, h) = view_with(calendar());
    press(&mut v, "Skip", 800.0, 480.0);
    let t = v.transcript().join("\n");
    assert!(t.contains("You: Skipped") && !h.borrow().answers[0].1, "{t} / {:?}", h.borrow().answers);
}

fn daily() -> AskQuestion {
    AskQuestion::with_options("How often should I schedule them?", AskKind::Choice, &[("d", "Daily at 18:00"), ("w", "Weekdays only"), ("e", "Every other day")])
}

#[test]
fn a_choice_is_rows_and_a_press_on_one_answers_with_its_id_and_shows_its_label() {
    let (mut v, h) = view_with(daily());
    press(&mut v, "Weekdays only", 800.0, 480.0);
    assert_eq!(h.borrow().answers[0].2, "id:w\n");
    assert!(v.transcript().join("\n").contains("You: Weekdays only"));
}

#[test]
fn arrows_and_enter_pick_a_row_of_a_choice() {
    let (mut v, h) = view_with(daily());
    draw(&mut v, 800.0, 480.0, 1.0);
    assert!(v.key(UiKey::Down) && v.key(UiKey::Down));
    assert!(v.key(UiKey::Enter));
    assert_eq!(h.borrow().answers[0].2, "id:e\n");
}

fn topics() -> AskQuestion {
    AskQuestion::with_options("Which topics?", AskKind::Multi, &[("a", "Breathing"), ("b", "Balance"), ("c", "Strength")])
}

#[test]
fn checkbox_rows_need_confirm_and_send_every_ticked_id() {
    let (mut v, h) = view_with(topics());
    press(&mut v, "Breathing", 800.0, 480.0);
    assert!(h.borrow().answers.is_empty(), "a tick answers nothing yet");
    press(&mut v, "Strength", 800.0, 480.0);
    press(&mut v, "Confirm", 800.0, 480.0);
    assert_eq!(h.borrow().answers[0].2, "id:a\nid:c\n");
    assert!(v.transcript().join("\n").contains("You: Breathing, Strength"));
}

#[test]
fn space_ticks_and_enter_confirms() {
    let (mut v, h) = view_with(topics());
    draw(&mut v, 800.0, 480.0, 1.0);
    assert!(v.key(UiKey::Char(' ')) && v.key(UiKey::Down) && v.key(UiKey::Char(' ')) && v.key(UiKey::Enter));
    assert_eq!(h.borrow().answers[0].2, "id:a\nid:b\n");
}

fn cities() -> AskQuestion {
    let owned: Vec<(String, String)> = (0..400).map(|i| (format!("c{i}"), format!("City {i} of the world"))).collect();
    let refs: Vec<(&str, &str)> = owned.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    AskQuestion::with_options("Which city?", AskKind::List, &refs)
}

#[test]
fn a_long_list_has_a_search_box_and_typing_filters_it() {
    let (mut v, h) = view_with(cities());
    let l = draw(&mut v, 800.0, 480.0, 1.0);
    assert!(l.a11y().iter().any(|n| n.name.contains("Search")), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(v.text("City 399"), "the letters go to the list's search while the card waits");
    draw(&mut v, 800.0, 480.0, 1.0);
    assert!(v.key(UiKey::Enter));
    assert_eq!(h.borrow().answers[0].2, "id:c399\n");
}

#[test]
fn other_row_hands_the_field_the_keys_and_typed_words_are_the_answer() {
    let mut q = daily();
    q.allow_other = true;
    let (mut v, h) = view_with(q);
    draw(&mut v, 800.0, 480.0, 1.0);
    for _ in 0..3 {
        assert!(v.key(UiKey::Down));
    }
    assert!(v.key(UiKey::Enter), "Enter on the Other... row");
    assert!(h.borrow().answers.is_empty());
    assert!(v.wants_keyboard(), "the field has the keys now");
    v.text("every Sunday");
    assert!(v.key(UiKey::Enter));
    assert_eq!(h.borrow().answers[0].2, "text:every Sunday\n");
    assert!(v.transcript().join("\n").contains("You: every Sunday"));
}

#[test]
fn a_text_question_focuses_the_field_and_a_question_that_takes_no_words_refuses_them() {
    let (mut v, h) = view_with(AskQuestion { kind: AskKind::Text, ..AskQuestion::yes_no("What is your name?") });
    assert!(v.wants_keyboard());
    v.text("Asha");
    assert!(v.key(UiKey::Enter));
    assert_eq!(h.borrow().answers[0].2, "text:Asha\n");
    // a choice takes no typed words: the tool of a dev client is refused in a sentence and nothing is sent
    let (mut v, h) = view_with(daily());
    assert!(v.answer_question_with(&[], "hourly", false).unwrap_err().contains("no typed answer"));
    assert!(v.answer_question_with(&["zzz".into()], "", false).unwrap_err().contains("not one of the options"));
    assert!(h.borrow().answers.is_empty() && v.pending_question().is_some());
    assert_eq!(v.answer_question_with(&["d".into()], "", false).unwrap(), "Daily at 18:00");
    assert!(v.answer_question_with(&["d".into()], "", false).is_err(), "no question waits any more");
}

#[test]
fn a_question_that_cannot_be_skipped_has_no_skip_button_and_escape_does_nothing() {
    let mut q = calendar();
    q.skip = false;
    let (mut v, h) = view_with(q);
    assert!(named(&draw(&mut v, 800.0, 480.0, 1.0), "Skip").is_none());
    v.key(UiKey::Esc);
    assert!(h.borrow().answers.is_empty() && v.pending_question().is_some());
}

#[test]
fn stop_takes_the_card_away_and_the_default_row_is_where_the_keys_start() {
    let (mut v, _) = view_with(calendar());
    v.cancel();
    assert!(v.pending_question().is_none());
    let mut q = daily();
    q.default = "e".into();
    let (mut v, h) = view_with(q);
    draw(&mut v, 800.0, 480.0, 1.0);
    assert!(v.key(UiKey::Enter));
    assert_eq!(h.borrow().answers[0].2, "id:e\n", "Enter on the default row");
}

#[test]
fn the_card_fits_from_a_phone_to_a_large_screen_at_every_text_size_and_never_covers_the_input_row() {
    for q in [calendar(), daily(), topics(), cities()] {
        for (w, h) in [(360.0f32, 800.0f32), (800.0, 480.0), (1280.0, 720.0), (2560.0, 1600.0)] {
            for ts in [1.0f32, 2.0, 3.0] {
                let (mut v, _) = view_with(q.clone());
                let l = draw(&mut v, w, h, ts);
                let field_y = l.ops.iter().find_map(|o| if let Op::Text { y, text, .. } | Op::TextEx { y, text, .. } = o { text.starts_with("Ask the").then_some(*y) } else { None });
                for o in &l.ops {
                    if let Op::Hit(r, hit) = o {
                        if ["Yes", "No", "Skip", "Confirm"].contains(&hit.name.as_str()) {
                            assert!(r.h >= 24.0, "{w}x{h} x{ts} {}: touch target {} high", hit.name, r.h);
                            assert!(r.right() <= w + 0.5 && r.bottom() <= h + 0.5 && r.x >= -0.5, "{w}x{h} x{ts} {}: inside the pane: {r:?}", hit.name);
                            if let Some(fy) = field_y {
                                assert!(r.bottom() <= fy + 0.5, "{w}x{h} x{ts} {}: ends {} above the input row {fy}", hit.name, r.bottom());
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_wire_text_is_what_the_core_reads() {
    use crate::askcard::wire;
    assert_eq!(wire(&Outcome::Skip), "skip");
    assert_eq!(wire(&Outcome::Ids(vec!["a".into(), "b c/d".into()])), "id:a\nid:bcd\n");
    assert_eq!(wire(&Outcome::Text("one\ntwo".into())), "text:one two\n");
}
