//! Tests of `CorePhonePort` (F-NET-36) against the fake core's phone facet: the port only maps, the core decides. A send needs the card, the card's own
//! number and text are what goes out, a number not in the list goes as "once", a list change is a card, the audit lines carry no text, and a core with no
//! phone link is one sentence.
use super::*;
use iyakki_core_fake::FakeCore;
use iyakki_core_api::phone::Phone;
use iyakki_ui_sdk::phone::PhonePort;

fn core() -> Arc<FakeCore> {
    Arc::new(FakeCore::new())
}

fn port(c: &Arc<FakeCore>) -> CorePhonePort {
    CorePhonePort::new(c.clone())
}

#[test]
fn a_text_to_a_listed_number_is_one_card_then_it_goes_out_through_the_facet() {
    let c = core();
    let mut p = port(&c);
    let add = p.plan_allow_add("Mum", "+1 555 0100", NumberKind::Family).unwrap();
    assert!(c.phone_fake().guard.allowed().is_empty(), "planning adds nothing");
    p.decide(&add.id, true).unwrap();
    assert_eq!(p.allowed().unwrap().len(), 1);
    let card = p.plan_send("+15550100", "On my way").unwrap();
    assert!(card.on_list && card.text.contains("Mum") && card.text.contains("On my way"), "{card:?}");
    assert!(c.phone_fake().link.outbox().is_empty());
    p.decide(&card.id, true).unwrap();
    assert_eq!(c.phone_fake().link.outbox(), vec![("+15550100".to_string(), "On my way".to_string())]);
}

#[test]
fn a_number_not_in_the_list_goes_as_once_and_its_card_says_so_without_the_chat_words() {
    let c = core();
    let mut p = port(&c);
    let card = p.plan_send("+15550777", "Hello").unwrap();
    assert!(!card.on_list && card.text.contains("not in your list"), "{card:?}");
    assert!(!card.text.contains("phone_allowed_add") && !card.text.contains("Answer Send once"), "{:?}", card.text);
    p.decide(&card.id, true).unwrap();
    assert_eq!(c.phone_fake().link.outbox().len(), 1);
    assert!(p.allowed().unwrap().is_empty(), "once adds nothing");
}

#[test]
fn a_no_sends_nothing_and_a_wrong_card_id_is_refused() {
    let c = core();
    let mut p = port(&c);
    let card = p.plan_send("+15550777", "Hello").unwrap();
    assert!(p.decide("p99", true).is_err());
    p.decide(&card.id, false).unwrap();
    assert!(c.phone_fake().link.outbox().is_empty());
    assert!(p.decide(&card.id, true).is_err(), "answered once");
}

#[test]
fn the_card_that_was_answered_is_what_goes_out_even_if_the_screen_changed() {
    let c = core();
    let mut p = port(&c);
    let first = p.plan_send("+15550777", "first").unwrap();
    let second = p.plan_send("+15550888", "second").unwrap();
    assert!(p.decide(&first.id, true).is_err(), "the earlier card is gone");
    p.decide(&second.id, true).unwrap();
    assert_eq!(c.phone_fake().link.outbox(), vec![("+15550888".to_string(), "second".to_string())]);
}

#[test]
fn the_audit_lines_name_who_what_to_whom_and_never_the_text() {
    let c = core();
    let mut p = port(&c);
    let card = p.plan_send("+15550777", "a secret sentence").unwrap();
    p.decide(&card.id, true).unwrap();
    let lines = c.phone_fake().audit.lines();
    assert!(!lines.is_empty() && lines.iter().all(|l| !l.contains("secret")), "{lines:?}");
}

#[test]
fn the_core_rules_come_back_as_sentences() {
    let c = core();
    let mut p = port(&c);
    assert!(matches!(p.plan_send("*21*5550100#", "hi"), Err(PhoneError::Refused(_))));
    assert!(matches!(p.plan_send("+15550100", "   "), Err(PhoneError::Refused(_))));
    // a phone that went away between the card and the answer: the core refuses, nothing goes out
    let card = p.plan_send("+15550100", "hi there").unwrap();
    c.phone_fake().link.disconnect();
    assert!(p.decide(&card.id, true).is_err());
    assert!(c.phone_fake().link.outbox().is_empty());
}

#[test]
fn messages_calls_and_the_state_are_mapped() {
    let c = core();
    c.phone_fake().link.receive("+15550100", "Dinner at six?", false);
    c.phone_fake().link.ring("+15550100");
    let mut p = port(&c);
    let s = p.state().unwrap();
    assert_eq!(s.phone.as_deref(), Some("Fake phone"));
    assert!(s.unread >= 1, "{s:?}");
    let m = p.messages().unwrap();
    assert!(m.iter().any(|x| x.text == "Dinner at six?" && x.incoming));
    assert!(p.calls().is_ok());
}

#[test]
fn removing_a_number_is_a_card_too() {
    let c = core();
    let mut p = port(&c);
    let add = p.plan_allow_add("Dad", "+15550123", NumberKind::Own).unwrap();
    p.decide(&add.id, true).unwrap();
    let rm = p.plan_allow_remove("+15550123").unwrap();
    assert_eq!(p.allowed().unwrap().len(), 1);
    p.decide(&rm.id, true).unwrap();
    assert!(p.allowed().unwrap().is_empty());
}

#[test]
fn a_core_with_no_phone_link_is_one_sentence_and_unavailable() {
    // the sentence of `NoPhone` (the core that has no facet) is the one the port turns into "unavailable"
    let none = iyakki_core_api::phone::NoPhone;
    let said = iyakki_core_api::phone::Phone::messages(&none, 10).unwrap_err();
    assert_eq!(err(said), PhoneError::Unavailable);
    assert_eq!(err("The phone is not connected.".into()), PhoneError::Refused("The phone is not connected.".into()));
}

/// F-NET-40: the flow approvals of the core, listed and taken back by a card (written before the port mapped them; red: the port listed none).
#[test]
fn a_flow_approval_is_listed_and_taken_back_only_after_its_card_is_answered() {
    use iyakki_core_api::phone::{Action, Approval};
    let c = core();
    let mut p = port(&c);
    let add = p.plan_allow_add("Mum", "+15550100", NumberKind::Family).unwrap();
    p.decide(&add.id, true).unwrap();
    let ph = c.phone();
    let digest = "d1".to_string();
    let nums = vec!["+15550100".to_string()];
    ph.approve_flow("alert", &nums, true, false, &digest, &Approval::answered_yes(Action::FlowApprove { flow: "alert".into(), numbers: nums.clone(), send: true, call: false, digest: digest.clone() }, false)).unwrap();
    let f = p.flows().unwrap();
    assert_eq!((f.len(), f[0].flow.as_str(), f[0].numbers.clone(), f[0].send, f[0].call), (1, "alert", nums, true, false));
    let card = p.plan_flow_revoke("alert").unwrap();
    assert_eq!(card.what, CardKind::Revoke);
    assert_eq!(p.flows().unwrap().len(), 1, "planning takes nothing back");
    p.decide(&card.id, false).unwrap();
    assert_eq!(p.flows().unwrap().len(), 1, "no keeps it");
    let card = p.plan_flow_revoke("alert").unwrap();
    p.decide(&card.id, true).unwrap();
    assert!(p.flows().unwrap().is_empty());
    assert!(matches!(p.plan_flow_revoke("alert"), Err(PhoneError::Refused(_))));
}
