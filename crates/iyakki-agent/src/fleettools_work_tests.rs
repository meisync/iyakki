//! The chat tools of fleet work (F-FLEET-25) and the executor that runs an `agent_task` lease through the task machinery's inbox: two assistants on
//! two computers pair by the tools alone, one becomes the work master and one a host; the work travels over the real loopback channel of
//! `fleet_hub/work_master.rs` and `work_host.rs`. The task manager itself is not started here: the inbox item it would pick up is checked, and
//! its hand-back is stood in for by the state the real worker sets.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::agent::{Risk, Tools};
use crate::fleet::{FixedSource, Heartbeat};
use crate::fleet_hub::Hub;
use crate::fleettools::*;
use iyakki_core_api::Os as _;

struct NoInner;
impl Tools for NoInner {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        vec![]
    }
    fn call(&self, n: &str, _: &Value) -> Result<String, String> {
        Err(format!("inner: {n}"))
    }
    fn describe(&self, _: &str, _: &Value) -> String {
        String::new()
    }
}

struct Side {
    api: FleetApi,
    fake: Arc<iyakki_core_fake::FakeOs>,
    tools: FleetTools,
    lines: Arc<Mutex<Vec<String>>>,
}

fn hb() -> Heartbeat {
    Heartbeat { disk_free_mb: 1, disk_total_mb: 2, cpu_load_pct: 3, cpus: 4, mem_used_pct: 5, mem_total_mb: 6, tasks_running: 0, models: vec![], battery_pct: None }
}

fn side(tag: &str) -> Side {
    let dir = crate::testdir::outside_project("fleetwork", tag);
    let hub = Arc::new(Hub::load(&dir).unwrap());
    hub.set_bind("127.0.0.1:0");
    hub.set_work_timers(false); // these tests tick the roles by hand
    let fake = Arc::new(iyakki_core_fake::FakeOs::new());
    let lines = Arc::new(Mutex::new(vec![]));
    let l2 = lines.clone();
    let api = FleetApi::new(hub, fake.fleet(), Arc::new(FixedSource(hb())), Arc::new(move |w, d| l2.lock().unwrap().push(format!("{w} {d}")))).with_dir(&dir);
    let tools = FleetTools::new(Arc::new(NoInner), api.clone());
    Side { api, fake, tools, lines }
}

fn call(s: &Side, name: &str, a: Value) -> Result<String, String> {
    s.tools.call(name, &a)
}

/// `a` (alpha, a host) and `b` (bravo, the master of the work) are paired and know each other's address.
fn paired(tag: &str) -> (Side, Side) {
    let (a, b) = (side(&format!("{tag}a")), side(&format!("{tag}b")));
    call(&b, PAIR, json!({"action": "create", "name": "lab", "my_name": "bravo"})).unwrap();
    let offer = call(&b, PAIR, json!({"action": "offer"})).unwrap();
    let code: String = offer.split("Join code ").nth(1).unwrap().chars().take(11).collect();
    let addr = b.api.hub.listening().unwrap().to_string();
    call(&a, PAIR, json!({"action": "join", "address": addr, "code": code, "my_name": "alpha"})).unwrap();
    call(&b, PAIR, json!({"action": "approve"})).unwrap();
    call(&a, PAIR, json!({"action": "accept"})).unwrap();
    b.api.hub.settle();
    for _ in 0..2 {
        a.api.hub.heartbeat_tick(&FixedSource(hb()));
        b.api.hub.heartbeat_tick(&FixedSource(hb()));
    }
    call(&b, WORK_ROLE, json!({"action": "master_on"})).unwrap();
    call(&a, WORK_ROLE, json!({"action": "host_on", "master": "bravo", "slots": 2})).unwrap();
    a.api.hub.work_host_tick().unwrap();
    (a, b)
}

fn id_in(text: &str) -> String {
    text.split_whitespace().find(|w| w.starts_with("w-")).unwrap().trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-').to_string()
}

#[test]
fn every_state_change_is_a_tool_that_asks_and_the_status_is_a_free_read() {
    let s = side("risk");
    let defs = s.tools.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk).unwrap_or_else(|| panic!("{n} is not a tool"));
    assert_eq!(risk(WORK_STATUS), Risk::Safe);
    for n in [WORK_ASSIGN, WORK_CANCEL, WORK_PAUSE, WORK_RESUME, WORK_CARD, WORK_ROLE, WORK_SUGGEST, WORK_POLICY] {
        assert_eq!(risk(n), Risk::Ask, "{n}");
    }
}

#[test]
fn a_refusal_at_the_core_assigns_nothing_and_a_yes_gives_the_master_the_item() {
    let (a, b) = paired("asg");
    b.fake.fleet_fake().refuse(true);
    let e = call(&b, WORK_ASSIGN, json!({"title": "Run the quick tests", "goal": "run them", "to": "alpha"})).unwrap_err();
    assert!(e.contains("refused"), "{e}");
    b.fake.fleet_fake().refuse(false);
    assert!(call(&b, WORK_STATUS, json!({})).unwrap().contains("nothing yet"), "nothing was made");
    let said = call(&b, WORK_ASSIGN, json!({"title": "Run the quick tests", "goal": "run them", "to": "alpha"})).unwrap();
    assert!(said.contains("w-"), "{said}");
    assert!(b.fake.fleet_fake().calls().join(" ").contains("assign("), "the ask went to the core");
    let _ = a;
}

