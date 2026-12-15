//! F-IDE-163: a background run that is blocked waits in the background. Written first (docs/development/TDD-RULE.md): the gate a blocked call sleeps on,
//! the tool the agent calls, and the kinds. The run's side (parking, slots, answers, restart) is in `bgruns_tests.rs`.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[test]
fn a_kind_outside_the_list_is_other_and_the_six_kinds_stay() {
    for k in KINDS {
        assert_eq!(kind_of(k), k);
    }
    assert_eq!(kind_of(" needs_answer "), "needs_answer");
    assert_eq!(kind_of("whatever"), "other");
    assert_eq!(kind_of(""), "other");
}

#[test]
fn the_gate_sleeps_until_the_answer_and_a_second_answer_changes_nothing() {
    let g = BlockGate::new();
    let done = Arc::new(AtomicBool::new(false));
    let (g2, d2) = (g.clone(), done.clone());
    let h = std::thread::spawn(move || {
        let r = g2.wait();
        d2.store(true, Ordering::SeqCst);
        r
    });
    std::thread::sleep(Duration::from_millis(60)); // flaky-ok: a negative check, the gate has no timer so a late thread can only make it pass, never fail
    assert!(!done.load(Ordering::SeqCst), "no timer: it is still waiting");
    g.answer(Ok("use port 8081".into()));
    g.answer(Err("late".into()));
    assert_eq!(h.join().unwrap(), Ok("use port 8081".to_string()));
    assert_eq!(g.wait(), Ok("use port 8081".to_string()), "answered once");
}

#[test]
fn a_stopped_run_releases_the_gate_with_words() {
    let g = BlockGate::new();
    let g2 = g.clone();
    let h = std::thread::spawn(move || g2.wait());
    g.cancel();
    assert!(h.join().unwrap().unwrap_err().contains("stopped"));
}

struct Host;
impl Tools for Host {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _: &Value) -> Result<String, String> {
        Ok(format!("host {name}"))
    }
    fn describe(&self, name: &str, _: &Value) -> String {
        name.into()
    }
}

#[test]
fn the_tool_is_offered_safe_forwards_every_other_call_and_asks_for_a_reason() {
    let d = crate::testdir::outside_project("iyakki-bgb", "tool");
    let t = BlockedTool::new(Arc::new(Host), BgRuns::open(&d), "ann", "r1");
    let defs = t.defs();
    let me = defs.iter().find(|x| x.spec.name == TOOL).expect("report_blocked is offered");
    assert!(matches!(me.risk, Risk::Safe), "no approval to say you are stuck");
    assert!(me.spec.description.contains("blocked"));
    assert_eq!(t.call("read_file", &json!({})).unwrap(), "host read_file");
    assert!(t.call(TOOL, &json!({"kind": "other"})).unwrap_err().contains("reason"));
    assert!(t.inner_tools().is_some(), "a wrapper forwards what it does not decide");
    assert!(INSTRUCTION.contains("report_blocked") && INSTRUCTION.contains("do NOT loop"));
}
