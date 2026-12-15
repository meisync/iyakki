//! The pure parts of the served wording fix (KI-1097 `dict_fix`): the caps, the dropped model and the list-of-zero-or-one wire form.

use iyakki_shared::dictfix::{Fixed, Reason};
use iyakki_ui_rpc::served_dict_fix::{clean, unwire, wire, MAX_CHAT, MAX_CHAT_CHARS, MAX_EARLIER, MAX_RAW, MAX_TERMS, MAX_TERM_CHARS};

#[test]
fn clean_drops_the_model_and_caps_every_field() {
    let chat: Vec<String> = (0..5).map(|_| "x".repeat(MAX_CHAT_CHARS + 50)).collect();
    let terms: Vec<String> = (0..MAX_TERMS + 10).map(|_| "t".repeat(MAX_TERM_CHARS + 5)).collect();
    let ctx = clean("hello", &"e".repeat(MAX_EARLIER + 100), &chat, &terms).unwrap();
    assert!(ctx.model.is_none());
    assert_eq!(ctx.chat.len(), MAX_CHAT);
    assert!(ctx.chat.iter().all(|m| m.chars().count() == MAX_CHAT_CHARS));
    assert_eq!(ctx.terms.len(), MAX_TERMS);
    assert!(ctx.terms.iter().all(|t| t.chars().count() == MAX_TERM_CHARS));
    assert_eq!(ctx.earlier.chars().count(), MAX_EARLIER);
}

#[test]
fn clean_keeps_the_tail_of_the_earlier_text() {
    let earlier = format!("{}END", "a".repeat(MAX_EARLIER));
    assert!(clean("x", &earlier, &[], &[]).unwrap().earlier.ends_with("END"));
}

#[test]
fn clean_refuses_too_long_a_text() {
    assert!(clean(&"a".repeat(MAX_RAW + 1), "", &[], &[]).is_err());
    assert!(clean(&"a".repeat(MAX_RAW), "", &[], &[]).is_ok());
}

#[test]
fn a_kept_result_round_trips_as_lists_of_zero_or_one() {
    let f = Fixed::kept("as heard", Reason::NoModel, "no model");
    let w = wire(&f);
    assert!(w.needs_consent.is_empty());
    assert!(w.kept_because.len() <= 1);
    let back = unwire(w);
    assert_eq!(back.text, "as heard");
    assert!(!back.changed);
    assert!(back.needs_consent.is_none());
    assert_eq!(back.reason.label(), Reason::NoModel.label());
}

#[test]
fn every_reason_survives_the_wire() {
    for r in [Reason::Changed, Reason::Unchanged, Reason::Timeout, Reason::Guard, Reason::Error, Reason::NoModel, Reason::Consent] {
        let mut f = Fixed::kept("a", r, "why");
        f.needs_consent = Some(("server".into(), "ok?".into()));
        let back = unwire(wire(&f));
        assert_eq!(back.reason.label(), r.label());
        assert_eq!(back.needs_consent, Some(("server".into(), "ok?".into())));
    }
}

#[test]
fn an_unknown_reason_word_becomes_error_not_a_change() {
    let mut w = wire(&Fixed::kept("a", Reason::Unchanged, "x"));
    w.reason = "bogus".into();
    assert_eq!(unwire(w).reason.label(), Reason::Error.label());
}

// ---- KI-5580 (test first 2026-12-07): the switch `Correct my wording` on the Settings Voice page answered "the arguments are wrong: invalid type: sequence, expected a boolean" ----

#[test]
fn the_set_enabled_call_reads_the_one_argument_the_program_sends_as_a_list_of_one() {
    // the program sends `json!([on])` (RemoteDictFix::set_enabled); the core must read a list of one boolean
    assert_eq!(iyakki_ui_rpc::served_dict_fix::set_enabled_arg(serde_json::json!([true])), Ok(true));
    assert_eq!(iyakki_ui_rpc::served_dict_fix::set_enabled_arg(serde_json::json!([false])), Ok(false));
    assert!(iyakki_ui_rpc::served_dict_fix::set_enabled_arg(serde_json::json!([])).is_err(), "no argument is refused in words");
    assert!(iyakki_ui_rpc::served_dict_fix::set_enabled_arg(serde_json::json!(["yes"])).unwrap_err().contains("arguments are wrong"));
}
