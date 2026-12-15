//! Tests of the ledger's automation (F-IDE-28, 29, 33, 36, 37). Written before the code (docs/development/TDD-RULE.md).
use super::*;
use std::sync::Mutex;

/// A fake git: answers from tables and records every call, so the order of calls can be checked.
#[derive(Default)]
struct FakeGit {
    cherry: Mutex<std::collections::BTreeMap<String, String>>,
    wip: Mutex<Option<Result<Option<String>, String>>>,
    branches: Vec<String>,
    log: Mutex<Vec<String>>,
    /// F-IDE-70/71: what `git log base..branch` and `git show rev:path` answer (`hash<TAB>subject` lines; (rev, path) -> text).
    commits: Mutex<String>,
    files: Mutex<std::collections::BTreeMap<(String, String), String>>,
}

impl GitProbe for FakeGit {
    fn cherry(&self, upstream: &str, branch: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("cherry {upstream} {branch}"));
        self.cherry.lock().unwrap().get(branch).cloned().ok_or_else(|| format!("no branch {branch}"))
    }
    fn commit_wip(&self, branch: &str, message: &str) -> Result<Option<String>, String> {
        self.log.lock().unwrap().push(format!("wip {branch}: {message}"));
        self.wip.lock().unwrap().clone().unwrap_or(Ok(None))
    }
    fn branches(&self) -> Result<Vec<String>, String> {
        Ok(self.branches.clone())
    }
    fn commits(&self, _base: &str, _branch: &str) -> Result<String, String> {
        Ok(self.commits.lock().unwrap().clone())
    }
    fn show_file(&self, rev: &str, path: &str) -> Result<String, String> {
        self.files.lock().unwrap().get(&(rev.to_string(), path.to_string())).cloned().ok_or_else(|| format!("no {path} at {rev}"))
    }
}

fn start(feature: &str, branch: &str) -> StartInfo {
    StartInfo { feature: feature.into(), title: format!("{feature} title"), summary: "does a thing".into(), branch: branch.into(), base: Some("abc".into()), agent_kind: "copilot".into(), model: Some("m".into()), session: Some("s1".into()), boot: "boot-1".into() }
}

// ---- F-IDE-28: git by content ----

#[test]
fn parse_cherry_splits_plus_and_minus_lines() {
    let c = parse_cherry("+ aaa\n- bbb\n+ ccc\n\nnoise\n");
    assert_eq!(c.ahead, vec!["aaa", "ccc"]);
    assert_eq!(c.applied, vec!["bbb"]);
}

#[test]
fn merge_status_from_cherry_by_content() {
    assert_eq!(merge_status_of(&parse_cherry("")), MergeStatus::Open);
    assert_eq!(merge_status_of(&parse_cherry("+ a\n+ b\n- c")), MergeStatus::Ahead(2));
    assert_eq!(merge_status_of(&parse_cherry("- a\n- b")), MergeStatus::Merged { how: "by content (git cherry)".into(), hash: "b".into() });
}

#[test]
fn refresh_merge_appends_only_when_the_status_changed() {
    let store = MemStore::new();
    let git = FakeGit::default();
    git.cherry.lock().unwrap().insert("alpha/x".into(), "+ a".into());
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    assert_eq!(refresh_merge(&store, &git, "F-X-1", "release", 11).unwrap(), Some(MergeStatus::Ahead(1)));
    assert_eq!(refresh_merge(&store, &git, "F-X-1", "release", 12).unwrap(), None, "same status, nothing written");
    git.cherry.lock().unwrap().insert("alpha/x".into(), "- a".into());
    assert!(matches!(refresh_merge(&store, &git, "F-X-1", "release", 13).unwrap(), Some(MergeStatus::Merged { .. })));
    let merges = store.events("F-X-1").unwrap().iter().filter(|e| matches!(e, Event::Merge(_))).count();
    assert_eq!(merges, 2);
}

#[test]
fn a_branch_that_was_ahead_and_now_has_nothing_the_release_lacks_is_merged() {
    // git cherry prints nothing when every commit of the branch is an ancestor of the release (fast-forward or merge commit)
    let store = MemStore::new();
    let git = FakeGit::default();
    git.cherry.lock().unwrap().insert("alpha/x".into(), "+ a".into());
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    refresh_merge(&store, &git, "F-X-1", "release", 11).unwrap();
    git.cherry.lock().unwrap().insert("alpha/x".into(), "".into());
    assert!(matches!(refresh_merge(&store, &git, "F-X-1", "release", 12).unwrap(), Some(MergeStatus::Merged { .. })));
    assert!(matches!(fold(&store.events("F-X-1").unwrap()).merge, MergeStatus::Merged { .. }));
}

