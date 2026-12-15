//! F-SDK-1543 (added 2026-12-02, lane A2): the step palette of the editor's graph: one button for each of the first kinds of step the port offers, so a step is added to
//! the graph with one tap instead of through the Add form. To remove the feature: delete this file, its `mod` line in lib.rs, `PALETTE` and the palette buttons in
//! editor.rs (marked F-SDK-1543). Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::flows::MemFlows;

use super::slice_tests::{has_control, host, key, tap};

/// The demo account with the first flow's editor open, showing the graph.
fn graph(mem: &MemFlows) -> iyakki_ui_sdk::host::Host<super::FlowsApp> {
    let mut h = host(mem, 1280, 720);
    key(&mut h, 'e');
    key(&mut h, 'g');
    h
}

#[test]
fn the_graph_offers_the_first_kinds_as_a_palette_and_the_other_views_do_not() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem);
    let l = h.record();
    for k in ["Add HTTP request", "Add Command", "Add Ask a person", "Add Notify"] {
        assert!(has_control(&l, k), "{k}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    }
    key(&mut h, 'l');
    assert!(!has_control(&h.record(), "Add Notify"), "the step list has the Add form, not the palette");
}

#[test]
fn a_tap_on_a_palette_button_adds_a_step_of_that_kind_after_the_chosen_one_and_the_box_is_named() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem);
    tap(&mut h, "Step Read the calendar");
    tap(&mut h, "Add Notify");
    assert!(h.app.edit_dirty() && h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    assert!(has_control(&h.record(), "Step Notify"), "{:?}", h.record().a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    key(&mut h, 's');
    let d = mem.saved_draft("f1").unwrap();
    let kinds: Vec<(&str, &str)> = d.steps.iter().map(|s| (s.id.as_str(), s.kind.as_str())).collect();
    assert_eq!(kinds.len(), 4);
    assert_eq!(kinds[1].1, "notify", "after the chosen step on a straight flow: {kinds:?}");
    // and Undo takes it away again
    key(&mut h, 'u');
    assert!(!has_control(&h.record(), "Step Notify"));
}
