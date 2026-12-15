//! Tests of the real feature-ledger facet (F-IDE-72), written first (docs/development/TDD-RULE.md): the person's own ledger only, a change asks
//! first and writes nothing before the yes, a secret in typed text is refused, the writer is named by the account, park keeps the reason.
use super::*;
use iyakki_agent_api::{FeatureLedger, LedgerChange};
use iyakki_shared::featureledger::{fold, FeatureStore};
use iyakki_shared::featureledger_auto::{record_start, StartInfo};

// Outside the real home and outside any repository, wherever TMPDIR is: a gate's TMPDIR is `<repo>/target/tmp`, below the user's home, and the person's
// home root is that real `$HOME` here, so a workspace below it was "inside the folders you allowed" and the refusal tests merged instead.
fn tmpdir(tag: &str) -> std::path::PathBuf {
    crate::testdir::outside_home_and_project("iyakki-flf", tag)
}

fn start(d: &std::path::Path, user: &str, id: &str, boot: &str) {
    let store = crate::featuretools::open_person_ledger(d, user).unwrap();
    record_start(&*store, &StartInfo { feature: id.into(), title: format!("{id} title"), summary: "s".into(), branch: format!("b/{id}"), base: None, agent_kind: "claude-code".into(), model: None, session: Some("sess".into()), boot: boot.into() }, 10).unwrap();
}

#[test]
fn a_person_sees_only_their_own_ledger() {
    let d = tmpdir("own");
    start(&d, "ann", "F-A-1", "b1");
    start(&d, "bob", "F-B-1", "b1");
    let f = RealFeatureLedger::new(&d);
    let rows = f.rows("ann").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].id.as_str(), rows[0].branch.as_str(), rows[0].agent.as_str(), rows[0].state.as_str()), ("F-A-1", "b/F-A-1", "claude-code", "running"));
    assert_eq!(f.rows("bob").unwrap()[0].id, "F-B-1");
    assert!(f.rows("../evil").is_err(), "a name that is not an account is refused");
}

#[test]
fn a_change_without_the_yes_is_only_the_question_and_writes_nothing() {
    let d = tmpdir("ask");
    start(&d, "ann", "F-A-1", "b1");
    let f = RealFeatureLedger::new(&d);
    let r = f.change("ann", LedgerChange::Note, "F-A-1", "remember the plan", "", &[], false).unwrap();
    assert!(!r.done && r.text.contains("F-A-1") && !r.text.contains("remember the plan"), "{r:?}");
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    assert!(fold(&store.events("F-A-1").unwrap()).notes.is_empty());
}

#[test]
fn decide_note_and_park_are_written_by_the_account_and_a_decision_needs_its_reason() {
    let d = tmpdir("write");
    start(&d, "ann", "F-A-1", "b1");
    let f = RealFeatureLedger::new(&d);
    assert!(f.change("ann", LedgerChange::Decide, "F-A-1", "use a table", "", &[], true).unwrap_err().contains("why"));
    assert!(f.change("ann", LedgerChange::Decide, "F-A-1", "use a table", "it is simple", &[], true).unwrap().done);
    assert!(f.change("ann", LedgerChange::Note, "F-A-1", "ping me", "", &[], true).unwrap().done);
    assert!(f.change("ann", LedgerChange::Park, "F-A-1", "waiting for the owner", "", &[], true).unwrap().done);
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    let x = fold(&store.events("F-A-1").unwrap());
    assert_eq!(x.decisions[0].decided_by.as_deref(), Some("ann"), "named by the account, not by what the screen says");
    assert_eq!(x.notes.len(), 1);
    assert_eq!(f.rows("ann").unwrap()[0].merge, "parked: waiting for the owner");
    assert!(f.change("ann", LedgerChange::Park, "F-A-1", "", "", &[], true).is_err(), "a park needs its reason");
}

