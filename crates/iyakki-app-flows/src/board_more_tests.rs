//! F-SDK-7601 (added 2026-12-02, lane A2): the rest of the old board: the next runs the schedules will start, the history as a table, a search over the runs, and
//! several runs chosen to run again or stop (each asks, naming how many). To remove the feature: delete this file, its `mod` line in lib.rs, `Kind::Next` and
//! `Kind::RunTable` in manage.rs and `FlowsPort::next_runs`. Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::flows::{MemFlows, NextRun, RunRow, RunStatus};

use super::slice_tests::{calls_of, has_control, has_text, host, key, press, tap, tap_last, typed};

/// The text of the whole screen in one line (a dialog's sentence wraps over several lines).
fn about(l: &iyakki_ui_sdk::list::DisplayList, part: &str) -> bool {
    l.texts().join(" ").contains(part)
}

#[test]
fn the_next_runs_page_lists_what_each_schedule_will_start_and_when_and_says_when_there_is_none() {
    let mem = MemFlows::demo();
    mem.set_next_runs(vec![NextRun { flow_id: "f1".into(), flow_name: "Morning report".into(), trigger: "every day at 07:00".into(), when: "in 3h".into() }, NextRun { flow_id: "f2".into(), flow_name: "Backup the notes".into(), trigger: "every night at 02:00".into(), when: "in 19h".into() }]);
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Board");
    assert!(has_control(&h.record(), "Next runs"));
    tap(&mut h, "Next runs");
    assert_eq!(h.app.page_kind(), Some("next"));
    let l = h.record();
    assert!(has_text(&l, "Morning report · every day at 07:00") && has_text(&l, "in 3h") && has_text(&l, "Backup the notes · every night at 02:00"), "{:?}", l.texts());
    press(&mut h, UiKey::Esc);
    mem.set_next_runs(vec![]);
    tap(&mut h, "Next runs");
    assert!(has_text(&h.record(), "No schedule will start a run."), "{:?}", h.record().texts());
}

#[test]
fn the_history_table_has_a_row_for_every_run_with_its_columns_and_a_search_narrows_it() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    assert!(has_control(&h.record(), "Table"));
    tap(&mut h, "Table");
    assert_eq!(h.app.page_kind(), Some("runtable"));
    let l = h.record();
    for t in ["Run", "Flow", "Status", "When", "run1", "run2", "run3", "Backup the notes", "failed", "needs you"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    key(&mut h, '/');
    typed(&mut h, "backup");
    let l = h.record();
    assert!(has_text(&l, "run3") && !has_text(&l, "run1") && !has_text(&l, "run2"), "{:?}", l.texts());
    assert!(has_text(&l, "1 of 3"), "the count says how many are left of how many: {:?}", l.texts());
    press(&mut h, UiKey::Backspace);
    assert!(has_text(&h.record(), "backu"), "a key deletes a letter of the search");
    press(&mut h, UiKey::Esc); // the first Esc ends the search and clears it
    assert!(has_text(&h.record(), "run1") && has_text(&h.record(), "run3"));
    press(&mut h, UiKey::Esc);
    assert!(h.app.page_kind().is_none(), "the second Esc leaves the page");
}

/// KI-20101 (found 2026-12-14 on a real screen, lane r10 lenovo-105): the real shell sends a typed letter as a key press (`UiEvent::Key(Char)`), never as
/// `UiEvent::Text` (only a paste is Text), so the search of the history table took no letters there. Written first and seen to fail.
#[test]
fn the_search_takes_the_letters_that_the_shell_sends_as_key_presses() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "Table");
    key(&mut h, '/');
    for c in "backup".chars() {
        key(&mut h, c);
    }
    let l = h.record();
    assert!(has_text(&l, "Search: backup"), "the letters are in the search line: {:?}", l.texts());
    assert!(has_text(&l, "run3") && !has_text(&l, "run1") && !has_text(&l, "run2"), "{:?}", l.texts());
    press(&mut h, UiKey::Backspace);
    assert!(has_text(&h.record(), "Search: backu"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(has_text(&h.record(), "run1") && has_text(&h.record(), "run3"), "Esc clears the search");
}

fn several() -> MemFlows {
    let mem = MemFlows::demo();
    mem.set_runs(vec![
        RunRow::new("run1", "f1", "Morning report", RunStatus::Blocked, "just now"),
        RunRow::new("run2", "f1", "Morning report", RunStatus::Failed, "3m ago"),
        RunRow::new("run3", "f2", "Backup the notes", RunStatus::Succeeded, "2h ago"),
    ]);
    mem
}

#[test]
fn several_runs_are_chosen_and_run_again_after_one_question_that_names_how_many() {
    let mem = several();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "Table");
    assert!(!has_control(&h.record(), "Run again"), "nothing is chosen yet, so no bulk button");
    press(&mut h, UiKey::Char(' '));
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Char(' '));
    assert!(has_text(&h.record(), "2 chosen"), "{:?}", h.record().texts());
    tap(&mut h, "Run again");
    assert!(h.app.asking() && about(&h.record(), "Run 2 runs again"), "{:?}", h.record().texts());
    assert!(calls_of(&mem, "start").is_empty(), "nothing starts before the yes");
    tap_last(&mut h, "Run them again");
    assert_eq!(calls_of(&mem, "start"), vec!["f1 published".to_string(), "f2 published".to_string()]);
    assert!(h.app.page_notice().contains("Started 2 runs again."), "{}", h.app.page_notice());
    assert!(has_text(&h.record(), "0 chosen") || !has_text(&h.record(), "2 chosen"), "the choice is cleared");
}

#[test]
fn stopping_several_asks_and_leaves_the_runs_that_are_over_alone_saying_how_many() {
    let mem = several();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "Table");
    for _ in 0..3 {
        press(&mut h, UiKey::Char(' '));
        press(&mut h, UiKey::Down);
    }
    assert!(has_text(&h.record(), "3 chosen"), "{:?}", h.record().texts());
    tap(&mut h, "Stop runs");
    assert!(about(&h.record(), "Stop 1 run that is going. 2 are over and are left alone."), "{:?}", h.record().texts());
    tap_last(&mut h, "Stop them");
    assert_eq!(calls_of(&mem, "cancel"), vec!["run1".to_string()]);
    assert!(h.app.page_notice().contains("Stopped 1 run."), "{}", h.app.page_notice());
    // a refusal is a sentence
    press(&mut h, UiKey::Home);
    press(&mut h, UiKey::Char(' '));
    mem.fail_next("The engine is busy.");
    tap(&mut h, "Run again");
    tap_last(&mut h, "Run them again");
    assert_eq!(h.app.page_error(), "The engine is busy.");
}

/// KI-20301 (found 2026-12-14 on a real screen): a real keyboard sends each letter as a key press, not as a text event, so the search of the history table
/// took letters only from `UiEvent::Text` (a paste) and typing narrowed nothing. Red before the fix: the line stayed `Search:  · 3 of 3`.
#[test]
fn letters_typed_as_key_presses_make_the_search_text_of_the_history_table() {
    let mem = several();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "Table");
    key(&mut h, '/');
    key(&mut h, 'b');
    key(&mut h, 'a');
    key(&mut h, 'c');
    let l = h.record();
    assert!(has_text(&l, "run3") && !has_text(&l, "run1") && !has_text(&l, "run2"), "{:?}", l.texts());
    assert!(about(&l, "Search: bac"), "{:?}", l.texts());
    press(&mut h, UiKey::Backspace);
    assert!(about(&h.record(), "Search: ba"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(has_text(&h.record(), "run1"), "Esc clears the search");
}
