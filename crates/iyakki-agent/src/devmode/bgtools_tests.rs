//! The chat tools of the background runs (D-BGAGENTS-1), written first: the list is free, the start and the stop ask; a start only narrows the workspace's
//! strategy and only runs locally; the audit names the workspace, the run and the strategy, never the goal. Over a made-up device folder and a fake agent loop.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use iyakki_shared::agent::{RunEvent, RunHandle};
use iyakki_shared::strategy::Strategy;
use serde_json::json;

use super::bgtools;
use super::tests_adb::rig;
use crate::agent::Risk;
use crate::bgruns::{BgRuns, Spec, Starter};

struct Quiet(Mutex<Vec<std::sync::mpsc::Sender<RunEvent>>>, Mutex<Vec<Strategy>>);
impl Starter for Quiet {
    fn start(&self, spec: &Spec, _id: &str) -> Result<RunHandle, String> {
        let (etx, erx) = std::sync::mpsc::channel();
        let (dtx, _drx) = std::sync::mpsc::channel();
        self.0.lock().unwrap().push(etx);
        self.1.lock().unwrap().push(spec.strategy);
        Ok(RunHandle::from_parts(erx, dtx))
    }
}

fn audit() -> (Arc<Mutex<Vec<String>>>, impl Fn(&str, &str)) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    (log, move |a: &str, d: &str| l.lock().unwrap().push(format!("{a} {d}")))
}

#[test]
fn the_list_is_free_and_the_start_and_the_stop_ask() {
    let risk = |n: &str| bgtools::defs().into_iter().find(|d| d.spec.name == n).unwrap().risk;
    assert_eq!(risk(bgtools::LIST), Risk::Safe);
    assert_eq!(risk(bgtools::START), Risk::Ask);
    assert_eq!(risk(bgtools::STOP), Risk::Ask);
}

#[test]
fn a_start_runs_locally_names_the_workspace_in_the_audit_never_the_goal_and_the_list_and_stop_work() {
    let r = rig("bgt-run");
    let w = r.dir.join("work/shop");
    std::fs::create_dir_all(&w).unwrap();
    let st = Arc::new(Quiet(Mutex::new(vec![]), Mutex::new(vec![])));
    BgRuns::open(r.dm.data_dir()).set_starter(st.clone());
    let adm = Role::Admin.template();
    let (log, a) = audit();
    let args = json!({"workspace": w.display().to_string(), "goal": "SECRETGOAL tidy the readme"});
    let said = bgtools::call(&r.dm, &adm, "root", &a, bgtools::START, &args).unwrap();
    assert!(said.contains("Started the background run"), "{said}");
    let id = said.split_whitespace().nth(4).unwrap().to_string();
    assert_eq!(st.1.lock().unwrap()[0], Strategy::Manual, "the workspace's own strategy (none chosen: Manual)");
    let list = bgtools::call(&r.dm, &adm, "root", &a, bgtools::LIST, &json!({})).unwrap();
    assert!(list.contains(&id) && list.contains("shop") && list.contains("local") && list.contains("running"), "{list}");
    assert!(!list.contains("SECRETGOAL tidy the readme"), "the goal is not shown in the list: {list}");
    assert!(log.lock().unwrap().iter().all(|l| !l.contains("SECRETGOAL")), "{:?}", log.lock().unwrap());
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("devmode.bgrun.start") && l.contains(&id)));
    bgtools::call(&r.dm, &adm, "root", &a, bgtools::STOP, &json!({"run": format!("bg-{id}")})).unwrap();
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("devmode.bgrun.stop")));
    let e = bgtools::call(&r.dm, &adm, "root", &a, bgtools::STOP, &json!({"run": "nope"})).unwrap_err();
    assert!(e.contains("no background run"), "{e}");
}

#[test]
fn a_start_only_narrows_the_strategy_and_only_runs_on_this_computer() {
    let r = rig("bgt-narrow");
    let w = r.dir.join("work/shop");
    std::fs::create_dir_all(&w).unwrap();
    // widening is refused whatever the argument says: Auto and Hands-off are the workspace's own choice
    assert!(bgtools::refusal(bgtools::START, &json!({"workspace": "/w", "goal": "x", "strategy": "auto"})).is_some());
    assert!(bgtools::refusal(bgtools::START, &json!({"workspace": "/w", "goal": "x", "strategy": "hands-off"})).is_some());
    assert!(bgtools::refusal(bgtools::START, &json!({"workspace": "/w", "goal": "x", "strategy": "plan"})).is_none());
    assert!(bgtools::refusal(bgtools::START, &json!({"workspace": "/w", "goal": "x", "host": "lenovo"})).is_none(), "another computer is asked for through the route (F-IDE-161); a core without a route says so when it starts");
    assert!(bgtools::preview(bgtools::START, &json!({"workspace": "/w", "goal": "x", "host": "lenovo"})).unwrap().contains("lenovo"), "the card names the computer");
    assert!(bgtools::refusal(bgtools::START, &json!({"workspace": "/w", "goal": " "})).is_some());
    assert_eq!(bgtools::strategy_for(&r.dm, &w, "plan").unwrap(), Strategy::Plan);
    assert_eq!(bgtools::strategy_for(&r.dm, &w, "").unwrap(), Strategy::Manual);
    assert!(bgtools::strategy_for(&r.dm, &w, "accept-edits").is_err(), "Manual is narrower than Accept edits: widening is refused");
    iyakki_shared::strategy_store::StrategyStore::open(r.dm.dir()).set("root", &w, Strategy::AcceptEdits, 1).unwrap();
    assert_eq!(bgtools::strategy_for(&r.dm, &w, "").unwrap(), Strategy::AcceptEdits);
    assert_eq!(bgtools::strategy_for(&r.dm, &w, "manual").unwrap(), Strategy::Manual);
}