#[test]
fn a_secret_in_the_typed_text_is_refused_and_an_unknown_feature_is_said() {
    let d = tmpdir("secret");
    start(&d, "ann", "F-A-1", "b1");
    let f = RealFeatureLedger::new(&d);
    let key = format!("{}{}", "ghp_", "abcdefghijklmnopqrstuvwxyz0123456789AB");
    assert!(f.change("ann", LedgerChange::Note, "F-A-1", &format!("token {key}"), "", &[], true).is_err());
    assert!(f.change("ann", LedgerChange::Note, "F-NOPE-1", "hello", "", &[], true).unwrap_err().contains("not in the ledger"));
}

#[test]
fn the_card_lists_the_interrupted_and_resume_queues_only_the_named_ones() {
    let d = tmpdir("card");
    start(&d, "ann", "F-A-1", "old");
    start(&d, "ann", "F-A-2", "old");
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    iyakki_shared::featureledger_auto::detect_restart(&*store, "new", Some("reboot"), 20).unwrap();
    let f = RealFeatureLedger::new(&d);
    let card = f.card("ann").unwrap();
    assert_eq!(card.len(), 2);
    assert_eq!(card[0].cause, "reboot");
    assert!(card[0].how.contains("session"), "{}", card[0].how);
    let q = f.change("ann", LedgerChange::Resume, "", "", "", &["F-A-2".into()], false).unwrap();
    assert!(!q.done && q.text.contains("F-A-2"));
    let r = f.change("ann", LedgerChange::Resume, "", "", "", &["F-A-2".into()], true).unwrap();
    assert!(r.done && r.text.contains("Nothing has started"), "{r:?}");
    assert_eq!(fold(&store.events("F-A-2").unwrap()).state, Some(iyakki_shared::featureledger::StateName::Queued));
    assert_eq!(fold(&store.events("F-A-1").unwrap()).state, Some(iyakki_shared::featureledger::StateName::Interrupted), "the other stays");
    let l = f.change("ann", LedgerChange::Leave, "", "", "", &[], true).unwrap();
    assert!(l.done);
    assert_eq!(fold(&store.events("F-A-1").unwrap()).state, Some(iyakki_shared::featureledger::StateName::Stopped));
}

// ---- F-IDE-85, F-IDE-86: the story and the merge/import words, written before `detail`, `merge` and `import` of the real facet

#[test]
fn the_story_holds_summary_decisions_with_reasons_notes_agents_and_is_the_accounts_own() {
    let d = tmpdir("story");
    start(&d, "ann", "F-A-1", "b1");
    start(&d, "bob", "F-B-1", "b1");
    let f = RealFeatureLedger::new(&d);
    f.change("ann", LedgerChange::Decide, "F-A-1", "use a table", "it is simple", &[], true).unwrap();
    f.change("ann", LedgerChange::Note, "F-A-1", "ping me", "", &[], true).unwrap();
    let s = f.detail("ann", "F-A-1").unwrap();
    assert_eq!((s.id.as_str(), s.summary.as_str(), s.branch.as_str()), ("F-A-1", "s", "b/F-A-1"));
    assert_eq!(s.decisions, vec![("use a table".to_string(), "it is simple".to_string(), "ann".to_string())]);
    assert_eq!(s.notes.len(), 1);
    assert!(s.notes[0].contains("ping me"));
    assert!(s.agents.iter().any(|a| a.contains("claude-code")), "{:?}", s.agents);
    assert!(f.detail("ann", "F-B-1").unwrap_err().contains("not in the ledger"), "another account's feature is not here");
    assert!(f.detail("ann", "../x").is_err());
}

