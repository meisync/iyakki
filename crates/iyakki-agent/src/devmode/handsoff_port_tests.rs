//! F-IDE-73: the Hands-off screen's real port over the core's `HandsOffStore`. Written first (docs/development/TDD-RULE.md).
//! The hard rules of the store stay in the store; these tests pin that the screen cannot get around them: a question first, nothing
//! written before a yes, administrator and trusted-computer checks answered by the core, secret names only from the vault list, audit by name.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use iyakki_ui_sdk::handsoff::{HandsOffError, HandsOffPort};

use super::handsoff::{HandsOffStore, RealHandsOff};
use super::scopes::Scope;
use super::tests_adb::{key, rig, Rig};
use super::trusted::{TrustFor, TrustLevel};
use super::*;

fn rig_trusted(tag: &str) -> Rig {
    let r = rig(tag);
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Update, Scope::Power])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
    r.dm.trusted_on(&Role::Admin.template(), "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    r
}

fn workspace(r: &Rig) -> std::path::PathBuf {
    let w = r.dir.join("work/shop");
    std::fs::create_dir_all(&w).unwrap();
    w
}

type Audit = Arc<Mutex<Vec<String>>>;

fn port(r: &Rig, role: Role, vault: &[&str]) -> (RealHandsOff, Audit) {
    let log: Audit = Default::default();
    let l = log.clone();
    let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |e, d| l.lock().unwrap().push(format!("{e}: {d}")));
    (RealHandsOff::new(Arc::new(DevMode::open(&r.dir)), role.template(), "root".into(), workspace(r), vault.iter().map(|s| s.to_string()).collect(), audit), log)
}

#[test]
fn the_state_says_what_the_core_knows_and_offers_only_vault_names() {
    let r = rig_trusted("hop-state");
    let (mut p, _) = port(&r, Role::Admin, &["deploy-key", "registry"]);
    let s = p.state().unwrap();
    assert!(!s.on && s.admin && s.trusted, "{s:?}");
    assert_eq!(s.vault_names, vec!["deploy-key", "registry"]);
    assert_eq!(s.default_namespace, "shop-dev");
    // a person who is not an administrator is told so by the core's own check
    let (mut u, _) = port(&r, Role::User, &["deploy-key"]);
    assert!(!u.state().unwrap().admin);
}

#[test]
fn propose_writes_nothing_and_a_yes_writes_it_and_audits_by_name() {
    let r = rig_trusted("hop-yes");
    let (mut p, log) = port(&r, Role::Admin, &["deploy-key"]);
    let ask = p.propose(true, &["deploy-key".into()], None).unwrap();
    assert!(ask.summary.contains("deploy-key") && ask.summary.contains("shop-dev"), "{}", ask.summary);
    assert!(HandsOffStore::open(r.dm.dir()).get(&workspace(&r)).is_none(), "a question changes nothing");
    let said = p.decide(&ask.call, true).unwrap();
    assert!(said.contains("on"), "{said}");
    let s = HandsOffStore::open(r.dm.dir()).get(&workspace(&r)).unwrap();
    assert!(s.on && s.secrets == vec!["deploy-key"] && s.namespace == "shop-dev", "{s:?}");
    let l = log.lock().unwrap().join("\n");
    assert!(l.contains("devmode.handsoff.set") && l.contains("deploy-key") && !l.contains(r.dir.to_str().unwrap()), "names only, no whole path: {l}");
    // and the screen reads it back
    assert!(p.state().unwrap().on);
}

#[test]
fn a_no_and_a_wrong_question_id_change_nothing_and_a_question_is_answered_once() {
    let r = rig_trusted("hop-no");
    let (mut p, _) = port(&r, Role::Admin, &["deploy-key"]);
    let ask = p.propose(true, &["deploy-key".into()], None).unwrap();
    assert!(matches!(p.decide("not-this", true), Err(HandsOffError::Refused(_))));
    assert!(p.decide(&ask.call, false).unwrap().contains("Not changed"));
    assert!(HandsOffStore::open(r.dm.dir()).get(&workspace(&r)).is_none());
    assert!(matches!(p.decide(&ask.call, true), Err(HandsOffError::Refused(_))), "a question answered once is gone");
}

#[test]
fn the_cores_refusals_come_through_unchanged() {
    let r = rig_trusted("hop-refuse");
    let (mut user, _) = port(&r, Role::User, &["deploy-key"]);
    let e = user.propose(true, &["deploy-key".into()], None).unwrap_err().sentence();
    assert!(e.contains("administrator"), "{e}");
    let (mut p, _) = port(&r, Role::Admin, &["deploy-key"]);
    assert!(p.propose(true, &["not-in-the-vault".into()], None).unwrap_err().sentence().contains("not a secret in the vault"));
    assert!(p.propose(true, &[], Some("kube-system")).unwrap_err().sentence().contains("protected"));
    assert!(p.propose(false, &["x".into()], None).is_err(), "off takes nothing else");
    // not a trusted dev computer: refused by the core
    let plain = rig("hop-untrusted");
    let (mut q, _) = port(&plain, Role::Admin, &["deploy-key"]);
    assert!(q.propose(true, &["deploy-key".into()], None).unwrap_err().sentence().contains("trusted dev computer"));
    // off is always allowed and forgets the secrets
    let (mut p2, _) = port(&r, Role::Admin, &["deploy-key"]);
    let on = p2.propose(true, &["deploy-key".into()], None).unwrap();
    p2.decide(&on.call, true).unwrap();
    let off = p2.propose(false, &[], None).unwrap();
    p2.decide(&off.call, true).unwrap();
    let s = HandsOffStore::open(r.dm.dir()).get(&workspace(&r)).unwrap();
    assert!(!s.on && s.secrets.is_empty());
}
