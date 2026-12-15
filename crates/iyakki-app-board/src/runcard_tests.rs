//! F-SDK-6201 (lane X2): the board app's end of the core's runner. The run buttons ask the port for the card first (`plan_run`), the card shows the exact line,
//! the yes is `run_planned` with the token and the no is `deny_run`; the chat tool, whose own approval is the yes, plans and runs in one go. A port with no card
//! (the older ports) keeps running directly. How to remove: delete this file and its `mod` line in `lib.rs`.


use super::*;

#[test]
fn when_the_core_asks_the_run_button_shows_the_exact_line_on_a_card_and_nothing_starts_until_the_person_says_yes() {
    let (mem, mut h) = rich_host();
    mem.set_run_card(Some("cargo test --workspace"));
    key(&mut h, 'e');
    tap(&mut h, "Run tests");
    assert!(h.app.asking(), "a card is open");
    let l = h.record();
    assert!(has_text(&l, "cargo test --workspace"), "the card names the exact line: {:?}", l.texts());
    assert!(mem.asked().contains(&"plan_run test".to_string()));
    assert!(!mem.asked().iter().any(|a| a.starts_with("run_planned") || a == "run_tests"), "nothing starts before the yes: {:?}", mem.asked());
    press(&mut h, UiKey::Enter);
    assert!(mem.asked().contains(&"run_planned test cargo test --workspace".to_string()), "{:?}", mem.asked());
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Ran the tests."));
    assert!(!h.app.asking());
}

#[test]
fn a_no_on_the_card_starts_nothing_and_tells_the_core_and_the_coverage_button_asks_the_same_way() {
    let (mem, mut h) = rich_host();
    mem.set_run_card(Some("cargo llvm-cov"));
    key(&mut h, 'e');
    tap(&mut h, "Run coverage");
    assert!(h.app.asking() && has_text(&h.record(), "cargo llvm-cov"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking());
    assert!(mem.asked().contains(&"deny_run coverage".to_string()), "{:?}", mem.asked());
    assert!(!mem.asked().iter().any(|a| a.starts_with("run_planned")), "a no must start nothing");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Nothing was run: you said no."));
}

#[test]
fn the_chat_tool_that_asked_the_person_already_plans_and_runs_in_one_go_and_a_port_with_no_card_still_runs_directly() {
    let (mem, mut h) = rich_host();
    mem.set_run_card(Some("cargo test"));
    assert_eq!(h.app.run_tool("board_tests_run", "{}").unwrap(), "Ran the tests.");
    assert!(!h.app.asking(), "the tool's own approval was the yes, so no card");
    let asked = mem.asked();
    let (p, r) = (asked.iter().position(|a| a == "plan_run test"), asked.iter().position(|a| a == "run_planned test cargo test"));
    assert!(p.is_some() && r.is_some() && p < r, "plan, then run: {asked:?}");
    mem.set_run_card(None);
    assert_eq!(h.app.run_tool("board_tests_run", r#"{"coverage":true}"#).unwrap(), "Ran the coverage command.");
    assert!(mem.asked().contains(&"run_coverage".to_string()), "the older way");
}