#[test]
fn the_graph_of_a_story_is_laid_out_by_the_models_own_layout() {
    let d = tmpdir("graph");
    start(&d, "ann", "F-A-1", "b1");
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    for (id, dep) in [("T1", None), ("T2", Some("T1"))] {
        let mut j = serde_json::json!({"kind": "task", "at": 20, "by": "ann", "v": iyakki_shared::featureledger::SCHEMA_VERSION, "task": id, "title": format!("{id} work"), "state": "running"});
        if let Some(dep) = dep {
            j["depends_on"] = serde_json::json!([dep]);
        }
        store.append("F-A-1", &Event::from_json(&j).unwrap()).unwrap();
    }
    let s = RealFeatureLedger::new(&d).detail("ann", "F-A-1").unwrap();
    assert_eq!(s.nodes.len(), 2, "{:?}", s.nodes);
    let t2 = s.nodes.iter().find(|n| n.id == "T2").unwrap();
    let t1 = s.nodes.iter().find(|n| n.id == "T1").unwrap();
    assert!(t2.col > t1.col, "a task that waited is further right");
    assert_eq!(s.cols, 2);
    assert_eq!(s.edges.len(), 1);
    assert!(!s.plain.is_empty());
}

#[test]
fn merge_and_import_say_in_words_that_the_workspace_part_is_not_built_instead_of_the_generic_refusal() {
    let d = tmpdir("merge");
    start(&d, "ann", "F-A-1", "b1");
    let f = RealFeatureLedger::new(&d);
    let e = f.merge("ann", "F-A-1", true).unwrap_err();
    assert!(e.contains("workspace"), "{e}");
    let e = f.import("ann", true).unwrap_err();
    assert!(e.contains("workspace"), "{e}");
    assert!(f.merge("ann", "F-NOPE-1", true).unwrap_err().contains("not in the ledger"), "an unknown feature is said first");
}

// ---- F-IDE-80: the setting file through the facet

#[test]
fn the_auto_resume_setting_is_off_by_default_asks_first_names_agents_and_is_the_accounts_own() {
    let d = tmpdir("auto");
    start(&d, "ann", "F-A-1", "b1");
    start(&d, "bob", "F-B-1", "b1");
    let f = RealFeatureLedger::new(&d);
    assert!(!f.auto_resume("ann").unwrap().enabled);
    assert!(f.set_auto_resume("ann", true, &[], true).is_err(), "on with nobody named is refused");
    assert!(f.set_auto_resume("ann", true, &["a b".to_string()], true).is_err(), "a name with a space is refused");
    assert!(f.set_auto_resume("ann", true, &["../x".to_string()], true).is_err());
    let q = f.set_auto_resume("ann", true, &["copilot".to_string()], false).unwrap();
    assert!(!q.done && q.text.contains("copilot"));
    assert!(!f.auto_resume("ann").unwrap().enabled, "the question wrote nothing");
    assert!(f.set_auto_resume("ann", true, &["copilot".to_string()], true).unwrap().done);
    assert_eq!(f.auto_resume("ann").unwrap().agents, vec!["copilot".to_string()]);
    assert!(!f.auto_resume("bob").unwrap().enabled, "bob's setting is his own");
    // the file the core reads at the AI IDE's start is the one written
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    assert!(crate::ideledger::load_auto_resume(&store.root().join("auto-resume.json")).enabled);
    assert!(f.set_auto_resume("ann", false, &[], true).unwrap().done);
    assert!(!f.auto_resume("ann").unwrap().enabled);
}

// ---- F-IDE-83: the restart card after sign-in (the core marks what the restart interrupted, then gives the card) ----

#[test]
fn the_restart_card_after_sign_in_marks_the_work_of_an_older_boot_and_names_the_cause() {
    let d = tmpdir("restartcard");
    start(&d, "ann", "F-A-1", "old-boot");
    start(&d, "ann", "F-A-2", "this-boot");
    start(&d, "bob", "F-B-1", "old-boot");
    let f = RealFeatureLedger::new(&d).with_boot("this-boot");
    let card = f.restart_card("ann").unwrap();
    assert_eq!(card.len(), 1, "only the work that ran under an older boot: {card:?}");
    assert_eq!((card[0].feature.as_str(), card[0].cause.as_str()), ("F-A-1", "reboot"));
    // asking again marks nothing twice
    assert_eq!(f.restart_card("ann").unwrap().len(), 1);
    // bob's ledger is bob's: ann's call did not touch it
    assert!(f.card("bob").unwrap().is_empty());
    assert_eq!(f.restart_card("bob").unwrap()[0].feature, "F-B-1");
    // an update applied in the boot before says so
    crate::ideledger::mark_update_applied(&d, "older-boot").unwrap();
    start(&d, "cy", "F-C-1", "old-boot");
    assert_eq!(f.restart_card("cy").unwrap()[0].cause, "update");
}

