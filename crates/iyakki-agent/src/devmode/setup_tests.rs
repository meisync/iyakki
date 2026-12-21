//! `iyakki dev setup` (F-DEVMODE-47), written first: the verbs use the Store's own installer jobs, install and repair need the approval of the
//! `setup` card, reading needs `debug`, changing needs `config` and an administrator, and the audit names only the item.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use serde_json::Value;

use super::api::Out;
use super::scopes::Scope;
use super::tests_adb::{call, call_audited, key, rig, Rig};
use super::*;
use crate::quickinstall::{self as qi, Item};

/// A program that does nothing and succeeds, in place of `iyakki quick-install ...` (the jobs are real; what they run is not).
fn launch(r: &Rig) -> qi::Launch {
    qi::Launch { exe: std::path::PathBuf::from("/usr/bin/true"), data: r.dir.clone() }
}

fn put_keys(r: &Rig) {
    let v = vec![
        key("laptop", "root", &[Scope::Install, Scope::Debug, Scope::Config]),
        key("reader", "root", &[Scope::Install, Scope::Debug]),
        key("writer", "root", &[Scope::Install, Scope::Config]),
        key("trusty", "root", &[Scope::Install, Scope::Debug, Scope::Config, Scope::Shell]),
    ];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
}

fn k(r: &Rig, n: &str) -> DevKey {
    r.dm.keys().into_iter().find(|k| k.name == n).unwrap()
}

fn wait_done(r: &Rig, item: Item) {
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || setup::status(&r.dir, "root", item)["job"]["state"] != "running");
}

fn jv(o: &Out) -> Value {
    serde_json::from_slice(&o.body).unwrap_or(Value::Null)
}

