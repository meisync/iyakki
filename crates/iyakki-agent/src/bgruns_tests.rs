//! Workspace agents in the background (D-BGAGENTS-1), written first (docs/development/TDD-RULE.md). The agent loop is a FAKE here (a run handle the test
//! drives event by event); what is proved is the core's side: the run belongs to the core, not to a panel; it keeps going and ends with nobody looking;
//! it shows in the ledger (`work_status`, `work_digest`) and the list with a short line; approvals the strategy cannot grant wait with no timer and the
//! never-pre-approved ones are marked; a stop reaches the run; finished work is kept as a review patch and a notice; a core restart does not leave a
//! run saying "running".
#[cfg(test)]
use super::*;
use crate::work_facet::RealWork;
use crate::work_ledger::forget_user;
use iyakki_agent_api::WorkApi;
use iyakki_shared::agent::{CallInfo, RunEvent, RunHandle, Verdict};
use iyakki_shared::strategy::Strategy;
use serde_json::json;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn dir(tag: &str) -> PathBuf {
    crate::testdir::outside_project("iyakki-bg", tag)
}

/// The test's end of one fake run: send events, read the decisions the core made, see whether the core asked it to stop.
struct Fake {
    events: Sender<RunEvent>,
    decisions: Receiver<(String, Verdict)>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Default)]
struct FakeStarter {
    made: Mutex<Vec<Fake>>,
    specs: Mutex<Vec<(String, Strategy)>>,
    refuse: Mutex<Option<String>>,
}

impl Starter for FakeStarter {
    fn start(&self, spec: &Spec, id: &str) -> Result<RunHandle, String> {
        if let Some(r) = self.refuse.lock().unwrap().clone() {
            return Err(r);
        }
        let (etx, erx) = channel();
        let (dtx, drx) = channel();
        let h = RunHandle::from_parts(erx, dtx);
        self.made.lock().unwrap().push(Fake { events: etx, decisions: drx, cancel: h.cancel_flag() });
        self.specs.lock().unwrap().push((id.to_string(), spec.strategy));
        Ok(h)
    }
}

fn git(w: &Path, a: &[&str]) {
    assert!(std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(a).current_dir(w).output().unwrap().status.success(), "{a:?}");
}

fn workspace(tag: &str) -> PathBuf {
    let w = dir(&format!("{tag}-ws"));
    git(&w, &["init", "-q"]);
    std::fs::write(w.join("a.txt"), "one\n").unwrap();
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-qm", "base"]);
    w
}

fn spec(w: &Path, goal: &str) -> Spec {
    Spec { user: "ann".into(), workspace: "proj".into(), folder: w.to_path_buf(), goal: goal.into(), agent: "builtin".into(), host: "local".into(), strategy: Strategy::Manual }
}

fn setup(tag: &str) -> (PathBuf, Arc<FakeStarter>, Arc<BgRuns>, PathBuf) {
    let d = dir(tag);
    let st = Arc::new(FakeStarter::default());
    let bg = BgRuns::open(&d);
    bg.set_starter(st.clone());
    let w = workspace(tag);
    (d, st, bg, w)
}

fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(10), "waited for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn call(id: &str, name: &str, args: serde_json::Value) -> RunEvent {
    RunEvent::Model { text: String::new(), calls: vec![CallInfo { id: id.into(), name: name.into(), args }] }
}

fn view(bg: &BgRuns, id: &str) -> BgView {
    bg.get("ann", id).unwrap()
}

#[test]
fn a_run_starts_in_the_core_shows_a_short_line_and_ends_with_nobody_looking() {
    let (d, st, bg, w) = setup("detach");
    let id = bg.start(spec(&w, "fix the parser")).unwrap();
    assert!(id.starts_with("b") && crate::bgruns::run_of(&work_id(&id)) == Some(id.as_str()));
    assert_eq!(view(&bg, &id).state, "running");
    let f = st.made.lock().unwrap().remove(0);
    f.events.send(call("c1", "read_file", json!({"path": "src/lib.rs"}))).unwrap();
    until("the line", || view(&bg, &id).line.contains("read_file"));
    // "the panel closed": nothing holds the run but the core; a second view of the same data folder (a restarted screen program) sees it
    drop(bg);
    let again = BgRuns::open(&d);
    assert_eq!(view(&again, &id).state, "running");
    f.events.send(RunEvent::Final { text: "done: parser fixed".into() }).unwrap();
    until("done", || view(&again, &id).state == "done");
    assert_eq!(view(&again, &id).strategy, "manual");
    forget_user(&d, "ann");
}