#[test]
fn an_agent_task_goes_through_the_hosts_start_card_into_the_inbox_and_its_hand_back_completes_it() {
    let (a, b) = paired("e2e");
    let said = call(&b, WORK_ASSIGN, json!({"title": "Move the vault page", "goal": "Move it and hand back a branch.", "to": "alpha", "rows": ["F-SDK-1"]})).unwrap();
    let id = id_in(&said);
    b.api.hub.settle();
    a.api.hub.settle();
    // the host's accept setting is Ask: a card waits on alpha and nothing is in the inbox yet
    let cards = call(&a, WORK_CARD, json!({})).unwrap();
    assert!(cards.contains(&id) && cards.contains("Move the vault page"), "{cards}");
    assert!(a.api.hub.status().inbox.is_empty());
    assert!(call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("NeedsApproval"));
    // alpha's person says yes (asks the core on alpha first)
    a.fake.fleet_fake().refuse(true);
    assert!(call(&a, WORK_CARD, json!({"id": id, "approve": true})).unwrap_err().contains("refused"));
    a.fake.fleet_fake().refuse(false);
    call(&a, WORK_CARD, json!({"id": id, "approve": true})).unwrap();
    let inbox = a.api.hub.status().inbox;
    assert_eq!(inbox.len(), 1);
    assert_eq!((inbox[0].state.as_str(), inbox[0].body.title.as_str(), inbox[0].body.rows.clone()), ("accepted", "Move the vault page", vec!["F-SDK-1".to_string()]));
    assert!(call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("Running"));
    // the worker of fleet_work.rs starts and follows the task; here its states are set as it sets them
    let item = inbox[0].id.clone();
    a.api.hub.inbox_set(&item, "running", "t1", "");
    a.api.hub.work_host_tick().unwrap();
    assert!(call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("running as task t1"));
    a.api.hub.inbox_set(&item, "handed_back", "t1", "");
    a.api.hub.work_host_tick().unwrap();
    assert!(call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("Succeeded"));
    // the master also holds the item in its outbox, so the bundle that travels the old way is accepted there
    assert!(b.api.hub.status().outbox.iter().any(|o| o.title == "Move the vault page"));
}

#[test]
fn cancel_asks_then_stops_the_host_and_nothing_a_card_or_a_role_does_is_free() {
    let (a, b) = paired("cnl");
    let id = id_in(&call(&b, WORK_ASSIGN, json!({"title": "t", "goal": "g", "to": "alpha"})).unwrap());
    b.api.hub.settle();
    a.api.hub.settle();
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, WORK_CANCEL, json!({"id": id})).unwrap_err().contains("refused"));
    b.fake.fleet_fake().refuse(false);
    call(&b, WORK_CANCEL, json!({"id": id})).unwrap();
    b.api.hub.settle();
    a.api.hub.settle();
    assert!(call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("Cancelled"));
    assert!(call(&a, WORK_CARD, json!({})).unwrap().contains("No card"), "the host's lease is gone");
    for (s, args) in [(&a, json!({"action": "host_off"})), (&b, json!({"action": "master_off"}))] {
        s.fake.fleet_fake().refuse(true);
        assert!(call(s, WORK_ROLE, args).unwrap_err().contains("refused"));
        s.fake.fleet_fake().refuse(false);
    }
    assert!(a.lines.lock().unwrap().iter().any(|l| l.contains("work.host.start")));
}

#[test]
fn an_item_that_is_not_an_agent_task_is_given_back_in_words_until_its_slice_exists() {
    use iyakki_work_model::{Fence, WorkId, WorkKind, WorkSpec};
    let (a, _b) = paired("kind");
    let exec = crate::fleet_work_exec::InboxExecutor::new(&a.api.hub, "f", "m");
    let mut spec = WorkSpec::simple("j1");
    spec.kind = WorkKind::Job;
    let e = crate::fleet_hub::WorkExecutor::run(&exec, &WorkId::new("j1"), &spec, Fence { term: 1, n: 1 }, false).unwrap_err();
    assert!(e.contains("no job runner"), "{e}");
    spec.kind = WorkKind::Review;
    let e = crate::fleet_hub::WorkExecutor::run(&exec, &WorkId::new("j1"), &spec, Fence { term: 1, n: 1 }, false).unwrap_err();
    assert!(e.contains("only agent tasks"), "{e}");
}

// ---------------------------------------------------------------------------------------------- `fleet_assign` through the master (F-FLEET-26 routing)

/// Like `paired`, but `alpha` runs no host role: for the master it is a member on a build that never said hello to the work master.
fn paired_old(tag: &str) -> (Side, Side) {
    let (a, b) = (side(&format!("{tag}a")), side(&format!("{tag}b")));
    call(&b, PAIR, json!({"action": "create", "name": "lab", "my_name": "bravo"})).unwrap();
    let offer = call(&b, PAIR, json!({"action": "offer"})).unwrap();
    let code: String = offer.split("Join code ").nth(1).unwrap().chars().take(11).collect();
    let addr = b.api.hub.listening().unwrap().to_string();
    call(&a, PAIR, json!({"action": "join", "address": addr, "code": code, "my_name": "alpha"})).unwrap();
    call(&b, PAIR, json!({"action": "approve"})).unwrap();
    call(&a, PAIR, json!({"action": "accept"})).unwrap();
    b.api.hub.settle();
    for _ in 0..2 {
        a.api.hub.heartbeat_tick(&FixedSource(hb()));
        b.api.hub.heartbeat_tick(&FixedSource(hb()));
    }
    call(&b, WORK_ROLE, json!({"action": "master_on"})).unwrap();
    (a, b)
}

#[test]
fn fleet_assign_to_a_member_that_speaks_work_is_a_lease_on_the_masters_ledger_and_its_hand_back_completes_it() {
    let (a, b) = paired("route");
    b.fake.fleet_fake().refuse(true);
    let e = call(&b, ASSIGN, json!({"to": "alpha", "title": "Move the vault page", "goal": "Move it.", "base_branch": "main"})).unwrap_err();
    assert!(e.contains("refused"), "{e}");
    b.fake.fleet_fake().refuse(false);
    assert!(call(&b, WORK_STATUS, json!({})).unwrap().contains("nothing yet"), "a refusal makes nothing");
    let said = call(&b, ASSIGN, json!({"to": "alpha", "title": "Move the vault page", "goal": "Move it and hand back a branch.", "base_branch": "main", "rows": ["F-SDK-1"]})).unwrap();
    assert!(said.contains("work master"), "{said}");
    let id = id_in(&said);
    b.api.hub.settle();
    a.api.hub.settle();
    assert!(call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("NeedsApproval"), "a lease with a start card on the host");
    assert!(a.api.hub.status().inbox.is_empty(), "the old assign message was not sent");
    assert!(call(&a, WORK_CARD, json!({})).unwrap().contains(&id));
    call(&a, WORK_CARD, json!({"id": id, "approve": true})).unwrap();
    let inbox = a.api.hub.status().inbox;
    assert_eq!((inbox[0].body.title.as_str(), inbox[0].body.base_branch.as_str(), inbox[0].body.rows.clone()), ("Move the vault page", "main", vec!["F-SDK-1".to_string()]));
    a.api.hub.inbox_set(&inbox[0].id, "handed_back", "t1", "");
    a.api.hub.work_host_tick().unwrap();
    assert!(call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("Succeeded"));
    assert!(b.api.hub.status().outbox.iter().any(|o| o.title == "Move the vault page"), "the old hand-back path still knows the item");
}

