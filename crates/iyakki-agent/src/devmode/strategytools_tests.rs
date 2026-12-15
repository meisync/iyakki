//! D-IDE-STRATEGY-1: the chat tools `strategy_status` and `strategy_set`: a free read, a set that asks (Auto and Hands-off always, whatever the mode), kept per
//! workspace outside the workspace, Hands-off only on a trusted dev computer, and leaving Hands-off clears every box. Over a made-up device folder.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use iyakki_shared::strategy::Strategy;
use iyakki_shared::strategy_store::StrategyStore;
use serde_json::json;

use super::handsoff::{HandsOffStore, SetRequest};
use super::strategytools as st;
use super::tests_adb::{key, rig, Rig};
use super::toolboxmap::{self, ToolboxStore};
use super::trusted::{TrustFor, TrustLevel};
use crate::devmode::scopes::Scope;

fn rig_ws(tag: &str) -> (Rig, std::path::PathBuf) {
    let r = rig(tag);
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Update, Scope::Power])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
    let w = r.dir.join("work/shop");
    std::fs::create_dir_all(&w).unwrap();
    (r, w)
}

fn audit() -> (Arc<Mutex<Vec<String>>>, impl Fn(&str, &str)) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    (log, move |a: &str, d: &str| l.lock().unwrap().push(format!("{a} {d}")))
}

#[test]
fn the_tools_are_a_free_status_and_a_set_that_asks_and_auto_and_hands_off_always_ask() {
    let names: Vec<_> = st::defs().iter().map(|d| d.spec.name.clone()).collect();
    assert_eq!(names, ["strategy_status", "strategy_set"]);
    assert!(st::is_ours("strategy_set") && !st::is_ours("handsoff_set"));
    for s in ["auto", "hands-off", "Auto", "handsoff"] {
        assert!(iyakki_shared::toolpolicy::hard_ask("strategy_set", &json!({"strategy": s})).is_some(), "{s}: Auto mode never approves it");
    }
    for s in ["manual", "accept-edits", "plan"] {
        assert!(iyakki_shared::toolpolicy::hard_ask("strategy_set", &json!({"strategy": s})).is_none(), "{s} only narrows");
    }
    let d = st::defs();
    assert_eq!((d[0].risk, d[1].risk), (crate::agent::Risk::Safe, crate::agent::Risk::Ask));
}

#[test]
fn a_workspace_is_manual_until_chosen_and_the_choice_is_kept_outside_the_workspace() {
    let (r, w) = rig_ws("strat-keep");
    let (log, a) = audit();
    let adm = Role::Admin.template();
    let args = |s: &str| json!({"workspace": w.display().to_string(), "strategy": s});
    let out = st::call(&r.dm, &adm, "root", &a, "strategy_status", &json!({"workspace": w.display().to_string()})).unwrap();
    assert!(out.contains("Manual"), "{out}");
    st::call(&r.dm, &adm, "root", &a, "strategy_set", &args("plan")).unwrap();
    assert_eq!(StrategyStore::open(r.dm.dir()).get(&w), Some(Strategy::Plan));
    assert!(!w.join(".iyakki").exists(), "nothing written into the workspace");
    st::call(&r.dm, &adm, "root", &a, "strategy_set", &args("accept-edits")).unwrap();
    assert_eq!(StrategyStore::open(r.dm.dir()).list().len(), 1);
    let l = log.lock().unwrap().join("\n");
    assert!(l.contains("devmode.strategy.set") && l.contains("shop") && l.contains("plan -> accept-edits"), "{l}");
    assert!(!l.contains(&r.dir.display().to_string()), "no whole host path in the audit");
}

#[test]
fn only_an_administrator_sets_it_and_hands_off_needs_a_trusted_dev_computer() {
    let (r, w) = rig_ws("strat-who");
    let wsx = w.display().to_string();
    assert!(st::refusal(&r.dm, &Role::User.template(), "strategy_set", &json!({"workspace": wsx, "strategy": "plan"})).unwrap().contains("administrator"));
    let adm = Role::Admin.template();
    assert!(st::refusal(&r.dm, &adm, "strategy_set", &json!({"workspace": wsx, "strategy": "hands-off"})).unwrap().contains("trusted dev computer"));
    assert!(st::refusal(&r.dm, &adm, "strategy_set", &json!({"workspace": wsx, "strategy": "bogus"})).is_some());
    assert!(st::refusal(&r.dm, &adm, "strategy_set", &json!({"strategy": "plan"})).is_some(), "no workspace");
    assert!(st::refusal(&r.dm, &adm, "strategy_set", &json!({"workspace": wsx, "strategy": "plan"})).is_none());
    assert!(st::preview("strategy_set", &json!({"workspace": wsx, "strategy": "hands-off"})).unwrap().contains("always ask you"));
}