#[test]
fn refresh_merge_says_so_when_git_cannot_answer() {
    let store = MemStore::new();
    let git = FakeGit::default(); // knows no branch
    record_start(&store, &start("F-X-1", "alpha/gone"), 10).unwrap();
    let e = refresh_merge(&store, &git, "F-X-1", "release", 11).unwrap_err();
    assert!(e.contains("alpha/gone"), "{e}");
}

#[test]
fn start_opens_the_feature_and_writes_branch_agent_and_running_with_the_boot_id() {
    let store = MemStore::new();
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    let f = fold(&store.events("F-X-1").unwrap());
    assert_eq!(f.title, "F-X-1 title");
    assert_eq!(f.branch.as_ref().unwrap().name, "alpha/x");
    assert_eq!(f.agents.last().unwrap().agent_kind, "copilot");
    assert_eq!(f.state, Some(StateName::Running));
    assert_eq!(f.start, Some(10));
    match store.events("F-X-1").unwrap().last().unwrap() {
        Event::State(s) => assert_eq!(s.boot.as_deref(), Some("boot-1")),
        other => panic!("{other:?}"),
    }
    // a second start does not open it again
    record_start(&store, &start("F-X-1", "alpha/x"), 20).unwrap();
    let opened = store.events("F-X-1").unwrap().iter().filter(|e| matches!(e, Event::Opened(_))).count();
    assert_eq!(opened, 1);
}

#[test]
fn start_refuses_an_empty_branch_and_writes_nothing() {
    let store = MemStore::new();
    let s = start("F-X-1", "  ");
    assert!(record_start(&store, &s, 10).is_err());
    assert!(store.features().unwrap().is_empty());
}

#[test]
fn a_stop_commits_the_work_as_wip_before_it_writes_the_state() {
    let store = MemStore::new();
    let git = FakeGit::default();
    *git.wip.lock().unwrap() = Some(Ok(Some("deadbee".into())));
    git.cherry.lock().unwrap().insert("alpha/x".into(), "+ deadbee".into());
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    record_stop(&store, &git, "F-X-1", "usage_limit", "boot-1", "release", 50).unwrap();
    let log = git.log.lock().unwrap().clone();
    assert!(log[0].starts_with("wip alpha/x: WIP: stopped by usage_limit"), "{log:?}");
    let ev = store.events("F-X-1").unwrap();
    let wip_at = ev.iter().position(|e| matches!(e, Event::Implementation(i) if i.hash.as_deref() == Some("deadbee"))).expect("the WIP commit is recorded");
    let state_at = ev.iter().rposition(|e| matches!(e, Event::State(s) if s.state == "stopped")).expect("the stop is recorded");
    assert!(wip_at < state_at, "the WIP commit is recorded before the stop");
    let f = fold(&ev);
    assert_eq!(f.state, Some(StateName::Stopped));
    assert_eq!(f.stop_reason.as_deref(), Some("usage_limit"));
    assert_eq!(f.merge, MergeStatus::Ahead(1));
}

#[test]
fn a_stop_is_recorded_even_when_the_wip_commit_fails() {
    let store = MemStore::new();
    let git = FakeGit::default();
    *git.wip.lock().unwrap() = Some(Err("index locked".into()));
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    record_stop(&store, &git, "F-X-1", "crash", "boot-1", "release", 50).unwrap();
    let f = fold(&store.events("F-X-1").unwrap());
    assert_eq!(f.state, Some(StateName::Stopped));
    assert!(f.notes.iter().any(|n| n.text.contains("index locked")), "the failure is written down: {:?}", f.notes);
}

#[test]
fn orphans_are_features_with_commits_ahead_and_no_one_working_and_come_first() {
    let store = MemStore::new();
    let git = FakeGit::default();
    for (id, br, cherry) in [("F-A-1", "b/a", "- x"), ("F-B-2", "b/b", "+ y"), ("F-C-3", "b/c", "+ z")] {
        git.cherry.lock().unwrap().insert(br.into(), cherry.into());
        record_start(&store, &start(id, br), 10).unwrap();
    }
    // F-C-3 is still running (has an owner); F-B-2 stopped; F-A-1 is merged
    record_stop(&store, &git, "F-B-2", "crash", "boot-1", "release", 20).unwrap();
    refresh_all(&store, &git, "release", 30);
    let rows = list_rows(&store).unwrap();
    assert_eq!(rows.iter().map(|r| r.feature.id.as_str()).collect::<Vec<_>>(), vec!["F-B-2", "F-A-1", "F-C-3"]);
    assert!(rows[0].orphan && !rows[1].orphan && !rows[2].orphan);
}

