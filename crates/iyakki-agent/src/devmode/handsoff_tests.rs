//! F-IDE-39 (Hands-off slice 2): the workspace's Hands-off settings. Off by default; set by an administrator; only on a trusted dev computer; the
//! secrets are names the person chose beforehand; the namespace is the workspace's own and never a protected one; every change is audited by name;
//! the run gets a scope only when all of that holds; the chat tools are a free status and a hard-ask set. All over a made-up device folder.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use serde_json::json;

use super::handsoff::{self, HandsOffStore, SetRequest};
use super::scopes::Scope;
use super::tests_adb::{key, rig, Rig};
use super::trusted::{TrustFor, TrustLevel};
use super::*;

fn trusted_rig(tag: &str) -> Rig {
    let r = rig(tag);
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Update, Scope::Power])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
    r
}

fn make_trusted(r: &Rig, level: TrustLevel) {
    r.dm.trusted_on(&Role::Admin.template(), "root", "laptop", level, TrustFor::Kept).unwrap();
}

fn ws(r: &Rig) -> std::path::PathBuf {
    let w = r.dir.join("work/shop");
    std::fs::create_dir_all(&w).unwrap();
    w
}

fn req(secrets: &[&str]) -> SetRequest {
    SetRequest { on: true, secrets: secrets.iter().map(|s| s.to_string()).collect(), namespace: None }
}

fn store(r: &Rig) -> HandsOffStore {
    HandsOffStore::open(r.dm.dir())
}

#[test]
fn it_is_off_by_default_and_a_run_gets_no_scope() {
    let r = trusted_rig("ho-off");
    let w = ws(&r);
    assert!(store(&r).get(&w).is_none());
    assert!(handsoff::scope_for_run(&r.dm, &w).is_none(), "nothing set: the cards keep asking");
}

#[test]
fn only_an_administrator_on_a_trusted_dev_computer_may_set_it_and_the_refusal_says_why() {
    let r = trusted_rig("ho-who");
    let w = ws(&r);
    let (adm, user) = (Role::Admin.template(), Role::User.template());
    let s = store(&r);
    // not a trusted dev computer yet: refused, nothing stored
    let e = s.set(&r.dm, &adm, "root", &w, &req(&["gitea-deploy-key"]), 100).unwrap_err();
    assert!(e.contains("trusted dev computer"), "{e}");
    assert!(s.get(&w).is_none());
    // the Patches-only switch is not the trusted dev computer switch
    make_trusted(&r, TrustLevel::Patches);
    assert!(s.set(&r.dm, &adm, "root", &w, &req(&[]), 100).is_err(), "patches without asking is not enough");
    make_trusted(&r, TrustLevel::Everything);
    // a plain person may not
    assert!(s.set(&r.dm, &user, "bob", &w, &req(&[]), 100).unwrap_err().contains("administrator"));
    // an administrator may
    let v = s.set(&r.dm, &adm, "root", &w, &req(&["gitea-deploy-key"]), 100).unwrap();
    assert!(v.on && v.secrets == ["gitea-deploy-key"] && v.by == "root" && v.since == 100);
    assert_eq!(s.get(&w).unwrap(), v, "kept on disk, read back");
}

#[test]
fn the_scope_has_exactly_the_chosen_secrets_and_the_workspaces_own_namespace() {
    let r = trusted_rig("ho-scope");
    let w = ws(&r);
    make_trusted(&r, TrustLevel::Everything);
    store(&r).set(&r.dm, &Role::Admin.template(), "root", &w, &req(&["gitea-deploy-key", "store-token-src2", "gitea-deploy-key"]), 5).unwrap();
    let sc = handsoff::scope_for_run(&r.dm, &w).unwrap();
    assert_eq!(sc.secrets, ["gitea-deploy-key", "store-token-src2"], "listed once each, in the order chosen");
    assert_eq!(sc.namespace, "shop-dev", "the default is the workspace folder's name plus -dev");
    // another workspace has nothing
    let other = r.dir.join("work/other");
    std::fs::create_dir_all(&other).unwrap();
    assert!(handsoff::scope_for_run(&r.dm, &other).is_none());
    // the same settings with the trusted switch gone: no scope at all (Hands-off then acts as Auto)
    r.dm.trusted_off(&Role::Admin.template(), "root", "laptop").unwrap();
    assert!(handsoff::scope_for_run(&r.dm, &w).is_none(), "no longer a trusted dev computer");
    assert!(store(&r).get(&w).is_some(), "the choice is kept, only unused");
}