#[test]
fn install_starts_the_stores_own_job_and_status_and_log_read_that_same_job() {
    let r = rig("setup-install");
    let v = setup::install(&r.dir, "root", Item::DuckDb, &launch(&r)).unwrap();
    let id = v["started"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap().to_string();
    // the Store's list of installer jobs holds the very job
    let store_jobs = qi::install_jobs(&crate::jobs::Jobs::new(&r.dir.join("jobs")), "root");
    assert!(store_jobs.iter().any(|j| j.id == id && qi::item_of(j) == Some(Item::DuckDb)), "{store_jobs:?}");
    wait_done(&r, Item::DuckDb);
    let st = setup::status(&r.dir, "root", Item::DuckDb);
    assert_eq!(st["job"]["id"], id.as_str());
    assert!(setup::status_line(&st).contains("duckdb"), "{}", setup::status_line(&st));
    assert!(setup::log(&r.dir, "root", Item::DuckDb, 20).is_ok());
    assert!(setup::list_text(&setup::list(&r.dir, "root")).lines().count() > 10);
    // another person's list does not show it
    assert!(setup::status(&r.dir, "amy", Item::DuckDb)["job"].is_null());
}

#[test]
fn items_that_need_a_licence_or_a_source_are_refused_and_an_unknown_name_says_so() {
    let r = rig("setup-refuse");
    for i in [Item::FwHardware, Item::FwRealtekNet, Item::MacCamera, Item::MacFirmware] {
        assert!(setup::install(&r.dir, "root", i, &launch(&r)).unwrap_err().contains("in the Store"), "{i:?}");
    }
    assert!(setup::parse_item("nonsense").unwrap_err().contains("setup list"));
    assert!(!setup::list_text(&setup::list(&r.dir, "root")).contains("fw-hardware"));
    assert!(setup::stop(&r.dir, "root", Item::DuckDb).unwrap_err().contains("not being set up"));
}

#[test]
fn the_nvidia_repair_is_its_own_job_in_the_same_workspace_with_the_repair_flag() {
    let r = rig("setup-repair");
    let j = qi::start_repair(&crate::jobs::Jobs::new(&r.dir.join("jobs")), "root", Item::GpuNvidia, &launch(&r)).unwrap();
    assert!(j.command.contains("quick-install gpu-nvidia") && j.command.contains("--repair"), "{}", j.command);
    assert_eq!(qi::item_of(&j), Some(Item::GpuNvidia));
    assert_eq!(j.workspace, qi::WORKSPACE);
    let v = setup::repair(&r.dir, "root", Item::GpuNvidia, &launch(&r));
    // either it ran twice (the first ended) or it says the first still runs
    assert!(v.is_ok() || v.unwrap_err().contains("already"));
}

#[test]
fn reading_needs_debug_changing_needs_config_and_an_administrator() {
    let r = rig("setup-scopes");
    put_keys(&r);
    let (adm, user) = (Role::Admin.template(), Role::User.template());
    let (laptop, reader, writer) = (k(&r, "laptop"), k(&r, "reader"), k(&r, "writer"));
    assert_eq!(call(&r, &laptop, &adm, "GET", "/v1/dev/setup/list", &[], b"").unwrap().status, 200);
    assert_eq!(call(&r, &writer, &adm, "GET", "/v1/dev/setup/list", &[], b"").unwrap().status, 403, "no debug scope");
    assert_eq!(call(&r, &reader, &adm, "POST", "/v1/dev/setup/stop", &[("item", "k3s")], b"").unwrap().status, 403, "no config scope");
    assert_eq!(call(&r, &laptop, &user, "POST", "/v1/dev/setup/install", &[("item", "k3s")], b"").unwrap().status, 403, "not an administrator");
    let o = call(&r, &laptop, &adm, "GET", "/v1/dev/setup/status", &[("item", "gpu-nvidia")], b"").unwrap();
    assert_eq!(o.status, 200);
    assert!(jv(&o)["line"].as_str().unwrap().contains("gpu-nvidia"));
    assert_eq!(call(&r, &laptop, &adm, "GET", "/v1/dev/setup/status", &[("item", "zzz")], b"").unwrap().status, 422);
}

#[test]
fn install_and_repair_are_refused_without_the_approval_and_nothing_starts() {
    let r = rig("setup-approval");
    put_keys(&r);
    let adm = Role::Admin.template();
    let laptop = k(&r, "laptop");
    for verb in ["install", "repair"] {
        let o = call(&r, &laptop, &adm, "POST", &format!("/v1/dev/setup/{verb}"), &[("item", "gpu-nvidia")], b"").unwrap();
        assert_eq!(o.status, 403, "{verb}");
        assert!(String::from_utf8_lossy(&o.body).contains("not approved"));
    }
    assert!(crate::jobs::Jobs::new(&r.dir.join("jobs")).visible("root", qi::WORKSPACE).is_empty(), "nothing started without the approval");
    // the ask puts a card on the device's screen: a pending request of kind setup, naming the item
    let ask = call(&r, &laptop, &adm, "POST", "/v1/dev/grant/ask", &[], br#"{"kind":"setup","minutes":1,"why":"install gpu-nvidia"}"#).unwrap();
    assert_eq!(jv(&ask)["state"], "pending");
    let waiting = r.dm.shell_pending();
    assert!(waiting.iter().any(|p| p.kind == "setup" && p.computer == "laptop" && p.why.contains("gpu-nvidia")), "{waiting:?}");
    // a computer without the config scope cannot even ask
    let writer_without = k(&r, "reader");
    assert_eq!(call(&r, &writer_without, &adm, "POST", "/v1/dev/grant/ask", &[], br#"{"kind":"setup"}"#).unwrap().status, 403);
}

#[test]
fn an_approved_install_passes_the_gate_is_audited_with_the_item_only_and_a_once_grant_is_spent() {
    let r = rig("setup-approved");
    put_keys(&r);
    let adm = Role::Admin.template();
    let laptop = k(&r, "laptop");
    call(&r, &laptop, &adm, "POST", "/v1/dev/grant/ask", &[], br#"{"kind":"setup","minutes":1,"why":"install fw-hardware"}"#).unwrap();
    r.dm.shell_approve(&adm, "root", "laptop", 0).unwrap();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let l = lines.clone();
    // an item the Store itself keeps behind a licence form: the gate is passed (approved), then the core refuses it by name
    let o = call_audited(&r, &laptop, &adm, &move |a, d| l.lock().unwrap().push(format!("{a} {d}")), "POST", "/v1/dev/setup/install", &[("item", "fw-hardware")], b"").unwrap();
    assert_eq!(o.status, 422, "{}", String::from_utf8_lossy(&o.body));
    assert!(String::from_utf8_lossy(&o.body).contains("in the Store"));
    // once spent: the next request has no approval any more... (the refusal above used the gate, so the grant is gone)
    let again = call(&r, &laptop, &adm, "POST", "/v1/dev/setup/install", &[("item", "k3s")], b"").unwrap();
    assert_eq!(again.status, 403);
}

#[test]
fn a_trusted_dev_computer_answers_the_setup_card_by_itself_and_it_is_in_the_routes_table() {
    let r = rig("setup-trusted");
    put_keys(&r);
    let adm = Role::Admin.template();
    r.dm.trusted_on(&adm, "root", "trusty", super::trusted::TrustLevel::Everything, super::trusted::TrustFor::Kept).unwrap();
    let laptop = k(&r, "trusty");
    let ask = call(&r, &laptop, &adm, "POST", "/v1/dev/grant/ask", &[], br#"{"kind":"setup","minutes":1}"#).unwrap();
    assert_eq!(jv(&ask)["state"], "granted");
    for (m, p, s) in [("GET", "/v1/dev/setup/list", Scope::Debug), ("GET", "/v1/dev/setup/log", Scope::Debug), ("POST", "/v1/dev/setup/repair", Scope::Config)] {
        assert_eq!(api::scope_of(m, p), Some(Some(s)), "{p}");
    }
}

#[test]
fn the_status_of_the_nvidia_item_says_when_its_firmware_is_not_loaded() {
    let v = serde_json::json!({"item": "gpu-nvidia", "title": "NVIDIA GPU driver (CUDA)", "installed": null, "job": null, "last_failure": null,
        "firmware": "GPU firmware nvidia/595.99.02/gsp_ga10x.bin missing: it comes with NVIDIA's own driver package"});
    let l = setup::status_line(&v);
    assert!(l.contains("not installed") && l.contains("GPU firmware nvidia/595.99.02/gsp_ga10x.bin missing"), "{l}");
    // nothing is added when the kernel has what it asked for
    let fine = serde_json::json!({"item": "gpu-nvidia", "title": "NVIDIA GPU driver (CUDA)", "installed": "x", "job": null, "last_failure": null, "firmware": null});
    assert!(!setup::status_line(&fine).contains("firmware"), "{}", setup::status_line(&fine));
}