#[test]
fn the_restart_card_refuses_a_name_that_is_not_an_account_and_a_core_without_a_ledger_says_so() {
    let d = tmpdir("restartcard-refuse");
    assert!(RealFeatureLedger::new(&d).restart_card("../evil").is_err());
    assert_eq!(iyakki_agent_api::NoLedger.restart_card("ann").unwrap_err(), iyakki_agent_api::LEDGER_UNAVAILABLE);
}

// ---- F-IDE-91: what a merge and an import do after the yes (real git in a temporary repository) ----

fn git(d: &std::path::Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).current_dir(d).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// A workspace on `main` with a branch `alpha/x` one commit ahead; the ledger of `ann` knows it as F-A-1 and the core was told the workspace.
fn workspace_with_branch(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let (data, ws) = workspace_with_branch_unregistered(tag);
    // the folders the person allowed: the AI IDE opened this workspace, so it is one of their workspaces (F-IDE-98 checks this at use time)
    iyakki_shared::workspace::Registry::load(&data, "ann").add("ws", &ws).unwrap();
    (data, ws)
}

fn workspace_with_branch_unregistered(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let data = tmpdir(tag);
    let ws = data.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    git(&ws, &["init", "-q", "-b", "main"]);
    std::fs::write(ws.join("a.txt"), "one\n").unwrap();
    git(&ws, &["add", "-A"]);
    git(&ws, &["commit", "-q", "-m", "init"]);
    git(&ws, &["checkout", "-q", "-b", "alpha/x"]);
    std::fs::write(ws.join("b.txt"), "feature\n").unwrap();
    git(&ws, &["add", "-A"]);
    git(&ws, &["commit", "-q", "-m", "the feature"]);
    git(&ws, &["checkout", "-q", "main"]);
    let store = crate::featuretools::open_person_ledger(&data, "ann").unwrap();
    record_start(&*store, &StartInfo { feature: "F-A-1".into(), title: "the feature".into(), summary: "s".into(), branch: "alpha/x".into(), base: None, agent_kind: "claude-code".into(), model: None, session: None, boot: "b1".into() }, 10).unwrap();
    crate::ideledger::remember_workspace(store.root(), &ws).unwrap();
    (data, ws)
}

#[test]
fn a_merge_asks_first_then_merges_the_ledgers_branch_into_the_checked_out_branch_and_says_merged() {
    let (data, ws) = workspace_with_branch("merge91");
    let f = RealFeatureLedger::new(&data);
    let q = f.merge("ann", "F-A-1", false).unwrap();
    assert!(!q.done, "{q:?}");
    assert!(!ws.join("b.txt").exists(), "the question changed nothing");
    let r = f.merge("ann", "F-A-1", true).unwrap();
    assert!(r.done && r.text.contains("alpha/x") && r.text.contains("main"), "{r:?}");
    assert!(ws.join("b.txt").is_file(), "the feature's file is on main now");
    assert!(git(&ws, &["status", "--porcelain"]).trim().is_empty());
    assert!(f.rows("ann").unwrap()[0].merge.starts_with("merged"), "{:?}", f.rows("ann").unwrap());
    // a second merge of the same feature changes nothing and says so
    assert!(f.merge("ann", "F-A-1", true).unwrap().text.contains("already"), "merged twice");
}