#[test]
fn fleet_assign_to_a_member_on_an_old_build_keeps_the_old_message_and_makes_no_work_item() {
    let (a, b) = paired_old("oldb");
    let said = call(&b, ASSIGN, json!({"to": "alpha", "title": "Old way", "goal": "g", "base_branch": "main"})).unwrap();
    assert!(said.contains("Sent the task") && !said.contains("work master"), "{said}");
    b.api.hub.settle();
    assert!(call(&b, WORK_STATUS, json!({})).unwrap().contains("nothing yet"), "the ledger got nothing");
    assert_eq!(a.api.hub.status().inbox.len(), 1, "the member got the old assign message");
    // a task that waits for other tasks (`after`) is an old-style message too: the ledger's edges are work ids, not task ids
    let (_a2, b2) = paired("aftr");
    let said = call(&b2, ASSIGN, json!({"to": "alpha", "title": "After", "goal": "g", "after": ["abcdefabcdefabcdefabcdefabcdefab"]})).unwrap();
    assert!(said.contains("Sent the task"), "{said}");
}

#[test]
fn a_job_by_fleet_assign_to_a_host_with_a_job_runner_is_a_job_lease_that_asks_there_and_returns_its_result() {
    use crate::fleet_job::{Caps as JobCaps, JobRunner, JobSpec, Quota, RunState};
    struct R(Mutex<Option<RunState>>, Mutex<Vec<String>>);
    impl JobRunner for R {
        fn caps(&self) -> JobCaps {
            JobCaps { cpu_free_m: 4000, mem_free_mb: 8000, gpu: false, images: vec![] }
        }
        fn start(&self, spec: &JobSpec, _from: &str) -> Result<String, String> {
            self.1.lock().unwrap().push(spec.image.clone());
            Ok("pod".into())
        }
        fn poll(&self, _: &str) -> RunState {
            self.0.lock().unwrap().clone().unwrap_or(RunState::Running)
        }
        fn log(&self, _: &str) -> String {
            "96 passed\n".into()
        }
        fn stop(&self, _: &str) {}
    }
    let (a, b) = paired_old("jobr");
    let runner = Arc::new(R(Mutex::new(None), Mutex::new(vec![])));
    a.api.hub.set_work_job_runner(runner.clone(), Quota::default());
    call(&a, WORK_ROLE, json!({"action": "host_on", "master": "bravo", "slots": 2})).unwrap();
    a.api.hub.work_host_tick().unwrap();
    let args = json!({"to": "alpha", "title": "Quick tests", "job": {"kind": "test", "image": "rust:1.99", "command": ["cargo", "test"], "cpu": 2, "memory_mb": 2048, "timeout_s": 600}});
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, ASSIGN, args.clone()).unwrap_err().contains("refused"));
    b.fake.fleet_fake().refuse(false);
    let said = call(&b, ASSIGN, args).unwrap();
    assert!(said.contains("work master"), "{said}");
    let id = id_in(&said);
    b.api.hub.settle();
    a.api.hub.settle();
    assert!(call(&a, WORK_CARD, json!({})).unwrap().contains("rust:1.99"), "the card waits on the worker, trusted or not, and says what runs");
    assert!(runner.1.lock().unwrap().is_empty());
    call(&a, WORK_CARD, json!({"id": id, "approve": true})).unwrap();
    assert_eq!(runner.1.lock().unwrap().clone(), vec!["rust:1.99".to_string()]);
    *runner.0.lock().unwrap() = Some(RunState::Exited(0));
    a.api.hub.work_host_tick().unwrap();
    let st = call(&b, WORK_STATUS, json!({"id": id})).unwrap();
    assert!(st.contains("Succeeded") && st.contains("exit 0"), "{st}");
    // F-FLEET-39: the master shows the end of the log the host sent after its result
    assert!(st.contains("Log (end):") && st.contains("96 passed"), "{st}");
}

#[test]
fn a_job_by_fleet_assign_to_a_member_that_never_said_hello_goes_the_old_job_way() {
    let (_a, b) = paired_old("jobo");
    let e = call(&b, ASSIGN, json!({"to": "alpha", "title": "Quick tests", "job": {"kind": "test", "image": "rust:1.99", "command": ["cargo", "test"]}})).unwrap_err();
    assert!(e.contains("cannot send jobs yet"), "the old job message was tried: {e}");
    assert!(call(&b, WORK_STATUS, json!({})).unwrap().contains("nothing yet"));
}

// ---------------------------------------------------------------------------------------------- slice 5 (F-FLEET-28)

#[test]
fn the_command_list_of_a_host_is_changed_only_by_its_person_through_a_tool_that_asks() {
    let (a, _b) = paired("pol");
    assert!(call(&a, WORK_POLICY, json!({"action": "list"})).unwrap().contains("No command"), "empty by default");
    a.fake.fleet_fake().refuse(true);
    assert!(call(&a, WORK_POLICY, json!({"action": "allow", "name": "run_tests"})).unwrap_err().contains("refused"));
    a.fake.fleet_fake().refuse(false);
    assert!(call(&a, WORK_POLICY, json!({"action": "list"})).unwrap().contains("No command"), "nothing changed");
    call(&a, WORK_POLICY, json!({"action": "allow", "name": "run_tests"})).unwrap();
    assert!(call(&a, WORK_POLICY, json!({"action": "list"})).unwrap().contains("run_tests"));
    assert!(call(&a, WORK_POLICY, json!({"action": "allow", "name": "shell"})).unwrap_err().contains("shell"));
    call(&a, WORK_POLICY, json!({"action": "deny", "name": "run_tests"})).unwrap();
    assert!(call(&a, WORK_POLICY, json!({"action": "list"})).unwrap().contains("No command"));
    // shell lines from the fleet: a separate switch, asks too
    a.fake.fleet_fake().refuse(true);
    assert!(call(&a, WORK_POLICY, json!({"action": "shell_on"})).unwrap_err().contains("refused"));
    a.fake.fleet_fake().refuse(false);
    call(&a, WORK_POLICY, json!({"action": "shell_on"})).unwrap();
    assert!(call(&a, WORK_POLICY, json!({"action": "list"})).unwrap().contains("Shell lines from the fleet: on"));
    assert!(a.lines.lock().unwrap().iter().any(|l| l.contains("work.policy")));
}

