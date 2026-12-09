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