// ---- F-IDE-29: decisions and the trail ----

#[test]
fn a_decision_needs_what_and_why_and_is_kept_with_its_links() {
    let store = MemStore::new();
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    assert!(decide(&store, "F-X-1", &DecisionInput { what: "".into(), why: "w".into(), ..Default::default() }, "agent:copilot", 11).is_err());
    assert!(decide(&store, "F-X-1", &DecisionInput { what: "w".into(), why: " ".into(), ..Default::default() }, "agent:copilot", 11).is_err());
    decide(&store, "F-X-1", &DecisionInput { what: "use the release's GIT app".into(), why: "tested".into(), alternatives: vec!["lane's".into()], links: vec!["commit:abc".into()] }, "agent:copilot", 12).unwrap();
    let f = fold(&store.events("F-X-1").unwrap());
    assert_eq!(f.decisions.len(), 1);
    assert_eq!(f.decisions[0].decided_by.as_deref(), Some("agent:copilot"));
    assert_eq!(f.decisions[0].links, vec!["commit:abc"]);
}

#[test]
fn decide_on_an_unknown_feature_is_refused_in_words() {
    let store = MemStore::new();
    let e = decide(&store, "F-NOPE-1", &DecisionInput { what: "a".into(), why: "b".into(), ..Default::default() }, "person", 1).unwrap_err();
    assert!(e.contains("F-NOPE-1") && e.contains("not in the ledger"), "{e}");
}

#[test]
fn commits_test_runs_and_row_changes_are_recorded_as_implementation_events() {
    let store = MemStore::new();
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    record_commit(&store, "F-X-1", "abc1234", "feat: x", &["a.rs".into()], "core", 11).unwrap();
    record_test_run(&store, "F-X-1", "cargo test -p x", "red", 0, 1, "host-a", "core", 12).unwrap();
    record_test_run(&store, "F-X-1", "cargo test -p x", "green", 1, 0, "host-a", "core", 13).unwrap();
    record_row_change(&store, "F-X-1", "F-X-1", (50, 50), (100, 50), "core", 14).unwrap();
    let f = fold(&store.events("F-X-1").unwrap());
    let kinds: Vec<_> = f.implementation.iter().map(|i| i.item.as_str()).collect();
    assert_eq!(kinds, vec!["commit", "test_run", "test_run", "row_change"]);
    assert_eq!(f.implementation[1].phase.as_deref(), Some("red"));
    assert_eq!(f.implementation[2].passed, Some(1));
    assert_eq!(f.implementation[3].impl_after, Some(100));
    assert!(record_test_run(&store, "F-X-1", "c", "blue", 0, 0, "h", "core", 1).is_err(), "only red or green");
}

// ---- F-SDK-7411: the tokens an agent reported ----

#[test]
fn the_tokens_an_agent_reported_are_one_implementation_event_and_a_zero_is_never_written() {
    let store = MemStore::new();
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    record_tokens(&store, "F-X-1", 1500, "task-manager", 20).unwrap();
    let f = fold(&store.events("F-X-1").unwrap());
    let t: Vec<_> = f.implementation.iter().filter(|i| i.item == "tokens").collect();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].extra.get("tokens").and_then(|v| v.as_u64()), Some(1500));
    assert_eq!(t[0].at, 20);
    assert!(record_tokens(&store, "F-X-1", 0, "task-manager", 21).is_err(), "nothing reported is nothing written, never an estimate");
    assert!(record_tokens(&store, "F-NOPE", 5, "task-manager", 21).is_err(), "a feature the ledger does not know");
}

// ---- F-IDE-33: import ----

const LANES: &str = "# comment\nalpha.13/h-x\tmerged\tsquashed as c2c886acc\nlane-b2\tparked\tstopped by the limit\nmac/P-B4\tsuperseded\tredone in lane-pdf\nsite-sync\tsite\tthe public site\nalpha.13/s-y\topen\tstarted ~20:20\nbad\tweird\tx\nnonote\tmerged\t\n";

