use super::*;

#[test]
fn an_outcome_is_checked_against_the_question_the_same_way_the_core_checks_it() {
    let q = AskQuestion::with_options("q", AskKind::Choice, &[("a", "A"), ("b", "B")]);
    assert!(q.refuse(&Outcome::Ids(vec!["a".into()])).is_none());
    assert!(q.refuse(&Outcome::Ids(vec!["a".into(), "b".into()])).unwrap().contains("one answer"));
    assert!(q.refuse(&Outcome::Ids(vec![])).unwrap().contains("no answer"));
    assert!(q.refuse(&Outcome::Text("x".into())).unwrap().contains("no typed answer"));
    let multi = AskQuestion::with_options("q", AskKind::Multi, &[("a", "A"), ("b", "B")]);
    assert!(multi.refuse(&Outcome::Ids(vec![])).is_none() && multi.refuse(&Outcome::Ids(vec!["a".into(), "b".into()])).is_none());
    let yn = AskQuestion::yes_no("q");
    assert!(yn.refuse(&Outcome::Ids(vec!["yes".into()])).is_none() && yn.refuse(&Outcome::Ids(vec!["maybe".into()])).is_some());
}

#[test]
fn the_shown_reply_reads_as_words() {
    let q = AskQuestion::with_options("q", AskKind::Multi, &[("a", "Alpha"), ("b", "Beta")]);
    assert_eq!(q.shown(&Outcome::Ids(vec!["a".into(), "b".into()])), "Alpha, Beta");
    assert_eq!(q.shown(&Outcome::Skip), "Skipped");
    assert_eq!(AskQuestion::yes_no("q").shown(&Outcome::Ids(vec!["no".into()])), "No");
}

#[test]
fn a_card_has_one_range_of_actions_and_a_press_outside_it_is_not_its() {
    let c = AskCard::new(5000, "q1", AskQuestion::yes_no("ok?"));
    assert!(c.owns(5000) && c.owns(5000 + ACTIONS - 1) && !c.owns(4999) && !c.owns(5000 + ACTIONS));
}
