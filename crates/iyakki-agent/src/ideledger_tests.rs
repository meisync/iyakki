//! Tests of the AI IDE's ledger wiring (F-IDE-63, F-IDE-64, F-IDE-65), lane I 2026-12-02.
use super::*;
use iyakki_shared::featureledger::{fold, MemStore, StateName};
use iyakki_shared::featureledger_auto::{record_start, StartInfo};

#[derive(Default)]
struct FakeGit {
    branches: Vec<String>,
}

impl GitProbe for FakeGit {
    fn cherry(&self, _u: &str, _b: &str) -> Result<String, String> {
        Ok("+ abc\n".into())
    }
    fn commit_wip(&self, _b: &str, _m: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn branches(&self) -> Result<Vec<String>, String> {
        Ok(self.branches.clone())
    }
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-ideledger-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn running(store: &MemStore, id: &str, boot: &str, agent: &str) {
    record_start(store, &StartInfo { feature: id.into(), title: format!("{id} title"), summary: "s".into(), branch: format!("b/{id}"), base: None, agent_kind: agent.into(), model: None, session: Some("sess-1".into()), boot: boot.into() }, 10).unwrap();
}

#[test]
fn the_boot_id_is_read_trimmed_and_a_missing_file_is_one_fixed_word() {
    let d = tmpdir("boot");
    std::fs::write(d.join("id"), "1234-abcd\n").unwrap();
    assert_eq!(read_boot_id(&d.join("id")), "1234-abcd");
    assert_eq!(read_boot_id(&d.join("none")), "unknown-boot");
    std::fs::write(d.join("empty"), "\n").unwrap();
    assert_eq!(read_boot_id(&d.join("empty")), "unknown-boot");
    assert!(!boot_id().is_empty());
}

#[test]
fn the_cause_is_an_update_a_crash_or_a_plain_reboot() {
    assert_eq!(cause_of(false, true), "update");
    assert_eq!(cause_of(true, false), "crash or power cut");
    assert_eq!(cause_of(false, false), "reboot");
    assert_eq!(cause_of(true, true), "update", "an applied update is the stated reason even after an unclean session");
}

#[test]
fn the_first_open_imports_once_and_a_restart_marks_running_tasks_interrupted_and_fills_the_card() {
    let d = tmpdir("open");
    let marker = d.join("imported");
    let store = MemStore::new();
    running(&store, "F-1", "old-boot", "copilot");
    running(&store, "F-2", "new-boot", "claude-code");
    let git = FakeGit { branches: vec!["main".into(), "alpha/x".into()] };
    let lanes = "alpha/old\tmerged\tabc123\n";
    let r = open_session(&store, &git, "main", "new-boot", "reboot", Some(lanes), &marker, 100).unwrap();
    assert!(r.first_open && marker.exists());
    assert_eq!(r.import.as_ref().map(|i| i.imported), Some(2), "one lane and one unrecorded branch: {:?}", r.import);
    assert_eq!(r.interrupted, vec!["F-1".to_string()], "only the task of the older boot");
    assert_eq!(r.card.items.len(), 1);
    assert_eq!(r.card.items[0].cause, "reboot");
    assert_eq!(fold(&store.events("F-2").unwrap()).state, Some(StateName::Running), "same boot: still running");
    // the second open imports nothing new and does not mark again, but the card still lists the unanswered one
    let r2 = open_session(&store, &git, "main", "new-boot", "reboot", Some(lanes), &marker, 200).unwrap();
    assert!(!r2.first_open && r2.import.is_none() && r2.interrupted.is_empty());
    assert_eq!(r2.card.items.len(), 1);
}

#[test]
fn a_persons_hook_writes_into_their_own_ledger_under_their_data_folder_and_refuses_a_bad_name() {
    // not inside a repository (a gate's TMPDIR is `<repo>/target/tmp`, where git would answer with the repository's own branch)
    let d = crate::testdir::outside_project("iyakki-ideledger", "hook");
    let ws = d.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let h = crate::tasks_ledger::person_hook(&d, "ada", &ws).expect("a valid account name gets a ledger");
    // not a repository: the upstream falls back to main
    assert_eq!(h.upstream, "main");
    running_in(&*h.store, "task-1");
    let again = crate::tasks_ledger::person_hook(&d, "ada", &ws).unwrap();
    assert_eq!(again.store.features().unwrap(), vec!["task-1".to_string()], "the same person's ledger is read again from disk");
    assert!(crate::tasks_ledger::person_hook(&d, "../evil", &ws).is_none(), "an account name that is not valid gets no ledger");
}

#[test]
fn opening_the_ide_through_the_persons_hook_imports_the_first_time_only() {
    let d = tmpdir("openide");
    let ws = d.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let h = crate::tasks_ledger::person_hook(&d, "ada", &ws).unwrap();
    let r = h.open_ide(Some("alpha/old\tmerged\tabc123\n"), 10).unwrap();
    assert!(r.first_open && r.import.as_ref().is_some_and(|i| i.imported >= 1), "{r:?}");
    let r2 = h.open_ide(Some("alpha/old\tmerged\tabc123\n"), 20).unwrap();
    assert!(!r2.first_open, "the marker remembers it");
    assert!(LedgerHookNoMarker::open().is_err(), "a hook without a marker refuses in words");
}

struct LedgerHookNoMarker;
impl LedgerHookNoMarker {
    fn open() -> Result<(), String> {
        let h = crate::tasks_ledger::LedgerHook::new(std::sync::Arc::new(MemStore::new()), std::sync::Arc::new(FakeGit::default()), "main", "b");
        h.open_ide(None, 1).map(|_| ())
    }
}

fn running_in(store: &dyn FeatureStore, id: &str) {
    record_start(store, &StartInfo { feature: id.into(), title: "t".into(), summary: "s".into(), branch: "b".into(), base: None, agent_kind: "builtin".into(), model: None, session: None, boot: "x".into() }, 1).unwrap();
}

#[test]
fn the_import_button_imports_again_without_adding_twice() {
    let store = MemStore::new();
    let git = FakeGit { branches: vec!["main".into(), "alpha/x".into()] };
    let a = import_now(&store, &git, "main", Some("alpha/old\tparked\twhy not\n"), 5).unwrap();
    assert_eq!((a.imported, a.already), (2, 0));
    let b = import_now(&store, &git, "main", Some("alpha/old\tparked\twhy not\n"), 6).unwrap();
    assert_eq!((b.imported, b.already), (0, 2));
}

#[test]
fn the_resume_setting_is_off_by_default_names_agents_and_refuses_on_with_nobody() {
    let d = tmpdir("setting");
    let p = d.join("sub/resume.json");
    assert_eq!(load_auto_resume(&p), AutoResume { enabled: false, agents: vec![] });
    assert!(save_auto_resume(&p, &AutoResume { enabled: true, agents: vec![] }).is_err());
    save_auto_resume(&p, &AutoResume { enabled: true, agents: vec!["copilot".into()] }).unwrap();
    assert_eq!(load_auto_resume(&p), AutoResume { enabled: true, agents: vec!["copilot".into()] });
    std::fs::write(&p, "not json").unwrap();
    assert!(!load_auto_resume(&p).enabled, "a broken file is off");
}

// ---- F-IDE-75: the cause of a restart read from the core's own log and the update marker ----

fn unclean_note() -> iyakki_core_api::crashlog::Unclean {
    iyakki_core_api::crashlog::Unclean { boot_id: "old".into(), started: 1, last_line: "x".into(), uptime_s: 5, file: String::new(), audited: true, seen: false, marker: false }
}

#[test]
fn the_restart_cause_comes_from_the_core_log_and_the_update_marker() {
    let d = tmpdir("cause");
    let log = iyakki_core_fake::FakeCrashLog::default();
    let marker = d.join("update-applied");
    assert_eq!(restart_cause(&log, &d, &marker), "reboot", "no note, no marker");
    log.set(|s| s.unclean = Some(unclean_note()));
    assert_eq!(restart_cause(&log, &d, &marker), "crash or power cut");
    // a note the person has already seen is not this restart's news: it falls back to the plain word
    log.set(|s| s.unclean.as_mut().unwrap().seen = true);
    assert_eq!(restart_cause(&log, &d, &marker), "reboot");
    std::fs::write(&marker, "applied\n").unwrap();
    assert_eq!(restart_cause(&log, &d, &marker), "update", "an applied update is the stated reason");
}

#[test]
fn a_persons_hook_carries_the_cause_read_from_the_log_folder_of_the_data_folder() {
    let d = tmpdir("hookcause");
    let ws = d.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let logs = d.join(iyakki_core_api::crashlog::LOG_SUBDIR);
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join("unclean.json"), unclean_note().to_json()).unwrap();
    let h = crate::tasks_ledger::person_hook(&d, "ada", &ws).unwrap();
    assert_eq!(h.cause.as_deref(), Some("crash or power cut"));
    running_in(&*h.store, "task-1");
    // the card of the next open names it
    let r = h.open_ide(None, 10).unwrap();
    assert_eq!(r.card.items[0].cause, "crash or power cut");
}

// ---- F-IDE-82: the update flow writes the marker, the first read in the restarted boot clears it for later boots ----

#[test]
fn an_applied_update_is_the_cause_of_the_next_boot_only_f_ide_82() {
    let d = tmpdir("marker82");
    let log = iyakki_core_fake::FakeCrashLog::default();
    let marker = d.join(UPDATE_MARKER);
    assert!(!update_is_the_cause(&marker, "boot-1"), "no marker, no update");
    mark_update_applied(&d, "boot-1").unwrap();
    assert!(marker.exists(), "the update flow writes the marker in the data folder");
    // the update was applied in this very boot: nothing has restarted yet, so it is not the cause of anything
    assert!(!update_is_the_cause(&marker, "boot-1"));
    assert_eq!(restart_cause_at(&log, &d, &marker, "boot-1"), "reboot");
    assert!(marker.exists(), "the marker stays until the restarted boot has read it");
    // the restarted boot: the card says update, for every person who asks in that boot
    assert_eq!(restart_cause_at(&log, &d, &marker, "boot-2"), "update");
    assert_eq!(restart_cause_at(&log, &d, &marker, "boot-2"), "update", "a second person in the same boot reads the same cause");
    // the next boot: the marker is old news and is cleared
    assert_eq!(restart_cause_at(&log, &d, &marker, "boot-3"), "reboot");
    assert!(!marker.exists(), "cleared once its restart was read");
}

#[test]
fn a_marker_written_by_an_older_build_without_a_boot_id_still_says_update_once() {
    let d = tmpdir("marker82-legacy");
    let log = iyakki_core_fake::FakeCrashLog::default();
    let marker = d.join(UPDATE_MARKER);
    std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
    std::fs::write(&marker, "applied\n").unwrap();
    assert_eq!(restart_cause_at(&log, &d, &marker, "boot-2"), "update");
    assert_eq!(restart_cause_at(&log, &d, &marker, "boot-3"), "reboot");
    assert!(!marker.exists());
}

// ---- the stall of 2026-12-14: opening the AI IDE must not wait for a slow git ----

/// A git whose cherry waits until the test lets it go; the number of calls is kept.
struct SlowGit {
    gate: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    calls: std::sync::atomic::AtomicUsize,
}

impl GitProbe for SlowGit {
    fn cherry(&self, _u: &str, _b: &str) -> Result<String, String> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // never forever: a git that nobody lets go ends after 30 s, so a broken open cannot hang the test run
        let _ = self.gate.lock().unwrap().recv_timeout(std::time::Duration::from_secs(30));
        Ok("+ abc\n".into())
    }
    fn commit_wip(&self, _b: &str, _m: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn branches(&self) -> Result<Vec<String>, String> {
        Ok(vec!["alpha/one".into(), "alpha/two".into()])
    }
}

#[test]
fn opening_the_ide_returns_before_a_slow_git_has_finished_and_the_import_completes_behind_it() {
    let d = tmpdir("slowgit");
    let (tx, rx) = std::sync::mpsc::channel();
    let store = std::sync::Arc::new(MemStore::new());
    let git = std::sync::Arc::new(SlowGit { gate: std::sync::Mutex::new(rx), calls: Default::default() });
    let marker = d.join("imported");
    let h = crate::tasks_ledger::LedgerHook::new(store.clone(), git.clone(), "main", "b1").with_marker(marker.clone()).with_import_wait(std::time::Duration::from_millis(100));
    // git cannot finish before the sends below: an open that returns here, with the import still pending, did not wait for it (no clock needed)
    let r = h.open_ide(Some("alpha/old\tmerged\tabc123\n"), 10).unwrap();
    assert!(r.first_open && r.import_pending, "{r:?}");
    assert!(!marker.exists(), "the marker is written when the import is complete");
    assert!(store.features().unwrap().iter().any(|f| f.contains("old")), "the lane ledger is in at once");
    // let git go: the background import finishes and writes the marker
    tx.send(()).unwrap();
    tx.send(()).unwrap();
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || marker.exists());
    assert!(marker.exists(), "the import finished behind the open");
    assert!(store.features().unwrap().iter().any(|f| f == "lane-alpha--one"));
    let r2 = h.open_ide(None, 20).unwrap();
    assert!(!r2.first_open && !r2.import_pending);
}
