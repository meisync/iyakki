//! The ledger's functions run on the real file store (a temporary folder, reopened between steps) and on real git (a temporary
//! repository), not on the in-memory store and a fake git. Written before any row was re-rated (docs/development/TDD-RULE.md).
use super::*;

struct Cleanup(std::path::PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tmp(tag: &str) -> (std::path::PathBuf, Cleanup) {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("iyakki-ledger-real-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    (dir.clone(), Cleanup(dir))
}

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn features_md(rows: &[(&str, &str)]) -> String {
    rows.iter().map(|(id, it)| format!("| {id} | a row | P5 | partial | P2 | {it} | needed | t | n |\n")).collect()
}

/// A repository: `release` with a FEATURES.md, and the lane `lane/x` branched from it.
fn repo(dir: &std::path::Path) -> String {
    git(dir, &["init", "-q", "-b", "release"]);
    std::fs::write(dir.join("FEATURES.md"), features_md(&[("F-A-1", "100/30"), ("F-A-2", "90/0")])).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "base"]);
    let base = git(dir, &["rev-parse", "HEAD"]).trim().to_string();
    git(dir, &["checkout", "-q", "-b", "lane/x"]);
    base
}

fn start(feature: &str, branch: &str, base: &str, boot: &str) -> StartInfo {
    StartInfo { feature: feature.into(), title: "a real task".into(), summary: "runs on real files".into(), branch: branch.into(), base: Some(base.into()), agent_kind: "copilot".into(), model: Some("m".into()), session: Some("task-1".into()), boot: boot.into() }
}

#[test]
fn a_lane_on_real_git_and_a_real_file_store_goes_from_ahead_to_merged_and_survives_a_reopen() {
    let (dir, _c) = tmp("lane");
    let (root, _c2) = tmp("lane-store");
    let base = repo(&dir);
    let g = CliGit::new(&dir);
    let store = FileStore::open(&root).unwrap();
    record_start(&store, &start("F-REAL-1", "lane/x", &base, "boot-1"), 10).unwrap();
    // the agent commits one change and leaves another unsaved; the stop commits it as WIP first
    std::fs::write(dir.join("a.txt"), "1\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "feat: a"]);
    std::fs::write(dir.join("b.txt"), "unsaved\n").unwrap();
    record_stop(&store, &g, "F-REAL-1", "the usage limit", "boot-1", "release", 20).unwrap();
    drop(store);
    let store = FileStore::open(&root).unwrap();
    let f = fold(&store.events("F-REAL-1").unwrap());
    assert_eq!(f.state, Some(StateName::Stopped));
    assert_eq!(f.stop_reason.as_deref(), Some("the usage limit"));
    assert_eq!(f.implementation.iter().filter(|i| i.item == "commit").count(), 1, "the WIP commit is recorded");
    assert_eq!(f.merge, MergeStatus::Ahead(2), "the commit and the WIP commit are ahead of the release");
    assert!(git(&dir, &["log", "-1", "--format=%s"]).starts_with("WIP: stopped by the usage limit"));
    // an unchanged refresh writes nothing
    assert_eq!(refresh_merge(&store, &g, "F-REAL-1", "release", 30).unwrap(), None);
    // the release takes the lane by fast-forward: by content it is merged, and the file says so after another reopen
    git(&dir, &["checkout", "-q", "release"]);
    git(&dir, &["merge", "-q", "--ff-only", "lane/x"]);
    let s = refresh_merge(&store, &g, "F-REAL-1", "release", 40).unwrap();
    assert!(matches!(s, Some(MergeStatus::Merged { .. })), "{s:?}");
    drop(store);
    let again = FileStore::open(&root).unwrap();
    assert!(matches!(fold(&again.events("F-REAL-1").unwrap()).merge, MergeStatus::Merged { .. }));
    // one JSON line per event under the feature's own file
    let text = std::fs::read_to_string(root.join("F-REAL-1.jsonl")).unwrap();
    assert!(text.lines().count() >= 7, "header and the events are lines of the file: {text}");
}

#[test]
fn the_end_of_a_task_reads_its_commits_and_row_changes_from_real_git_once() {
    let (dir, _c) = tmp("facts");
    let (root, _c2) = tmp("facts-store");
    let base = repo(&dir);
    let g = CliGit::new(&dir);
    let store = FileStore::open(&root).unwrap();
    record_start(&store, &start("F-REAL-2", "lane/x", &base, "b1"), 1).unwrap();
    std::fs::write(dir.join("FEATURES.md"), features_md(&[("F-A-1", "100/50"), ("F-A-2", "90/0"), ("F-A-3", "10/0")])).unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "test: raise F-A-1"]);
    let r = record_task_facts(&store, &g, "F-REAL-2", "release", "FEATURES.md", 5).unwrap();
    assert_eq!(r.commits, 1, "{r:?}");
    assert_eq!(r.row_changes, 2, "F-A-1 went 100/30 to 100/50 and F-A-3 is new: {r:?}");
    assert!(r.notes.is_empty(), "{:?}", r.notes);
    drop(store);
    let store = FileStore::open(&root).unwrap();
    let again = record_task_facts(&store, &g, "F-REAL-2", "release", "FEATURES.md", 6).unwrap();
    assert_eq!((again.commits, again.row_changes), (0, 0), "a second end writes nothing twice, after a reopen too");
    let f = fold(&store.events("F-REAL-2").unwrap());
    let change = f.implementation.iter().find(|i| i.item == "row_change" && i.row.as_deref() == Some("F-A-1")).expect("the row change");
    assert_eq!((change.impl_before, change.test_before, change.impl_after, change.test_after), (Some(100), Some(30), Some(100), Some(50)));
    // a decision, a test run and a note are kept in the same file
    decide(&store, "F-REAL-2", &DecisionInput { what: "keep the Test at 50".into(), why: "fakes only".into(), alternatives: vec![], links: vec![] }, "agent", 7).unwrap();
    record_test_run(&store, "F-REAL-2", "cargo test -p x", "green", 3, 0, "mac", "core", 8).unwrap();
    add_note(&store, "F-REAL-2", "checked on a real repository", "agent", 9).unwrap();
    drop(store);
    let f = fold(&FileStore::open(&root).unwrap().events("F-REAL-2").unwrap());
    assert_eq!(f.decisions.len(), 1);
    assert!(f.implementation.iter().any(|i| i.item == "test_run"));
    assert_eq!(f.notes.len(), 1);
}