#[test]
fn a_command_item_by_chat_is_refused_by_a_host_that_does_not_list_it_and_asks_a_card_when_it_does() {
    let (a, b) = paired("cmd");
    let said = call(&b, WORK_ASSIGN, json!({"title": "Quick tests", "goal": "run the quick tests", "to": "alpha", "command": {"name": "run_tests", "profile": "quick"}})).unwrap();
    let id = id_in(&said);
    b.api.hub.settle();
    a.api.hub.settle();
    assert!(call(&a, WORK_CARD, json!({})).unwrap().contains("No card"), "not on the list: no card, nothing runs");
    assert!(a.lines.lock().unwrap().iter().any(|l| l.contains("work.command.refused") && l.contains("run_tests")));
    assert!(!call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("Running"));
    // a command that names no known command is refused where it is made
    let e = call(&b, WORK_ASSIGN, json!({"title": "x", "goal": "y", "to": "alpha", "command": {"name": "rm_all"}})).unwrap_err();
    assert!(e.contains("rm_all") || e.contains("command"), "{e}");
    // a shell line made without the shell switch on the host is declined too
    call(&b, WORK_ASSIGN, json!({"title": "line", "goal": "one line", "to": "alpha", "command": {"name": "shell", "line": "ls"}})).unwrap();
    b.api.hub.settle();
    a.api.hub.settle();
    assert!(a.lines.lock().unwrap().iter().any(|l| l.contains("work.command.refused") && l.contains("shell")));
    assert!(!a.lines.lock().unwrap().iter().any(|l| l.contains("ls")), "the line is never logged");
}

#[test]
fn work_suggest_asks_records_on_the_master_and_lists_without_asking() {
    let (a, b) = paired("sug");
    let id = id_in(&call(&b, WORK_ASSIGN, json!({"title": "t", "goal": "g", "to": "alpha"})).unwrap());
    b.api.hub.settle();
    a.api.hub.settle();
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, WORK_SUGGEST, json!({"id": id, "text": "start with the vault page"})).unwrap_err().contains("refused"));
    b.fake.fleet_fake().refuse(false);
    assert!(call(&b, WORK_SUGGEST, json!({"id": id})).unwrap().contains("No advice"), "nothing recorded");
    call(&b, WORK_SUGGEST, json!({"id": id, "text": "start with the vault page"})).unwrap();
    assert!(call(&b, WORK_SUGGEST, json!({"id": id})).unwrap().contains("start with the vault page"));
    assert!(call(&b, WORK_STATUS, json!({"id": id})).unwrap().contains("1 advice"), "the status shows it");
    // the host person's side: the same tool sends advice back to the master (it asks there too)
    a.fake.fleet_fake().refuse(true);
    assert!(call(&a, WORK_SUGGEST, json!({"id": id, "text": "the vault page is big"})).unwrap_err().contains("refused"));
    a.fake.fleet_fake().refuse(false);
    call(&a, WORK_SUGGEST, json!({"id": id, "text": "the vault page is big"})).unwrap();
    b.api.hub.settle();
    assert!(call(&b, WORK_SUGGEST, json!({"id": id})).unwrap().contains("the vault page is big"));
}

#[test]
fn the_inbox_executor_runs_a_command_through_its_runner_and_reports_bounded_output() {
    use iyakki_work_model::{Command, Fence, WorkId, WorkKind, WorkSpec};
    struct R(Result<String, String>);
    impl crate::fleet_work_exec::CommandRunner for R {
        fn run(&self, _c: &Command) -> Result<String, String> {
            self.0.clone()
        }
    }
    let (a, _b) = paired("exec");
    let big: String = (1..=900).map(|i| format!("out {i}\n")).collect::<String>() + "TOKEN=abcdefghijklmnopqrstuvwxyz\nlast\n";
    let exec = crate::fleet_work_exec::InboxExecutor::new(&a.api.hub, "f", "m").with_runner(Arc::new(R(Ok(big))));
    let mut spec = WorkSpec::simple("c1");
    spec.kind = WorkKind::Command;
    spec.command = Some(Command::RunTests { profile: "quick".into() });
    crate::fleet_hub::WorkExecutor::run(&exec, &WorkId::new("c1"), &spec, Fence { term: 1, n: 1 }, false).unwrap();
    let events = iyakki_testkit::wait::wait_for_state(iyakki_testkit::wait::BUDGET, || {
        let e = crate::fleet_hub::WorkExecutor::poll(&exec);
        if e.is_empty() { Err("no event yet".to_string()) } else { Ok(e) }
    });
    let crate::fleet_hub::ExecEvent::Done { result, .. } = &events[0] else { panic!("{events:?}") };
    assert!(result.summary.len() <= 400 && result.summary.contains("last") && !result.summary.contains("abcdefghijklmnop"), "{}", result.summary);
    // a runner that cannot do it: a failure in words that is not retried
    let exec = crate::fleet_work_exec::InboxExecutor::new(&a.api.hub, "f", "m").with_runner(Arc::new(R(Err("no tests are set up here".into()))));
    crate::fleet_hub::WorkExecutor::run(&exec, &WorkId::new("c1"), &spec, Fence { term: 1, n: 1 }, false).unwrap();
    let events = iyakki_testkit::wait::wait_for_state(iyakki_testkit::wait::BUDGET, || {
        let e = crate::fleet_hub::WorkExecutor::poll(&exec);
        if e.is_empty() { Err("no event yet".to_string()) } else { Ok(e) }
    });
    assert!(matches!(&events[0], crate::fleet_hub::ExecEvent::Failed { words, retryable: false, .. } if words.contains("no tests")), "{events:?}");
}