#[test]
fn a_merge_is_refused_in_words_for_a_dirty_workspace_a_conflict_a_forged_branch_and_an_unknown_workspace() {
    // a workspace nobody opened in the AI IDE
    let d = tmpdir("merge91-nows");
    start(&d, "ann", "F-A-1", "b1");
    assert!(RealFeatureLedger::new(&d).merge("ann", "F-A-1", true).unwrap_err().contains("Open the AI IDE"));
    assert!(RealFeatureLedger::new(&d).import("ann", true).unwrap_err().contains("Open the AI IDE"));
    // uncommitted work in the workspace
    let (data, ws) = workspace_with_branch("merge91-dirty");
    std::fs::write(ws.join("a.txt"), "changed\n").unwrap();
    let e = RealFeatureLedger::new(&data).merge("ann", "F-A-1", true).unwrap_err();
    assert!(e.contains("uncommitted") && e.contains("nothing was merged"), "{e}");
    assert!(!ws.join("b.txt").exists());
    // a conflict is undone
    let (data, ws) = workspace_with_branch("merge91-conflict");
    std::fs::write(ws.join("b.txt"), "main wrote this first\n").unwrap();
    git(&ws, &["add", "-A"]);
    git(&ws, &["commit", "-q", "-m", "main also made b.txt"]);
    let e = RealFeatureLedger::new(&data).merge("ann", "F-A-1", true).unwrap_err();
    assert!(e.contains("conflict") && e.contains("nothing was merged"), "{e}");
    assert!(git(&ws, &["status", "--porcelain"]).trim().is_empty(), "the merge was aborted");
    assert_eq!(std::fs::read_to_string(ws.join("b.txt")).unwrap(), "main wrote this first\n");
    // a branch name in the ledger that looks like a git option is never given to git
    let (data, ws) = workspace_with_branch("merge91-forged");
    let store = crate::featuretools::open_person_ledger(&data, "ann").unwrap();
    record_start(&*store, &StartInfo { feature: "F-EVIL".into(), title: "x".into(), summary: "s".into(), branch: "--upload-pack=touch /tmp/x".into(), base: None, agent_kind: "claude-code".into(), model: None, session: None, boot: "b1".into() }, 11).unwrap();
    assert!(RealFeatureLedger::new(&data).merge("ann", "F-EVIL", true).unwrap_err().contains("not a branch name"));
    assert!(!ws.join("b.txt").exists());
}

#[test]
fn an_import_asks_first_then_reads_the_lane_ledger_and_the_unrecorded_branches_of_the_workspace() {
    let (data, ws) = workspace_with_branch("import91");
    git(&ws, &["branch", "alpha/unrecorded", "alpha/x"]);
    let f = RealFeatureLedger::new(&data);
    let q = f.import("ann", false).unwrap();
    assert!(!q.done);
    assert_eq!(f.rows("ann").unwrap().len(), 1, "the question wrote nothing");
    let r = f.import("ann", true).unwrap();
    assert!(r.done && r.text.contains("2 imported"), "{r:?}");
    let ids: Vec<String> = f.rows("ann").unwrap().into_iter().map(|r| r.id).collect();
    assert_eq!(ids.len(), 3, "F-A-1 is not named like its branch, so both branches arrive: {ids:?}");
    // again: nothing new
    assert!(f.import("ann", true).unwrap().text.contains("0 imported"));
}

// F-SDK-7411: the feature map of the workspace the IDE opened (F-IDE-91), read-only, written first.
fn map_workspace(tag: &str, features: Option<&str>) -> (std::path::PathBuf, std::path::PathBuf) {
    let data = tmpdir(&format!("{tag}-d"));
    let ws = tmpdir(&format!("{tag}-w"));
    if let Some(t) = features {
        std::fs::write(ws.join("FEATURES.md"), t).unwrap();
    }
    start(&data, "ann", "F-A-1", "b1");
    let store = crate::featuretools::open_person_ledger(&data, "ann").unwrap();
    crate::ideledger::remember_workspace(store.root(), &ws).unwrap();
    iyakki_shared::workspace::Registry::load(&data, "ann").add("ws", &ws).unwrap();
    (data, ws)
}

