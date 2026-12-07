//! The core's work ledger over the UI socket (F-IDE-92, F-IDE-93): the AI IDE's Background line and the chat tools read the signed-in person's own
//! work ledger and switch Keep through the object `CoreWork`. Real accounts (`ann`, `bob`) run behind the real UI socket over the REAL ledger (a
//! folder under a temporary data directory), so replay after a restart is the real file's.
//! WHAT/WHY/HOW TO REMOVE: this file tests `served_work.rs`; delete both together.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::work_ledger::{for_user, forget_user, SnapState, TaskSnap};
use iyakki_agent_api::{AccountsApi, AuditApi, WorkApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteWork, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// The audit sink of the core: every record as (user, event, detail).
#[derive(Default)]
struct Notes(Mutex<Vec<(String, String, String)>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
}
impl Notes {
    /// One line per record: "user event detail".
    fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect()
    }
}

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

struct Machine {
    notes: Arc<Notes>,
    sock: PathBuf,
    _on: UiServer,
    dir: PathBuf,
    data: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        forget_user(&self.data, "ann");
        forget_user(&self.data, "bob");
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-uw", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let data = d.join("svc");
    let svc = iyakki_agent::services::Services::open(&data, Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    // the default work facet is the real one over the core's own data folder
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, _on: on, dir: d, data: svc.dir().to_path_buf() }
}

fn person(m: &Machine, name: &str, pw: &str) -> Arc<RemoteWork> {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteWork::connect(&rpc).unwrap()
}