#[test]
fn bad_secret_names_and_namespaces_are_refused_and_nothing_is_stored() {
    let r = trusted_rig("ho-bad");
    let w = ws(&r);
    make_trusted(&r, TrustLevel::Everything);
    let s = store(&r);
    let adm = Role::Admin.template();
    for bad in ["", " ", "a b", "x/../y", "name\nline", &"n".repeat(65), "$(rm)"] {
        assert!(s.set(&r.dm, &adm, "root", &w, &req(&[bad]), 1).is_err(), "secret name {bad:?}");
    }
    let many: Vec<String> = (0..33).map(|i| format!("k{i}")).collect();
    assert!(s.set(&r.dm, &adm, "root", &w, &SetRequest { on: true, secrets: many, namespace: None }, 1).is_err(), "at most 32 names");
    for ns in ["default", "kube-system", "kube-public", "iyakki-registry", "Shop-Dev", "shop_dev", "shop", "-dev", &format!("{}-dev", "a".repeat(60))] {
        let q = SetRequest { on: true, secrets: vec![], namespace: Some(ns.into()) };
        assert!(s.set(&r.dm, &adm, "root", &w, &q, 1).is_err(), "namespace {ns}");
    }
    assert!(s.get(&w).is_none());
    // a developer namespace of a computer is allowed
    let q = SetRequest { on: true, secrets: vec![], namespace: Some("dev-laptop".into()) };
    assert_eq!(s.set(&r.dm, &adm, "root", &w, &q, 1).unwrap().namespace, "dev-laptop");
}

#[test]
fn switching_off_forgets_the_secrets_and_a_relative_or_missing_folder_is_refused() {
    let r = trusted_rig("ho-off2");
    let w = ws(&r);
    make_trusted(&r, TrustLevel::Everything);
    let s = store(&r);
    let adm = Role::Admin.template();
    s.set(&r.dm, &adm, "root", &w, &req(&["gitea-deploy-key"]), 1).unwrap();
    let v = s.set(&r.dm, &adm, "root", &w, &SetRequest { on: false, secrets: vec![], namespace: None }, 2).unwrap();
    assert!(!v.on && v.secrets.is_empty(), "off clears the list: turning it on again means choosing again");
    assert!(handsoff::scope_for_run(&r.dm, &w).is_none());
    assert!(s.set(&r.dm, &adm, "root", std::path::Path::new("work/shop"), &req(&[]), 3).is_err(), "relative folder");
    assert!(s.set(&r.dm, &adm, "root", &r.dir.join("nowhere"), &req(&[]), 3).is_err(), "missing folder");
    // off with secrets in the same request is a mistake, not a quiet half
    assert!(s.set(&r.dm, &adm, "root", &w, &SetRequest { on: false, secrets: vec!["a".into()], namespace: None }, 4).is_err());
}