#[test]
fn lane_ledger_lines_become_features_with_their_merge_status() {
    let store = MemStore::new();
    let r = import_lane_ledger(&store, LANES, 100).unwrap();
    assert_eq!(r.imported, 5);
    assert_eq!(r.skipped.len(), 2, "{:?}", r.skipped);
    assert!(r.skipped.iter().any(|s| s.contains("weird")) && r.skipped.iter().any(|s| s.contains("nonote")));
    let f = fold(&store.events("lane-alpha.13--h-x").unwrap());
    assert_eq!(f.branch.as_ref().unwrap().name, "alpha.13/h-x");
    assert!(matches!(f.merge, MergeStatus::Merged { .. }));
    let p = fold(&store.events("lane-lane-b2").unwrap());
    assert_eq!(p.merge, MergeStatus::Parked { why: "stopped by the limit".into() });
    let s = fold(&store.events("lane-mac--P-B4").unwrap());
    assert!(matches!(s.merge, MergeStatus::Superseded { .. }));
    let o = fold(&store.events("lane-alpha.13--s-y").unwrap());
    assert_eq!(o.state, Some(StateName::Running));
    let site = fold(&store.events("lane-site-sync").unwrap());
    assert_eq!(site.fields.get("kind").map(String::as_str), Some("site"));
}

#[test]
fn importing_twice_adds_nothing_the_second_time() {
    let store = MemStore::new();
    import_lane_ledger(&store, LANES, 100).unwrap();
    let before: usize = store.features().unwrap().iter().map(|f| store.events(f).unwrap().len()).sum();
    let r = import_lane_ledger(&store, LANES, 200).unwrap();
    let after: usize = store.features().unwrap().iter().map(|f| store.events(f).unwrap().len()).sum();
    assert_eq!((r.imported, r.already), (0, 5));
    assert_eq!(before, after);
}

#[test]
fn branches_nobody_recorded_are_imported_with_their_status_from_git() {
    let store = MemStore::new();
    let mut git = FakeGit::default();
    git.branches = vec!["alpha.13/new-one".into(), "alpha.13/old".into()];
    git.cherry.lock().unwrap().insert("alpha.13/new-one".into(), "+ a\n+ b".into());
    git.cherry.lock().unwrap().insert("alpha.13/old".into(), "- a".into());
    import_lane_ledger(&store, "alpha.13/old\tmerged\talready there\n", 1).unwrap();
    let r = import_branches(&store, &git, "release", 2).unwrap();
    assert_eq!(r.imported, 1);
    let f = fold(&store.events("lane-alpha.13--new-one").unwrap());
    assert_eq!(f.merge, MergeStatus::Ahead(2));
}

// ---- F-IDE-36: restart detection and the resume card ----

#[test]
fn work_running_under_an_older_boot_is_recorded_as_interrupted_with_its_place() {
    let store = MemStore::new();
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    record_commit(&store, "F-X-1", "c0ffee1", "feat", &[], "core", 11).unwrap();
    let progress = Event::from_json(&serde_json::json!({"kind":"progress","at":12,"by":"agent","v":"1.0","text":"step 3 of 5"})).unwrap();
    store.append("F-X-1", &progress).unwrap();
    record_start(&store, &start("F-Y-2", "alpha/y"), 10).unwrap();
    record_done(&store, "F-Y-2", "boot-1", 15).unwrap();
    let hit = detect_restart(&store, "boot-2", Some("update"), 100).unwrap();
    assert_eq!(hit, vec!["F-X-1"]);
    let f = fold(&store.events("F-X-1").unwrap());
    assert_eq!(f.state, Some(StateName::Interrupted));
    assert_eq!(f.stop_reason.as_deref(), Some("update"));
    let p = f.place.unwrap();
    assert_eq!(p.branch.as_deref(), Some("alpha/x"));
    assert_eq!(p.last_commit.as_deref(), Some("c0ffee1"));
    assert_eq!(p.session_id.as_deref(), Some("s1"));
    assert_eq!(p.plan_step.as_deref(), Some("step 3 of 5"));
    // nothing more on a second look, and none under the same boot
    assert!(detect_restart(&store, "boot-2", Some("update"), 101).unwrap().is_empty());
    assert_eq!(fold(&store.events("F-Y-2").unwrap()).state, Some(StateName::Done));
}