fn snap(id: &str, st: SnapState) -> TaskSnap {
    TaskSnap { id: id.into(), title: "PRIVATE TITLE".into(), workspace: "iyakki-src".into(), rows: vec![], branch: String::new(), state: st, text: "PRIVATE PROGRESS".into(), pct: 30, cost_cents: 42, tokens: 9, card: None, needs_secret: false }
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn each_person_reads_only_their_own_ledger_through_the_socket_and_the_screen_names_nobody() {
    let m = machine("own");
    for_user(&m.data, "ann").unwrap().observe(&snap("task-a1", SnapState::Running)).unwrap();
    for_user(&m.data, "bob").unwrap().observe(&snap("task-b1", SnapState::Queued)).unwrap();
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    assert_eq!(ann.digest("bob", "").unwrap().count("running"), 1, "the name the screen sends is ignored: the account of the connection is used");
    assert_eq!(bob.digest("ann", "").unwrap().count("queued"), 1);
    assert_eq!(ann.status("bob", "task-a1").unwrap().state, "running");
    assert!(ann.status("ann", "task-b1").is_err(), "ann cannot read bob's item");
    assert!(bob.status("bob", "task-a1").is_err());
    assert!(!ann.watch("x", 0, 50).unwrap().events.is_empty());
}

#[test]
fn nobody_signed_in_is_refused_in_words() {
    let m = machine("nobody");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let w = RemoteWork::connect(&rpc).unwrap();
    assert!(w.digest("ann", "").unwrap_err().contains("nobody is signed in"));
    assert!(w.set_keep("ann", "iyakki-src", true, true).unwrap_err().contains("nobody is signed in"));
}

#[test]
fn a_digest_over_the_socket_is_names_and_numbers_only() {
    let m = machine("names");
    for_user(&m.data, "ann").unwrap().observe(&snap("task-a1", SnapState::Running)).unwrap();
    let ann = person(&m, "ann", "annpass12345");
    let json = serde_json::to_string(&ann.digest("", "").unwrap()).unwrap();
    assert!(!json.contains("PRIVATE"), "{json}");
    assert!(json.contains("running"));
}

#[test]
fn keep_without_the_yes_is_only_the_question_and_writes_nothing() {
    let m = machine("ask");
    let ann = person(&m, "ann", "annpass12345");
    let q = ann.set_keep("ann", "iyakki-src", true, false).unwrap();
    assert!(!q.done && q.text.contains("iyakki-src"), "{q:?}");
    assert!(!ann.keep("ann", "iyakki-src").unwrap());
    assert!(m.notes.lines().iter().all(|l| !l.contains("work.keep")), "nothing changed, so nothing is audited as a change: {:?}", m.notes.lines());
}

#[test]
fn a_confirmed_keep_is_made_for_the_connections_account_audited_and_read_back_by_the_digest() {
    let m = machine("do");
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    let r = ann.set_keep("bob", "iyakki-src", true, true).unwrap();
    assert!(r.done, "{r:?}");
    assert!(ann.keep("x", "iyakki-src").unwrap());
    assert_eq!(ann.digest("", "").unwrap().kept, vec!["iyakki-src".to_string()]);
    assert!(!bob.keep("x", "iyakki-src").unwrap(), "the name the screen sent (bob) was ignored: ann's ledger changed, not bob's");
    assert!(m.notes.lines().iter().any(|l| l.contains("work.keep") && l.contains("ann via the UI program: on")), "{:?}", m.notes.lines());
    assert!(m.notes.lines().iter().all(|l| !l.contains("iyakki-src")), "the audit line names no session");
}

#[test]
fn the_durable_card_switch_asks_first_and_is_off_by_default() {
    let m = machine("cards");
    let ann = person(&m, "ann", "annpass12345");
    assert!(!ann.durable_cards("ann").unwrap());
    assert!(!ann.set_durable_cards("ann", true, false).unwrap().done);
    assert!(!ann.durable_cards("ann").unwrap());
    assert!(ann.set_durable_cards("ann", true, true).unwrap().done);
    assert!(ann.durable_cards("ann").unwrap());
}

#[test]
fn after_the_core_service_restarts_the_digest_over_the_socket_is_the_same() {
    let m = machine("replay");
    let w = for_user(&m.data, "ann").unwrap();
    w.observe(&snap("task-a1", SnapState::Running)).unwrap();
    w.observe(&snap("task-a2", SnapState::Queued)).unwrap();
    w.set_keep("iyakki-src", true).unwrap();
    drop(w);
    let ann = person(&m, "ann", "annpass12345");
    let before = ann.digest("", "").unwrap();
    // the core service is gone: its in-memory copy is dropped, the next read replays the file
    forget_user(&m.data, "ann");
    let after = ann.digest("", "").unwrap();
    assert_eq!((after.counts.clone(), after.cost_cents, after.kept.clone()), (before.counts.clone(), before.cost_cents, before.kept.clone()));
    assert_eq!(ann.status("ann", "task-a1").unwrap().state, "running");
}

#[test]
fn an_oversize_name_or_id_is_refused_before_it_reaches_the_ledger() {
    let m = machine("big");
    let ann = person(&m, "ann", "annpass12345");
    let long = "x".repeat(200);
    assert!(ann.status("ann", &long).is_err());
    assert!(ann.set_keep("ann", &long, true, true).is_err());
    assert!(ann.digest("ann", &long).is_err());
    assert!(ann.set_keep("ann", "  ", true, true).is_err());
}

// ---------------------------------------------------------------------------------------------------------------- F-IDE-94: runs the core owns

fn signed_in(m: &Machine, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

/// The core's own runner in these tests: every run works until the test lets one go (no model, no sleep: a run waits on a condition).
#[derive(Default)]
struct FakeRuns {
    permits: Mutex<usize>,
    cv: std::sync::Condvar,
    started: std::sync::atomic::AtomicUsize,
}
impl FakeRuns {
    fn release(&self, n: usize) {
        *self.permits.lock().unwrap() += n;
        self.cv.notify_all();
    }
}
struct CoreSide(Arc<FakeRuns>);
impl iyakki_agent::work_hub::CoreRuns for CoreSide {
    fn runner(&self, _user: &str, _root: &Path) -> Option<iyakki_shared::tasks::Runner> {
        let runs = self.0.clone();
        Some(Arc::new(move |_spec| {
            let (etx, erx) = std::sync::mpsc::channel();
            let (dtx, _drx) = std::sync::mpsc::channel();
            let h = iyakki_shared::agent::RunHandle::from_parts(erx, dtx);
            let (cancel, runs) = (h.cancel_flag(), runs.clone());
            std::thread::spawn(move || {
                runs.started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut p = runs.permits.lock().unwrap();
                loop {
                    if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                        let _ = etx.send(iyakki_shared::agent::RunEvent::Stopped { reason: "stopped".into() });
                        return;
                    }
                    if *p > 0 {
                        *p -= 1;
                        let _ = etx.send(iyakki_shared::agent::RunEvent::Final { text: "ok".into() });
                        return;
                    }
                    p = runs.cv.wait_timeout(p, Duration::from_millis(10)).unwrap().0;
                }
            });
            h
        }))
    }
}

fn workspace(m: &Machine, name: &str) -> PathBuf {
    let d = m.dir.join(name);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    std::fs::write(d.join("FEATURES.md"), "# Feature board\n").unwrap();
    std::fs::canonicalize(&d).unwrap()
}

fn task_status(mgr: &Arc<dyn iyakki_agent_api::TaskMgr>, id: &str) -> Option<iyakki_shared::tasks::Status> {
    mgr.get(id).map(|t| t.status)
}

// KI-4060 through the real socket: the UI program goes away and comes back while a task of its workspace runs.
#[test]
fn a_ui_program_that_reconnects_finds_its_workspace_run_still_going_and_each_connection_acts_for_its_own_account() {
    use iyakki_agent_api::ServicesHandle;
    use iyakki_shared::tasks::Status;
    let m = machine("bgrun");
    let runs = Arc::new(FakeRuns::default());
    // the screen cannot hand a runner over the socket (KI-1103): the core has its own
    iyakki_agent::work_hub::for_data(&m.data).set_core_runs(Arc::new(CoreSide(runs.clone())));
    let root = workspace(&m, "site");
    let features = root.join("FEATURES.md");
    // the first UI program: ann signs in, opens the workspace, starts a task; it sets no runner at all
    let rpc1 = signed_in(&m, "ann", "annpass12345");
    let ui1 = iyakki_ui_rpc::RemoteServicesHandle::new(rpc1.clone());
    let mgr1 = ui1.tasks_facet().open_for("ann", &root, &features).expect("the core gives ann the manager of her workspace");
    mgr1.set_memory_source(None);
    let id = mgr1.spawn(iyakki_shared::tasks::NewTask { title: "long job".into(), goal: "work".into(), ..Default::default() }).unwrap();
    iyakki_testkit::wait_until(Duration::from_secs(60), || task_status(&mgr1, &id) == Some(Status::Running));
    let ann = person(&m, "ann", "annpass12345");
    let ws = ann.workspaces("x").unwrap();
    assert_eq!((ws.len(), ws[0].running, ws[0].open), (1, 1, true), "{ws:?}");
    // the UI program stops (a crash, a restart of the screen): its connection is gone
    drop(mgr1);
    drop(ui1);
    drop(rpc1);
    iyakki_testkit::wait_until(Duration::from_secs(60), || ann.workspaces("x").is_ok_and(|w| w.len() == 1 && !w[0].open));
    let ws = ann.workspaces("x").unwrap();
    assert_eq!(ws[0].running, 1, "the run goes on with no screen: {ws:?}");
    assert_eq!(ann.digest("x", "").unwrap().count("running"), 1);
    // bob's UI program asks for the same folder and NAMES ann: the core uses the account of the connection, so bob only reads
    let rpc_b = signed_in(&m, "bob", "bobpass12345");
    let ui_b = iyakki_ui_rpc::RemoteServicesHandle::new(rpc_b.clone());
    let mgr_b = ui_b.tasks_facet().open_for("ann", &root, &features).unwrap();
    assert_eq!(task_status(&mgr_b, &id), Some(Status::Running));
    assert!(mgr_b.stop(&id).unwrap_err().contains("ann runs this workspace's tasks"), "bob cannot stop ann's run");
    assert!(person(&m, "bob", "bobpass12345").workspaces("ann").unwrap().is_empty(), "and it is not listed as his");
    // nobody signed in on a connection: no manager at all
    let anon = iyakki_ui_rpc::RemoteServicesHandle::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()));
    assert!(anon.tasks_facet().open_for("ann", &root, &features).is_none());
    // ann's new UI program: the SAME manager, the task still running (never interrupted), and it ends once
    let rpc2 = signed_in(&m, "ann", "annpass12345");
    let ui2 = iyakki_ui_rpc::RemoteServicesHandle::new(rpc2.clone());
    let mgr2 = ui2.tasks_facet().open_for("ann", &root, &features).unwrap();
    assert_eq!(task_status(&mgr2, &id), Some(Status::Running));
    assert!(ann.workspaces("x").unwrap()[0].open);
    runs.release(1);
    iyakki_testkit::wait_until(Duration::from_secs(60), || task_status(&mgr2, &id) == Some(Status::Done));
    assert_eq!(runs.started.load(std::sync::atomic::Ordering::SeqCst), 1, "one run, not a second one after the reconnect");
}