// ---------------------------------------------------------------------------------------------- slices 4 and 6: plans, limits, kill, drain

const NEW_TOOLS: [&str; 7] = [WORK_PLAN_PROPOSE, WORK_PLAN_SHOW, WORK_PLAN_ACCEPT, WORK_PLAN_REJECT, WORK_KILL, WORK_LIMITS, WORK_DRAIN];

fn steps() -> Value {
    json!([{"title": "build", "goal": "build it"}, {"title": "test", "goal": "test it", "depends_on": [1]}, {"title": "tidy", "goal": "tidy up", "on_failure_of": [2]}])
}

#[test]
fn the_new_tools_exist_and_only_what_starts_or_widens_work_asks() {
    let s = side("risk2");
    let defs = s.tools.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk).unwrap_or_else(|| panic!("{n} is not a tool"));
    for n in NEW_TOOLS {
        assert!(is_work_tool(n), "{n}");
    }
    for n in [WORK_PLAN_PROPOSE, WORK_PLAN_SHOW, WORK_PLAN_REJECT, WORK_KILL, WORK_DRAIN] {
        assert_eq!(risk(n), Risk::Safe, "{n}: only stops or draws, so it never asks up front");
    }
    for n in [WORK_PLAN_ACCEPT, WORK_LIMITS] {
        assert_eq!(risk(n), Risk::Ask, "{n}");
    }
    // Auto mode may not approve accepting a plan or changing limits; the kill switch is not on the hard-ask list at all
    use iyakki_shared::toolpolicy::hard_ask;
    assert!(hard_ask(WORK_PLAN_ACCEPT, &json!({"id": "p"})).is_some());
    assert!(hard_ask(WORK_LIMITS, &json!({"action": "set"})).is_some());
    assert!(hard_ask(WORK_LIMITS, &json!({"action": "show"})).is_none());
    assert!(hard_ask(WORK_KILL, &json!({"on": true})).is_none(), "the kill switch is never refused to a person");
    assert!(hard_ask(WORK_KILL, &json!({"on": false})).is_some(), "switching it off starts work again, so it asks");
    assert!(hard_ask(WORK_DRAIN, &json!({"on": true})).is_none());
}

#[test]
fn a_plan_is_drawn_without_asking_runs_nothing_and_is_accepted_only_through_the_core() {
    let (a, b) = paired("plantool");
    let base = b.fake.fleet_fake().calls().len();
    let said = call(&b, WORK_PLAN_PROPOSE, json!({"id": "p", "title": "ship it", "steps": steps()})).unwrap();
    assert!(said.contains("waits for a person"), "{said}");
    assert_eq!(b.fake.fleet_fake().calls().len(), base, "drawing a plan asks nobody");
    assert!(call(&b, WORK_STATUS, json!({})).unwrap().contains("nothing yet"));
    assert!(call(&b, WORK_PLAN_SHOW, json!({"id": "p"})).unwrap().contains("p-2"));
    // a refusal at the core makes no item
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, WORK_PLAN_ACCEPT, json!({"id": "p"})).unwrap_err().contains("refused"));
    b.fake.fleet_fake().refuse(false);
    assert!(b.api.hub.work_status("p-1").is_err());
    let ok = call(&b, WORK_PLAN_ACCEPT, json!({"id": "p"})).unwrap();
    assert!(ok.contains("3 item"), "{ok}");
    let st = call(&b, WORK_STATUS, json!({})).unwrap();
    assert!(st.contains("Plans") && st.contains("p"), "the master's status shows the plan: {st}");
    // a cycle is refused in a sentence; rejecting needs no ask
    let bad = json!([{"title": "a", "depends_on": [2]}, {"title": "b", "depends_on": [1]}]);
    assert!(call(&b, WORK_PLAN_PROPOSE, json!({"id": "c", "title": "loop", "steps": bad})).unwrap_err().contains("cycle"));
    call(&b, WORK_PLAN_PROPOSE, json!({"id": "q", "title": "no", "steps": [{"title": "x"}]})).unwrap();
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, WORK_PLAN_REJECT, json!({"id": "q"})).unwrap().contains("rejected"));
    let _ = a;
}

#[test]
fn the_kill_switch_is_never_refused_to_a_person_and_switching_it_off_asks() {
    let (a, b) = paired("killtool");
    let said = call(&b, WORK_ASSIGN, json!({"title": "Run the quick tests", "goal": "run them", "to": "alpha"})).unwrap();
    let id = id_in(&said);
    b.api.hub.settle();
    a.api.hub.settle();
    // even when the core refuses everything, the switch goes on
    b.fake.fleet_fake().refuse(true);
    let on = call(&b, WORK_KILL, json!({"on": true})).unwrap();
    assert!(on.contains("Kill switch ON"), "{on}");
    assert!(b.lines.lock().unwrap().iter().any(|l| l.contains("work.kill on=true")), "audited");
    assert!(b.api.hub.work_limits_text().unwrap().contains("kill switch is ON"));
    // off asks, and a refusal leaves it on
    let e = call(&b, WORK_KILL, json!({"on": false})).unwrap_err();
    assert!(e.contains("refused"), "{e}");
    b.fake.fleet_fake().refuse(false);
    assert!(call(&b, WORK_LIMITS, json!({"action": "show"})).unwrap().contains("kill switch is ON"));
    assert!(call(&b, WORK_STATUS, json!({})).unwrap().contains("kill switch is ON"), "the status says it too");
    assert!(call(&b, WORK_KILL, json!({"on": false})).unwrap().contains("off"));
    let _ = id;
}