#[test]
fn hands_off_starts_with_nothing_ticked_and_leaving_it_clears_every_box() {
    let (r, w) = rig_ws("strat-hands");
    let (_, a) = audit();
    let adm = Role::Admin.template();
    let wsx = w.display().to_string();
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    st::call(&r.dm, &adm, "root", &a, "strategy_set", &json!({"workspace": wsx, "strategy": "hands-off"})).unwrap();
    assert!(HandsOffStore::open(r.dm.dir()).get(&w).is_some_and(|s| s.on), "Hands-off is on for the workspace");
    assert_eq!(toolboxmap::boxes_for_run(&r.dm, &w), Default::default(), "every box unticked by default");
    let b = iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: false, ssh_hosts: vec!["mac-mini".into()], git_remotes: vec!["origin".into()], destructive: true, package_mirrors: vec![] };
    ToolboxStore::open(r.dm.dir()).set_boxes(&adm, "root", &w, &b, 5).unwrap();
    assert_eq!(toolboxmap::boxes_for_run(&r.dm, &w).ssh_hosts, ["mac-mini"]);
    st::call(&r.dm, &adm, "root", &a, "strategy_set", &json!({"workspace": wsx, "strategy": "manual"})).unwrap();
    assert!(!HandsOffStore::open(r.dm.dir()).get(&w).is_some_and(|s| s.on), "Hands-off is off again");
    let c = ToolboxStore::open(r.dm.dir()).get(&w).unwrap();
    assert!(c.ssh_hosts.is_empty() && c.git_remotes.is_empty() && !c.destructive, "every box cleared: {c:?}");
    // going back to Hands-off does not bring the old boxes back
    st::call(&r.dm, &adm, "root", &a, "strategy_set", &json!({"workspace": wsx, "strategy": "hands-off"})).unwrap();
    assert_eq!(toolboxmap::boxes_for_run(&r.dm, &w), Default::default());
    let _ = SetRequest { on: false, secrets: vec![], namespace: None };
}

// ---- the Strategy picker's question and its answer (the facet's calls) ----

use iyakki_agent_api::{HandsOffFacet, StrategyBoxes};

fn all_ticked() -> StrategyBoxes {
    StrategyBoxes { secrets: vec!["deploy-key".into()], ssh_hosts: vec!["laptop".into()], git_remotes: vec!["origin".into()], destructive: true, package_mirrors: vec!["10.43.0.20/32".into()], teardown: true }
}

