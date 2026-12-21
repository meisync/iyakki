//! F-SDK-6201 (lane X2): the shell's board port calls the core's runner (`BoardRunnerLink`, which the UI program makes over `RemoteBoardRunner`):
//! `plan_run` asks for the card, `run_planned` is the yes with the token and the line, `deny_run` is the no. The link here is a fake that records
//! every call; the real socket is run in `iyakki-compose` (`runner_real.rs`) and the adapter in `iyakki-ui-bin`.
//! How to remove: delete this file, its `mod` line in `board_sdk.rs`, `BoardRunnerLink` and the three port methods.

use std::sync::{Arc, Mutex};

use super::*;

#[derive(Default)]
struct Link {
    calls: Mutex<Vec<String>>,
    /// What `run` answers: the exit code and the text.
    answer: Mutex<(i32, String)>,
}

impl BoardRunnerLink for Link {
    fn plan(&self, workspace: &str, kind: &str) -> Result<(String, String), String> {
        self.calls.lock().unwrap().push(format!("plan {workspace} {kind}"));
        Ok((format!("cargo {kind}"), "tok-1".into()))
    }
    fn run(&self, workspace: &str, kind: &str, line: &str, token: &str) -> Result<(i32, String), String> {
        self.calls.lock().unwrap().push(format!("run {workspace} {kind} {line} {token}"));
        Ok(self.answer.lock().unwrap().clone())
    }
    fn deny(&self, workspace: &str, kind: &str, line: &str, token: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("deny {workspace} {kind} {line} {token}"));
        Ok(())
    }
}

fn tmp_base() -> std::path::PathBuf {
    std::env::temp_dir()
}

fn port(tag: &str, read_only: bool) -> (CoreBoardPort, Arc<Link>, String) {
    let d = tmp_base().join(format!("iyakki-board-runner-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("FEATURES.md");
    std::fs::write(&p, "| ID | Feature | Phase | Status | Priority | Progress | Notes |\n|---|---|---|---|---|---|---|\n| F-A-01 | First | P1 | planned | P1 | 0% | |\n").unwrap();
    let link = Arc::new(Link::default());
    let name = d.file_name().unwrap().to_string_lossy().to_string();
    (CoreBoardPort::with_file(p, read_only).with_runner(link.clone()), link, name)
}

#[test]
fn a_port_with_the_cores_runner_asks_for_the_card_names_the_workspace_and_the_kind_and_sends_the_token_back_with_the_yes() {
    let (mut p, link, ws) = port("yes", false);
    *link.answer.lock().unwrap() = (0, "ok\nall 12 tests passed".into());
    let plan = p.plan_run(false).unwrap().expect("the core has a runner, so there is a card");
    assert_eq!((plan.line.as_str(), plan.token.as_str()), ("cargo test", "tok-1"));
    let said = p.run_planned(false, &plan).unwrap();
    assert!(said.starts_with("The tests passed.") && said.contains("all 12 tests passed"), "{said}");
    let cov = p.plan_run(true).unwrap().unwrap();
    assert_eq!(cov.line, "cargo coverage", "coverage is asked as its own kind");
    assert_eq!(*link.calls.lock().unwrap(), vec![format!("plan {ws} test"), format!("run {ws} test cargo test tok-1"), format!("plan {ws} coverage")]);
}

#[test]
fn a_failing_run_is_said_with_its_exit_code_and_a_no_tells_the_core_and_starts_nothing() {
    let (mut p, link, ws) = port("no", false);
    *link.answer.lock().unwrap() = (101, "test a ... FAILED".into());
    let plan = p.plan_run(false).unwrap().unwrap();
    let said = p.run_planned(false, &plan).unwrap();
    assert!(said.starts_with("The tests failed (exit 101)."), "{said}");
    let again = p.plan_run(true).unwrap().unwrap();
    assert_eq!(p.deny_run(true, &again).unwrap(), "Nothing was run: you said no.");
    assert_eq!(link.calls.lock().unwrap().last().cloned(), Some(format!("deny {ws} coverage cargo coverage tok-1")));
    assert!(!link.calls.lock().unwrap().iter().any(|c| c.starts_with("run") && c.contains("coverage")), "a no ran nothing");
}

#[test]
fn a_read_only_workspace_is_never_planned_and_a_port_without_the_runner_has_no_card_and_says_where_to_go() {
    let (mut ro, link, _) = port("ro", true);
    assert_eq!(ro.plan_run(false).unwrap_err(), READ_ONLY);
    assert!(link.calls.lock().unwrap().is_empty(), "the core was not even asked");
    let (mut plain, _, _) = port("plain", false);
    plain.runner = None;
    assert_eq!(plain.plan_run(false).unwrap(), None, "no runner: the older way");
    assert!(plain.run_tests(false).unwrap_err().contains("AI IDE"));
}

#[test]
fn a_run_started_from_the_tests_view_stores_its_results_and_its_coverage_and_the_report_shows_them_at_once() {
    // KI-42400: the run went through the core and was said to have passed, but nothing was stored, so the view kept "no results".
    let (mut p, link, ws) = port("stores", false);
    let root = tmp_base().join(&ws);
    assert_eq!(p.test_report().unwrap_err(), sdk::NO_TESTS);
    *link.answer.lock().unwrap() = (0, "running 2 tests\ntest calc::orphan ... ok\ntest calc::adds ... FAILED\n".into());
    let plan = p.plan_run(false).unwrap().unwrap();
    p.run_planned(false, &plan).unwrap();
    let stored = iyakki_shared::testresults::load(&root).expect("the run stored its results in .iyakki/test-results.json");
    assert_eq!(stored.tests.len(), 2);
    assert!(stored.ran_at > 0);
    let rep = p.test_report().expect("the Tests view reads the stored results");
    assert!(rep.unlinked.iter().any(|t| t.contains("calc::orphan")), "{:?}", rep.unlinked);
    // coverage: the command prints a report; it is parsed and stored
    *link.answer.lock().unwrap() = (0, "SF:src/a.rs\nDA:1,1\nDA:2,0\nend_of_record\n".into());
    let plan = p.plan_run(true).unwrap().unwrap();
    p.run_planned(true, &plan).unwrap();
    let cov = iyakki_shared::coverage::load(&root).expect("the coverage run stored its report");
    assert_eq!(cov.files["src/a.rs"], (1, 2));
    assert_eq!(p.test_report().unwrap().coverage, Some(50));
    // a run that prints nothing recognisable keeps what was stored, and says so
    *link.answer.lock().unwrap() = (0, "all fine".into());
    let plan = p.plan_run(false).unwrap().unwrap();
    let said = p.run_planned(false, &plan).unwrap();
    assert!(said.contains("no test results were stored"), "{said}");
    assert_eq!(iyakki_shared::testresults::load(&root).unwrap().tests.len(), 2);
}