#[test]
fn limits_are_read_free_set_through_the_core_and_always_shown_in_words() {
    let (_a, b) = paired("limtool");
    let asked = |b: &Side| b.fake.fleet_fake().calls().iter().filter(|c| !c.starts_with("read(") && !c.starts_with("record(")).count();
    let base = asked(&b);
    let shown = call(&b, WORK_LIMITS, json!({"action": "show"})).unwrap();
    assert!(shown.contains("no cap") && shown.contains("Quiet hours are off") && shown.contains("kill switch is off"), "{shown}");
    assert_eq!(asked(&b), base, "reading limits asks nobody");
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, WORK_LIMITS, json!({"action": "set", "fleet_cap_cents": 300})).unwrap_err().contains("refused"));
    b.fake.fleet_fake().refuse(false);
    let set = call(&b, WORK_LIMITS, json!({"action": "set", "fleet_cap_cents": 300, "quiet": "pause"})).unwrap();
    assert!(set.contains("300 cents") && set.contains("Quiet hours are ON") && set.contains("paused"), "{set}");
    assert!(b.lines.lock().unwrap().iter().any(|l| l.contains("work.limits fleet_cap=300")));
    let off = call(&b, WORK_LIMITS, json!({"action": "set", "quiet": "off", "fleet_cap_cents": 0})).unwrap();
    assert!(off.contains("no cap") && off.contains("Quiet hours are off"), "{off}");
    assert!(call(&b, WORK_LIMITS, json!({"action": "nonsense"})).unwrap_err().contains("action is one of"));
}

#[test]
fn the_quiet_hours_schedule_is_set_through_the_core_checked_before_asking_shown_in_words_and_removed() {
    let (_a, b) = paired("schedtool");
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, WORK_LIMITS, json!({"action": "set", "schedule": "22:00-06:30"})).unwrap_err().contains("refused"), "a change asks, and a refusal changes nothing");
    b.fake.fleet_fake().refuse(false);
    assert!(b.api.hub.work_schedule_words().unwrap().contains("No schedule for the master"));
    let bad = call(&b, WORK_LIMITS, json!({"action": "set", "schedule": "mon-nope 22:00-06:30"})).unwrap_err();
    assert!(bad.contains("range of days"), "a window that cannot be read is said before anybody is asked: {bad}");
    assert!(call(&b, WORK_LIMITS, json!({"action": "set", "schedule": "22:00-06:30", "schedule_rule": "sometimes"})).unwrap_err().contains("finish or pause"));
    let set = call(&b, WORK_LIMITS, json!({"action": "set", "schedule": "mon-fri 22:00-06:30", "schedule_rule": "pause", "host_schedule": "01:00-05:00"})).unwrap();
    assert!(set.contains("mon-fri 22:00-06:30") && set.contains("paused") && set.contains("drains by itself during 01:00-05:00"), "{set}");
    assert!(b.lines.lock().unwrap().iter().any(|l| l.contains("work.schedule master=mon-fri 22:00-06:30 rule=pause")), "audited");
    assert!(call(&b, WORK_LIMITS, json!({"action": "show"})).unwrap().contains("mon-fri 22:00-06:30"), "shown free, with the limits");
    let off = call(&b, WORK_LIMITS, json!({"action": "set", "schedule": "off", "host_schedule": "off"})).unwrap();
    assert!(off.contains("No schedule for the master") && off.contains("no quiet hours of its own"), "{off}");
}

#[test]
fn the_settings_page_sets_both_quiet_windows_through_one_call_that_asks_and_blanks_change_nothing() {
    let (_a, b) = paired("schedpage");
    b.fake.fleet_fake().refuse(true);
    assert!(b.api.set_quiet_hours("mon-fri 22:00-06:30", "pause", "").unwrap_err().contains("refused"), "a change asks");
    b.fake.fleet_fake().refuse(false);
    assert!(b.api.hub.work_schedule_words().unwrap().contains("No schedule for the master"));
    assert!(b.api.set_quiet_hours("mon-nope 22:00-06:30", "pause", "").unwrap_err().contains("range of days"), "a window that cannot be read is said before anybody is asked");
    assert!(b.api.set_quiet_hours("22:00-06:30", "sometimes", "").unwrap_err().contains("finish or pause"));
    let set = b.api.set_quiet_hours("mon-fri 22:00-06:30", "pause", "01:00-05:00").unwrap();
    assert!(set.contains("mon-fri 22:00-06:30") && set.contains("paused") && set.contains("01:00-05:00"), "{set}");
    // a blank leaves that window as it is, `off` removes it
    let keep = b.api.set_quiet_hours("", "", "off").unwrap();
    assert!(keep.contains("mon-fri 22:00-06:30") && keep.contains("no quiet hours of its own"), "{keep}");
    assert!(b.api.set_quiet_hours("", "", "").unwrap_err().contains("Give a window"));
    // the page reads the words from the status
    assert!(b.api.view().unwrap().quiet.contains("mon-fri 22:00-06:30"));
}

#[test]
fn drain_on_is_free_state_is_read_and_drain_off_asks() {
    let (a, _b) = paired("draintool");
    a.fake.fleet_fake().refuse(true);
    let on = call(&a, WORK_DRAIN, json!({"on": true})).unwrap();
    assert!(on.contains("draining"), "{on}");
    assert!(a.lines.lock().unwrap().iter().any(|l| l.contains("work.drain on=true")));
    assert!(call(&a, WORK_DRAIN, json!({})).unwrap().contains("an update may start"));
    assert!(call(&a, WORK_DRAIN, json!({"on": false})).unwrap_err().contains("refused"));
    a.fake.fleet_fake().refuse(false);
    assert!(call(&a, WORK_DRAIN, json!({"on": false})).unwrap().contains("takes work"));
}

// ---------------------------------------------------------------------------------------------- F-FLEET-44: the namespace for fleet jobs, asked first

mod namespace {
    use super::*;
    use crate::fleet_job_kube::{KubeAccess, KubeJobRunner};
    use crate::fleet_namespace::tests::{cluster, Cluster};
    use crate::fleettools::{ClusterSeam, WORK_NAMESPACE};

    struct Access(Arc<Cluster>);
    impl KubeAccess for Access {
        fn with(&self, f: &mut dyn FnMut(&dyn crate::devmode::kubedev::KubeRunner)) {
            f(&*self.0)
        }
    }