#[test]
fn a_restart_marks_running_work_interrupted_in_the_real_file_and_the_card_resumes_it() {
    let (dir, _c) = tmp("restart");
    let (root, _c2) = tmp("restart-store");
    let base = repo(&dir);
    let store = FileStore::open(&root).unwrap();
    record_start(&store, &start("F-REAL-3", "lane/x", &base, "boot-1"), 1).unwrap();
    record_start(&store, &start("F-REAL-4", "lane/y", &base, "boot-1"), 1).unwrap();
    record_done(&store, "F-REAL-4", "boot-1", 2).unwrap();
    drop(store);
    // the computer restarts: a new boot id, a new process reading the same folder
    let store = FileStore::open(&root).unwrap();
    assert_eq!(detect_restart(&store, "boot-2", Some("a power cut"), 10).unwrap(), vec!["F-REAL-3".to_string()]);
    assert!(detect_restart(&store, "boot-2", Some("a power cut"), 11).unwrap().is_empty(), "a second call writes nothing new");
    drop(store);
    let store = FileStore::open(&root).unwrap();
    let card = resume_card(&store).unwrap();
    assert_eq!(card.items.len(), 1);
    assert_eq!(card.items[0].feature, "F-REAL-3");
    assert_eq!(card.items[0].cause, "a power cut");
    assert_eq!(card.items[0].place.branch.as_deref(), Some("lane/x"));
    // the session `task-1` is the manager's own label: no CLI can resume it, so the card says it starts again
    assert!(matches!(card.items[0].mode, ResumeMode::FromPlanStep { .. }));
    // the CLI's own id is recorded once, and then the card continues it
    assert!(record_cli_session(&store, "F-REAL-3", "cli-77", 12).unwrap());
    assert!(!record_cli_session(&store, "F-REAL-3", "cli-77", 13).unwrap());
    let outcome = apply_choice(&store, &resume_card(&store).unwrap(), &ResumeChoice::All, "person", 14).unwrap();
    assert_eq!(outcome.queued, vec!["F-REAL-3".to_string()]);
    assert!(outcome.needs_approval);
    drop(store);
    let store = FileStore::open(&root).unwrap();
    assert_eq!(fold(&store.events("F-REAL-3").unwrap()).state, Some(StateName::Queued));
    assert_eq!(fold(&store.events("F-REAL-4").unwrap()).state, Some(StateName::Done), "finished work is not touched");
    assert!(resume_card(&store).unwrap().items.is_empty());
}

