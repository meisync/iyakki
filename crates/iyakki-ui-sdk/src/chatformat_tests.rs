//! F-SDK-311: the answer drawn with headings, lists, code and bold; a scroll bar and a way back to the newest line; the host's check before a message goes;
//! the host-owned refresh pace; following a conversation that is still running.
use crate::assistant::*;
use crate::canvas::TextStyle;
use crate::chatmd::{self, Block};
use crate::chatview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;
use std::cell::RefCell;
use std::rc::Rc;

fn cfg() -> SessionConfig {
    SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() }
}

fn view(script: Vec<Turn>) -> (ChatView, Rc<RefCell<ScriptedAssistant>>) {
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

/// (text, size, style, x) of every text op drawn.
fn texts(l: &DisplayList) -> Vec<(String, f32, TextStyle, f32)> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, size, style, x, .. } = o { Some((text.clone(), *size, *style, *x)) } else { None }).collect()
}

const ANSWER: &str = "# Plan\nFirst do **this** now.\n\n- apples\n- pears and `plums`\n1. wake up\n2. get up\n```\nlet x = 1;\n```\nDone.";

#[test]
fn an_answer_is_read_into_headings_items_code_and_paragraphs() {
    let b = chatmd::parse(ANSWER);
    assert_eq!(b[0], Block::Heading(1, "Plan".into()));
    assert_eq!(b[1], Block::Para("First do **this** now.".into()));
    assert_eq!(b[2], Block::Gap);
    assert_eq!(b[3], Block::Item(0, "\u{2022}".into(), "apples".into()));
    assert_eq!(b[5], Block::Item(0, "1.".into(), "wake up".into()));
    assert_eq!(b[7], Block::Code("let x = 1;".into()));
    assert_eq!(b[8], Block::Para("Done.".into()));
    // deeper marks are the third level; a mark with no space after it is only text; nested items are deeper
    assert_eq!(chatmd::parse("##### Small")[0], Block::Heading(3, "Small".into()));
    assert_eq!(chatmd::parse("#hashtag")[0], Block::Para("#hashtag".into()));
    assert_eq!(chatmd::parse("  - inner")[0], Block::Item(1, "\u{2022}".into(), "inner".into()));
    // a code block that is not closed (the answer is still coming) is code to the end
    assert_eq!(chatmd::parse("```\nabc"), vec![Block::Code("abc".into())]);
}

#[test]
fn bold_and_code_marks_are_read_and_a_mark_with_no_partner_is_shown_as_written() {
    let s = chatmd::spans("a **b** `c` d", TextStyle::Regular);
    assert_eq!(
        s.iter().map(|x| (x.text.as_str(), x.style)).collect::<Vec<_>>(),
        vec![("a ", TextStyle::Regular), ("b", TextStyle::Bold), (" ", TextStyle::Regular), ("c", TextStyle::Mono), (" d", TextStyle::Regular)]
    );
    for open in ["half **bold", "one ` tick", "2 * 3 * 4", "**", "``"] {
        let joined: String = chatmd::spans(open, TextStyle::Regular).iter().map(|x| x.text.as_str()).collect();
        assert_eq!(joined, open, "nothing of {open:?} is lost");
    }
}

#[test]
fn the_drawn_answer_has_a_bold_heading_bullets_with_markers_a_code_band_and_no_marks_left_in_the_text() {
    let (mut v, _) = view(vec![Turn::say(ANSWER)]);
    v.send("plan please");
    let l = draw(&mut v, 1280.0, 900.0, false, 1.0);
    let t = texts(&l);
    let body = t.iter().find(|x| x.0 == "apples").expect("a bullet's words").1;
    let head = t.iter().find(|x| x.0 == "Plan").expect("the heading");
    assert_eq!(head.2, TextStyle::Bold);
    assert!(head.1 > body, "the heading is larger than the text: {} vs {body}", head.1);
    assert!(t.iter().any(|x| x.0.trim() == "this" && x.2 == TextStyle::Bold), "bold: {t:?}");
    assert!(t.iter().any(|x| x.0.trim() == "plums" && x.2 == TextStyle::Mono), "inline code");
    let marker = t.iter().find(|x| x.0 == "\u{2022}").expect("a bullet marker");
    let apples = t.iter().find(|x| x.0 == "apples").unwrap();
    assert!(apples.3 > marker.3, "the words are indented after the marker");
    assert!(t.iter().any(|x| x.0 == "1.") && t.iter().any(|x| x.0 == "2."), "numbers are the markers of a numbered list");
    let code = t.iter().find(|x| x.0 == "let x = 1;").expect("the code line");
    assert_eq!(code.2, TextStyle::Mono);
    // the marks themselves are not drawn
    for (text, ..) in &t {
        assert!(!text.contains("**") && !text.starts_with("# ") && !text.contains("```"), "mark left in {text:?}");
    }
    // the transcript, which the person copies, is the model's own text
    assert_eq!(v.transcript().last().unwrap(), &format!("Assistant: {ANSWER}"));
}

#[test]
fn the_persons_own_words_are_drawn_as_written() {
    let (mut v, _) = view(vec![Turn::say("ok")]);
    v.send("# not a heading **nor bold**");
    let l = draw(&mut v, 1280.0, 900.0, false, 1.0);
    let t = texts(&l);
    assert!(t.iter().any(|x| x.0.contains("# not a heading **nor bold**") && x.2 == TextStyle::Regular), "{t:?}");
}

