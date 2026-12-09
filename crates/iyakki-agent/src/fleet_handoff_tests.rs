//! F-IDE-140 (decision D-IDE-140), written first: an AI IDE run is handed to another computer of the fleet. What moves is the goal and the working copy's
//! changes as a patch against the same commit; the conversation does not move; the person at the other computer answers a card each time. The other
//! computer is a second hub over the real loopback channel (an old-build member, so it gets the plain assign message and asks its person); the run is a real
//! task over a scripted runner in a real temporary git repository.
// the boundary scan reads a file's code up to its first #[cfg(test)]: this whole file is test code (it runs real `git` in temp folders)
#[cfg(test)]
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::agent::{RunEvent, RunHandle, Risk, Tools, Verdict};
use crate::fleet::{FixedSource, Heartbeat};
use crate::fleet_hub::Hub;
use crate::fleettools::*;
use crate::tasks::*;
use iyakki_core_api::Os as _;

struct NoInner;
impl Tools for NoInner {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        vec![]
    }
    fn call(&self, n: &str, _: &serde_json::Value) -> Result<String, String> {
        Err(format!("inner: {n}"))
    }
    fn describe(&self, _: &str, _: &serde_json::Value) -> String {
        String::new()
    }
}

struct Side {
    api: FleetApi,
    tools: FleetTools,
    asked: Arc<Mutex<Vec<String>>>,
}

fn hb() -> Heartbeat {
    Heartbeat { disk_free_mb: 1, disk_total_mb: 2, cpu_load_pct: 3, cpus: 4, mem_used_pct: 5, mem_total_mb: 6, tasks_running: 0, models: vec![], battery_pct: None }
}

fn side(tag: &str) -> Side {
    let dir = crate::testdir::outside_project("fleethand", tag);
    let hub = Arc::new(Hub::load(&dir).unwrap());
    hub.set_bind("127.0.0.1:0");
    hub.set_work_timers(false);
    let fake = Arc::new(iyakki_core_fake::FakeOs::new());
    let asked = Arc::new(Mutex::new(vec![]));
    let a2 = asked.clone();
    let api = FleetApi::new(hub, fake.fleet(), Arc::new(FixedSource(hb())), Arc::new(move |w, d| a2.lock().unwrap().push(format!("{w} {d}")))).with_dir(&dir);
    let tools = FleetTools::new(Arc::new(NoInner), api.clone());
    Side { api, tools, asked }
}

fn call(s: &Side, name: &str, a: serde_json::Value) -> Result<String, String> {
    s.tools.call(name, &a)
}

/// `a` (alpha) is a member on an old build, `b` (bravo) is the computer the run is on.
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
    (a, b)
}