#[test]
fn the_cause_is_unknown_in_words_when_the_core_does_not_know() {
    let store = MemStore::new();
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    detect_restart(&store, "boot-2", None, 100).unwrap();
    let f = fold(&store.events("F-X-1").unwrap());
    assert_eq!(f.stop_reason.as_deref(), Some("unknown (power cut or crash)"));
}

#[test]
fn the_card_lists_the_interrupted_and_each_choice_does_what_it_says() {
    let store = MemStore::new();
    for (id, br) in [("F-A-1", "b/a"), ("F-B-2", "b/b"), ("F-C-3", "b/c")] {
        record_start(&store, &start(id, br), 10).unwrap();
    }
    detect_restart(&store, "boot-2", Some("reboot"), 100).unwrap();
    let card = resume_card(&store).unwrap();
    assert_eq!(card.items.len(), 3);
    assert_eq!(card.title(), "3 tasks were running when this computer restarted");
    // Not now: nothing is written
    let n0: usize = store.events("F-A-1").unwrap().len();
    apply_choice(&store, &card, &ResumeChoice::NotNow, "person", 110).unwrap();
    assert_eq!(store.events("F-A-1").unwrap().len(), n0);
    // Resume the ticked ones: only F-B-2 is queued, by the person, and nothing starts an agent
    let out = apply_choice(&store, &card, &ResumeChoice::Ticked(vec!["F-B-2".into()]), "person", 111).unwrap();
    assert_eq!(out.queued, vec!["F-B-2"]);
    assert_eq!(fold(&store.events("F-B-2").unwrap()).state, Some(StateName::Queued));
    assert_eq!(fold(&store.events("F-A-1").unwrap()).state, Some(StateName::Interrupted));
    // Leave stopped: the rest become stopped with a reason, and the card is empty afterwards
    let card2 = resume_card(&store).unwrap();
    assert_eq!(card2.items.len(), 2);
    apply_choice(&store, &card2, &ResumeChoice::Leave, "person", 112).unwrap();
    let f = fold(&store.events("F-A-1").unwrap());
    assert_eq!((f.state, f.stop_reason.as_deref()), (Some(StateName::Stopped), Some("left stopped by the person after a restart")));
    assert!(resume_card(&store).unwrap().items.is_empty());
}

#[test]
fn resume_all_queues_every_interrupted_feature_and_never_starts_an_agent() {
    let store = MemStore::new();
    for (id, br) in [("F-A-1", "b/a"), ("F-B-2", "b/b")] {
        record_start(&store, &start(id, br), 10).unwrap();
    }
    detect_restart(&store, "boot-2", Some("crash"), 100).unwrap();
    let card = resume_card(&store).unwrap();
    let out = apply_choice(&store, &card, &ResumeChoice::All, "person", 110).unwrap();
    assert_eq!(out.queued.len(), 2);
    assert!(out.needs_approval, "a resume asks the approvals of a new start");
    let ev = store.events("F-A-1").unwrap();
    match ev.last().unwrap() {
        Event::State(s) => assert_eq!((s.state.as_str(), s.by.as_str()), ("queued", "person")),
        other => panic!("{other:?}"),
    }
}

// ---- F-IDE-37: resume per agent ----

