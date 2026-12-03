//! F-SDK-3030 (added 2026-12-02, lane A2): the query of a panel is a field of several lines, and while the person types a word the data source's completion is asked
//! (names of metrics, tables, fields) and offered as buttons under the field. To remove the feature: delete this file, its `mod` line in lib.rs, `DashPort::complete`
//! and the code marked F-SDK-3030. Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::dash::MemDash;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::host::Host;

use super::edit_tests::{asked, has_control, host, key, press, tap, typed};
use super::*;

/// The editor of the first board with the form of a new panel open and the keys in its Query field.
fn query_form(mem: &MemDash) -> Host<DashApp> {
    let mut h = host(mem);
    key(&mut h, 'e');
    tap(&mut h, "Add panel");
    // the Kind choice has the keys first: Tab to the title, type one (a panel needs it), Tab past the data source to the query
    press(&mut h, UiKey::Tab);
    typed(&mut h, "My panel");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    h
}

#[test]
fn the_query_is_a_field_of_several_lines_and_enter_makes_a_new_line_in_it() {
    let mem = MemDash::demo();
    let mut h = query_form(&mem);
    typed(&mut h, "sum(cpu_user)");
    press(&mut h, UiKey::Enter);
    typed(&mut h, "+ sum(cpu_system)");
    assert!(h.app.wants_keyboard(), "Enter did not save the form");
    tap(&mut h, "Add");
    key(&mut h, 's');
    assert!(queries(&mem).iter().any(|q| q == "sum(cpu_user)\n+ sum(cpu_system)"), "the two lines were kept: {:?}", queries(&mem));
}

/// The queries of the panels of the board as last saved.
fn queries(mem: &MemDash) -> Vec<String> {
    mem.saved_spec("this-computer").map(|s| s.panels.into_iter().map(|p| p.query).collect()).unwrap_or_default()
}

#[test]
fn typing_a_word_asks_the_completion_and_a_tap_on_a_suggestion_puts_it_in_place_of_the_word() {
    let mem = MemDash::demo();
    let mut h = query_form(&mem);
    typed(&mut h, "sum(cpu_");
    assert_eq!(asked(&mem, "complete").last().map(String::as_str), Some("complete local cpu_"), "{:?}", mem.asked());
    let l = h.record();
    assert!(has_control(&l, "Suggestion cpu_user") && has_control(&l, "Suggestion cpu_system"), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(!has_control(&l, "Suggestion mem_free"), "only the names that begin with the word");
    tap(&mut h, "Suggestion cpu_system");
    assert!(!has_control(&h.record(), "Suggestion cpu_user"), "the suggestions are used up");
    typed(&mut h, ")");
    tap(&mut h, "Add");
    key(&mut h, 's');
    assert!(queries(&mem).iter().any(|q| q == "sum(cpu_system)"), "{:?}", queries(&mem));
}

#[test]
fn no_word_no_question_a_refused_completion_shows_no_buttons_and_no_error_and_the_source_choice_is_asked() {
    let mem = MemDash::demo();
    let mut h = query_form(&mem);
    typed(&mut h, "sum( ");
    assert!(asked(&mem, "complete").iter().all(|a| !a.ends_with(" ")), "a space is no word: {:?}", mem.asked());
    mem.deny_complete("The data source does not answer.");
    typed(&mut h, "cpu");
    let l = h.record();
    assert!(!l.a11y().iter().any(|n| n.name.starts_with("Suggestion ")), "no buttons when it is refused");
    assert!(!l.texts().iter().any(|t| t.contains("does not answer")), "a completion that fails is not an error of the form: {:?}", l.texts());
    assert!(h.app.wants_keyboard(), "the form stays and keeps what was typed");
}