#[test]
fn the_computers_limit_is_read_by_anyone_signed_in_and_changed_only_with_the_yes_audited() {
    let m = machine("limits");
    let ann = person(&m, "ann", "annpass12345");
    let l = ann.limits("x").unwrap();
    assert_eq!((l.computer, l.computer_max, l.running), (6, 16, 0));
    let q = ann.set_limits("x", 2, false).unwrap();
    assert!(!q.done && q.text.contains("at most 2 agents"), "{q:?}");
    assert_eq!(ann.limits("x").unwrap().computer, 6, "the question writes nothing");
    assert!(!m.notes.lines().iter().any(|l| l.contains("work.limits")));
    assert!(ann.set_limits("x", 2, true).unwrap().done);
    assert_eq!(ann.limits("x").unwrap().computer, 2);
    assert!(m.notes.lines().iter().any(|l| l.contains("work.limits") && l.contains("ann") && l.contains("2 agents at once")), "{:?}", m.notes.lines());
    assert!(ann.set_limits("x", 0, true).is_err() && ann.set_limits("x", 65, true).is_err() && ann.set_limits("x", 17, true).is_err());
    assert_eq!(ann.limits("x").unwrap().computer, 2);
    // nobody signed in: refused in words
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let w = RemoteWork::connect(&rpc).unwrap();
    assert!(w.workspaces("ann").unwrap_err().contains("nobody is signed in"));
    assert!(w.limits("ann").unwrap_err().contains("nobody is signed in"));
    assert!(w.set_limits("ann", 3, true).unwrap_err().contains("nobody is signed in"));
}

