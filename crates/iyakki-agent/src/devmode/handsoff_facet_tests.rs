//! F-IDE-84: the Hands-off screen's facet, served to the UI program. Written first (docs/development/TDD-RULE.md). The hard rules stay in the store;
//! these tests pin the facet's own: the account and its policy come from the core, a question is held per person and workspace, names come from the
//! vault's own list, a workspace is a real folder, and nothing about a secret but its name is ever returned.

use std::sync::{Arc, Mutex};

use iyakki_agent_api::HandsOffFacet;
use iyakki_sec::policy::Role;

use crate::devmode::handsoff::{HandsOffStore, SET};
use crate::devmode::scopes::Scope;
use crate::devmode::tests_adb::{key, rig, Rig};
use crate::devmode::trusted::{TrustFor, TrustLevel};
use super::*;

fn rig_trusted(tag: &str) -> Rig {
    let r = rig(tag);
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Update, Scope::Power])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
    r.dm.trusted_on(&Role::Admin.template(), "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    r
}

fn ws(r: &Rig) -> String {
    let w = r.dir.join("work/shop");
    std::fs::create_dir_all(&w).unwrap();
    w.to_string_lossy().into_owned()
}

type Audit = Arc<Mutex<Vec<String>>>;

fn facet(r: &Rig, vault: &[&str]) -> (RealHandsOffFacet, Audit) {
    let log: Audit = Default::default();
    let l = log.clone();
    let names: Vec<String> = vault.iter().map(|s| s.to_string()).collect();
    (RealHandsOffFacet::new(&r.dir, Arc::new(move |_user| Ok(names.clone())), Arc::new(move |u, e, d| l.lock().unwrap().push(format!("{u} {e}: {d}")))), log)
}

#[test]
fn the_state_offers_vault_names_only_and_says_what_the_core_knows_about_the_person_and_the_computer() {
    let r = rig_trusted("hof-state");
    let (f, _) = facet(&r, &["deploy-key", "registry"]);
    let s = f.state(&Role::Admin.template(), "root", &ws(&r)).unwrap();
    assert!(s.admin && s.trusted && !s.on && s.vault_names == ["deploy-key", "registry"], "{s:?}");
    assert!(!f.state(&Role::User.template(), "ann", &ws(&r)).unwrap().admin, "the policy is the core's, not the screen's");
}

#[test]
fn a_question_is_held_for_the_person_and_the_workspace_and_only_their_yes_writes_it() {
    let r = rig_trusted("hof-yes");
    let (f, log) = facet(&r, &["deploy-key"]);
    let admin = Role::Admin.template();
    let q = f.propose(&admin, "root", &ws(&r), true, &["deploy-key".into()], None).unwrap();
    assert!(q.summary.contains("deploy-key") && q.summary.contains("shop-dev"), "{}", q.summary);
    assert!(HandsOffStore::open(r.dm.dir()).get(std::path::Path::new(&ws(&r))).is_none(), "the question wrote nothing");
    // another person cannot answer it, and a wrong id does not either
    assert!(f.decide(&admin, "mallory", &ws(&r), &q.call, true).is_err());
    assert!(f.decide(&admin, "root", &ws(&r), "h999", true).is_err());
    assert!(HandsOffStore::open(r.dm.dir()).get(std::path::Path::new(&ws(&r))).is_none());
    let said = f.decide(&admin, "root", &ws(&r), &q.call, true).unwrap();
    assert!(said.contains("on"), "{said}");
    assert!(HandsOffStore::open(r.dm.dir()).get(std::path::Path::new(&ws(&r))).is_some_and(|s| s.on && s.secrets == ["deploy-key"]));
    let l = log.lock().unwrap().join("\n");
    assert!(l.starts_with("root ") && l.contains("devmode.handsoff.set") && l.contains("deploy-key") && !l.contains(&r.dir.to_string_lossy().into_owned()), "names only: {l}");
    // the question was answered once
    assert!(f.decide(&admin, "root", &ws(&r), &q.call, true).is_err());
}

#[test]
fn the_cores_refusals_come_through_in_words_and_a_no_changes_nothing() {
    let r = rig_trusted("hof-refuse");
    let (f, _) = facet(&r, &["deploy-key"]);
    let user = Role::User.template();
    assert!(f.propose(&user, "ann", &ws(&r), true, &[], None).unwrap_err().contains("administrator"));
    let admin = Role::Admin.template();
    assert!(f.propose(&admin, "root", &ws(&r), true, &["invented".into()], None).unwrap_err().contains("not a secret in the vault"));
    assert!(f.propose(&admin, "root", &ws(&r), true, &[], Some("kube-system")).is_err(), "a protected namespace");
    assert!(f.propose(&admin, "root", "relative/path", true, &[], None).unwrap_err().contains("folder"), "a workspace is a whole folder path");
    assert!(f.propose(&admin, "root", &format!("{}/missing", ws(&r)), true, &[], None).unwrap_err().contains("folder"));
    let q = f.propose(&admin, "root", &ws(&r), true, &["deploy-key".into()], None).unwrap();
    assert!(f.decide(&admin, "root", &ws(&r), &q.call, false).unwrap().contains("Not changed"));
    assert!(HandsOffStore::open(r.dm.dir()).get(std::path::Path::new(&ws(&r))).is_none());
    // a vault that cannot be listed (locked) is said, and nothing is offered
    let broken = RealHandsOffFacet::new(&r.dir, Arc::new(|_| Err("your vault is locked".into())), Arc::new(|_, _, _| {}));
    assert!(broken.state(&admin, "root", &ws(&r)).unwrap_err().contains("locked"));
    let _ = SET;
}

#[test]
fn a_role_that_changed_after_the_question_is_not_honoured_at_the_yes() {
    let r = rig_trusted("hof-role");
    let (f, _) = facet(&r, &["deploy-key"]);
    let q = f.propose(&Role::Admin.template(), "root", &ws(&r), true, &["deploy-key".into()], None).unwrap();
    // the account is an ordinary person by the time they answer
    assert!(f.decide(&Role::User.template(), "root", &ws(&r), &q.call, true).unwrap_err().contains("administrator"));
    assert!(HandsOffStore::open(r.dm.dir()).get(std::path::Path::new(&ws(&r))).is_none());
}

#[test]
fn a_core_without_hands_off_settings_refuses_in_words() {
    let n = iyakki_agent_api::NoHandsOff;
    let p = Role::Admin.template();
    assert_eq!(n.state(&p, "root", "/x").unwrap_err(), iyakki_agent_api::HANDSOFF_UNAVAILABLE);
    assert!(n.propose(&p, "root", "/x", false, &[], None).is_err() && n.decide(&p, "root", "/x", "h1", true).is_err());
}