fn rig_trusted(tag: &str) -> (Rig, std::path::PathBuf) {
    let (r, w) = rig_ws(tag);
    r.dm.trusted_on(&Role::Admin.template(), "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    std::fs::create_dir_all(w.join(".git")).unwrap();
    std::fs::write(w.join(".git/config"), "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = x\n").unwrap();
    (r, w)
}

#[test]
fn the_question_names_exactly_what_is_granted_and_nothing_is_written_by_asking() {
    let (r, w) = rig_trusted("strat-q");
    let adm = Role::Admin.template();
    let names = vec!["deploy-key".to_string()];
    let none = st::question(&r.dm, &adm, &w, Strategy::HandsOff, &StrategyBoxes::default(), &names).unwrap();
    assert!(none.contains("nothing pre-approved"), "{none}");
    let q = st::question(&r.dm, &adm, &w, Strategy::HandsOff, &all_ticked(), &names).unwrap();
    for part in ["deploy-key", "ssh, scp and sftp to laptop", "git push to origin", "rm, rmdir, mv and chmod", "10.43.0.20/32", "teardown and delete in the namespace shop-dev", "Licences, trust switches, passwords"] {
        assert!(q.contains(part), "{part} missing in {q}");
    }
    assert_eq!(StrategyStore::open(r.dm.dir()).get(&w), None, "asking writes nothing");
    assert_eq!(toolboxmap::boxes_for_run(&r.dm, &w), Default::default());
    // a name the lists do not offer, the wrong person, the wrong computer, boxes on another strategy: refused in words
    assert!(st::question(&r.dm, &adm, &w, Strategy::HandsOff, &StrategyBoxes { ssh_hosts: vec!["stranger".into()], ..Default::default() }, &names).unwrap_err().contains("not a paired computer"));
    assert!(st::question(&r.dm, &adm, &w, Strategy::HandsOff, &StrategyBoxes { git_remotes: vec!["upstream".into()], ..Default::default() }, &names).unwrap_err().contains("not a git remote"));
    assert!(st::question(&r.dm, &adm, &w, Strategy::HandsOff, &StrategyBoxes { secrets: vec!["other".into()], ..Default::default() }, &names).unwrap_err().contains("not a secret in the vault"));
    assert!(st::question(&r.dm, &adm, &w, Strategy::HandsOff, &StrategyBoxes { package_mirrors: vec!["10.0.0.0/8".into()], ..Default::default() }, &names).is_err());
    assert!(st::question(&r.dm, &Role::User.template(), &w, Strategy::Plan, &StrategyBoxes::default(), &names).unwrap_err().contains("administrator"));
    assert!(st::question(&r.dm, &adm, &w, Strategy::Plan, &all_ticked(), &names).unwrap_err().contains("Only Hands-off has boxes"));
    let (u, w2) = rig_ws("strat-untrusted");
    assert!(st::question(&u.dm, &adm, &w2, Strategy::HandsOff, &StrategyBoxes::default(), &names).unwrap_err().contains("trusted dev computer"));
}

#[test]
fn applying_hands_off_writes_the_boxes_and_the_teardown_choice_and_stopping_clears_everything() {
    let (r, w) = rig_trusted("strat-apply");
    let (log, a) = audit();
    let adm = Role::Admin.template();
    let names = vec!["deploy-key".to_string()];
    st::apply(&r.dm, &adm, "root", &a, &w, Strategy::HandsOff, &all_ticked(), &names).unwrap();
    assert_eq!(StrategyStore::open(r.dm.dir()).get(&w), Some(Strategy::HandsOff));
    assert_eq!(StrategyStore::open(r.dm.dir()).teardown(&w), Some(true));
    let b = toolboxmap::boxes_for_run(&r.dm, &w);
    assert_eq!((b.ssh_hosts.as_slice(), b.git_remotes.as_slice(), b.destructive, b.package_mirrors.as_slice()), (["laptop".to_string()].as_slice(), ["origin".to_string()].as_slice(), true, ["10.43.0.20/32".to_string()].as_slice()));
    assert_eq!(HandsOffStore::open(r.dm.dir()).get(&w).unwrap().secrets, ["deploy-key"]);
    // the teardown box unticked
    st::apply(&r.dm, &adm, "root", &a, &w, Strategy::HandsOff, &StrategyBoxes { teardown: false, ..all_ticked() }, &names).unwrap();
    assert_eq!(StrategyStore::open(r.dm.dir()).teardown(&w), Some(false));
    let l = log.lock().unwrap().join("\n");
    assert!(l.contains("devmode.strategy.set") && l.contains("hands-off") && l.contains("git push to origin"), "{l}");
    assert!(!l.contains(&r.dir.display().to_string()), "no whole host path in the audit");
    // Stop hands-off: Manual clears every box and turns Hands-off off
    st::apply(&r.dm, &adm, "root", &a, &w, Strategy::Manual, &StrategyBoxes::default(), &names).unwrap();
    assert!(!HandsOffStore::open(r.dm.dir()).get(&w).is_some_and(|s| s.on));
    let c = ToolboxStore::open(r.dm.dir()).get(&w).unwrap();
    assert!(c.ssh_hosts.is_empty() && c.git_remotes.is_empty() && !c.destructive && c.package_mirrors.is_empty(), "{c:?}");
    assert_eq!(StrategyStore::open(r.dm.dir()).get(&w), Some(Strategy::Manual));
}

#[test]
fn the_facet_asks_first_a_wrong_id_leaves_the_question_and_a_no_changes_nothing() {
    let (r, w) = rig_trusted("strat-facet");
    let wsx = w.display().to_string();
    let (log, _) = audit();
    let l2 = log.clone();
    let f = super::handsoff_facet::RealHandsOffFacet::new(r.dm.data_dir(), Arc::new(|_| Ok(vec!["deploy-key".to_string()])), Arc::new(move |_, e, d| l2.lock().unwrap().push(format!("{e} {d}"))));
    let adm = Role::Admin.template();
    let info = f.strategy_state(&adm, "root", &wsx).unwrap();
    assert_eq!((info.strategy.as_str(), info.hands_off_on, info.trusted, info.admin), ("manual", false, true, true));
    assert_eq!((info.machines.as_slice(), info.remotes.as_slice(), info.vault_names.as_slice()), (["laptop".to_string()].as_slice(), ["origin".to_string()].as_slice(), ["deploy-key".to_string()].as_slice()));
    let q = f.strategy_propose(&adm, "root", &wsx, "hands-off", &all_ticked()).unwrap();
    assert!(q.summary.contains("git push to origin"));
    assert_eq!(StrategyStore::open(r.dm.dir()).get(&w), None, "nothing before the yes");
    assert!(f.decide(&adm, "root", &wsx, "s999", true).is_err(), "a wrong id");
    assert_eq!(f.decide(&adm, "root", &wsx, &q.call, false).unwrap(), "Not changed: you said no.");
    assert_eq!(StrategyStore::open(r.dm.dir()).get(&w), None);
    let q = f.strategy_propose(&adm, "root", &wsx, "hands-off", &all_ticked()).unwrap();
    f.decide(&adm, "root", &wsx, &q.call, true).unwrap();
    assert_eq!(StrategyStore::open(r.dm.dir()).get(&w), Some(Strategy::HandsOff));
    assert!(log.lock().unwrap().iter().any(|l| l.contains("devmode.strategy.set")));
    assert!(f.strategy_propose(&adm, "root", &wsx, "bogus", &StrategyBoxes::default()).is_err());
}
