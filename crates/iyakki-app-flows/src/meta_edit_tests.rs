//! F-SDK-1544 / F-SDK-8404 (lane A5, 2026-12-02): what the editor still left out of a flow: how it starts (triggers), what it is given and hands back (inputs and outputs), the
//! port an arrow leaves by, and moving a step of a flow that branches (the decision of the lead: the step moves in the flow's order, every arrow stays where it is by id).
//! To remove the feature: delete this file, its `mod` line in lib.rs and the code marked F-SDK-8404 meta in editor.rs. Written first and seen to fail before the code existed
//! (TDD-RULE.md).

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::flows::{EditEdge, FlowMeta, FlowParam, FlowTrigger, MemFlows};
use iyakki_ui_sdk::host::Host;

use super::slice_tests::{has_control, has_text, host, key, press, tap, typed};
use super::FlowsApp;

fn param(name: &str, ty: &str, required: bool, default: &str) -> FlowParam {
    FlowParam { name: name.into(), ty: ty.into(), required, default: default.into(), description: String::new() }
}

/// The demo flow whose draft holds a cron trigger, a webhook, one input and no output.
fn held() -> MemFlows {
    let mem = MemFlows::demo();
    let mut d = mem.saved_draft("f1").unwrap();
    d.meta = FlowMeta {
        held: true,
        triggers: vec![FlowTrigger { id: "t1".into(), kind: "cron".into(), detail: "0 7 * * *".into(), enabled: true }, FlowTrigger { id: "t2".into(), kind: "webhook".into(), detail: String::new(), enabled: true }],
        inputs: vec![param("city", "text", true, "Rome")],
        outputs: vec![],
    };
    mem.set_draft(d);
    mem
}

fn text_view(mem: &MemFlows) -> Host<FlowsApp> {
    let mut h = host(mem, 1280, 720);
    key(&mut h, 'e');
    key(&mut h, 't');
    h
}

fn saved_meta(mem: &MemFlows) -> FlowMeta {
    mem.saved_draft("f1").unwrap().meta
}

#[test]
fn the_text_view_lists_how_the_flow_starts_what_it_is_given_and_what_it_hands_back() {
    let mem = held();
    let mut h = text_view(&mem);
    let l = h.record();
    assert!(has_text(&l, "Starts by cron") && has_text(&l, "0 7 * * *"), "{:?}", l.texts());
    assert!(has_text(&l, "Starts by webhook"), "{:?}", l.texts());
    assert!(has_text(&l, "Input city") && has_text(&l, "required"), "{:?}", l.texts());
    for c in ["Add trigger", "Add input", "Add output"] {
        assert!(has_control(&l, c), "{c}");
    }
}

#[test]
fn a_port_that_holds_none_shows_no_buttons_for_them() {
    let mem = MemFlows::demo();
    let mut h = text_view(&mem);
    let l = h.record();
    for c in ["Add trigger", "Add input", "Add output"] {
        assert!(!has_control(&l, c), "{c}");
    }
}

#[test]
fn a_trigger_is_added_from_a_kind_and_its_words_saved_switched_off_and_taken_away_and_undo_brings_it_back() {
    let mem = held();
    let mut h = text_view(&mem);
    tap(&mut h, "Add trigger");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right); // manual, chat, cron
    press(&mut h, UiKey::Tab);
    typed(&mut h, "*/15 * * * *");
    tap(&mut h, "Add");
    assert!(h.app.edit_dirty() && h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    assert!(has_text(&h.record(), "*/15 * * * *"), "{:?}", h.record().texts());
    key(&mut h, 's');
    let m = saved_meta(&mem);
    assert_eq!(m.triggers.len(), 3);
    assert_eq!((m.triggers[2].kind.as_str(), m.triggers[2].detail.as_str(), m.triggers[2].enabled), ("cron", "*/15 * * * *", true));
    assert!(!m.triggers[2].id.is_empty() && m.triggers[2].id != "t1" && m.triggers[2].id != "t2", "the editor makes a fresh id");
    // switch the webhook off
    tap(&mut h, "Starts by webhook");
    tap(&mut h, "On or off");
    key(&mut h, 's');
    assert!(!saved_meta(&mem).triggers[1].enabled);
    assert!(has_text(&h.record(), "off"), "{:?}", h.record().texts());
    // take the first away, then undo
    tap(&mut h, "Starts by cron");
    tap(&mut h, "Remove entry");
    assert_eq!(h.app.draft_meta().triggers.len(), 2);
    key(&mut h, 'u');
    assert_eq!(h.app.draft_meta().triggers.len(), 3, "undo brings it back");
}

#[test]
fn a_bad_trigger_is_refused_in_words_and_nothing_is_added() {
    let mem = held();
    let mut h = text_view(&mem);
    // an interval is whole seconds
    tap(&mut h, "Add trigger");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right); // interval
    press(&mut h, UiKey::Tab);
    typed(&mut h, "soon");
    tap(&mut h, "Add");
    assert!(h.app.edit_error().contains("seconds"), "{}", h.app.edit_error());
    // a cron line has five or six words
    tap(&mut h, "Add trigger");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Tab);
    typed(&mut h, "every day");
    tap(&mut h, "Add");
    assert!(h.app.edit_error().contains("cron"), "{}", h.app.edit_error());
    // an event needs a name
    tap(&mut h, "Add trigger");
    for _ in 0..4 {
        press(&mut h, UiKey::Right);
    }
    tap(&mut h, "Add");
    assert!(h.app.edit_error().contains("event"), "{}", h.app.edit_error());
    assert_eq!(h.app.draft_meta().triggers.len(), 2);
    assert!(!h.app.edit_dirty());
}

