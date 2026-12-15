//! The chat tools of the background workspaces (F-IDE-162), written first: `workspace_list` is free; `workspace_pause` and `workspace_stop` ask, name the
//! workspace in the card and the audit (never a goal), say in words what they did or why they did not, and a stop ends the workspace's runs and its real
//! processes (a `sleep 600` job under a guard) and leaves the other workspace alone.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use iyakki_shared::agent::{RunEvent, RunHandle};
use iyakki_shared::strategy::Strategy;
use serde_json::json;

use super::tests_adb::rig;
use super::wstools;
use crate::agent::Risk;
use crate::bgruns::{BgRuns, Spec, Starter};
use crate::jobs::{Cmd, Jobs};

#[derive(Default)]
struct Quiet(Mutex<Vec<std::sync::mpsc::Sender<RunEvent>>>);
impl Starter for Quiet {
    fn start(&self, _spec: &Spec, _id: &str) -> Result<RunHandle, String> {
        let (etx, erx) = std::sync::mpsc::channel();
        let (dtx, _drx) = std::sync::mpsc::channel();
        self.0.lock().unwrap().push(etx);
        Ok(RunHandle::from_parts(erx, dtx))
    }
}

fn audit() -> (Arc<Mutex<Vec<String>>>, impl Fn(&str, &str)) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    (log, move |a: &str, d: &str| l.lock().unwrap().push(format!("{a} {d}")))
}

/// Stops every job of the test in `Drop`, whatever happens to the test.
struct Reap(std::path::PathBuf);
impl Drop for Reap {
    fn drop(&mut self) {
        let jobs = Jobs::new(&self.0.join("jobs"));
        for j in jobs.list("root").into_iter().filter(|j| j.running()) {
            let _ = jobs.stop("root", &j.id, std::time::Duration::from_millis(200));
        }
    }
}

fn spec(name: &str, w: &std::path::Path) -> Spec {
    Spec { user: "root".into(), workspace: name.into(), folder: w.to_path_buf(), goal: "SECRETGOAL do it".into(), agent: "builtin".into(), host: "local".into(), strategy: Strategy::Manual }
}

#[test]
fn the_list_is_free_and_the_pause_and_the_stop_ask() {
    let risk = |n: &str| wstools::defs().into_iter().find(|d| d.spec.name == n).unwrap().risk;
    assert_eq!(risk(wstools::LIST), Risk::Safe);
    assert_eq!(risk(wstools::PAUSE), Risk::Ask);
    assert_eq!(risk(wstools::STOP), Risk::Ask);
    assert!(wstools::is_ours("workspace_list") && !wstools::is_ours("bg_runs_list"));
}

#[test]
fn the_tools_list_both_workspaces_and_a_stop_ends_one_workspaces_runs_and_processes_only() {
    let r = rig("wst-two");
    let _reap = Reap(r.dm.data_dir().to_path_buf());
    let (a, b) = (r.dir.join("work/alpha"), r.dir.join("work/bravo"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    BgRuns::open(r.dm.data_dir()).set_starter(Arc::new(Quiet::default()));
    let bg = BgRuns::open(r.dm.data_dir());
    bg.start(spec("alpha", &a)).unwrap();
    bg.start(spec("bravo", &b)).unwrap();
    let jobs = Jobs::new(&r.dm.data_dir().join("jobs"));
    let job = |name: &str, w: &std::path::Path| jobs.start("root", &crate::jobs::Spec { label: "sleeper".into(), cmd: Cmd::Shell("sleep 600".into()), cwd: w.to_path_buf(), workspace: name.into() }, &|_| Ok(())).unwrap().id;
    let (ja, jb) = (job("alpha", &a), job("bravo", &b));
    let adm = Role::Admin.template();
    let (log, au) = audit();
    let list = wstools::call(&r.dm, &adm, "root", &au, wstools::LIST, &json!({})).unwrap();
    assert!(list.contains("alpha") && list.contains("bravo") && list.contains("running"), "{list}");
    assert!(!list.contains("SECRETGOAL"), "the goal is never listed: {list}");
    let card = wstools::describe(wstools::STOP, &json!({"workspace": a.display().to_string()}));
    assert!(card.contains("alpha"), "{card}");
    let said = wstools::call(&r.dm, &adm, "root", &au, wstools::STOP, &json!({"workspace": "alpha"})).unwrap();
    assert!(said.contains("1 run") && said.contains("1 process"), "{said}");
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if jobs.get("root", &ja).unwrap().running() { Err("alpha's process still runs".to_string()) } else { Ok(()) });
    assert!(jobs.get("root", &jb).unwrap().running(), "bravo's process is not touched");
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("devmode.workspace.stop") && l.contains("alpha")), "{:?}", log.lock().unwrap());
    assert!(log.lock().unwrap().iter().all(|l| !l.contains("SECRETGOAL")));
    let said = wstools::call(&r.dm, &adm, "root", &au, wstools::PAUSE, &json!({"workspace": "bravo"})).unwrap();
    assert!(said.contains("pause") && said.contains("bravo"), "{said}");
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("devmode.workspace.pause") && l.contains("bravo")));
}

#[test]
fn a_tool_that_cannot_do_it_says_why_in_words_and_nothing_is_touched() {
    let r = rig("wst-refuse");
    let adm = Role::Admin.template();
    let (log, au) = audit();
    assert!(wstools::refusal(wstools::STOP, &json!({"workspace": " "})).unwrap().contains("which workspace"));
    assert!(wstools::refusal(wstools::PAUSE, &json!({})).is_some());
    assert!(wstools::refusal(wstools::STOP, &json!({"workspace": "alpha"})).is_none());
    assert_eq!(wstools::call(&r.dm, &adm, "root", &au, wstools::LIST, &json!({})).unwrap(), "No workspaces with background work.");
    let e = wstools::call(&r.dm, &adm, "root", &au, wstools::STOP, &json!({"workspace": "nowhere"})).unwrap_err();
    assert!(e.contains("no workspace"), "{e}");
    assert!(log.lock().unwrap().is_empty(), "a refused tool writes no 'done' line: {:?}", log.lock().unwrap());
    assert!(wstools::preview(wstools::STOP, &json!({"workspace": "alpha"})).unwrap().contains("every process"));
}
