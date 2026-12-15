// Tests of the phone port's in-memory fake (F-NET-36), written before the code: it follows the core's rules that matter to a screen.
use crate::phone::*;

fn plan_send(m: &mut MemPhone, to: &str, text: &str) -> PhoneCard {
    m.plan_send(to, text).unwrap()
}

#[test]
fn numbers_are_written_the_core_way_and_the_bad_ones_are_refused_in_words() {
    assert_eq!(normalize_number("+1 (555) 010-0100").unwrap(), "+15550100100");
    assert_eq!(normalize_number("0044 20 7946 0958").unwrap(), "00442079460958");
    for bad in ["*21*5550100#", "555;0100", "12", "+1234567890123456", "abc", ""] {
        assert!(normalize_number(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_text_needs_a_card_and_only_the_answered_card_sends_exactly_its_text() {
    let mut m = MemPhone::demo();
    let c = plan_send(&mut m, "+15550100", "On my way");
    assert!(m.sent.is_empty(), "planning sends nothing");
    assert!(c.on_list && c.text.contains("Mum") && c.text.contains("On my way"), "{c:?}");
    assert!(m.decide("p99", true).is_err(), "another card id is refused");
    assert!(m.sent.is_empty());
    m.decide(&c.id, true).unwrap();
    assert_eq!(m.sent, vec![("+15550100".to_string(), "On my way".to_string())]);
    assert_eq!(m.once, vec![false], "a listed number is one tap, not the stronger once");
    assert!(m.decide(&c.id, true).is_err(), "a card is answered once");
}

#[test]
fn a_number_not_in_the_list_says_so_and_goes_out_as_once() {
    let mut m = MemPhone::demo();
    let c = plan_send(&mut m, "+15550777", "Hello");
    assert!(!c.on_list && c.text.contains("not in your list"), "{c:?}");
    m.decide(&c.id, true).unwrap();
    assert_eq!(m.once, vec![true]);
}

#[test]
fn a_no_does_nothing_and_a_new_plan_replaces_the_old_card() {
    let mut m = MemPhone::demo();
    let c = plan_send(&mut m, "+15550100", "x1x1x1");
    m.decide(&c.id, false).unwrap();
    assert!(m.sent.is_empty() && m.dialled.is_empty());
    let a = plan_send(&mut m, "+15550100", "first text");
    let b = plan_send(&mut m, "+15550100", "second text");
    assert!(m.decide(&a.id, true).is_err());
    m.decide(&b.id, true).unwrap();
    assert_eq!(m.sent.len(), 1);
    assert_eq!(m.sent[0].1, "second text");
}

#[test]
fn texts_and_calls_are_checked_before_any_card() {
    let mut m = MemPhone::demo();
    assert!(m.plan_send("123", "hi").unwrap_err().sentence().contains("7 digits"));
    assert!(m.plan_send("+15550100", "   ").unwrap_err().sentence().contains("empty"));
    assert!(m.plan_send("+15550100", &"x".repeat(1531)).is_err());
    assert!(m.plan_send("*21*5550100#", "hi").is_err());
    assert!(m.plan_call("112").is_ok(), "a call may go to a short emergency number");
    assert!(m.plan_call("*21*5550100#").is_err());
}

#[test]
fn a_call_is_dialled_and_answer_and_hangup_need_a_call() {
    let mut m = MemPhone::demo();
    assert!(m.hangup().is_err() && m.answer().is_err());
    let c = m.plan_call("+15550100").unwrap();
    assert_eq!(c.what, CardKind::Call);
    m.decide(&c.id, true).unwrap();
    assert_eq!(m.dialled, vec!["+15550100".to_string()]);
    m.hangup().unwrap();
    assert!(m.state().unwrap().call.is_none());
}

#[test]
fn the_list_changes_only_through_cards_and_keeps_fifty_at_most() {
    let mut m = MemPhone::new();
    let c = m.plan_allow_add("Dad", "+15550123", NumberKind::Family).unwrap();
    assert!(m.allowed().unwrap().is_empty(), "planning adds nothing");
    m.decide(&c.id, true).unwrap();
    assert_eq!(m.allowed().unwrap().len(), 1);
    assert!(m.plan_allow_add("Dad again", "+1 555 0123", NumberKind::Known).unwrap_err().sentence().contains("already"));
    assert!(m.plan_allow_add("", "+15550124", NumberKind::Own).is_err());
    let r = m.plan_allow_remove("+15550123").unwrap();
    m.decide(&r.id, false).unwrap();
    assert_eq!(m.allowed().unwrap().len(), 1);
    let r = m.plan_allow_remove("+15550123").unwrap();
    m.decide(&r.id, true).unwrap();
    assert!(m.allowed().unwrap().is_empty());
    for i in 0..MAX_ALLOWED {
        m.allowed.push(AllowedEntry { name: format!("n{i}"), number: format!("+1555{i:07}"), kind: NumberKind::Known });
    }
    assert!(m.plan_allow_add("Over", "+15559999999", NumberKind::Known).unwrap_err().sentence().contains("50"));
}

#[test]
fn no_phone_not_connected_an_iphone_and_no_link_are_plain_sentences() {
    let mut m = MemPhone::demo();
    m.state.phone = None;
    assert!(m.plan_send("+15550100", "hi").unwrap_err().sentence().contains("No phone is chosen"));
    let mut m = MemPhone::demo();
    m.state.connected = false;
    assert!(m.messages().unwrap_err().sentence().contains("not connected"));
    let mut m = MemPhone::demo();
    m.state.messages_supported = false;
    assert!(m.messages().unwrap_err().sentence().contains("does not share"));
    let mut m = MemPhone::unavailable();
    assert_eq!(m.state().unwrap_err(), PhoneError::Unavailable);
    assert!(m.state().unwrap_err().sentence().contains("no phone link"));
}

#[test]
fn the_log_never_holds_a_text() {
    let mut m = MemPhone::demo();
    let c = plan_send(&mut m, "+15550100", "a secret sentence");
    m.decide(&c.id, true).unwrap();
    assert!(m.log.iter().all(|l| !l.contains("secret")), "{:?}", m.log);
}