#[test]
fn a_run_shows_in_the_work_status_digest_and_watch_with_its_line() {
    let (d, st, bg, w) = setup("ledger");
    let id = bg.start(spec(&w, "write the docs")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    f.events.send(call("c1", "write_file", json!({"path": "docs/a.md", "content": "x"}))).unwrap();
    until("line", || view(&bg, &id).line.contains("write_file"));
    bg.sync("ann");
    let r = RealWork::new(&d);
    let s = r.status("ann", &work_id(&id)).unwrap();
    assert_eq!(s.state, "running", "{s:?}");
    assert!(s.last_text.contains("write_file"), "{s:?}");
    assert_eq!(r.digest("ann", "proj").unwrap().count("running"), 1);
    f.events.send(RunEvent::Final { text: "ok".into() }).unwrap();
    until("done", || view(&bg, &id).state == "done");
    bg.sync("ann");
    assert_eq!(r.digest("ann", "proj").unwrap().count("running"), 0);
    forget_user(&d, "ann");
}

#[test]
fn an_approval_waits_with_no_timer_is_answered_by_the_person_and_goes_back_to_the_agent() {
    let (d, st, bg, w) = setup("card");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    f.events.send(call("c1", "write_file", json!({"path": "a.txt", "content": "y"}))).unwrap();
    f.events.send(RunEvent::Approval { id: "c1".into(), name: "write_file".into(), summary: "Write a.txt".into(), detail: String::new() }).unwrap();
    until("waiting", || view(&bg, &id).state == "needs_approval");
    let v = view(&bg, &id);
    assert_eq!(v.card.as_ref().map(|c| (c.id.as_str(), c.never.is_none())), Some(("c1", true)), "an ordinary edit is not on the never list: {v:?}");
    bg.sync("ann");
    let r = RealWork::new(&d);
    let s = r.status("ann", &work_id(&id)).unwrap();
    assert_eq!((s.state.as_str(), s.card.clone()), ("needs_approval", Some(("c1".to_string(), "Write a.txt".to_string()))), "{s:?}");
    // no timer: a long while later (several polls) it is still waiting and nothing was decided
    std::thread::sleep(Duration::from_millis(400));
    assert!(f.decisions.try_recv().is_err(), "nobody answered it");
    assert!(bg.answer("ann", &id, "wrong", true).is_err(), "only the card that waits now");
    bg.answer("ann", &id, "c1", true).unwrap();
    let (cid, verdict) = f.decisions.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!((cid.as_str(), verdict), ("c1", Verdict::Approve));
    f.events.send(RunEvent::Decision { id: "c1".into(), name: "write_file".into(), approved: true, by: "user".into() }).unwrap();
    until("running again", || view(&bg, &id).state == "running");
    assert!(bg.answer("ann", &id, "c1", true).is_err(), "answered once only");
    forget_user(&d, "ann");
}

#[test]
fn a_deny_goes_back_as_a_deny_and_the_run_goes_on() {
    let (d, st, bg, w) = setup("deny");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    f.events.send(call("c1", "fetch_url", json!({"url": "https://example.org"}))).unwrap();
    f.events.send(RunEvent::Approval { id: "c1".into(), name: "fetch_url".into(), summary: "Fetch".into(), detail: String::new() }).unwrap();
    until("waiting", || view(&bg, &id).state == "needs_approval");
    bg.answer("ann", &id, "c1", false).unwrap();
    assert_eq!(f.decisions.recv_timeout(Duration::from_secs(5)).unwrap().1, Verdict::Deny);
    forget_user(&d, "ann");
}

#[test]
fn what_no_strategy_may_grant_is_marked_never_and_stays_pending() {
    let (d, st, bg, w) = setup("never");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    for (i, (name, args)) in [("toolbox_map_set", json!({"workspace": "/w", "on": true})), ("job_start", json!({"command": "sudo passwd root"})), ("user_create", json!({"name": "x"})), ("vault_unlock", json!({}))].into_iter().enumerate() {
        let cid = format!("n{i}");
        f.events.send(call(&cid, name, args)).unwrap();
        f.events.send(RunEvent::Approval { id: cid.clone(), name: name.into(), summary: format!("{name}?"), detail: String::new() }).unwrap();
        until("waiting", || view(&bg, &id).card.as_ref().is_some_and(|c| c.id == cid));
        let c = view(&bg, &id).card.unwrap();
        assert!(c.never.is_some(), "{name} is never pre-approved: {c:?}");
        assert_eq!(view(&bg, &id).state, "needs_approval");
        bg.answer("ann", &id, &cid, false).unwrap();
        let _ = f.decisions.recv_timeout(Duration::from_secs(5)).unwrap();
        f.events.send(RunEvent::Decision { id: cid, name: name.into(), approved: false, by: "user".into() }).unwrap();
        until("running", || view(&bg, &id).state == "running");
    }
    forget_user(&d, "ann");
}

#[test]
fn stop_reaches_the_run_and_it_ends_stopped() {
    let (d, st, bg, w) = setup("stop");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    bg.stop("ann", &id).unwrap();
    until("the flag", || f.cancel.load(std::sync::atomic::Ordering::SeqCst));
    f.events.send(RunEvent::Stopped { reason: "cancelled".into() }).unwrap();
    until("stopped", || view(&bg, &id).state == "stopped");
    assert!(bg.stop("ann", &id).is_err(), "a finished run is not stopped again");
    assert!(bg.stop("bob", &id).is_err(), "somebody else's run is not reachable");
    forget_user(&d, "ann");
}

#[test]
fn finished_work_with_changes_waits_for_review_as_a_patch_and_a_notice_and_forget_drops_both() {
    let (d, st, bg, w) = setup("review");
    let id = bg.start(spec(&w, "edit a")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    std::fs::write(w.join("a.txt"), "one\ntwo\n").unwrap();
    std::fs::write(w.join("new.txt"), "n\n").unwrap();
    f.events.send(RunEvent::Final { text: "I changed two files".into() }).unwrap();
    until("review", || view(&bg, &id).state == "review");
    let v = view(&bg, &id);
    assert_eq!(v.changed, 2, "{v:?}");
    let patch = std::fs::read_to_string(v.patch.clone().expect("a patch")).unwrap();
    assert!(patch.contains("+two") && patch.contains("new.txt"), "{patch}");
    // the person's phone and bell: the ledger item waits for the person; the inbox has one notice
    bg.sync("ann");
    let r = RealWork::new(&d);
    let s = r.status("ann", &work_id(&id)).unwrap();
    assert_eq!((s.state.as_str(), s.card.as_ref().map(|c| c.0.as_str())), ("needs_approval", Some("review")), "a finished run with changes waits for the person as a card (the phone's notice kind): {s:?}");
    let inbox = iyakki_shared::inbox::Inbox::new(&d.join("inbox"));
    assert!(inbox.list("ann").iter().any(|n| n.title.contains("finished")), "{:?}", inbox.list("ann").iter().map(|n| n.title.clone()).collect::<Vec<_>>());
    // deny takes the changes back with the kept patch
    bg.answer("ann", &id, "review", false).unwrap();
    assert_eq!(std::fs::read_to_string(w.join("a.txt")).unwrap(), "one\n");
    assert!(!w.join("new.txt").exists());
    assert_eq!(view(&bg, &id).state, "done");
    assert!(!inbox.list("ann").iter().any(|n| n.title.contains("finished")));
    assert!(bg.forget("ann", &id).is_ok());
    assert!(bg.get("ann", &id).is_err());
    forget_user(&d, "ann");
}

#[test]
fn finished_work_with_no_change_is_simply_done_and_a_failure_says_why() {
    let (d, st, bg, w) = setup("nochange");
    let a = bg.start(spec(&w, "look")).unwrap();
    let b = bg.start(spec(&w, "break")).unwrap();
    let mut made = st.made.lock().unwrap();
    made.remove(0).events.send(RunEvent::Final { text: "nothing to change".into() }).unwrap();
    made.remove(0).events.send(RunEvent::Failed { error: "the model refused".into() }).unwrap();
    drop(made);
    until("both over", || view(&bg, &a).state == "done" && view(&bg, &b).state == "failed");
    assert!(view(&bg, &b).line.contains("refused"));
    assert_eq!(view(&bg, &a).changed, 0);
    forget_user(&d, "ann");
}

#[test]
fn a_run_the_core_lost_by_a_restart_ends_as_interrupted_and_never_stays_running() {
    let (d, st, bg, w) = setup("restart");
    let id = bg.start(spec(&w, "x")).unwrap();
    let _keep = st.made.lock().unwrap().remove(0);
    let f = bg.file_of("ann", &id).unwrap();
    let t = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, t.replace(&crate::work_chat::boot(), "an-older-boot")).unwrap();
    bg.lose_threads();
    let again = BgRuns::open(&d);
    again.sync("ann");
    let v = again.get("ann", &id).unwrap();
    assert_eq!(v.state, "interrupted", "{v:?}");
    assert!(v.line.contains("restart"), "{v:?}");
    forget_user(&d, "ann");
}

#[test]
fn at_most_four_run_at_once_per_person_and_a_bad_start_is_refused_in_words() {
    let (d, st, bg, w) = setup("caps");
    for _ in 0..MAX_RUNNING {
        bg.start(spec(&w, "x")).unwrap();
    }
    let e = bg.start(spec(&w, "x")).unwrap_err();
    assert!(e.contains("already running"), "{e}");
    drop(st.made.lock().unwrap().drain(..));
    let (d2, _s2, bg2, w2) = setup("bad");
    assert!(bg2.start(spec(&w2, "  ")).unwrap_err().contains("goal"));
    assert!(bg2.start(Spec { folder: PathBuf::from("relative"), ..spec(&w2, "x") }).unwrap_err().contains("folder"));
    assert!(bg2.start(Spec { user: "../x".into(), ..spec(&w2, "x") }).is_err());
    let none = BgRuns::open(&dir("nostarter"));
    assert!(none.start(spec(&w2, "x")).unwrap_err().contains("not available"));
    *_s2.refuse.lock().unwrap() = Some("no model is set up".into());
    assert_eq!(bg2.start(spec(&w2, "x")).unwrap_err(), "no model is set up");
    assert!(bg2.list("ann").is_empty(), "a refused start leaves nothing behind");
    forget_user(&d, "ann");
    forget_user(&d2, "ann");
}

#[test]
fn the_run_is_told_its_strategy_and_the_goal_never_reaches_the_ledger_or_the_list_line() {
    let (d, st, bg, w) = setup("strat");
    let id = bg.start(Spec { strategy: Strategy::Plan, ..spec(&w, "use key sk-abcdefghijklmnopqrstuvwxyz0123456789 to deploy") }).unwrap();
    assert_eq!(st.specs.lock().unwrap()[0], (id.clone(), Strategy::Plan));
    bg.sync("ann");
    let r = RealWork::new(&d);
    let s = r.status("ann", &work_id(&id)).unwrap();
    assert!(!format!("{s:?}").contains("sk-abc") && !format!("{:?}", view(&bg, &id)).contains("sk-abc"), "{s:?}");
    assert!(!s.last_text.contains("deploy"), "the goal is not copied into the line: {s:?}");
    forget_user(&d, "ann");
}

#[test]
fn allowing_the_review_keeps_the_changes_and_an_undo_that_no_longer_fits_changes_nothing() {
    let (d, st, bg, w) = setup("keep");
    let id = bg.start(spec(&w, "edit")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    std::fs::write(w.join("a.txt"), "one\ntwo\n").unwrap();
    f.events.send(RunEvent::Final { text: "ok".into() }).unwrap();
    until("review", || view(&bg, &id).state == "review");
    assert!(bg.answer("ann", &id, "other", true).is_err());
    // the person edited the same line meanwhile: the undo is refused whole and the card stays
    std::fs::write(w.join("a.txt"), "one\nTHREE\n").unwrap();
    let e = bg.answer("ann", &id, "review", false).unwrap_err();
    assert!(e.contains("cannot be taken back"), "{e}");
    assert_eq!(std::fs::read_to_string(w.join("a.txt")).unwrap(), "one\nTHREE\n");
    assert_eq!(view(&bg, &id).state, "review");
    bg.answer("ann", &id, "review", true).unwrap();
    assert_eq!(view(&bg, &id).state, "done");
    assert!(view(&bg, &id).line.starts_with("kept"));
    forget_user(&d, "ann");
}

/// The whole chain with fakes at the two ends: a "model" thread (what the loop would be) calls the REAL `toolbox_run` runner against the fake cluster,
/// reports through the events, and finishes; the panel is gone from the first line on.
struct ToolboxAgent {
    tb: Arc<crate::toolbox_run::Toolbox>,
}

impl Starter for ToolboxAgent {
    fn start(&self, spec: &Spec, _id: &str) -> Result<RunHandle, String> {
        use crate::devmode::toolboxmap::Runner;
        let (etx, erx) = channel();
        let (dtx, _drx) = channel();
        let (tb, folder) = (self.tb.clone(), spec.folder.clone());
        std::thread::spawn(move || {
            etx.send(call("t1", "toolbox_run", json!({"command": "echo agent > made.txt"}))).unwrap();
            let r = tb.run(&folder, "", "echo agent > made.txt && cat a.txt");
            let ok = r.as_ref().is_ok_and(|o| o.exit == 0);
            etx.send(RunEvent::ToolResult { id: "t1".into(), name: "toolbox_run".into(), ok, text: String::new() }).unwrap();
            etx.send(RunEvent::Final { text: "created made.txt".into() }).unwrap();
        });
        Ok(RunHandle::from_parts(erx, dtx))
    }
}

#[test]
fn a_background_run_works_through_the_toolbox_and_is_in_review_when_nobody_was_there() {
    use crate::toolbox_run::tests as tbt;
    let d = dir("chain");
    let f = tbt::Fake::new("bgchain");
    let tb = Arc::new(tbt::toolbox(&f));
    let bg = BgRuns::open(&d);
    bg.set_starter(Arc::new(ToolboxAgent { tb }));
    let w = workspace("chain");
    let id = bg.start(spec(&w, "make a file")).unwrap();
    // nobody looks, nobody answers: the run still ends by itself
    until("review", || view(&bg, &id).state == "review");
    let v = view(&bg, &id);
    assert_eq!(v.changed, 1, "{v:?}");
    assert_eq!(std::fs::read_to_string(w.join("made.txt")).unwrap(), "agent\n", "the toolbox brought the file back into the workspace");
    assert!(f.calls().iter().any(|c| c.contains("Job/tb-run-")), "the command ran in the toolbox pod, not on the host: {:?}", f.calls());
    forget_user(&d, "ann");
}

#[test]
fn the_agent_inbox_reaches_a_background_run_stop_card_answer_and_forget_all_asking_first_and_a_message_is_refused_in_words() {
    let (d, st, bg, w) = setup("facet");
    let r = RealWork::new(&d);
    let id = bg.start(spec(&w, "edit")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    let work = work_id(&id);
    // a card: the question first, then the person's own press
    f.events.send(call("c1", "write_file", json!({"path": "a.txt", "content": "z"}))).unwrap();
    f.events.send(RunEvent::Approval { id: "c1".into(), name: "write_file".into(), summary: "Write a.txt".into(), detail: String::new() }).unwrap();
    until("waiting", || view(&bg, &id).state == "needs_approval");
    assert!(!r.answer_card("ann", &work, "c1", true, false).unwrap().done, "the question first");
    assert_eq!(f.decisions.try_recv().ok(), None);
    assert!(r.answer_card("ann", &work, "c1", true, true).unwrap().done);
    assert_eq!(f.decisions.recv_timeout(Duration::from_secs(5)).unwrap().1, Verdict::Approve);
    assert!(r.tell("ann", &work, "do it differently", true).unwrap_err().contains("bg_run_stop"));
    // stop through the inbox
    assert!(!r.cancel("ann", &work, false).unwrap().done);
    assert!(r.cancel("ann", &work, true).unwrap().done);
    until("the flag", || f.cancel.load(std::sync::atomic::Ordering::SeqCst));
    f.events.send(RunEvent::Stopped { reason: "x".into() }).unwrap();
    until("stopped", || view(&bg, &id).state == "stopped");
    assert!(r.forget("ann", &work, true).unwrap().done);
    assert!(bg.get("ann", &id).is_err());
    forget_user(&d, "ann");
}

// ------------------------------------------------------------------------------------------------------------------------ the real starter's two parts (F-IDE-160)

/// A core that makes the background runner from the plan it is given and keeps the plan, so the test sees what the starter asked for.
struct PlanCore {
    plan: Mutex<Option<iyakki_shared::tasks::BackgroundPlan>>,
}
impl crate::work_hub::CoreRuns for PlanCore {
    fn runner(&self, _: &str, _: &Path) -> Option<iyakki_shared::tasks::Runner> {
        None
    }
    fn background_runner(&self, _: &str, _: &Path, plan: iyakki_shared::tasks::BackgroundPlan) -> Option<iyakki_shared::tasks::Runner> {
        *self.plan.lock().unwrap() = Some(plan);
        Some(Arc::new(|_spec| {
            let (_etx, erx) = channel();
            let (dtx, _drx) = channel();
            RunHandle::from_parts(erx, dtx)
        }))
    }
}

struct Echo;
impl iyakki_shared::agent::Tools for Echo {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _: &serde_json::Value) -> Result<String, String> {
        Ok(format!("host {name}"))
    }
    fn describe(&self, name: &str, _: &serde_json::Value) -> String {
        name.into()
    }
}

struct Box1(Mutex<Vec<String>>);
impl crate::devmode::toolboxmap::Runner for Box1 {
    fn run(&self, _: &Path, _: &str, line: &str) -> Result<crate::devmode::toolboxmap::RunOut, String> {
        self.0.lock().unwrap().push(line.into());
        Ok(crate::devmode::toolboxmap::RunOut { output: "in the box".into(), exit: 0 })
    }
}

#[test]
fn the_real_starter_asks_the_core_for_a_runner_with_the_no_timer_wait_and_the_commands_through_the_toolbox() {
    let d = dir("hubstart");
    let w = workspace("hubstart");
    let core = Arc::new(PlanCore { plan: Mutex::new(None) });
    crate::work_hub::for_data(&d).set_core_runs(core.clone());
    let tb = Arc::new(Box1(Mutex::new(vec![])));
    let starter = HubStarter { data: d.clone(), toolbox: Some(tb.clone()) };
    starter.start(&spec(&w, "build it"), "r1").unwrap();
    let plan = core.plan.lock().unwrap().take().expect("the core was asked for a background runner");
    assert_eq!(plan.approval_wait, APPROVAL_WAIT, "no 10-minute timer on a card of a background run");
    let tools = (plan.wrap)(Arc::new(Echo));
    assert_eq!(tools.call("run_command", &json!({"program": "cargo", "args": ["build"]})).unwrap(), "in the box");
    assert_eq!(tb.0.lock().unwrap().clone(), vec!["cargo build".to_string()]);
    assert_eq!(tools.call("read_file", &json!({})).unwrap(), "host read_file");
}

#[test]
fn a_core_that_cannot_make_a_background_runner_is_refused_in_words_never_run_on_the_host() {
    struct Plain;
    impl crate::work_hub::CoreRuns for Plain {
        fn runner(&self, _: &str, _: &Path) -> Option<iyakki_shared::tasks::Runner> {
            Some(Arc::new(|_| panic!("the plain runner must not be used for a background run")))
        }
    }
    let d = dir("hubplain");
    crate::work_hub::for_data(&d).set_core_runs(Arc::new(Plain));
    let starter = HubStarter { data: d.clone(), toolbox: Some(Arc::new(Box1(Mutex::new(vec![])))) };
    let e = starter.start(&spec(&workspace("hubplain"), "x"), "r2").map(|_| ()).unwrap_err();
    assert!(e.contains("toolbox") && e.contains("no agent"), "{e}");
}

// ---------------------------------------------------------------------------------------------------------------- a run assigned to a paired computer (F-IDE-161)

#[derive(Default)]
struct FakeRoute {
    assigned: Mutex<Vec<(String, String)>>,
    cancelled: Mutex<Vec<String>>,
    state: Mutex<(String, String)>,
    refuse: Mutex<Option<String>>,
}

impl RemoteRoute for FakeRoute {
    fn assign(&self, spec: &Spec, run: &str) -> Result<String, String> {
        if let Some(r) = self.refuse.lock().unwrap().clone() {
            return Err(r);
        }
        self.assigned.lock().unwrap().push((spec.host.clone(), run.to_string()));
        Ok(format!("w-{run}"))
    }
    fn state(&self, _work: &str) -> Result<(String, String), String> {
        Ok(self.state.lock().unwrap().clone())
    }
    fn cancel(&self, work: &str) -> Result<(), String> {
        self.cancelled.lock().unwrap().push(work.to_string());
        Ok(())
    }
}

fn remote_spec(w: &Path, host: &str) -> Spec {
    Spec { host: host.into(), ..spec(w, "build it over there") }
}

#[test]
fn a_run_for_another_computer_is_refused_in_words_when_no_route_to_it_exists_and_starts_nothing_here() {
    let (_d, st, bg, w) = setup("rem-none");
    let e = bg.start(remote_spec(&w, "studio")).unwrap_err();
    assert!(e.contains("studio") && e.contains("cannot hand"), "{e}");
    assert!(st.made.lock().unwrap().is_empty(), "the local starter is never used for another computer's run");
    assert!(bg.list("ann").is_empty());
}

#[test]
fn a_run_for_a_paired_computer_goes_through_the_route_shows_where_it_runs_and_is_never_driven_here() {
    let (_d, st, bg, w) = setup("rem-go");
    let route = Arc::new(FakeRoute::default());
    bg.set_route(route.clone());
    *route.state.lock().unwrap() = ("running".into(), "running on studio, 40%".into());
    let id = bg.start(remote_spec(&w, "studio")).unwrap();
    assert_eq!(route.assigned.lock().unwrap().clone(), vec![("studio".to_string(), id.clone())]);
    assert!(st.made.lock().unwrap().is_empty(), "nothing started on this computer");
    let v = bg.get("ann", &id).unwrap();
    assert_eq!((v.host.as_str(), v.state.as_str()), ("studio", "running"));
    bg.sync("ann");
    assert_eq!(bg.get("ann", &id).unwrap().line, "running on studio, 40%", "the master's line is shown");
    // a core restart does not make a remote run "interrupted": it is not this core's thread
    bg.lose_threads();
    bg.sync("ann");
    assert_eq!(bg.get("ann", &id).unwrap().state, "running");
    *route.state.lock().unwrap() = ("done".into(), "finished on studio".into());
    bg.sync("ann");
    assert_eq!(bg.get("ann", &id).unwrap().state, "done");
}

#[test]
fn stop_reaches_the_other_computer_and_a_refusing_route_leaves_no_run_behind() {
    let (_d, _st, bg, w) = setup("rem-stop");
    let route = Arc::new(FakeRoute::default());
    bg.set_route(route.clone());
    *route.refuse.lock().unwrap() = Some("studio is not a member of your fleet".into());
    assert!(bg.start(remote_spec(&w, "studio")).unwrap_err().contains("not a member"));
    assert!(bg.list("ann").is_empty(), "nothing kept");
    *route.refuse.lock().unwrap() = None;
    let id = bg.start(remote_spec(&w, "studio")).unwrap();
    bg.stop("ann", &id).unwrap();
    assert_eq!(route.cancelled.lock().unwrap().clone(), vec![format!("w-{id}")]);
    assert_eq!(bg.get("ann", &id).unwrap().state, "stopped");
    assert!(bg.answer("ann", &id, "c1", true).is_err(), "a card of another computer is answered there");
}

#[test]
fn a_card_that_waits_on_the_other_computer_is_shown_but_only_answered_there() {
    let (_d, _st, bg, w) = setup("rem-card");
    let route = Arc::new(FakeRoute::default());
    bg.set_route(route.clone());
    let id = bg.start(remote_spec(&w, "studio")).unwrap();
    *route.state.lock().unwrap() = ("needs_approval".into(), "waits for the person on studio".into());
    bg.sync("ann");
    let v = bg.get("ann", &id).unwrap();
    assert_eq!(v.state, "needs_approval");
    let e = bg.answer("ann", &id, "any", true).unwrap_err();
    assert!(e.contains("on that computer"), "{e}");
}

/// D-SECR-5 (R-5): the confinement wrapper covers the built-in tools only, so an external coding agent (its own shell and file tools) is refused for a
/// background run, in words, and nothing is started or left behind.
#[test]
fn an_external_agent_is_refused_for_a_background_run_in_words_and_the_built_in_one_still_starts() {
    let (d, st, bg, w) = setup("extrefuse");
    for agent in ["claude-code", "codex", "x"] {
        let mut s = spec(&w, "fix the parser");
        s.agent = agent.into();
        let e = bg.start(s).unwrap_err();
        assert!(e.contains("built-in") && e.contains(agent), "a plain message that names the agent and the built-in one: {e}");
    }
    assert!(st.made.lock().unwrap().is_empty(), "no loop was started");
    assert!(bg.list("ann").is_empty(), "nothing was left behind");
    let mut s = spec(&w, "fix the parser");
    s.agent = String::new();
    bg.start(s).unwrap();
    bg.start(spec(&w, "other")).ok();
    forget_user(&d, "ann");
}

// ------------------------------------------------------------------------------------------------------------------------ waiting and blocked (F-IDE-163)

use crate::bgblock::{BlockedTool, CARD};
use iyakki_shared::agent::Tools;

struct Host;
impl Tools for Host {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _: &serde_json::Value) -> Result<String, String> {
        Ok(format!("host {name}"))
    }
    fn describe(&self, name: &str, _: &serde_json::Value) -> String {
        name.into()
    }
}

/// The agent's loop calls `report_blocked` on its own thread: the thread the call sleeps on, with its result.
fn agent_is_blocked(bg: &Arc<BgRuns>, f: &Fake, id: &str, kind: &str) -> std::thread::JoinHandle<Result<String, String>> {
    // like a real loop: the model's call comes first (the ledger sees the run work), then the tool is called
    f.events.send(call("k0", "report_blocked", json!({"kind": kind}))).unwrap();
    until("the call is shown", || view(bg, id).line == "running report_blocked");
    let tool = BlockedTool::new(Arc::new(Host), bg.clone(), "ann", id);
    let args = json!({"kind": kind, "reason": "the build needs the staging password", "need": "the password in the vault"});
    std::thread::spawn(move || tool.call("report_blocked", &args))
}

#[test]
fn a_waiting_card_parks_the_run_no_thread_no_slot_and_the_answer_starts_a_driver_that_goes_on() {
    let (d, st, bg, w) = setup("park");
    // four runs work: the limit is full
    let ids: Vec<String> = (0..MAX_RUNNING).map(|_| bg.start(spec(&w, "x")).unwrap()).collect();
    assert_eq!((bg.slots_used("ann"), bg.driver_threads()), (MAX_RUNNING, MAX_RUNNING));
    let fakes: Vec<Fake> = st.made.lock().unwrap().drain(..).collect();
    fakes[0].events.send(call("c1", "write_file", json!({"path": "a.txt", "content": "z"}))).unwrap();
    fakes[0].events.send(RunEvent::Approval { id: "c1".into(), name: "write_file".into(), summary: "Write a.txt".into(), detail: String::new() }).unwrap();
    until("parked", || bg.parked_runs() == 1);
    assert_eq!(view(&bg, &ids[0]).state, "needs_approval");
    // the waiting run holds no driver thread and no slot: the three others still drive and one more run may start
    until("its driver ended", || bg.driver_threads() == MAX_RUNNING - 1);
    assert_eq!(bg.slots_used("ann"), MAX_RUNNING - 1, "a run that waits for the person is not a running slot");
    let fifth = bg.start(spec(&w, "y"));
    assert!(fifth.is_ok(), "{fifth:?}");
    // the person's answer wakes it: a driver again, the decision reaches the loop, and the loop's Decision event puts it back to running
    bg.answer("ann", &ids[0], "c1", true).unwrap();
    assert_eq!(fakes[0].decisions.recv_timeout(Duration::from_secs(5)).unwrap().1, Verdict::Approve);
    fakes[0].events.send(RunEvent::Decision { id: "c1".into(), name: "write_file".into(), approved: true, by: "user".into() }).unwrap();
    until("running again", || view(&bg, &ids[0]).state == "running");
    assert_eq!(bg.parked_runs(), 0);
    // a stop while parked reaches the loop too
    fakes[1].events.send(RunEvent::Approval { id: "c2".into(), name: "run_command".into(), summary: "Run it".into(), detail: String::new() }).unwrap();
    until("second parked", || bg.parked_runs() == 1);
    bg.stop("ann", &ids[1]).unwrap();
    until("cancel reached the loop", || fakes[1].cancel.load(std::sync::atomic::Ordering::SeqCst));
    forget_user(&d, "ann");
}

#[test]
fn a_blocked_agent_parks_with_its_reason_frees_its_slot_and_a_typed_answer_is_the_tool_result() {
    let (d, st, bg, w) = setup("blocked");
    let id = bg.start(spec(&w, "deploy")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    let agent = agent_is_blocked(&bg, &f, &id, "needs_answer");
    until("blocked", || view(&bg, &id).state == "blocked");
    let v = view(&bg, &id);
    let b = v.blocked.clone().expect("the reason is in the snapshot");
    assert_eq!((b.kind.as_str(), b.reason.as_str(), b.need.as_str()), ("needs_answer", "the build needs the staging password", "the password in the vault"));
    assert!(b.since > 0);
    assert_eq!(v.card.as_ref().map(|c| c.id.as_str()), Some(CARD));
    assert!(v.line.starts_with("blocked:"), "{}", v.line);
    // no thread, no slot
    until("driver parked", || bg.driver_threads() == 0 && bg.parked_runs() == 1);
    assert_eq!(bg.slots_used("ann"), 0);
    // the ledger shows it as an item that needs the person, with the card (the phone's 'An agent needs you')
    let item = crate::work_ledger::for_user(&d, "ann").unwrap().status(&work_id(&id)).unwrap();
    assert_eq!(item.card.as_ref().map(|c| c.id.as_str()), Some(CARD), "{item:?}");
    // the person answers with words through the inbox tell (confirmed press); an unconfirmed call only asks
    let r = RealWork::new(&d);
    assert!(!r.tell("ann", &work_id(&id), "the password is in the vault as staging-pw", false).unwrap().done);
    assert_eq!(view(&bg, &id).state, "blocked", "the question changes nothing");
    assert!(r.tell("ann", &work_id(&id), "the password is in the vault as staging-pw", true).unwrap().done);
    assert_eq!(agent.join().unwrap().unwrap(), "The person answered: the password is in the vault as staging-pw");
    let v = view(&bg, &id);
    assert_eq!((v.state.as_str(), v.blocked.is_none(), v.card.is_none()), ("running", true, true), "{v:?}");
    until("a driver again", || bg.driver_threads() == 1 && bg.parked_runs() == 0);
    // the words are the person's: not in the file
    let file = std::fs::read_to_string(bg.file_of("ann", &id).unwrap()).unwrap();
    assert!(!file.contains("staging-pw"), "{file}");
    // a run that is not blocked takes no message
    assert!(r.tell("ann", &work_id(&id), "hello", true).unwrap_err().contains("bg_run_stop"));
    forget_user(&d, "ann");
}

#[test]
fn allow_releases_a_block_and_deny_refuses_it_both_through_the_existing_card_answer() {
    let (d, st, bg, w) = setup("blockcard");
    let r = RealWork::new(&d);
    for allow in [true, false] {
        let id = bg.start(spec(&w, "x")).unwrap();
        let f = st.made.lock().unwrap().remove(0);
        let agent = agent_is_blocked(&bg, &f, &id, "failed_dependency");
        until("blocked", || view(&bg, &id).state == "blocked");
        let q = r.answer_card("ann", &work_id(&id), CARD, allow, false).unwrap();
        assert!(!q.done && q.text.contains("Blocked"), "the question first, with the reason: {q:?}");
        assert_eq!(view(&bg, &id).state, "blocked");
        let said = r.answer_card("ann", &work_id(&id), CARD, allow, true).unwrap();
        assert!(said.done && (said.text.starts_with("Released") || said.text.starts_with("Refused")), "{said:?}");
        let got = agent.join().unwrap();
        if allow {
            assert!(got.unwrap().contains("go on"));
        } else {
            assert!(got.unwrap_err().contains("refused"));
        }
        assert!(r.answer_card("ann", &work_id(&id), CARD, true, true).is_err(), "answered once only");
        bg.stop("ann", &id).unwrap();
    }
    forget_user(&d, "ann");
}

#[test]
fn a_secret_is_never_typed_to_the_agent_only_allowed_after_the_person_put_it_in_the_vault() {
    let (d, st, bg, w) = setup("secret");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    let agent = agent_is_blocked(&bg, &f, &id, "needs_secret");
    until("blocked", || view(&bg, &id).state == "blocked");
    assert!(view(&bg, &id).card.unwrap().never.is_some(), "marked: only the person's own vault step");
    let e = RealWork::new(&d).tell("ann", &work_id(&id), "hunter2", true).unwrap_err();
    assert!(e.contains("vault") && !e.contains("hunter2"), "{e}");
    assert_eq!(view(&bg, &id).state, "blocked");
    bg.answer("ann", &id, CARD, true).unwrap();
    assert!(agent.join().unwrap().is_ok());
    bg.stop("ann", &id).unwrap();
    forget_user(&d, "ann");
}

#[test]
fn stopping_a_blocked_run_releases_the_sleeping_call_and_reaches_the_loop() {
    let (d, st, bg, w) = setup("blockstop");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    let agent = agent_is_blocked(&bg, &f, &id, "other");
    until("parked", || view(&bg, &id).state == "blocked" && bg.parked_runs() == 1);
    bg.stop("ann", &id).unwrap();
    assert!(agent.join().unwrap().unwrap_err().contains("stopped"));
    until("the cancel switch", || f.cancel.load(std::sync::atomic::Ordering::SeqCst));
    f.events.send(RunEvent::Stopped { reason: "asked".into() }).unwrap();
    until("stopped", || view(&bg, &id).state == "stopped");
    assert_eq!((bg.driver_threads(), bg.parked_runs()), (0, 0));
    forget_user(&d, "ann");
}

#[test]
fn a_block_the_loop_reports_as_an_event_is_released_by_a_decision_under_its_id() {
    let (d, st, bg, w) = setup("blockevent");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    f.events.send(RunEvent::Blocked { id: "k1".into(), kind: "needs_tool".into(), reason: "no cargo in the toolbox".into(), need: "an image with cargo".into() }).unwrap();
    until("blocked and parked", || view(&bg, &id).state == "blocked" && bg.parked_runs() == 1);
    assert_eq!(view(&bg, &id).blocked.unwrap().kind, "needs_tool");
    let e = bg.unblock("ann", &id, "try this").unwrap_err();
    assert!(e.contains("allow or deny"), "{e}");
    bg.answer("ann", &id, "k1", true).unwrap();
    assert_eq!(f.decisions.recv_timeout(Duration::from_secs(5)).unwrap(), ("k1".to_string(), Verdict::Approve));
    f.events.send(RunEvent::Decision { id: "k1".into(), name: "report_blocked".into(), approved: true, by: "user".into() }).unwrap();
    until("running", || view(&bg, &id).state == "running" && view(&bg, &id).blocked.is_none());
    bg.stop("ann", &id).unwrap();
    forget_user(&d, "ann");
}

#[test]
fn a_run_blocked_when_the_core_restarted_ends_interrupted_and_keeps_the_reason() {
    let (d, st, bg, w) = setup("blockrestart");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    let agent = agent_is_blocked(&bg, &f, &id, "needs_answer");
    until("blocked", || view(&bg, &id).state == "blocked");
    until("parked", || bg.parked_runs() == 1);
    let gate = bg.gate_of("ann", &id).expect("the sleeping call's gate");
    let f = bg.file_of("ann", &id).unwrap();
    let t = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, t.replace(&crate::work_chat::boot(), "an-older-boot")).unwrap();
    bg.lose_threads();
    let again = BgRuns::open(&d);
    again.sync("ann");
    let v = again.get("ann", &id).unwrap();
    assert_eq!(v.state, "interrupted", "{v:?}");
    assert!(v.line.contains("blocked") && v.line.contains("staging password"), "{}", v.line);
    assert_eq!(v.blocked.map(|b| b.kind), Some("needs_answer".to_string()), "the reason survives the restart");
    assert!(v.card.is_none());
    gate.cancel();
    assert!(agent.join().unwrap().is_err(), "the sleeping call of the lost run is released");
    forget_user(&d, "ann");
}

#[test]
fn the_workspace_list_counts_waiting_and_blocked_runs_with_the_reason() {
    use iyakki_core_api::workspaces::Workspaces;
    let (d, st, bg, w) = setup("wslist");
    let id = bg.start(spec(&w, "x")).unwrap();
    let f = st.made.lock().unwrap().remove(0);
    let _agent = agent_is_blocked(&bg, &f, &id, "refused");
    until("blocked", || view(&bg, &id).state == "blocked");
    let ws = crate::workspaces::AgentWorkspaces::new(&d);
    let l = ws.list("ann");
    assert_eq!(l.len(), 1, "{l:?}");
    assert_eq!((l[0].waiting_runs, l[0].blocked_runs), (1, 1));
    assert!(l[0].blocked_reason.as_deref().unwrap().starts_with("refused: the build needs"), "{:?}", l[0].blocked_reason);
    assert_eq!(l[0].state, iyakki_core_api::workspaces::WorkspaceState::Waiting);
    assert!(l[0].waiting_for.as_deref().unwrap().contains("Blocked (refused)"));
    // the chat tool's row says it
    let row = crate::devmode::bgtools::call_row_for_test(&view(&bg, &id));
    assert!(row.contains("BLOCKED (refused)") && row.contains("needs: the password in the vault"), "{row}");
    bg.stop("ann", &id).unwrap();
    forget_user(&d, "ann");
}

#[test]
fn at_most_sixteen_runs_wait_parked() {
    let (d, st, bg, w) = setup("waitcap");
    let mut fakes = Vec::new();
    for i in 0..MAX_WAITING {
        let id = bg.start(spec(&w, "x")).unwrap();
        let f = st.made.lock().unwrap().remove(0);
        f.events.send(RunEvent::Approval { id: format!("c{i}"), name: "write_file".into(), summary: "w".into(), detail: String::new() }).unwrap();
        until("parked", || bg.parked_runs() == i + 1);
        assert_eq!(view(&bg, &id).state, "needs_approval");
        fakes.push(f);
    }
    assert_eq!(bg.slots_used("ann"), 0);
    let e = bg.start(spec(&w, "x")).unwrap_err();
    assert!(e.contains("wait for you"), "{e}");
    forget_user(&d, "ann");
}

#[test]
fn what_a_loop_says_while_its_run_waits_is_not_lost_an_end_a_crash_and_a_usage_line_are_seen_by_the_next_look() {
    let (d, st, bg, w) = setup("parkedevents");
    let ids: Vec<String> = (0..3).map(|_| bg.start(spec(&w, "x")).unwrap()).collect();
    let fakes: Vec<Fake> = st.made.lock().unwrap().drain(..).collect();
    for (i, f) in fakes.iter().enumerate() {
        f.events.send(RunEvent::Approval { id: format!("c{i}"), name: "write_file".into(), summary: "w".into(), detail: String::new() }).unwrap();
    }
    until("all parked", || bg.parked_runs() == 3);
    // 0: the loop ends while the card waits; 1: usage; 2: the loop's thread is gone (its end of the channel dropped)
    fakes[0].events.send(RunEvent::Failed { error: "the model refused".into() }).unwrap();
    fakes[1].events.send(RunEvent::Usage { tokens: 42, cost_cents: 3.0, files: 0, seconds: 1 }).unwrap();
    let mut it = fakes.into_iter();
    let (_f0, _f1, f2) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
    drop(f2);
    until("a look sees all three", || {
        bg.sync("ann");
        view(&bg, &ids[0]).state == "failed" && view(&bg, &ids[1]).tokens == 42 && view(&bg, &ids[2]).state == "failed"
    });
    assert_eq!(view(&bg, &ids[1]).state, "needs_approval", "the usage line did not answer the card");
    until("run 1 parked again", || bg.parked_runs() == 1);
    assert!(view(&bg, &ids[2]).line.contains("without a result"), "{:?}", view(&bg, &ids[2]));
    forget_user(&d, "ann");
}