// F-IDE-100: work started and changed from the ledger's side, over the real socket: a question first, the account of the connection acts, a refusal is words.
#[test]
fn work_started_and_changed_from_the_ledger_asks_first_over_the_socket_and_acts_for_the_connections_account() {
    let m = machine("assign");
    let ann = person(&m, "ann", "annpass12345");
    let q = ann.assign("bob", "site", "write docs", "", false).unwrap();
    assert!(!q.done && q.text.contains("site") && q.text.contains("write docs"), "{q:?}");
    assert!(!m.notes.lines().iter().any(|l| l.contains("work.assign")), "a question is not a start: {:?}", m.notes.lines());
    // a yes for a workspace nobody has open is words, and the audit line says it was refused (the line names ann, the account of the connection, not the name the screen sent)
    assert!(ann.assign("bob", "nowhere", "t", "g", true).unwrap_err().contains("no workspace named nowhere"));
    assert!(m.notes.lines().iter().any(|l| l.starts_with("iyakki-ui work.assign") && l.contains("ann via the UI program: refused or failed")), "{:?}", m.notes.lines());
    assert!(ann.assign("ann", "", "t", "g", true).is_err(), "a workspace must be named");
    assert!(ann.assign("ann", "site", &"x".repeat(201), "", true).is_err(), "sizes are limited before the facet");
    for (call, f) in [("cancel", ann.cancel("ann", "task-x", false)), ("pause", ann.pause("ann", "task-x", false)), ("forget", ann.forget("ann", "task-x", false))] {
        let r = f.unwrap();
        assert!(!r.done && r.text.contains("task-x"), "{call}: {r:?}");
    }
    assert!(ann.cancel("ann", "task-x", true).unwrap_err().contains("no task behind"));
    assert!(ann.forget("ann", &"x".repeat(65), true).unwrap_err().contains("64"));
    // bob has no workspace of his own and cannot reach ann's
    let bob = person(&m, "bob", "bobpass12345");
    assert!(bob.pause("ann", "task-x", true).unwrap_err().contains("no task behind"));
}

// F-IDE-104: the list of runs over the real socket: the connection's account only, read only, sizes limited, refused in words with nobody signed in.
#[test]
fn the_list_of_runs_is_the_connections_own_and_read_only_over_the_socket() {
    let m = machine("items");
    let ann = person(&m, "ann", "annpass12345");
    assert!(ann.items("bob", "", 50).unwrap().is_empty(), "an empty ledger lists nothing (the name the screen sends is not used)");
    assert!(ann.items("ann", &"x".repeat(129), 50).is_err(), "sizes are limited before the facet");
    assert!(ann.items("ann", "site", 0).unwrap().is_empty());
    assert!(!m.notes.lines().iter().any(|l| l.contains("work.items")), "a read writes no audit line");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let w = RemoteWork::connect(&rpc).unwrap();
    assert!(w.items("ann", "", 50).unwrap_err().contains("nobody is signed in"));
}

// ---- F-IDE-130..132: the agent inbox over the real UI socket, written before `served_work.rs` served these calls

