//! The core's real-time task tools in the assistant's list: the status tool is free, the pin tool asks, only administrators move a
//! task, an unknown core is refused in words, and the audit line names the action only. The kernel is a fake.

use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::agent::{Risk, Tools};
use crate::assign::tests_support::NoTools;
use crate::rtschedtools::RtTools;
use iyakki_core_local::rtsched::{RtTasks, SchedSys};

/// A fake kernel with `cpus` cores: it records each affinity call.
struct FakeSys {
    cpus: usize,
    affinity: Mutex<Vec<(i32, usize)>>,
}

impl SchedSys for FakeSys {
    fn online_cpus(&self) -> usize {
        self.cpus
    }
    fn current_tid(&self) -> i32 {
        7
    }
    fn set_fifo(&self, _tid: i32, _prio: i32) -> Result<(), i32> {
        Ok(())
    }
    fn set_affinity(&self, tid: i32, cpu: usize) -> Result<(), i32> {
        self.affinity.lock().unwrap().push((tid, cpu));
        Ok(())
    }
}

type Audit = Arc<Mutex<Vec<(String, String)>>>;

/// The tools over a fake kernel with one task `worker` on core 1, and the audit lines they wrote.
fn rig(is_admin: bool) -> (RtTools<FakeSys>, Arc<FakeSys>, Audit) {
    let sys = Arc::new(FakeSys { cpus: 4, affinity: Mutex::new(vec![]) });
    let tasks = Arc::new(Mutex::new(RtTasks::new(sys.clone())));
    tasks.lock().unwrap().start("worker", 1, 10, true, || {}).expect("the fake kernel starts the task");
    // starting the task pins it once; the tests count only the calls the tools make
    sys.affinity.lock().unwrap().clear();
    let audit: Audit = Arc::new(Mutex::new(vec![]));
    let log = audit.clone();
    let tools = RtTools::new(Arc::new(NoTools), tasks, is_admin, Arc::new(move |a: &str, d: &str| log.lock().unwrap().push((a.to_string(), d.to_string()))));
    (tools, sys, audit)
}

#[test]
fn the_list_has_the_status_tool_free_and_the_pin_tool_asking() {
    let (tools, _, _) = rig(true);
    let defs = tools.defs();
    let status = defs.iter().find(|d| d.spec.name == "core_pin_status").expect("core_pin_status is listed");
    let set = defs.iter().find(|d| d.spec.name == "core_pin_set").expect("core_pin_set is listed");
    assert!(matches!(status.risk, Risk::Safe), "the status tool changes nothing and does not ask");
    assert!(matches!(set.risk, Risk::Ask), "the pin tool asks the person every time");
}

#[test]
fn a_non_administrator_is_refused_and_no_core_is_touched() {
    let (tools, sys, audit) = rig(false);
    let err = tools.call("core_pin_set", &json!({"task": "worker", "cpu": 2})).expect_err("refused");
    assert!(err.contains("Only administrators"), "said in words: {err}");
    assert!(sys.affinity.lock().unwrap().is_empty(), "no kernel call was made");
    assert!(audit.lock().unwrap().iter().all(|(_, d)| !d.contains("worker")), "no task name in the audit");
}

#[test]
fn status_answers_with_the_tasks_and_changes_nothing() {
    let (tools, sys, _) = rig(false);
    let text = tools.call("core_pin_status", &json!({})).expect("status answers");
    assert!(text.contains("worker on core 1 at priority 10"), "{text}");
    assert!(sys.affinity.lock().unwrap().is_empty());
}

#[test]
fn an_unknown_core_is_refused_in_words() {
    let (tools, sys, _) = rig(true);
    let err = tools.call("core_pin_set", &json!({"task": "worker", "cpu": 9})).expect_err("refused");
    assert_eq!(err, "There is no core 9; this computer has 4 online.");
    assert!(sys.affinity.lock().unwrap().is_empty());
}

#[test]
fn an_administrator_moves_the_task_and_the_audit_line_names_the_action_only() {
    let (tools, sys, audit) = rig(true);
    let ok = tools.call("core_pin_set", &json!({"task": "worker", "cpu": 2})).expect("moved");
    assert!(ok.contains("runs on core 2"), "{ok}");
    assert_eq!(sys.affinity.lock().unwrap().len(), 1);
    let lines = audit.lock().unwrap().clone();
    assert_eq!(lines, vec![("core_pin_set".to_string(), String::new())], "the action only: no task, no core");
}

#[test]
fn the_wrapper_passes_other_tools_to_the_inner_set() {
    let (tools, _, _) = rig(true);
    assert!(tools.inner_tools().is_some(), "wrappers forward through inner_tools");
    assert!(tools.call("no_such_tool", &json!({})).is_err());
}