#[test]
fn the_file_lives_with_the_device_not_in_the_workspace_so_an_agent_cannot_edit_its_own_scope() {
    let r = trusted_rig("ho-where");
    let w = ws(&r);
    make_trusted(&r, TrustLevel::Everything);
    store(&r).set(&r.dm, &Role::Admin.template(), "root", &w, &req(&["gitea-deploy-key"]), 1).unwrap();
    assert!(r.dm.dir().join(handsoff::FILE).is_file());
    assert!(!w.join(".iyakki").exists(), "nothing was written into the workspace");
    let mode = std::fs::metadata(r.dm.dir().join(handsoff::FILE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(mode.permissions().mode() & 0o077, 0, "private to the owner");
    handsoff::SPEC.check().unwrap();
}

#[test]
fn the_run_says_on_the_timeline_what_hands_off_covers_naming_the_secrets_but_never_their_values() {
    let sc = iyakki_shared::toolpolicy::HandsOffScope { secrets: vec!["gitea-deploy-key".into()], namespace: "shop-dev".into() };
    let t = handsoff::cover_note(&sc);
    assert!(t.contains("Hands-off") && t.contains("gitea-deploy-key") && t.contains("shop-dev") && t.contains("inside this workspace"), "{t}");
    assert!(t.contains("everything else still asks"), "{t}");
    let none = iyakki_shared::toolpolicy::HandsOffScope::default();
    assert!(handsoff::cover_note(&none).contains("no secrets"));
}

fn tools(r: &Rig, role: Role) -> (restarttools::RestartTools, Arc<Mutex<Vec<String>>>) {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let l2 = lines.clone();
    struct Nothing;
    impl crate::agent::Tools for Nothing {
        fn defs(&self) -> Vec<crate::agent::ToolDef> {
            Vec::new()
        }
        fn call(&self, n: &str, _: &serde_json::Value) -> Result<String, String> {
            Err(format!("unknown {n}"))
        }
        fn describe(&self, n: &str, _: &serde_json::Value) -> String {
            format!("inner {n}")
        }
    }
    (restarttools::RestartTools::new(Arc::new(Nothing), r.dm.clone(), role.template(), "root", Arc::new(move |a, x| l2.lock().unwrap().push(format!("{a} {x}")))), lines)
}

#[test]
fn the_chat_tools_read_for_free_set_with_a_hard_ask_name_the_secrets_on_the_card_and_audit_by_name() {
    use crate::agent::{Risk, Tools};
    let r = trusted_rig("ho-tools");
    let w = ws(&r);
    let (t, lines) = tools(&r, Role::Admin);
    let defs = t.defs();
    assert!(defs.iter().find(|d| d.spec.name == handsoff::STATUS).is_some_and(|d| matches!(d.risk, Risk::Safe)), "the status is free");
    assert!(defs.iter().find(|d| d.spec.name == handsoff::SET).is_some_and(|d| matches!(d.risk, Risk::Ask)), "the change asks");
    assert!(t.grant_blocker(handsoff::SET, &json!({})).is_some(), "a session grant never covers it");
    let a = json!({"workspace": w.to_str().unwrap(), "on": true, "secrets": ["gitea-deploy-key"]});
    assert!(crate::agent::hard_ask(handsoff::SET, &a).is_some(), "Auto mode asks too");
    // not trusted: the card is not even offered, the refusal says why
    assert!(t.refusal(handsoff::SET, &a).unwrap().contains("trusted dev computer"));
    make_trusted(&r, TrustLevel::Everything);
    assert!(t.refusal(handsoff::SET, &a).is_none());
    let q = t.preview(handsoff::SET, &a).unwrap();
    assert!(q.contains("gitea-deploy-key") && q.contains("shop-dev") && q.contains("everything else still asks") && !q.contains("sk-"), "{q}");
    assert!(t.describe(handsoff::SET, &a).contains("Hands-off"));
    // the status before and after
    assert!(t.call(handsoff::STATUS, &json!({"workspace": w.to_str().unwrap()})).unwrap().contains("off"));
    let said = t.call(handsoff::SET, &a).unwrap();
    assert!(said.contains("shop-dev") && said.contains("gitea-deploy-key"), "{said}");
    let st = t.call(handsoff::STATUS, &json!({"workspace": w.to_str().unwrap()})).unwrap();
    assert!(st.contains("on") && st.contains("gitea-deploy-key") && st.contains("shop-dev"), "{st}");
    assert!(lines.lock().unwrap().iter().any(|l| l.starts_with("devmode.handsoff.set shop") && l.contains("gitea-deploy-key")), "{:?}", lines.lock().unwrap());
    // a plain person is refused, in words
    let (t2, _) = tools(&r, Role::User);
    assert!(t2.refusal(handsoff::SET, &a).unwrap().contains("administrator"));
    assert!(t2.call(handsoff::SET, &a).is_err());
    assert!(t2.call(handsoff::STATUS, &json!({"workspace": w.to_str().unwrap()})).unwrap().contains("administrator"), "the list of secrets is not shown to a plain person");
    // missing or relative folder
    assert!(t.refusal(handsoff::SET, &json!({"on": true})).is_some());
    // switching off is easy and audited
    let off = json!({"workspace": w.to_str().unwrap(), "on": false});
    assert!(crate::agent::hard_ask(handsoff::SET, &off).is_none());
    t.call(handsoff::SET, &off).unwrap();
    assert!(handsoff::scope_for_run(&r.dm, &w).is_none());
    assert!(lines.lock().unwrap().iter().any(|l| l.starts_with("devmode.handsoff.off shop")));
    // listed for chat
    let doc = include_str!("../../../../docs/development/CHAT-REACHABILITY.md");
    for n in [handsoff::STATUS, handsoff::SET] {
        assert!(doc.contains(&format!("`{n}`")), "{n} is listed in CHAT-REACHABILITY.md");
    }
}