    fn with_cluster(s: &Side, c: &Arc<Cluster>, present: bool) -> Side {
        let c2 = c.clone();
        let api = s.api.clone().with_cluster(Arc::new(move || {
            let c3 = c2.clone();
            present.then(|| ClusterSeam {
                access: Arc::new(Access(c3.clone())),
                computer: "lenovo".into(),
                install_runner: Arc::new(move |hub| {
                    if hub.job_runner_installed() {
                        return false;
                    }
                    let caps = Arc::new(|| crate::fleet_job::Caps { cpu_free_m: 1000, mem_free_mb: 1000, gpu: false, images: vec![] });
                    hub.set_work_job_runner(Arc::new(KubeJobRunner::new(Arc::new(Access(c3.clone())), "dev-lenovo", caps)), crate::fleet_job::Quota::default());
                    true
                }),
            })
        }));
        let tools = FleetTools::new(Arc::new(NoInner), api.clone());
        Side { api, fake: s.fake.clone(), tools, lines: s.lines.clone() }
    }

    #[test]
    fn the_tool_exists_status_is_free_and_making_the_namespace_always_asks_and_auto_never_approves() {
        let s = side("nsrisk");
        let d = s.tools.defs();
        assert!(is_work_tool(WORK_NAMESPACE));
        assert!(d.iter().any(|x| x.spec.name == WORK_NAMESPACE && x.risk == Risk::Safe), "the tool itself is listed; the change asks inside");
        use iyakki_shared::toolpolicy::hard_ask;
        assert!(hard_ask(WORK_NAMESPACE, &json!({"action": "make"})).is_some());
        assert!(hard_ask(WORK_NAMESPACE, &json!({"action": "status"})).is_none());
    }

    #[test]
    fn status_says_where_the_namespace_stands_and_changes_nothing_and_make_asks_then_makes_it_and_installs_the_runner() {
        let c = Arc::new(cluster());
        let s = with_cluster(&side("nsmake"), &c, true);
        let said = call(&s, WORK_NAMESPACE, json!({"action": "status"})).unwrap();
        assert!(said.contains("dev-lenovo") && said.contains("not there") && said.contains("make"), "{said}");
        assert!(c.applied.lock().unwrap().is_empty());
        // the person says no: nothing is made
        s.fake.fleet_fake().refuse(true);
        assert!(call(&s, WORK_NAMESPACE, json!({"action": "make"})).unwrap_err().contains("refused"));
        assert!(c.applied.lock().unwrap().is_empty(), "no yes, no namespace");
        assert!(!s.api.hub.job_runner_installed());
        s.fake.fleet_fake().refuse(false);
        let made = call(&s, WORK_NAMESPACE, json!({"action": "make"})).unwrap();
        assert!(made.contains("Made dev-lenovo"), "{made}");
        assert_eq!(c.applied.lock().unwrap().len(), 1);
        assert!(s.api.hub.job_runner_installed(), "the job runner is installed when the namespace is there");
        assert!(s.lines.lock().unwrap().iter().any(|l| l.contains("work.namespace")), "{:?}", s.lines.lock().unwrap());
        assert!(call(&s, WORK_NAMESPACE, json!({"action": "status"})).unwrap().contains("ready"));
    }

    #[test]
    fn a_cluster_that_appears_after_boot_gets_the_runner_when_the_host_role_starts_and_no_cluster_changes_nothing() {
        let c = Arc::new(cluster());
        let none = with_cluster(&side("nsnone"), &c, false);
        assert!(!none.api.cluster_appeared());
        assert!(call(&none, WORK_NAMESPACE, json!({"action": "status"})).unwrap().contains("no dev cluster"));
        let s = with_cluster(&side("nslate"), &c, true);
        assert!(!s.api.hub.job_runner_installed(), "booted without a runner");
        assert!(s.api.cluster_appeared(), "the cluster is there now: the runner is installed");
        assert!(!s.api.cluster_appeared(), "once");
        assert!(s.api.hub.job_runner_installed());
    }
}


// ---------------------------------------------------------------------------------------------- F-FLEET-18 and 40: the work on the Settings page

#[test]
fn an_item_in_words_names_its_state_its_host_its_progress_and_the_layers_that_built_it() {
    use iyakki_work_model::{ItemState, WorkId, WorkStatus};
    let mut s = WorkStatus { id: WorkId::new("w-1"), state: ItemState::Succeeded, reason: Default::default(), host: None, fence: None, attempts: 1, lost: 0, pct: 100, last_text: "done".into(), cost_cents: 0, tokens: 0, seq: 1, result: None, built_under: vec![], card: None, paused: false };
    assert_eq!(crate::fleet_hub::item_words(&s, "alpha"), "succeeded on alpha, 100%. done");
    s.built_under = vec!["core=0.1.0-alpha.15".into(), "apps=0.1.0-alpha.14".into()];
    let w = crate::fleet_hub::item_words(&s, "alpha");
    assert!(w.contains("built under core=0.1.0-alpha.15, apps=0.1.0-alpha.14"), "{w}");
    s.state = ItemState::NeedsApproval;
    assert!(crate::fleet_hub::item_words(&s, "alpha").starts_with("waits for the person on alpha"));
}

