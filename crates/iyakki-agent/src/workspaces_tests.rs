//! The background workspaces of the core (F-IDE-162), written first (docs/development/TDD-RULE.md). The agent loop is a FAKE (a run handle the test
//! drives event by event) but the folders are real temp folders and the processes are real jobs (`sleep 600` under a guard that stops them when the test
//! ends, however it ends). Proved: two workspaces of one person run at the same time and their ledgers, cards, counters and budgets do not mix; a stop ends
//! the runs of ONE workspace and every process it started and leaves the other alone; a pause stops the run where it is; one workspace cannot claim a
//! folder that is (or links into) another's.

use super::*;
use crate::bgruns::{BgRuns, Spec, Starter};
use crate::jobs::{Cmd, Jobs};
use iyakki_core_api::workspaces::WorkspaceState as S;
use iyakki_shared::agent::{RunEvent, RunHandle, Verdict};
use iyakki_shared::strategy::Strategy;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;

fn dir(tag: &str) -> PathBuf {
    crate::testdir::outside_project("iyakki-ws", tag)
}

struct Fake {
    events: Sender<RunEvent>,
    decisions: Receiver<(String, Verdict)>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Default)]
struct FakeStarter {
    made: Mutex<Vec<(String, Fake)>>,
}

impl Starter for FakeStarter {
    fn start(&self, spec: &Spec, _id: &str) -> Result<RunHandle, String> {
        let (etx, erx) = channel();
        let (dtx, drx) = channel();
        let h = RunHandle::from_parts(erx, dtx);
        self.made.lock().unwrap().push((spec.workspace.clone(), Fake { events: etx, decisions: drx, cancel: h.cancel_flag() }));
        Ok(h)
    }
}

/// The processes a test starts: stopped in `Drop`, so a failed assert, a panic or a kill leaves nothing running.
struct Rig {
    data: PathBuf,
    st: Arc<FakeStarter>,
    bg: Arc<BgRuns>,
    reg: Arc<AgentWorkspaces>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let jobs = Jobs::new(&self.data.join("jobs"));
        if let Ok(owners) = std::fs::read_dir(self.data.join("jobs")) {
            for o in owners.flatten() {
                let owner = o.file_name().to_string_lossy().to_string();
                for j in jobs.list(&owner).into_iter().filter(|j| j.running()) {
                    let _ = jobs.stop(&owner, &j.id, Duration::from_millis(200));
                }
            }
        }
    }
}

fn rig(tag: &str) -> Rig {
    let data = dir(tag);
    let st = Arc::new(FakeStarter::default());
    let bg = BgRuns::open(&data);
    bg.set_starter(st.clone());
    Rig { reg: AgentWorkspaces::new(&data), data, st, bg }
}

fn spec(name: &str, folder: &Path, goal: &str) -> Spec {
    Spec { user: "ann".into(), workspace: name.into(), folder: folder.to_path_buf(), goal: goal.into(), agent: "builtin".into(), host: "local".into(), strategy: Strategy::Manual }
}

impl Rig {
    fn fake(&self, name: &str) -> std::sync::MutexGuard<'_, Vec<(String, Fake)>> {
        let _ = name;
        self.st.made.lock().unwrap()
    }
    fn send(&self, name: &str, ev: RunEvent) {
        let g = self.fake(name);
        g.iter().find(|(n, _)| n == name).unwrap().1.events.send(ev).unwrap();
    }
    fn job(&self, name: &str, folder: &Path) -> String {
        let jobs = Jobs::new(&self.data.join("jobs"));
        jobs.start("ann", &crate::jobs::Spec { label: format!("{name} sleeper"), cmd: Cmd::Shell("sleep 600".into()), cwd: folder.to_path_buf(), workspace: name.into() }, &|_| Ok(())).unwrap().id
    }
    fn job_running(&self, id: &str) -> bool {
        Jobs::new(&self.data.join("jobs")).get("ann", id).unwrap().running()
    }
    fn state_of(&self, who: &str, name: &str) -> Option<iyakki_core_api::WorkspaceInfo> {
        self.reg.list(who).into_iter().find(|w| w.name == name)
    }
    fn until(&self, name: &str, what: &str, f: impl Fn(&iyakki_core_api::WorkspaceInfo) -> bool) -> iyakki_core_api::WorkspaceInfo {
        iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match self.state_of("ann", name) {
            Some(w) if f(&w) => Ok(w),
            other => Err(format!("{what}: {other:?}")),
        })
    }
}

fn approval(id: &str, summary: &str) -> RunEvent {
    RunEvent::Approval { id: id.into(), name: "write_file".into(), summary: summary.into(), detail: String::new() }
}