#[test]
fn an_input_and_an_output_are_added_with_a_type_a_default_and_whether_they_are_needed() {
    let mem = held();
    let mut h = text_view(&mem);
    tap(&mut h, "Add input");
    typed(&mut h, "days");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Right); // text -> number
    press(&mut h, UiKey::Tab);
    typed(&mut h, "3");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Right); // not needed -> needed
    tap(&mut h, "Add");
    assert!(h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    tap(&mut h, "Add output");
    typed(&mut h, "report");
    tap(&mut h, "Add");
    assert!(has_text(&h.record(), "Input days") && has_text(&h.record(), "Output report"), "{:?}", h.record().texts());
    key(&mut h, 's');
    let m = saved_meta(&mem);
    assert_eq!(m.inputs[1], param("days", "number", true, "3"));
    assert_eq!((m.outputs[0].name.as_str(), m.outputs[0].ty.as_str()), ("report", "text"));
}

#[test]
fn a_bad_name_a_name_twice_and_a_default_of_the_wrong_type_are_refused_in_words() {
    let mem = held();
    let mut h = text_view(&mem);
    tap(&mut h, "Add input");
    typed(&mut h, "9 days");
    tap(&mut h, "Add");
    assert!(h.app.edit_error().contains("name"), "{}", h.app.edit_error());
    tap(&mut h, "Add input");
    typed(&mut h, "city");
    tap(&mut h, "Add");
    assert!(h.app.edit_error().contains("already"), "{}", h.app.edit_error());
    tap(&mut h, "Add input");
    typed(&mut h, "days");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Tab);
    typed(&mut h, "many");
    tap(&mut h, "Add");
    assert!(h.app.edit_error().contains("number"), "{}", h.app.edit_error());
    assert!(!h.app.edit_dirty());
}

// ---- the port of an arrow

fn graph(mem: &MemFlows) -> Host<FlowsApp> {
    let mut h = host(mem, 1280, 720);
    key(&mut h, 'e');
    key(&mut h, 'g');
    h
}

#[test]
fn an_arrow_gets_the_port_it_leaves_by_in_a_form_and_the_port_shows_on_it_and_is_saved() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem);
    assert!(!has_control(&h.record(), "Port"), "no arrow chosen yet");
    tap(&mut h, "Arrow Ask before sending to Send the mail");
    tap(&mut h, "Port");
    assert!(h.app.wants_keyboard());
    typed(&mut h, "no");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.wants_keyboard() && h.app.edit_dirty(), "{}", h.app.edit_error());
    assert!(h.record().texts().iter().any(|t| t.contains("[no]")), "the port is on the arrow: {:?}", h.record().texts());
    key(&mut h, 's');
    let d = mem.saved_draft("f1").unwrap();
    let e = d.edges.iter().find(|e| e.from == "b" && e.to == "c").unwrap();
    assert_eq!(e.port, "no");
    assert!(d.graph_edited, "the arrows are the person's own now");
    // back to the plain port: an empty form
    tap(&mut h, "Arrow Ask before sending to Send the mail");
    tap(&mut h, "Port");
    for _ in 0..4 {
        press(&mut h, UiKey::Backspace);
    }
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.draft_edges().iter().find(|e| e.from == "b").unwrap().port, "out");
}

#[test]
fn a_port_that_is_not_a_plain_word_is_refused_in_words_and_changes_nothing() {
    let mem = MemFlows::demo();
    let mut h = graph(&mem);
    tap(&mut h, "Arrow Ask before sending to Send the mail");
    tap(&mut h, "Port");
    typed(&mut h, "bad port!");
    press(&mut h, UiKey::Enter);
    assert!(h.app.edit_error().contains("port"), "{}", h.app.edit_error());
    assert!(!h.app.edit_dirty());
}

// ---- moving a step of a flow that branches

#[test]
fn a_flow_that_branches_moves_a_step_in_its_order_and_every_arrow_stays_where_it_is_by_id() {
    let mem = MemFlows::demo();
    let mut d = mem.saved_draft("f1").unwrap();
    d.branching = true;
    d.graph_edited = true;
    d.edges = vec![EditEdge::new("a", "b"), EditEdge::new("b", "c"), EditEdge { when: "urgent".into(), ..EditEdge::new("a", "c") }];
    mem.set_draft(d);
    let mut h = host(&mem, 800, 480);
    key(&mut h, 'e');
    assert!(has_control(&h.record(), "Move down") && !has_control(&h.record(), "Move up"), "the first step can go down");
    key(&mut h, 'j');
    assert!(h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    assert_eq!(h.app.edit_step(), Some("a"), "the same step stays chosen");
    assert!(h.app.edit_dirty() && has_control(&h.record(), "Move up"));
    key(&mut h, 's');
    let d = mem.saved_draft("f1").unwrap();
    assert_eq!(d.steps.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["b", "a", "c"]);
    let edges: Vec<(&str, &str, &str)> = d.edges.iter().map(|e| (e.from.as_str(), e.to.as_str(), e.when.as_str())).collect();
    assert_eq!(edges, [("a", "b", ""), ("b", "c", ""), ("a", "c", "urgent")], "no arrow moved or changed");
    // up again puts the order back; undo takes a move back like any change
    key(&mut h, 'k');
    assert!(h.app.edit_dirty() && h.app.draft_order() == ["a", "b", "c"]);
    key(&mut h, 'u');
    assert!(!h.app.edit_dirty() && h.app.draft_order() == ["b", "a", "c"], "undo is back at the saved order");
}