#[test]
fn the_page_view_lists_the_work_the_members_and_what_they_can_take_and_the_job_card_that_waits_here() {
    use crate::fleet_job::{Caps as JobCaps, JobRunner, JobSpec, Quota, RunState};
    struct R;
    impl JobRunner for R {
        fn caps(&self) -> JobCaps {
            JobCaps { cpu_free_m: 4000, mem_free_mb: 8000, gpu: false, images: vec![] }
        }
        fn start(&self, _: &JobSpec, _: &str) -> Result<String, String> {
            Ok("pod".into())
        }
        fn poll(&self, _: &str) -> RunState {
            RunState::Running
        }
        fn log(&self, _: &str) -> String {
            String::new()
        }
        fn stop(&self, _: &str) {}
    }
    let (a, b) = paired_old("pageview");
    a.api.hub.set_work_job_runner(Arc::new(R), Quota::default());
    call(&a, WORK_ROLE, json!({"action": "host_on", "master": "bravo", "slots": 2})).unwrap();
    a.api.hub.work_host_tick().unwrap();
    assert!(b.api.view().unwrap().work.items.is_empty() && a.api.view().unwrap().work.cards.is_empty(), "nothing yet");
    let said = call(&b, ASSIGN, json!({"to": "alpha", "title": "Quick tests", "job": {"kind": "test", "image": "rust:1.99", "command": ["cargo", "test"], "cpu": 2, "memory_mb": 2048, "timeout_s": 600}})).unwrap();
    let id = id_in(&said);
    b.api.hub.settle();
    a.api.hub.settle();
    // the master's page: the item with its state in words, and the hosts with what they said they can take
    let m = b.api.view().unwrap().work;
    let item = m.items.iter().find(|i| i.id == id).expect("the item is listed");
    assert!(item.title == "Quick tests" && item.kind == "job" && item.words.contains("alpha"), "{item:?}");
    let host = m.hosts.iter().find(|h| h.name == "alpha").expect("the host is listed");
    assert!(host.words.contains("slots") || host.words.contains("job-runner"), "{host:?}");
    // the worker's page: the card that waits for its person, with what will run
    let w = a.api.view().unwrap().work;
    let card = w.cards.iter().find(|c| c.id == id).expect("the card waits here");
    assert!(card.summary.contains("rust:1.99"), "{card:?}");
    // the page answers it through the same call as the chat tool
    let out = a.api.work_card(&json!({"id": id, "approve": false})).unwrap();
    assert!(out.contains("refused"), "{out}");
    assert!(a.api.view().unwrap().work.cards.is_empty(), "answered, so it no longer waits");
}

// F-FLEET-47: the setting of source delivery by chat, and the job that carries its source
#[test]
fn the_source_setting_is_read_free_and_set_or_cleared_only_after_the_person_says_yes_and_a_bad_value_is_refused_in_words() {
    use iyakki_shared::toolpolicy::hard_ask;
    let s = side("srcset");
    assert!(is_work_tool(WORK_SOURCE));
    assert!(s.tools.defs().iter().any(|x| x.spec.name == WORK_SOURCE && x.risk == Risk::Safe), "the tool is listed; the change asks inside");
    assert!(hard_ask(WORK_SOURCE, &json!({"action": "set"})).is_some() && hard_ask(WORK_SOURCE, &json!({"action": "clear"})).is_some());
    assert!(hard_ask(WORK_SOURCE, &json!({"action": "status"})).is_none());
    assert!(call(&s, WORK_SOURCE, json!({"action": "status"})).unwrap().contains("Not set"), "nothing is chosen for the person");
    assert!(call(&s, WORK_SOURCE, json!({"action": "set", "image": "alpine/git:2.45"})).unwrap_err().contains("needs an image and an address"));
    s.fake.fleet_fake().refuse(true);
    assert!(call(&s, WORK_SOURCE, json!({"action": "set", "image": "alpine/git:2.45", "address": "10.0.0.5"})).unwrap_err().contains("refused"));
    assert!(s.api.hub.work_source_net().is_err(), "no yes, no setting");
    s.fake.fleet_fake().refuse(false);
    assert!(call(&s, WORK_SOURCE, json!({"action": "set", "image": "-x", "address": "10.0.0.5"})).unwrap_err().contains("image"));
    call(&s, WORK_SOURCE, json!({"action": "set", "image": "alpine/git:2.45", "address": "10.0.0.5"})).unwrap();
    let said = call(&s, WORK_SOURCE, json!({"action": "status"})).unwrap();
    assert!(said.contains("alpine/git:2.45") && said.contains("10.0.0.5"), "{said}");
    call(&s, WORK_SOURCE, json!({"action": "clear"})).unwrap();
    assert!(call(&s, WORK_SOURCE, json!({"action": "status"})).unwrap().contains("Not set"));
    assert!(call(&s, WORK_SOURCE, json!({"action": "nonsense"})).is_err());
}

#[test]
fn a_job_that_asks_to_send_its_source_needs_an_open_project_and_a_commit_the_project_has_and_is_refused_in_words_otherwise() {
    let (_a, b) = paired("srcsend");
    let job = |commit: &str| json!({"title": "t", "job": {"kind": "test", "image": "rust:1.99", "command": ["cargo", "test"], "source": commit, "send_source": true}});
    // no project is open on the master
    let e = call(&b, ASSIGN, job(&"a".repeat(40))).unwrap_err();
    assert!(e.contains("open in the IDE"), "{e}");
}


/// F-DEV-21 (the chat half of pause and resume): both ask the core first, a refusal changes nothing, a yes holds the item back and lets it go again.
#[test]
fn pause_and_resume_ask_then_hold_an_item_back_and_let_it_go_and_an_unknown_item_is_said() {
    let (a, b) = paired("psr");
    let id = id_in(&call(&b, WORK_ASSIGN, json!({"title": "t", "goal": "g"})).unwrap());
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, WORK_PAUSE, json!({"id": id})).unwrap_err().contains("refused"));
    b.fake.fleet_fake().refuse(false);
    assert!(!b.api.hub.work_status(&id).unwrap().paused, "a refusal held nothing");
    call(&b, WORK_PAUSE, json!({"id": id})).unwrap();
    assert!(b.api.hub.work_status(&id).unwrap().paused);
    assert!(b.fake.fleet_fake().calls().join(" ").contains("hold back the fleet work"), "the card names what it does");
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, WORK_RESUME, json!({"id": id})).unwrap_err().contains("refused"));
    assert!(b.api.hub.work_status(&id).unwrap().paused, "still held");
    b.fake.fleet_fake().refuse(false);
    call(&b, WORK_RESUME, json!({"id": id})).unwrap();
    assert!(!b.api.hub.work_status(&id).unwrap().paused);
    let e = call(&b, WORK_PAUSE, json!({"id": "w-nope"})).unwrap_err();
    assert!(!e.is_empty() && !e.contains("refused"), "{e}");
    assert!(b.lines.lock().unwrap().iter().any(|l| l.contains("work.pause")), "{:?}", b.lines.lock().unwrap());
    let _ = a;
}
