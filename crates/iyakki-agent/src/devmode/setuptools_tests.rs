//! The chat tools of the Setup items (F-DEVMODE-47), written first: the status is free, the install and the repair ask, administrators only, the
//! audit names the item only, and they are served by the same chain as the other developer-mode tools.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use serde_json::json;

use super::restarttools::RestartTools;
use super::setuptools as t;
use super::tests_adb::rig;
use crate::agent::{Risk, Tools};

struct Nothing;
impl Tools for Nothing {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

#[test]
fn the_status_is_free_and_install_and_repair_ask() {
    let risk = |n: &str| t::defs().into_iter().find(|d| d.spec.name == n).unwrap().risk;
    assert_eq!(risk(t::STATUS), Risk::Safe);
    assert_eq!(risk(t::INSTALL), Risk::Ask);
    assert_eq!(risk(t::REPAIR), Risk::Ask);
}

#[test]
fn a_user_account_is_refused_an_unknown_or_licensed_item_is_refused_and_the_status_names_the_items() {
    let r = rig("setuptools");
    let (adm, user) = (Role::Admin.template(), Role::User.template());
    assert!(t::refusal(&user, t::INSTALL, &json!({"item": "k3s"})).unwrap().contains("administrator"));
    assert!(t::refusal(&adm, t::REPAIR, &json!({})).unwrap().contains("which Setup item"));
    assert!(t::refusal(&adm, t::INSTALL, &json!({"item": "nonsense"})).is_some());
    assert!(t::refusal(&adm, t::INSTALL, &json!({"item": "fw-hardware"})).unwrap().contains("in the Store"));
    assert!(t::refusal(&adm, t::INSTALL, &json!({"item": "k3s"})).is_none());
    assert!(t::refusal(&user, t::STATUS, &json!({})).is_none(), "looking is free for everybody");
    let audit: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let said = t::call(&r.dm, &adm, "root", &|a: &str, d: &str| audit.lock().unwrap().push(format!("{a} {d}")), t::STATUS, &json!({})).unwrap();
    assert!(said.contains("gpu-nvidia") && said.contains("not installed"), "{said}");
    let one = t::call(&r.dm, &adm, "root", &|_: &str, _: &str| {}, t::STATUS, &json!({"item": "gpu-nvidia"})).unwrap();
    assert!(one.starts_with("gpu-nvidia"), "{one}");
    assert!(t::call(&r.dm, &user, "bob", &|_: &str, _: &str| {}, t::INSTALL, &json!({"item": "k3s"})).is_err());
    assert!(audit.lock().unwrap().is_empty(), "looking audits nothing");
    assert!(t::preview(t::REPAIR, &json!({"item": "gpu-nvidia"})).unwrap().contains("exec format error"));
    assert!(t::describe(t::INSTALL, &json!({"item": "gpu-nvidia"})).contains("NVIDIA"));
}

#[test]
fn the_tools_are_served_by_the_developer_mode_chain_for_a_chat() {
    let r = rig("setuptools-chain");
    let tools = RestartTools::new(Arc::new(Nothing), r.dm.clone(), Role::Admin.template(), "root", Arc::new(|_: &str, _: &str| {}));
    let names: Vec<String> = tools.defs().into_iter().map(|d| d.spec.name).collect();
    for n in [t::STATUS, t::INSTALL, t::REPAIR] {
        assert!(names.iter().any(|x| x == n), "{n} missing in {names:?}");
    }
    assert!(tools.call(t::STATUS, &json!({})).unwrap().contains("k3s"));
    assert!(tools.refusal(t::INSTALL, &json!({"item": "fw-hardware"})).is_some());
    assert!(!tools.pre_approved(t::INSTALL) && !tools.approved_always(t::INSTALL));
}