#[test]
fn the_agent_inbox_reads_the_connections_own_runs_over_the_socket_and_nobody_elses() {
    let m = machine("inbox-own");
    let mut waits = snap("task-a1", SnapState::Running);
    for_user(&m.data, "ann").unwrap().observe(&waits).unwrap();
    waits.state = SnapState::NeedsYou;
    waits.card = Some(("c1".into(), "run it".into()));
    for_user(&m.data, "ann").unwrap().observe(&waits).unwrap();
    for_user(&m.data, "bob").unwrap().observe(&snap("task-b1", SnapState::Queued)).unwrap();
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    // the name the screen sends is ignored: the account of the connection is used
    let mine = ann.agents("bob", 50).unwrap();
    assert!(mine.now > 1_600_000_000);
    assert_eq!(mine.agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["task-a1"]);
    assert_eq!((mine.agents[0].state.as_str(), mine.agents[0].card.clone()), ("needs_approval", Some(("c1".to_string(), "run it".to_string()))));
    assert_eq!(bob.agents("ann", 50).unwrap().agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["task-b1"]);
    // nobody signed in is refused in words
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let nobody = RemoteWork::connect(&rpc).unwrap();
    assert!(nobody.agents("ann", 50).unwrap_err().contains("nobody is signed in"));
    assert!(nobody.answer_card("ann", "task-a1", "c1", true, true).unwrap_err().contains("nobody is signed in"));
    assert!(nobody.take_open("ann").unwrap_err().contains("nobody is signed in"));
}

#[test]
fn a_card_over_the_socket_is_a_question_without_the_yes_and_another_persons_card_cannot_be_answered() {
    let m = machine("inbox-card");
    let mut waits = snap("task-a1", SnapState::Running);
    for_user(&m.data, "ann").unwrap().observe(&waits).unwrap();
    waits.state = SnapState::NeedsYou;
    waits.card = Some(("c1".into(), "run it".into()));
    for_user(&m.data, "ann").unwrap().observe(&waits).unwrap();
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    // without the yes nothing is decided and nothing is audited as an answer. (This ledger row is a snapshot with no task behind it, so the core
    // refuses even the question in words; the question with the card's line is proved on a real task in the agent crate's work_inbox_tests.)
    assert!(ann.answer_card("ann", "task-a1", "c1", true, false).unwrap_err().contains("no task behind"));
    assert!(m.notes.lines().iter().all(|l| !l.contains("work.answer")), "{:?}", m.notes.lines());
    assert!(ann.status("ann", "task-a1").unwrap().card.is_some(), "the card still waits");
    // bob names ann's item (and ann's name): his own ledger has no such item, so nothing of ann's is touched
    assert!(bob.answer_card("ann", "task-a1", "c1", true, true).is_err());
    assert!(bob.tell("ann", "task-a1", "hello", true).is_err());
    assert!(bob.talk("ann", "task-a1", 50).is_err());
    assert!(ann.status("ann", "task-a1").unwrap().card.is_some());
    // a card id that does not wait is refused in words; so is an item with no task behind it (this ledger row is a snapshot)
    assert!(ann.answer_card("ann", "task-a1", "c9", true, true).unwrap_err().contains("not waiting"));
    assert!(ann.answer_card("ann", "task-a1", "c1", true, true).unwrap_err().contains("no task behind"));
    assert!(m.notes.lines().iter().any(|l| l.contains("work.answer") && l.contains("ann pressed Allow in the screen program: refused or failed")), "a pressed answer is audited with its outcome: {:?}", m.notes.lines());
    // a message: the question never repeats the words, and the words are in no audit line
    let q = ann.tell("ann", "task-a1", "CANARY-WORDS", false).unwrap();
    assert!(!q.done && !q.text.contains("CANARY"), "{q:?}");
    assert!(ann.tell("ann", "task-a1", "CANARY-WORDS", true).is_err(), "no task behind a snapshot");
    assert!(ann.tell("ann", "task-a1", &"x".repeat(5000), true).unwrap_err().contains("at most"));
    assert!(m.notes.lines().iter().all(|l| !l.contains("CANARY")), "{:?}", m.notes.lines());
    // the switch request: a workspace that is not the person's is refused; nothing waits to be taken
    assert!(ann.ask_open("ann", "no-such", true).unwrap_err().contains("no workspace"));
    assert_eq!(ann.take_open("ann").unwrap(), None);
}

// ---- F-IDE-138: the agent inbox's pins, snoozes and recents over the real UI socket