const MAP_FILE: &str = "# Features\n\n| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |\n|---|---|---|---|---|---|---|---|---|\n| F-M-01 | First | P1 | planned | P1 | 0/0 | none | - | Needs F-M-02. |\n| F-M-02 | Second | P1 | partial | P1 | 0/0 | none | - | |\n| F-M-03 | Finished | P1 | done | P1 | 100/100 | none | - | |\n";

#[test]
fn the_map_groups_the_open_rows_of_the_remembered_workspaces_features_file() {
    let (data, _ws) = map_workspace("map1", Some(MAP_FILE));
    let g = RealFeatureLedger::new(&data).groups("ann").unwrap();
    let ids: Vec<&str> = g.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(ids, vec!["F-M-02", "F-M-01"], "what a row waits for comes first; the done row is left out");
    assert_eq!((g[0].group, g[1].group), (1, 1));
    assert_eq!(g[1].waits_for, vec!["F-M-02 (partial)".to_string()]);
    assert_eq!((g[1].status.as_str(), g[1].title.as_str()), ("planned", "First"));
}

#[test]
fn a_workspace_with_no_features_file_says_so_and_an_unknown_workspace_says_what_to_do() {
    let (data, _ws) = map_workspace("map2", None);
    assert_eq!(RealFeatureLedger::new(&data).groups("ann").unwrap_err(), iyakki_agent_api::NO_FEATURE_FILE);
    let d2 = tmpdir("map3-d");
    start(&d2, "ann", "F-A-1", "b1");
    assert!(RealFeatureLedger::new(&d2).groups("ann").unwrap_err().contains("Open the AI IDE"));
    assert!(RealFeatureLedger::new(&d2).groups("../evil").is_err(), "a name that is not an account is refused");
}

#[test]
fn the_map_reads_only_a_plain_file_of_a_sane_size_and_changes_nothing() {
    let (data, ws) = map_workspace("map4", Some(MAP_FILE));
    let before = std::fs::read(ws.join("FEATURES.md")).unwrap();
    RealFeatureLedger::new(&data).groups("ann").unwrap();
    assert_eq!(std::fs::read(ws.join("FEATURES.md")).unwrap(), before);
    std::fs::write(ws.join("FEATURES.md"), vec![b'x'; 9 * 1024 * 1024]).unwrap();
    assert!(RealFeatureLedger::new(&data).groups("ann").unwrap_err().contains("too large"));
}

// F-IDE-98: the core checks the remembered workspace against the person's file roots at the moment of a merge or an import, written first.
#[test]
fn a_merge_and_an_import_refuse_a_remembered_workspace_that_is_not_in_the_persons_file_roots_and_change_nothing() {
    let (data, ws) = workspace_with_branch_unregistered("roots98-out");
    let f = RealFeatureLedger::new(&data);
    for e in [f.merge("ann", "F-A-1", true).unwrap_err(), f.merge("ann", "F-A-1", false).unwrap_err(), f.import("ann", true).unwrap_err(), f.import("ann", false).unwrap_err()] {
        assert!(e.contains("not inside the folders you allowed") && e.contains("nothing was done"), "{e}");
    }
    assert!(!ws.join("b.txt").exists(), "nothing was merged");
    assert_eq!(f.rows("ann").unwrap().len(), 1, "nothing was imported");
    // allowing the folder (the IDE opened it as a workspace) makes the same call work
    iyakki_shared::workspace::Registry::load(&data, "ann").add("ws", &ws).unwrap();
    assert!(f.merge("ann", "F-A-1", true).unwrap().done);
}