#[test]
fn two_workspaces_run_at_the_same_time_and_their_ledgers_cards_counters_and_budgets_do_not_mix() {
    let r = rig("two");
    let (a, b) = (dir("two-alpha"), dir("two-bravo"));
    let ida = r.bg.start(spec("alpha", &a, "tidy alpha")).unwrap();
    let idb = r.bg.start(spec("bravo", &b, "tidy bravo")).unwrap();
    let list = r.reg.list("ann");
    assert_eq!(list.len(), 2, "{list:?}");
    assert!(list.iter().all(|w| w.state == S::Running && w.running_runs == 1), "both go at once: {list:?}");
    assert_eq!(r.state_of("ann", "alpha").unwrap().folder, std::fs::canonicalize(&a).unwrap().to_string_lossy());
    // the person looks at bravo; alpha goes on and asks for a card; bravo asks for a card with the SAME card id
    // (a run that waits for a card is parked and reads no more events until it is answered, F-IDE-163: the usage comes first, as a loop sends it)
    r.send("alpha", RunEvent::Usage { tokens: 1000, cost_cents: 5.0, files: 1, seconds: 1 });
    r.send("bravo", RunEvent::Usage { tokens: 7, cost_cents: 1.0, files: 0, seconds: 1 });
    r.until("alpha", "alpha usage first", |w| w.tokens == 1000);
    r.until("bravo", "bravo usage first", |w| w.tokens == 7);
    r.send("alpha", approval("c1", "write a.txt in alpha"));
    r.send("bravo", approval("c1", "run cargo in bravo"));
    let wa = r.until("alpha", "alpha waits", |w| w.state == S::Waiting);
    let wb = r.until("bravo", "bravo waits", |w| w.state == S::Waiting);
    assert_eq!(wa.waiting_for.as_deref(), Some("write a.txt in alpha"));
    assert_eq!(wb.waiting_for.as_deref(), Some("run cargo in bravo"));
    // budgets are each their own
    let wa = r.until("alpha", "alpha usage", |w| w.tokens == 1000);
    let wb = r.until("bravo", "bravo usage", |w| w.tokens == 7);
    assert_eq!((wa.cost_cents, wb.cost_cents), (5, 1));
    // the person answers ALPHA's card: only alpha's run hears it, bravo still waits
    r.bg.answer("ann", &ida, "c1", true).unwrap();
    {
        let g = r.fake("alpha");
        let alpha = &g.iter().find(|(n, _)| n == "alpha").unwrap().1;
        let heard = alpha.decisions.recv_timeout(iyakki_testkit::BUDGET).expect("alpha's run hears its answer");
        assert_eq!(heard, ("c1".to_string(), Verdict::Approve));
        let bravo = &g.iter().find(|(n, _)| n == "bravo").unwrap().1;
        assert!(bravo.decisions.try_recv().is_err(), "bravo's run heard nothing of alpha's answer");
    }
    assert_eq!(r.state_of("ann", "bravo").unwrap().state, S::Waiting);
    // the loop of alpha takes the answer and goes on (the fake sends what the real loop sends)
    r.send("alpha", RunEvent::Decision { id: "c1".into(), name: "write_file".into(), approved: true, by: "user".into() });
    r.until("alpha", "alpha goes on", |w| w.state == S::Running && w.waiting_for.is_none());
    // a card id that only the other workspace's run holds is refused for this run
    assert!(r.bg.answer("ann", &idb, "c9", true).unwrap_err().contains("not waiting"));
    // the work ledger holds each workspace's items apart
    let ledger = crate::work_ledger::for_user(&r.data, "ann").unwrap();
    let in_alpha: Vec<String> = ledger.items(Some("alpha"), 50).into_iter().map(|i| i.id).collect();
    let in_bravo: Vec<String> = ledger.items(Some("bravo"), 50).into_iter().map(|i| i.id).collect();
    assert_eq!(in_alpha, vec![format!("bg-{ida}")], "{in_alpha:?}");
    assert_eq!(in_bravo, vec![format!("bg-{idb}")], "{in_bravo:?}");
    assert!(ledger.digest(Some("alpha")).needs_approval.is_empty(), "alpha's card is answered; bravo's card is not in alpha's digest");
    assert_eq!(ledger.digest(Some("bravo")).needs_approval.len(), 1);
    // both end on their own
    r.send("alpha", RunEvent::Final { text: "done".into() });
    r.send("bravo", RunEvent::Failed { error: "the build broke".into() });
    assert_eq!(r.until("alpha", "alpha done", |w| w.state == S::Done).running_runs, 0);
    assert_eq!(r.until("bravo", "bravo failed", |w| w.state == S::Failed).running_runs, 0);
    crate::work_ledger::forget_user(&r.data, "ann");
}