#[test]
fn an_agent_that_keeps_a_session_is_continued_and_one_that_cannot_says_so() {
    let place = Place { session_id: Some("s1".into()), plan_step: Some("step 2".into()), ..Default::default() };
    assert_eq!(resume_mode("claude-code", &place), ResumeMode::ContinueSession { session: "s1".into() });
    assert_eq!(resume_mode("copilot", &place), ResumeMode::ContinueSession { session: "s1".into() });
    assert_eq!(resume_mode("built-in", &place), ResumeMode::ContinueSession { session: "s1".into() });
    match resume_mode("haiku", &place) {
        ResumeMode::FromPlanStep { step, sentence } => {
            assert_eq!(step, "step 2");
            assert!(sentence.contains("cannot continue") && sentence.contains("step 2"), "{sentence}");
        }
        other => panic!("{other:?}"),
    }
    // a session agent without a saved session also falls back, in words
    match resume_mode("copilot", &Place::default()) {
        ResumeMode::FromPlanStep { sentence, .. } => assert!(sentence.contains("no saved session"), "{sentence}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn automatic_resume_is_off_by_default_and_names_the_agents_allowed() {
    let s = AutoResume::default();
    assert!(!s.enabled && s.agents.is_empty());
    let store = MemStore::new();
    record_start(&store, &start("F-A-1", "b/a"), 10).unwrap();
    let mut other = start("F-B-2", "b/b");
    other.agent_kind = "claude-code".into();
    record_start(&store, &other, 10).unwrap();
    detect_restart(&store, "boot-2", Some("update"), 100).unwrap();
    let card = resume_card(&store).unwrap();
    assert!(auto_resume_candidates(&card, &s).is_empty(), "off by default");
    let on = AutoResume { enabled: true, agents: vec!["claude-code".into()] };
    assert_eq!(auto_resume_candidates(&card, &on), vec!["F-B-2"]);
    let on_no_agents = AutoResume { enabled: true, agents: vec![] };
    assert!(auto_resume_candidates(&card, &on_no_agents).is_empty());
}

// ---- the real git, in a temp repository ----

struct Cleanup(std::path::PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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

#[test]
fn the_real_git_sees_a_cherry_picked_branch_as_merged_by_content_and_commits_wip() {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("iyakki-ledger-git-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let _c = Cleanup(dir.clone());
    git(&dir, &["init", "-q", "-b", "release"]);
    // the repository's own identity (CliGit commits with whatever the repository has configured)
    git(&dir, &["config", "user.name", "t"]);
    git(&dir, &["config", "user.email", "t@example.invalid"]);
    std::fs::write(dir.join("a.txt"), "1\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    git(&dir, &["checkout", "-q", "-b", "lane/x"]);
    std::fs::write(dir.join("b.txt"), "2\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "lane work"]);
    let g = CliGit::new(&dir);
    assert_eq!(g.branches().unwrap().iter().filter(|b| b.as_str() == "lane/x").count(), 1);
    assert_eq!(merge_status_of(&parse_cherry(&g.cherry("release", "lane/x").unwrap())), MergeStatus::Ahead(1));
    // the work is cherry-picked onto release: by content it is merged
    let sha = git(&dir, &["rev-parse", "HEAD"]);
    git(&dir, &["checkout", "-q", "release"]);
    // another commit first, so the cherry-pick has another parent and is another commit with the same patch
    std::fs::write(dir.join("d.txt"), "4\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "other"]);
    git(&dir, &["cherry-pick", sha.trim()]);
    assert!(matches!(merge_status_of(&parse_cherry(&g.cherry("release", "lane/x").unwrap())), MergeStatus::Merged { .. }));
    // a dirty tree on the lane: the WIP commit is made, a clean tree makes none
    git(&dir, &["checkout", "-q", "lane/x"]);
    assert_eq!(g.commit_wip("lane/x", "WIP: test").unwrap(), None);
    std::fs::write(dir.join("c.txt"), "3\n").unwrap();
    let h = g.commit_wip("lane/x", "WIP: test").unwrap().expect("a commit was made");
    assert!(h.len() >= 7);
    assert!(git(&dir, &["log", "-1", "--format=%s"]).starts_with("WIP: test"));
}

// ---- F-IDE-70 / F-IDE-71: what a task did is recorded by the core when it ends ----

fn rows_text(rows: &[(&str, &str)]) -> String {
    rows.iter().map(|(id, it)| format!("| {id} | a row about things | P5 | partial | P2 | {it} | needed | t | note |\n")).collect()
}

#[test]
fn the_end_of_a_task_records_each_commit_once_by_hash_f_ide_71() {
    let store = MemStore::new();
    let git = FakeGit::default();
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    // the WIP commit the stop made was recorded under its short hash already
    record_commit(&store, "F-X-1", "bbb2222", "WIP: stopped by the person", &[], "core", 11).unwrap();
    *git.commits.lock().unwrap() = "aaa1111aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\tfeat: one\nbbb2222bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\tWIP: stopped by the person\n".into();
    let r = record_task_facts(&store, &git, "F-X-1", "release", "FEATURES.md", 20).unwrap();
    assert_eq!(r.commits, 1, "the short hash recorded before is the same commit");
    let again = record_task_facts(&store, &git, "F-X-1", "release", "FEATURES.md", 21).unwrap();
    assert_eq!(again.commits, 0, "a second end records nothing twice");
    let f = fold(&store.events("F-X-1").unwrap());
    let commits: Vec<_> = f.implementation.iter().filter(|i| i.item == "commit").collect();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[1].subject.as_deref(), Some("feat: one"));
}

#[test]
fn the_end_of_a_task_records_the_row_changes_of_features_md_f_ide_70() {
    let store = MemStore::new();
    let git = FakeGit::default();
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    git.files.lock().unwrap().insert(("abc".into(), "FEATURES.md".into()), rows_text(&[("F-A-1", "50/30"), ("F-A-2", "10/0"), ("F-A-3", "0/0")]));
    git.files.lock().unwrap().insert(("alpha/x".into(), "FEATURES.md".into()), rows_text(&[("F-A-1", "100/30"), ("F-A-2", "10/0"), ("F-A-3", "0/0"), ("F-A-4", "20/0")]));
    let r = record_task_facts(&store, &git, "F-X-1", "release", "FEATURES.md", 20).unwrap();
    assert_eq!(r.row_changes, 2, "F-A-1 changed, F-A-4 is new (before 0/0); F-A-2 and F-A-3 did not change");
    let f = fold(&store.events("F-X-1").unwrap());
    let rc: Vec<_> = f.implementation.iter().filter(|i| i.item == "row_change").collect();
    assert_eq!(rc[0].row.as_deref(), Some("F-A-1"));
    assert_eq!((rc[0].impl_before, rc[0].impl_after, rc[0].test_before, rc[0].test_after), (Some(50), Some(100), Some(30), Some(30)));
    assert_eq!(rc[1].row.as_deref(), Some("F-A-4"));
    // the same end again writes nothing more
    assert_eq!(record_task_facts(&store, &git, "F-X-1", "release", "FEATURES.md", 21).unwrap().row_changes, 0);
}

#[test]
fn a_task_end_with_git_trouble_says_so_in_a_note_and_never_fails() {
    let store = MemStore::new();
    let git = FakeGit::default(); // no FEATURES.md at any revision
    record_start(&store, &start("F-X-1", "alpha/x"), 10).unwrap();
    let r = record_task_facts(&store, &git, "F-X-1", "release", "FEATURES.md", 20).unwrap();
    assert_eq!((r.commits, r.row_changes), (0, 0));
    assert!(r.notes.iter().any(|n| n.contains("FEATURES.md")), "{:?}", r.notes);
    assert!(record_task_facts(&store, &git, "F-NOPE-1", "release", "FEATURES.md", 20).is_err(), "an unknown feature is an error");
}

// ---- F-IDE-81: the ledger keeps the CLI's own session id, and an external agent without one is not promised a continued session ----

#[test]
fn the_cli_session_id_is_recorded_once_and_the_card_then_continues_it_f_ide_81() {
    let store = MemStore::new();
    record_start(&store, &StartInfo { feature: "task-9".into(), title: "T".into(), summary: "s".into(), branch: "b/9".into(), base: None, agent_kind: "claude-code".into(), model: Some("m".into()), session: Some("task-9".into()), boot: "b1".into() }, 10).unwrap();
    // the task's own name is not a session any CLI knows: the card does not promise one
    detect_restart(&store, "b2", Some("reboot"), 20).unwrap();
    let before = resume_card(&store).unwrap();
    assert!(matches!(&before.items[0].mode, ResumeMode::FromPlanStep { sentence, .. } if sentence.contains("no saved session")), "{:?}", before.items[0].mode);
    // the CLI reported its id: it is written once, under the same agent and model
    assert!(record_cli_session(&store, "task-9", "7d0c-uuid", 30).unwrap());
    let n = store.events("task-9").unwrap().len();
    assert!(!record_cli_session(&store, "task-9", "7d0c-uuid", 31).unwrap(), "the same id again writes nothing");
    assert_eq!(store.events("task-9").unwrap().len(), n);
    let f = fold(&store.events("task-9").unwrap());
    let a = f.agents.last().unwrap();
    assert_eq!((a.agent_kind.as_str(), a.model.as_deref(), a.session.as_deref()), ("claude-code", Some("m"), Some("7d0c-uuid")));
    // a restart under a new boot: the place holds the CLI id and the card continues it
    record_start(&store, &StartInfo { feature: "task-9".into(), title: "T".into(), summary: "s".into(), branch: "b/9".into(), base: None, agent_kind: "claude-code".into(), model: Some("m".into()), session: Some("7d0c-uuid".into()), boot: "b2".into() }, 40).unwrap();
    detect_restart(&store, "b3", Some("update"), 50).unwrap();
    assert_eq!(resume_card(&store).unwrap().items[0].mode, ResumeMode::ContinueSession { session: "7d0c-uuid".into() });
    // a feature that is not in the ledger and an empty id are refused in words
    assert!(record_cli_session(&store, "task-none", "x", 60).is_err());
    assert!(record_cli_session(&store, "task-9", "  ", 60).unwrap_err().contains("empty"));
}

// ---- the stall of 2026-12-14: a repository with thousands of branches must not cost thousands of `git cherry` calls ----

/// A git with many branches that counts its cherry calls; the branches named in `ancestors` are answered by one `merged_into` call.
struct ManyGit {
    names: Vec<String>,
    ancestors: Vec<String>,
    cherry_calls: std::sync::atomic::AtomicUsize,
    merged_calls: std::sync::atomic::AtomicUsize,
}

impl ManyGit {
    fn new(n: usize, ancestors: usize) -> ManyGit {
        let names: Vec<String> = (0..n).map(|i| format!("lane/b{i}")).collect();
        ManyGit { ancestors: names.iter().take(ancestors).cloned().collect(), names, cherry_calls: Default::default(), merged_calls: Default::default() }
    }
}

impl GitProbe for ManyGit {
    fn cherry(&self, _u: &str, _b: &str) -> Result<String, String> {
        self.cherry_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok("+ abc\n".into())
    }
    fn commit_wip(&self, _b: &str, _m: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn branches(&self) -> Result<Vec<String>, String> {
        Ok(self.names.clone())
    }
    fn merged_into(&self, _u: &str) -> Result<Vec<(String, String)>, String> {
        self.merged_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(self.ancestors.iter().map(|b| (b.clone(), "c0ffee".to_string())).collect())
    }
}

#[test]
fn one_import_pass_runs_at_most_the_capped_number_of_cherry_calls_and_says_how_many_are_left() {
    let store = MemStore::new();
    let git = ManyGit::new(250, 0);
    let r = import_branches(&store, &git, "main", 1).unwrap();
    assert_eq!(git.cherry_calls.load(std::sync::atomic::Ordering::SeqCst), CHERRY_CAP);
    assert_eq!(r.imported, CHERRY_CAP);
    assert_eq!(r.left, 250 - CHERRY_CAP);
    // the next pass imports the next ones, and the last one leaves none
    let r2 = import_branches(&store, &git, "main", 2).unwrap();
    assert_eq!((r2.imported, r2.already, r2.left), (CHERRY_CAP, CHERRY_CAP, 250 - 2 * CHERRY_CAP));
    let r3 = import_branches(&store, &git, "main", 3).unwrap();
    assert_eq!((r3.imported, r3.left), (250 - 2 * CHERRY_CAP, 0));
}

#[test]
fn a_branch_that_is_an_ancestor_of_the_upstream_is_merged_without_a_cherry_call() {
    let store = MemStore::new();
    let git = ManyGit::new(300, 280);
    let r = import_branches(&store, &git, "main", 1).unwrap();
    assert_eq!(git.merged_calls.load(std::sync::atomic::Ordering::SeqCst), 1, "one git call for every ancestor");
    assert_eq!(git.cherry_calls.load(std::sync::atomic::Ordering::SeqCst), 20, "only the other branches are asked one by one");
    assert_eq!((r.imported, r.left), (300, 0));
    let f = fold(&store.events(&lane_feature_id("lane/b0")).unwrap());
    assert!(matches!(f.merge, MergeStatus::Merged { .. }), "{:?}", f.merge);
}

#[test]
fn a_branch_that_failed_in_a_pass_is_not_asked_again_by_the_same_import_all() {
    struct Failing(ManyGit);
    impl GitProbe for Failing {
        fn cherry(&self, u: &str, b: &str) -> Result<String, String> {
            if b == "lane/b0" {
                self.0.cherry_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return Err("broken ref".into());
            }
            self.0.cherry(u, b)
        }
        fn commit_wip(&self, b: &str, m: &str) -> Result<Option<String>, String> {
            self.0.commit_wip(b, m)
        }
        fn branches(&self) -> Result<Vec<String>, String> {
            self.0.branches()
        }
    }
    let store = MemStore::new();
    let git = Failing(ManyGit::new(150, 0));
    let r = import_branches_all(&store, &git, "main", 1).unwrap();
    assert_eq!((r.imported, r.left, r.skipped.len()), (149, 0, 1));
}