#[test]
fn the_inbox_prefs_are_kept_per_connection_account_over_the_socket_and_bounded() {
    let m = machine("inbox-prefs");
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    assert_eq!(ann.inbox_prefs("bob").unwrap(), iyakki_agent_api::InboxPrefsView::default());
    let want = iyakki_agent_api::InboxPrefsView { pins: vec!["task-1".into(), String::new()], snoozed: vec![("task-2".into(), 77)], recents: vec!["site".into(), "app".into()] };
    // the name the screen sends is ignored: the account of the connection is used
    ann.set_inbox_prefs("bob", &want).unwrap();
    let got = ann.inbox_prefs("bob").unwrap();
    assert_eq!((got.pins, got.snoozed, got.recents), (vec!["task-1".to_string()], vec![("task-2".to_string(), 77)], vec!["site".to_string(), "app".to_string()]));
    assert_eq!(bob.inbox_prefs("ann").unwrap(), iyakki_agent_api::InboxPrefsView::default(), "bob sees nothing of ann's");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let nobody = RemoteWork::connect(&rpc).unwrap();
    assert!(nobody.inbox_prefs("ann").unwrap_err().contains("nobody is signed in"));
    assert!(nobody.set_inbox_prefs("ann", &want).unwrap_err().contains("nobody is signed in"));
}

// ---- F-IDE-143: the workspaces of the AI IDE list over the real UI socket

#[test]
fn the_ide_workspaces_are_listed_over_the_socket_for_the_connections_own_account() {
    let m = machine("ide-list");
    let root = std::env::temp_dir().join(format!("iyakki-ide-list-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    iyakki_shared::workspace::Registry::load(&m.data, "ann").add("Docs", &root).unwrap();
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    let mine = ann.ide_workspaces("bob").unwrap();
    assert_eq!(mine.len(), 1, "{mine:?}");
    assert_eq!((mine[0].running, mine[0].open), (0, false));
    assert!(bob.ide_workspaces("ann").unwrap().is_empty(), "the name the screen sends is ignored");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    assert!(RemoteWork::connect(&rpc).unwrap().ide_workspaces("ann").unwrap_err().contains("nobody is signed in"));
    let _ = std::fs::remove_dir_all(&root);
}

// ---- F-IDE-139: the search over conversations over the real UI socket

#[test]
fn the_conversation_search_over_the_socket_is_the_connections_own_and_refuses_an_empty_text() {
    let m = machine("talk-search");
    let ann = person(&m, "ann", "annpass12345");
    assert!(ann.search_talk("bob", "staging", 5).unwrap().is_empty());
    assert!(ann.search_talk("ann", "  ", 5).is_err());
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    assert!(RemoteWork::connect(&rpc).unwrap().search_talk("ann", "staging", 5).unwrap_err().contains("nobody is signed in"));
}

// ---- F-IDE-141: the saved starts over the real UI socket

#[test]
fn the_saved_starts_are_kept_per_connection_account_over_the_socket() {
    let m = machine("templates");
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    let t = iyakki_agent_api::WorkTemplateView { id: "t1".into(), workspace: "site".into(), title: "Check".into(), goal: "check the links".into() };
    ann.set_start_templates("bob", &[t.clone(), iyakki_agent_api::WorkTemplateView { id: "t2".into(), ..Default::default() }]).unwrap();
    assert_eq!(ann.start_templates("bob").unwrap(), vec![t], "the unfit one is dropped; the name the screen sends is ignored");
    assert!(bob.start_templates("ann").unwrap().is_empty());
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    assert!(RemoteWork::connect(&rpc).unwrap().start_templates("ann").unwrap_err().contains("nobody is signed in"));
}

// ---- F-IDE-150: the subtasks over the real UI socket

#[test]
fn the_subtask_calls_are_the_connections_own_and_refuse_a_run_that_is_not_there() {
    let m = machine("subtasks");
    let ann = person(&m, "ann", "annpass12345");
    assert!(ann.subtasks("bob", "task-nope").is_err());
    assert!(ann.subtasks("ann", &"x".repeat(65)).is_err());
    assert!(ann.tell_subtask("ann", "task-nope", "F-A-1", "hello", false).is_err());
    assert!(ann.tell_subtask("ann", "task-1", &"x".repeat(65), "hello", true).is_err());
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let nobody = RemoteWork::connect(&rpc).unwrap();
    assert!(nobody.subtasks("ann", "task-1").unwrap_err().contains("nobody is signed in"));
    assert!(nobody.tell_subtask("ann", "task-1", "F-A-1", "hello", true).unwrap_err().contains("nobody is signed in"));
}
