//! F-NET-36 (D-BT-PHONE-2): the chat's approval card for the phone tools. A listed number is one tap (the card's own Allow). A number that is not in the
//! person's list ("not in your list" in the card) gets "Send once" or "Call once", "Add to my list" and Deny. "Add to my list" sends nothing: it denies the
//! call, says where to add the number and hands the number to the app (`take_phone_add`). Written before the buttons (red first).

use std::cell::RefCell;
use std::rc::Rc;

use crate::assistant::*;
use crate::chatview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

#[derive(Default)]
struct Core {
    queue: Vec<ChatEvent>,
    decided: Vec<(String, bool)>,
}

struct Port(Rc<RefCell<Core>>);

impl AssistantPort for Port {
    fn open(&mut self, _cfg: &SessionConfig) -> AssistResult<bool> {
        Ok(false)
    }
    fn decide(&mut self, call: &str, approve: bool) -> AssistResult<()> {
        let mut c = self.0.borrow_mut();
        c.decided.push((call.into(), approve));
        c.queue.push(ChatEvent::Decision { call: call.into(), tool: "phone_send".into(), approved: approve, by: "you".into() });
        Ok(())
    }
    fn poll(&mut self) -> Vec<ChatEvent> {
        std::mem::take(&mut self.0.borrow_mut().queue)
    }
}

fn view(tool: &str, summary: &str, detail: &str) -> (ChatView, Rc<RefCell<Core>>) {
    let core = Rc::new(RefCell::new(Core::default()));
    core.borrow_mut().queue.push(ChatEvent::Approval { call: "c1".into(), tool: tool.into(), summary: summary.into(), detail: detail.into() });
    let cfg = SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() };
    let mut v = ChatView::new(Box::new(Port(core.clone())), cfg, 500);
    v.open();
    v.pump();
    (v, core)
}

fn draw(v: &mut ChatView) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(900.0, 600.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(900.0, 600.0);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 900.0, 600.0));
    c.finish()
}

fn named(l: &DisplayList, name: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None })
}

const UNLISTED: &str = "Send to +15550777? This number is not in your list.\n\"Hello\"";
const LISTED: &str = "Send to Mum (family, +15550100)?\n\"Hello\"";
const ARGS: &str = r#"{"to":"+15550777","text":"Hello"}"#;

#[test]
fn a_listed_number_keeps_the_one_tap_allow_and_no_extra_buttons() {
    let (mut v, core) = view("phone_send", LISTED, r#"{"to":"+15550100","text":"Hello"}"#);
    let l = draw(&mut v);
    assert!(named(&l, "Allow").is_some() && named(&l, "Deny").is_some());
    assert!(named(&l, "Send once").is_none() && named(&l, "Add to my list").is_none(), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(v.action(named(&l, "Allow").unwrap()));
    assert_eq!(core.borrow().decided, vec![("c1".to_string(), true)]);
}

#[test]
fn a_number_not_in_the_list_gets_send_once_add_to_my_list_and_deny() {
    let (mut v, core) = view("phone_send", UNLISTED, ARGS);
    let l = draw(&mut v);
    for b in ["Send once", "Add to my list", "Deny"] {
        assert!(named(&l, b).is_some(), "{b}");
    }
    assert!(named(&l, "Allow").is_none(), "the weaker one-tap Allow is not offered for an unlisted number");
    assert!(v.action(named(&l, "Send once").unwrap()));
    assert_eq!(core.borrow().decided, vec![("c1".to_string(), true)]);
}

#[test]
fn a_call_to_an_unlisted_number_says_call_once() {
    let (mut v, _core) = view("phone_call", "Call +15550777? This number is not in your list.", r#"{"to":"+15550777"}"#);
    let l = draw(&mut v);
    assert!(named(&l, "Call once").is_some() && named(&l, "Add to my list").is_some() && named(&l, "Send once").is_none());
}

#[test]
fn add_to_my_list_denies_the_call_says_where_to_add_and_hands_over_the_number() {
    let (mut v, core) = view("phone_send", UNLISTED, ARGS);
    let l = draw(&mut v);
    assert!(v.action(named(&l, "Add to my list").unwrap()));
    assert_eq!(core.borrow().decided, vec![("c1".to_string(), false)], "nothing is sent");
    assert_eq!(v.take_phone_add().as_deref(), Some("+15550777"));
    assert_eq!(v.take_phone_add(), None, "once");
    v.pump();
    assert!(v.transcript().iter().any(|t| t.contains("Not sent") && t.contains("Allowed numbers") && t.contains("+15550777")), "{:?}", v.transcript());
}

#[test]
fn a_tool_that_only_looks_like_a_phone_card_gets_the_plain_buttons() {
    // the words of the card alone do not change the buttons: only the phone tools do (text from outside cannot make a card offer a longer path)
    let (mut v, _core) = view("files_write", UNLISTED, ARGS);
    let l = draw(&mut v);
    assert!(named(&l, "Allow").is_some() && named(&l, "Send once").is_none());
}

#[test]
fn the_keys_y_and_n_still_answer_and_a_y_on_an_unlisted_card_is_not_the_stronger_send_once() {
    let (mut v, core) = view("phone_send", UNLISTED, ARGS);
    draw(&mut v);
    // y would be the weaker one-tap answer for a number not in the list: the screen asks for the button
    assert!(!v.key(crate::event::UiKey::Char('y')));
    assert!(core.borrow().decided.is_empty());
    assert!(v.key(crate::event::UiKey::Char('n')));
    assert_eq!(core.borrow().decided, vec![("c1".to_string(), false)]);
}

// ---- F-NET-40: the card as the REAL agent writes it (the summary is the card's first line plus the "always asks" words, the detail is the whole card,
// the arguments are not in the event); the number is read from the card.

#[test]
fn the_number_is_read_from_the_real_card_a_bare_number_or_a_name_with_its_number_in_brackets() {
    let real = "Send this text message to +15550777? This number is not in your list.\n\"Hello\"\nAnswer Send once to do it this one time, or add the number to your list first (phone_allowed_add).";
    let (mut v, _c) = view("phone_send", "Send this text message to +15550777? This number is not in your list. (always asks)", real);
    let l = draw(&mut v);
    assert!(v.action(named(&l, "Add to my list").unwrap()));
    assert_eq!(v.take_phone_add().as_deref(), Some("+15550777"));
    let named_card = "Call Dr (Smith) (+15550888)? This number is not in your list.";
    let (mut v, _c) = view("phone_call", "Call Dr (Smith) (+15550888)? This number is not in your list.", named_card);
    let l = draw(&mut v);
    assert!(v.action(named(&l, "Add to my list").unwrap()));
    assert_eq!(v.take_phone_add().as_deref(), Some("+15550888"));
}