#[test]
fn the_check_is_made_at_use_time_so_a_workspace_that_was_taken_out_or_replaced_by_a_link_is_refused() {
    let (data, ws) = workspace_with_branch("roots98-later");
    let f = RealFeatureLedger::new(&data);
    assert!(f.merge("ann", "F-A-1", false).is_ok(), "allowed now");
    // the person removed the workspace from their list after the IDE remembered it
    let mut reg = iyakki_shared::workspace::Registry::load(&data, "ann");
    reg.items.clear();
    reg.save().unwrap();
    assert!(f.merge("ann", "F-A-1", true).unwrap_err().contains("not inside the folders you allowed"));
    assert!(!ws.join("b.txt").exists());
    // a remembered path that is a link to a folder outside the roots is judged by where it leads
    let (data2, ws2) = workspace_with_branch("roots98-link");
    let elsewhere = tmpdir("roots98-elsewhere");
    git(&elsewhere, &["init", "-q", "-b", "main"]);
    let link = data2.join("link");
    std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
    let store = crate::featuretools::open_person_ledger(&data2, "ann").unwrap();
    crate::ideledger::remember_workspace(store.root(), &link).unwrap();
    assert!(RealFeatureLedger::new(&data2).import("ann", true).unwrap_err().contains("not inside the folders you allowed"));
    assert!(ws2.is_dir());
}

// ---- F-IDE-106: the re-check also applies the account's own read and write folders (its policy), written first ----

fn policy_with(read: &[&std::path::Path], write: &[&std::path::Path]) -> std::sync::Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> {
    let mut p = iyakki_sec::policy::Role::Guest.template();
    let real = |d: &&std::path::Path| std::fs::canonicalize(d).unwrap().display().to_string();
    p.fs_read = read.iter().map(real).collect();
    p.fs_write = write.iter().map(real).collect();
    std::sync::Arc::new(move |u: &str| (u == "ann").then(|| p.clone()))
}

#[test]
fn a_workspace_outside_the_accounts_own_read_folders_is_refused_even_when_it_is_on_the_persons_list() {
    let (data, ws) = workspace_with_branch("pol106-out");
    let elsewhere = tmpdir("pol106-elsewhere");
    let f = RealFeatureLedger::new(&data).with_policy(policy_with(&[&elsewhere], &[&elsewhere]));
    for e in [f.merge("ann", "F-A-1", true).unwrap_err(), f.merge("ann", "F-A-1", false).unwrap_err(), f.import("ann", true).unwrap_err(), f.import("ann", false).unwrap_err()] {
        assert!(e.contains("not inside the folders you allowed") && e.contains("nothing was done"), "{e}");
    }
    assert!(!ws.join("b.txt").exists(), "nothing was merged");
    assert_eq!(f.rows("ann").unwrap().len(), 1, "nothing was imported");
}

#[test]
fn a_workspace_the_account_may_read_but_not_write_can_be_imported_from_but_never_merged_into() {
    let (data, ws) = workspace_with_branch("pol106-ro");
    let f = RealFeatureLedger::new(&data).with_policy(policy_with(&[&ws], &[]));
    let e = f.merge("ann", "F-A-1", true).unwrap_err();
    assert!(e.contains("may read but not change") && e.contains("nothing was done"), "{e}");
    assert!(!ws.join("b.txt").exists());
    assert!(f.import("ann", false).is_ok(), "reading is allowed");
    // the account's own write folder makes the same merge work
    let f = RealFeatureLedger::new(&data).with_policy(policy_with(&[&ws], &[&ws]));
    assert!(f.merge("ann", "F-A-1", true).unwrap().done);
    assert!(ws.join("b.txt").is_file());
}

#[test]
fn an_account_whose_policy_cannot_be_read_is_refused_in_words_and_without_a_source_the_roots_rule_stays_as_before() {
    let (data, ws) = workspace_with_branch("pol106-none");
    let gone: std::sync::Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = std::sync::Arc::new(|_| None);
    let f = RealFeatureLedger::new(&data).with_policy(gone);
    let e = f.merge("ann", "F-A-1", true).unwrap_err();
    assert!(e.contains("policy cannot be read") && e.contains("nothing was done"), "{e}");
    assert!(!ws.join("b.txt").exists());
    assert!(RealFeatureLedger::new(&data).merge("ann", "F-A-1", true).unwrap().done, "no source given: the roots decide, as before");
}