fn g(dir: &Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git").current_dir(dir).args(["-c", "user.name=T", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn repo(tag: &str) -> PathBuf {
    let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-handoff-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    g(&d, &["init", "-q", "-b", "main"]);
    std::fs::write(d.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(d.join("FEATURES.md"), "# board\n").unwrap();
    std::fs::write(d.join(".gitignore"), "target\n.iyakki/\n").unwrap();
    g(&d, &["add", "-A"]);
    g(&d, &["commit", "-q", "-m", "init"]);
    d
}

type Script = Arc<dyn Fn(RunSpec, Sender<RunEvent>, Arc<AtomicBool>, Receiver<(String, Verdict)>) + Send + Sync>;

fn runner(script: Script) -> Runner {
    Arc::new(move |spec: RunSpec| {
        let (etx, erx) = channel();
        let (dtx, drx) = channel();
        let h = RunHandle::from_parts(erx, dtx);
        let cancel = h.cancel_flag();
        let s = script.clone();
        std::thread::spawn(move || s(spec, etx, cancel, drx));
        h
    })
}

/// A run that writes `file` with `body` into its tree and says a line (the conversation).
fn writer(file: &'static str, body: String) -> Script {
    Arc::new(move |spec, etx, _, _| {
        std::fs::write(spec.tree.join(file), &body).unwrap();
        let _ = etx.send(RunEvent::Note { text: "CONVERSATION-LINE-NOT-TO-MOVE".into() });
        let _ = etx.send(RunEvent::Final { text: "done".into() });
    })
}

/// bravo's workspace: a task that wrote `file` and finished; its work id.
fn bravo_with_task(b: &Side, tag: &str, file: &'static str, body: String) -> (Arc<Manager>, String, PathBuf) {
    let root = repo(tag);
    let m = Manager::open(&root, &root.join("FEATURES.md"));
    m.set_runner(runner(writer(file, body)));
    let m = Arc::new(m);
    b.api.attach(m.clone(), &root, "", &root.join(".fleetctx"));
    let id = m.spawn(NewTask { title: "Add the new file".into(), goal: "Add new.txt with a greeting".into(), ..Default::default() }).unwrap();
    let t0 = Instant::now();
    while matches!(m.get(&id).unwrap().status, Status::Queued | Status::Running | Status::NeedsYou) {
        assert!(t0.elapsed() < Duration::from_secs(60), "the task did not finish");
        std::thread::sleep(Duration::from_millis(15));
    }
    (m, format!("task-{id}"), root)
}

#[test]
fn a_run_is_handed_on_with_its_goal_and_its_patch_and_no_conversation_and_the_other_person_gets_a_card() {
    let (a, b) = paired("ok");
    let (m, work, root) = bravo_with_task(&b, "ok", "new.txt", "hello\tthere\n".into());
    // the tool asks the person here
    let defs = b.tools.defs();
    assert_eq!(defs.iter().find(|d| d.spec.name == HAND_ON).expect("the tool exists").risk, Risk::Ask);
    let said = call(&b, HAND_ON, json!({"work": work, "to": "alpha"})).unwrap();
    assert!(said.contains("alpha") && said.contains("waiting"), "{said}");
    assert!(said.contains("conversation") && said.contains(&work), "it says what did not move and that the item stays: {said}");
    assert!(b.asked.lock().unwrap().iter().any(|l| l.starts_with("fleet.assign")), "the send went through the core's fleet.assign: {:?}", b.asked.lock().unwrap());
    // the other computer has a card (waiting), with the goal and the patch, never the conversation
    let inbox = a.api.hub.status().inbox;
    assert_eq!(inbox.len(), 1, "{inbox:?}");
    assert_eq!(inbox[0].state, "waiting", "its person answers a card each time");
    let body = &inbox[0].body;
    assert!(body.title.starts_with("Handed on: Add the new file"), "{}", body.title);
    assert!(body.goal.contains("Add new.txt with a greeting"), "the goal moves: {}", body.goal);
    assert!(body.goal.contains("+++ b/new.txt") && body.goal.contains("+hello"), "the patch moves: {}", body.goal);
    assert!(body.goal.contains("⇥") && !body.goal.contains('\t'), "a tab is written as a mark, the channel takes no control characters");
    assert!(!body.goal.contains("CONVERSATION-LINE"), "the conversation does not move");
    assert_eq!(body.base_commit, g(&root, &["rev-parse", "HEAD"]).trim(), "the same repository and commit");
    // the run here keeps its work item and is not touched
    assert_eq!(m.get(work.trim_start_matches("task-")).unwrap().status, Status::Done);
    assert!(a.asked.lock().unwrap().iter().all(|l| !l.contains("accept") || l.starts_with("fleet.join")), "nothing was decided there by this call: {:?}", a.asked.lock().unwrap());
}

#[test]
fn a_run_that_cannot_be_handed_on_says_why_and_nothing_is_sent() {
    let (a, b) = paired("no");
    let (_m, work, _root) = bravo_with_task(&b, "no-big", "big.txt", "x".repeat(6000) + "\n");
    // too big for the message: the person is told to commit and say the branch
    let e = call(&b, HAND_ON, json!({"work": work, "to": "alpha"})).unwrap_err();
    assert!(e.contains("too big"), "{e}");
    // not a task: a job, a chat run, a made-up item, a missing member
    for w in ["job-1", "chat-r1", "task-nope", ""] {
        assert!(call(&b, HAND_ON, json!({"work": w, "to": "alpha"})).is_err(), "{w}");
    }
    assert!(call(&b, HAND_ON, json!({"work": work, "to": "nobody"})).is_err());
    assert!(call(&b, HAND_ON, json!({"work": work})).unwrap_err().contains("to"), "the computer must be named: a person's run is not sent to a computer chosen by size");
    assert!(a.api.hub.status().inbox.is_empty(), "nothing reached alpha");
    // a patch that holds something that looks like a credential is not sent
    let (b2, tag) = (side("nob"), "no-secret");
    let (_m2, w2, _r2) = bravo_with_task(&b2, tag, "key.txt", "token = sk-abcdefghijklmnopqrstuvwxyz0123456789\n".into());
    let e = call(&b2, HAND_ON, json!({"work": w2, "to": "alpha"})).unwrap_err();
    assert!(e.contains("credential") || e.contains("secret"), "{e}");
    // no workspace open on this computer
    let lone = side("lone");
    assert!(call(&lone, HAND_ON, json!({"work": "task-1", "to": "alpha"})).unwrap_err().contains("workspace"));
}