#[test]
fn a_formatted_answer_stays_inside_the_pane_at_three_sizes_and_large_text() {
    for (w, h, touch) in [(360.0, 740.0, true), (800.0, 480.0, false), (1280.0, 720.0, false)] {
        for scale in [1.0f32, 3.0] {
            let long = format!("{ANSWER}\n- {}\n```\n{}\n```", "a very long bullet that has to wrap around the narrow pane ".repeat(3), "x".repeat(120));
            let (mut v, _) = view(vec![Turn::say(&long)]);
            v.send("go");
            let l = draw(&mut v, w, h, touch, scale);
            let area = Rect::new(0.0, 0.0, w, h);
            for n in l.a11y() {
                assert!(n.rect.right() <= area.right() + 0.5 && n.rect.bottom() <= area.bottom() + 0.5 && n.rect.x >= -0.5, "{} sticks out at {w}x{h} x{scale}", n.name);
            }
            for (text, _, _, x) in texts(&l) {
                assert!(x <= w, "{text:?} starts outside at {w}x{h} x{scale}");
            }
        }
    }
}

#[test]
fn a_long_conversation_has_a_scroll_bar_and_newest_takes_it_back_to_the_last_line() {
    let (mut v, _) = view((0..30).map(|i| Turn::say(&format!("answer number {i}"))).collect());
    for i in 0..30 {
        v.send(&format!("question {i}"));
    }
    let l = draw(&mut v, 360.0, 480.0, true, 1.0);
    let bar = |l: &DisplayList| l.ops.iter().filter(|o| matches!(o, Op::RoundRect(r, ..) if r.w < 12.0 && r.h > 8.0)).count();
    assert!(bar(&l) >= 1, "a thumb is drawn");
    assert!(!l.a11y().iter().any(|n| n.name == "Newest"), "at the newest line there is nothing to go back to");
    v.wheel(5);
    assert!(v.scroll_back_lines() > 0);
    let l = draw(&mut v, 360.0, 480.0, true, 1.0);
    let newest = l.a11y().into_iter().find(|n| n.name == "Newest").expect("Newest while scrolled back");
    assert!(newest.rect.h >= 44.0 - 0.1, "a finger can press it");
    let a = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Newest").then_some(h.action) } else { None }).unwrap();
    assert!(v.owns(a) && v.action(a));
    assert_eq!(v.scroll_back_lines(), 0);
    let l = draw(&mut v, 360.0, 480.0, true, 1.0);
    assert!(l.texts().iter().any(|t| t.contains("answer number 29")), "the newest answer is in view again");
}

#[test]
fn the_hook_before_a_message_goes_can_refuse_it_and_the_text_stays() {
    let (mut v, h) = view(vec![Turn::say("fine")]);
    let seen = Rc::new(RefCell::new(Vec::<String>::new()));
    let s2 = seen.clone();
    v.set_before_send(Box::new(move |t| {
        s2.borrow_mut().push(t.to_string());
        if t.contains("secret") {
            Err("Not that one.".into())
        } else {
            Ok(())
        }
    }));
    v.input = "a secret plan".into();
    v.focused = true;
    v.key(crate::event::UiKey::Enter);
    assert_eq!(v.input, "a secret plan", "the text stays in the field");
    assert_eq!(v.error(), Some("Not that one."));
    assert!(h.borrow().seen.is_empty(), "nothing reached the port");
    assert!(!v.send("a secret again"));
    assert!(v.send("a plain one"));
    assert_eq!(*seen.borrow(), vec!["a secret plan", "a secret again", "a plain one"]);
    assert_eq!(h.borrow().seen.len(), 1);
}

#[test]
fn the_host_owns_how_often_the_port_is_read_and_a_port_may_say_its_own_pace() {
    let (mut v, h) = view(vec![]);
    v.open();
    assert_eq!(v.refresh(), (POLL_BUSY, POLL_IDLE));
    let before = h.borrow().polls;
    for _ in 0..POLL_IDLE {
        v.tick();
    }
    assert_eq!(h.borrow().polls - before, 1, "idle: once in {POLL_IDLE} ticks");
    // the host asks for a slower pace (a tile reads through a door that costs more)
    v.set_refresh(10, 100);
    assert_eq!(v.refresh(), (10, 100));
    let before = h.borrow().polls;
    for _ in 0..100 {
        v.tick();
    }
    assert_eq!(h.borrow().polls - before, 1);
    // never zero
    v.set_refresh(0, 0);
    assert_eq!(v.refresh(), (1, 1));
    // a port that knows better wins over the host
    h.borrow_mut().refresh = Some((2, 4));
    assert_eq!(v.refresh(), (2, 4));
    let before = h.borrow().polls;
    for _ in 0..8 {
        v.tick();
    }
    assert_eq!(h.borrow().polls - before, 2);
}

#[test]
fn a_conversation_that_is_still_running_when_it_is_opened_again_is_followed_to_its_end() {
    let (mut v, h) = view(vec![]);
    // the core already has this conversation, and its answer is still coming
    h.borrow_mut().open(&cfg()).unwrap();
    h.borrow_mut().running_on_resume = true;
    assert!(v.open());
    assert!(v.busy(), "an answer is still coming, so the view says so and offers Stop");
    h.borrow_mut().push_event(ChatEvent::Partial("half an ans".into()));
    for _ in 0..POLL_BUSY {
        v.tick();
    }
    assert!(v.transcript().iter().any(|l| l.contains("half an ans")));
    h.borrow_mut().push_event(ChatEvent::Final("the whole answer".into()));
    for _ in 0..POLL_BUSY {
        v.tick();
    }
    assert!(!v.busy(), "the end of the turn ends the following");
    assert!(v.transcript().iter().any(|l| l.contains("the whole answer")));
    // a conversation that is not running is not busy
    let (mut w, g) = view(vec![]);
    g.borrow_mut().open(&cfg()).unwrap();
    assert!(w.open() && !w.busy());
}
