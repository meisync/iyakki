//! F-SDK-3022, F-SDK-3023, F-SDK-3025, F-SDK-7601 (added 2026-12-02, lane A2): the chat tools of the new pages: what a page reads is a free tool, what a button changes is
//! a tool that asks. A webhook's secret has no tool on purpose (it is shown on the screen once and never to the assistant). To remove them: delete this file, its `mod`
//! line in lib.rs and the arms marked F-SDK-3022 in tools.rs. Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::flows::{MemFlows, NextRun, NodeUpdate, SettingKind, SettingRow};

use super::slice_tests::calls_of;
use super::FlowsApp;

fn app(mem: &MemFlows) -> FlowsApp {
    FlowsApp::new(Box::new(mem.clone()))
}

fn seeded() -> MemFlows {
    let mem = MemFlows::demo();
    mem.set_settings(vec![SettingRow { id: "assist_on".into(), group: "Assist".into(), label: "Assist for every flow".into(), value: "on".into(), hint: "h".into(), kind: SettingKind::Toggle }, SettingRow { id: "assist_cap".into(), group: "Assist".into(), label: "Automatic publishes per day".into(), value: "3 a day".into(), hint: "h".into(), kind: SettingKind::Step }]);
    mem.set_node_updates("f1", vec![NodeUpdate { step: "a".into(), title: "Read the calendar".into(), kind: "http".into(), to_version: 2, waiting: 2, going: 1, compatible: true }]);
    mem.set_next_runs(vec![NextRun { flow_id: "f1".into(), flow_name: "Morning report".into(), trigger: "every day at 07:00".into(), when: "in 3h".into() }]);
    mem.set_qa_report("run2", vec!["QA report: FAILED · run run2".into()]);
    mem
}

#[test]
fn the_new_tools_are_listed_with_what_they_may_do_reads_are_free_changes_ask_and_no_tool_gives_a_secret() {
    let specs = crate::tools::tool_specs();
    for (name, ask) in [("flows_settings", false), ("flows_setting_set", true), ("flows_node_updates", false), ("flows_node_update_apply", true), ("flows_next_runs", false), ("flows_qa_report", false)] {
        let t = specs.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no tool {name}"));
        assert_eq!(t.ask, ask, "{name}");
    }
    assert!(!specs.iter().any(|t| t.name.contains("secret") || t.name == "flows_hook_make"), "a secret has no tool");
}

#[test]
fn the_reading_tools_answer_with_what_the_pages_show() {
    let mem = seeded();
    let mut a = app(&mem);
    let s = a.run_tool("flows_settings", "{}").unwrap();
    assert!(s.contains("assist_on: Assist for every flow = on") && s.contains("assist_cap: Automatic publishes per day = 3 a day"), "{s}");
    let u = a.run_tool("flows_node_updates", r#"{"flow":"f1"}"#).unwrap();
    assert!(u.contains("a: Read the calendar (http) to version 2") && u.contains("2 waiting, 1 going"), "{u}");
    let n = a.run_tool("flows_next_runs", "{}").unwrap();
    assert!(n.contains("Morning report") && n.contains("every day at 07:00") && n.contains("in 3h"), "{n}");
    assert!(a.run_tool("flows_qa_report", r#"{"run":"run2"}"#).unwrap().contains("QA report: FAILED"));
    assert_eq!(a.run_tool("flows_qa_report", r#"{"run":"run3"}"#).unwrap_err(), "This run has no QA report.");
    assert!(a.run_tool("flows_node_updates", "{}").is_err(), "the flow is needed");
}

#[test]
fn the_changing_tools_call_the_same_port_functions_as_the_buttons_and_the_port_refusal_is_the_answer() {
    let mem = seeded();
    let mut a = app(&mem);
    a.run_tool("flows_setting_set", r#"{"id":"assist_cap","up":true}"#).unwrap();
    assert_eq!(calls_of(&mem, "change_setting"), vec!["assist_cap up".to_string()]);
    assert!(a.run_tool("flows_settings", "{}").unwrap().contains("4 a day"));
    let ok = a.run_tool("flows_node_update_apply", r#"{"flow":"f1","step":"a"}"#).unwrap();
    assert!(ok.contains("Updated Read the calendar"), "{ok}");
    assert_eq!(calls_of(&mem, "apply_node_update"), vec!["f1 a".to_string()]);
    a.run_tool("flows_node_update_apply", r#"{"flow":"f1"}"#).unwrap();
    assert_eq!(calls_of(&mem, "apply_node_update").last().unwrap(), "f1 all", "no step means every compatible one");
    mem.fail_next("The setting could not be saved.");
    assert_eq!(a.run_tool("flows_setting_set", r#"{"id":"assist_on","up":false}"#).unwrap_err(), "The setting could not be saved.");
}