#[test]
fn the_real_lane_ledger_file_and_the_real_branches_import_once_into_the_file_store() {
    let (dir, _c) = tmp("import");
    let (root, _c2) = tmp("import-store");
    let (root2, _c3) = tmp("import-store2");
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/development/LANE-LEDGER.txt")).expect("the repository's lane ledger");
    let store = FileStore::open(&root).unwrap();
    let first = import_lane_ledger(&store, &text, 5).unwrap();
    assert!(first.imported > 10, "the lane ledger names many lanes: {first:?}");
    drop(store);
    let store = FileStore::open(&root).unwrap();
    let second = import_lane_ledger(&store, &text, 6).unwrap();
    assert_eq!(second.imported, 0, "importing twice adds nothing, after a reopen too");
    assert_eq!(second.already, first.imported + first.already, "a branch named twice in the file is one feature");
    assert_eq!(store.features().unwrap().len(), first.imported);
    // the branches of a real repository: one ahead, one merged by content
    let base = repo(&dir);
    let _ = base;
    std::fs::write(dir.join("a.txt"), "1\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "lane work"]);
    git(&dir, &["checkout", "-q", "release"]);
    git(&dir, &["checkout", "-q", "-b", "lane/same"]);
    let g = CliGit::new(&dir);
    let fresh = FileStore::open(&root2).unwrap();
    let r = import_branches(&fresh, &g, "release", 7).unwrap();
    assert_eq!(r.imported, 2, "lane/x and lane/same: {r:?}");
    assert_eq!(fold(&fresh.events(&lane_feature_id("lane/x")).unwrap()).merge, MergeStatus::Ahead(1));
    assert_eq!(fold(&fresh.events(&lane_feature_id("lane/same")).unwrap()).merge, MergeStatus::Open);
    assert_eq!(import_branches(&fresh, &g, "release", 8).unwrap().imported, 0);
}

#[test]
fn a_task_graph_written_to_the_real_file_comes_back_as_the_same_layout() {
    let (root, _c) = tmp("graph");
    let store = FileStore::open(&root).unwrap();
    record_planned(&store, "F-REAL-5", "a plan", "four tasks", "go", &[("owner", "lead")], "planner", 1).unwrap();
    for (id, deps) in [("A", vec![]), ("B", vec!["A"]), ("C", vec!["A"]), ("D", vec!["B", "C"])] {
        let e = make("task", 2, "task-manager", json!({"task": id, "title": format!("task {id}"), "depends_on": deps}));
        store.append("F-REAL-5", &e).unwrap();
    }
    // a kind this build does not know, and a field it does not know, stay in the file as they were
    let unknown = Event::from_json(&json!({"kind":"review","at":3,"by":"copilot","v":"1.0","score":7})).unwrap();
    store.append("F-REAL-5", &unknown).unwrap();
    let before = crate::featureledger_dag::layout(&fold(&store.events("F-REAL-5").unwrap()).graph);
    drop(store);
    let store = FileStore::open(&root).unwrap();
    let f = fold(&store.events("F-REAL-5").unwrap());
    let after = crate::featureledger_dag::layout(&f.graph);
    assert_eq!(before, after);
    assert_eq!(after.cols, 3);
    assert_eq!(f.graph.critical_path(), vec!["A", "B", "D"]);
    assert_eq!(f.fields.get("owner").map(String::as_str), Some("lead"));
    let text = std::fs::read_to_string(root.join("F-REAL-5.jsonl")).unwrap();
    assert!(text.lines().any(|l| l.contains("\"review\"") && l.contains("\"score\":7")), "the unknown event is on disk unchanged: {text}");
}