#[test]
fn a_stop_ends_the_runs_and_every_process_of_one_workspace_and_leaves_the_other_alone() {
    let r = rig("stop");
    let (a, b) = (dir("stop-alpha"), dir("stop-bravo"));
    r.bg.start(spec("alpha", &a, "g")).unwrap();
    r.bg.start(spec("bravo", &b, "g")).unwrap();
    let (ja1, ja2, jb) = (r.job("alpha", &a), r.job("alpha", &a), r.job("bravo", &b));
    assert_eq!(r.until("alpha", "two jobs", |w| w.running_jobs == 2).running_runs, 1);
    let said = r.reg.stop("ann", "alpha").unwrap();
    assert!(said.contains("1 run") && said.contains("2 processes"), "{said}");
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if !r.job_running(&ja1) && !r.job_running(&ja2) { Ok(()) } else { Err("alpha's processes still run".into()) });
    assert!(r.job_running(&jb), "bravo's process is not touched");
    {
        let g = r.fake("");
        iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if g.iter().find(|(n, _)| n == "alpha").unwrap().1.cancel.load(std::sync::atomic::Ordering::SeqCst) { Ok(()) } else { Err("alpha's loop was not asked to stop".into()) });
        assert!(!g.iter().find(|(n, _)| n == "bravo").unwrap().1.cancel.load(std::sync::atomic::Ordering::SeqCst), "bravo's loop was not asked to stop");
    }
    r.send("alpha", RunEvent::Stopped { reason: "stopped by the person".into() });
    let w = r.until("alpha", "alpha over", |w| w.running_runs == 0);
    assert_eq!((w.state, w.running_jobs), (S::Done, 0));
    assert!(w.line.contains("stopped"), "{}", w.line);
    assert_eq!(r.state_of("ann", "bravo").unwrap().state, S::Running);
    // words, never silence: an unknown workspace, another person's, and a name two workspaces share
    assert!(r.reg.stop("ann", "nowhere").unwrap_err().contains("no workspace"));
    assert!(r.reg.stop("bob", "bravo").unwrap_err().contains("no workspace"), "another person's workspace is not found");
    assert!(r.job_running(&jb));
    let c = dir("stop-clone");
    r.bg.start(spec("bravo", &c, "g")).unwrap();
    let e = r.reg.stop("ann", "bravo").unwrap_err();
    assert!(e.contains("2 workspaces") && e.contains("whole folder path"), "{e}");
    assert!(r.reg.stop("ann", &std::fs::canonicalize(&c).unwrap().to_string_lossy()).is_ok(), "the whole folder path names one of them");
    assert!(r.job_running(&jb), "the stop of bravo's clone left bravo's own process running");
}

#[test]
fn a_pause_stops_the_run_where_it_is_and_says_so_and_a_run_that_is_over_cannot_be_paused() {
    let r = rig("pause");
    let b = dir("pause-bravo");
    let id = r.bg.start(spec("bravo", &b, "g")).unwrap();
    let jb = r.job("bravo", &b);
    let said = r.reg.pause("ann", "bravo").unwrap();
    assert!(said.contains("1 run") && said.contains("processes keep going"), "{said}");
    r.send("bravo", RunEvent::Stopped { reason: "paused".into() });
    let w = r.until("bravo", "paused", |w| w.state == S::Paused);
    assert!(w.line.contains("paused"), "{}", w.line);
    assert!(r.job_running(&jb), "a pause leaves the processes");
    assert_eq!(r.bg.get("ann", &id).unwrap().state, "paused");
    let e = r.reg.pause("ann", "bravo").unwrap_err();
    assert!(e.contains("nothing") && e.contains("running"), "{e}");
}

#[test]
fn one_workspace_cannot_claim_the_folder_of_another_by_nesting_or_by_a_link() {
    let r = rig("claim");
    let (a, b) = (dir("claim-alpha"), dir("claim-bravo"));
    r.bg.start(spec("alpha", &a, "g")).unwrap();
    r.bg.start(spec("bravo", &b, "g")).unwrap();
    let inner = a.join("inner");
    std::fs::create_dir_all(&inner).unwrap();
    let e = r.bg.start(spec("inner", &inner, "g")).unwrap_err();
    assert!(e.contains("alpha") && e.contains("folder"), "inside alpha's folder: {e}");
    let link = dir("claim-link-parent").join("alias");
    std::os::unix::fs::symlink(&b, &link).unwrap();
    let e = r.bg.start(spec("alias", &link, "g")).unwrap_err();
    assert!(e.contains("bravo") && e.contains("folder"), "a link to bravo's folder: {e}");
    // the same workspace may have a second run in its own folder
    assert!(r.bg.start(spec("alpha", &a, "another goal")).is_ok());
    assert_eq!(r.state_of("ann", "alpha").unwrap().running_runs, 2);
    assert!(r.state_of("ann", "inner").is_none() && r.state_of("ann", "alias").is_none(), "a refused start leaves nothing behind");
}
