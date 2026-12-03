//! F-CORE-12 / F-CORE-13: the access broker with a real second process and a real UI socket. Uncompiled when written.
//! The broker of a second process (this test binary run again) decides from the store's real approvals file and writes the real log file;
//! a revoke or a time limit made by an administrator over the real socket applies at that process's next call.
//! The second process is `child_broker_decides`: it does nothing unless `IYAKKI_BROKER_CHILD` is set.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentFacetsB6, HelpersB6};
use iyakki_compose::rpc::RpcRoots;
use iyakki_core_api::appcaps::{record_approval, ApprovalBook, CapabilityRequest};
use iyakki_core_api::broker::{Call, Caller, CallerKind};
use iyakki_sec::policy::Role;
use iyakki_shared::accessbroker::{held_list, local, FileLog};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use serde_json::{json, Value};

// no slash: the socket accepts only plain words for an installation
const INST: &str = "notes.ann";
const CHILD_ENV: &str = "IYAKKI_BROKER_CHILD";

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

struct Machine {
    sock: PathBuf,
    data: PathBuf,
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-abr", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), data, _on: on, dir: d }
}

fn signed_in(m: &Machine, name: &str, pw: &str) -> RemoteAgentApi {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteAgentApi::new(rpc)
}

fn req(name: &str) -> CapabilityRequest {
    CapabilityRequest { name: name.into(), why: "x".into(), param: None, extra: Default::default() }
}

fn approve(data: &Path, reqs: &[CapabilityRequest]) {
    let store = iyakki_agent::store::Store::open(data);
    let mut book = iyakki_agent::store::approvals::FileBook(&store);
    book.put(INST, record_approval("ann", "notes", "1.0", "abc", 7, reqs));
}

/// The second process: asks its own broker (no card) and answers `ok` or the refusal's stable code.
#[test]
fn child_broker_decides() {
    let Ok(spec) = std::env::var(CHILD_ENV) else { return };
    let p: Vec<&str> = spec.split('|').collect();
    let (broker, _log) = local(Path::new(p[0]), None);
    let caller = Caller { app: "notes".into(), kind: CallerKind::Store { installation: p[1].into() }, person: "ann".into(), device: "box".into() };
    let unit = (!p[3].is_empty()).then_some(p[3]);
    let r = broker.decide(&Call { caller: &caller, capability: p[2], unit, label: "HD Webcam" });
    println!("ANSWER:{}", r.map_or_else(|d| d.code().to_string(), |()| "ok".into()));
}

/// Runs the second process and returns its answer.
fn ask_other_process(data: &Path, cap: &str, unit: &str) -> String {
    let exe = std::env::current_exe().unwrap();
    let out = Command::new(exe)
        .args(["--exact", "child_broker_decides", "--nocapture", "--test-threads=1"])
        .env(CHILD_ENV, format!("{}|{INST}|{cap}|{unit}", data.display()))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(out.status.success(), "{text}{}", String::from_utf8_lossy(&out.stderr));
    // libtest prints "test name ... " before the marker on the same line
    text.lines().find_map(|l| l.split_once("ANSWER:").map(|(_, a)| a)).unwrap_or_else(|| panic!("the second process gave no answer: {text}")).trim().to_string()
}

#[test]
fn a_second_process_decides_from_the_stores_real_file_and_each_refusal_has_its_stable_code() {
    let m = machine("codes");
    approve(&m.data, &[req("camera.view"), req("notify"), req("microphone.listen")]);
    assert_eq!(ask_other_process(&m.data, "camera.view", "usb:video0"), "ok");
    assert_eq!(ask_other_process(&m.data, "notify", ""), "ok");
    assert_eq!(ask_other_process(&m.data, "net.listen", ""), "not_granted");
    assert_eq!(ask_other_process(&m.data, "no.such.capability", ""), "unknown_capability");
    // a hard ask is never answered by a machine with no screen
    assert_eq!(ask_other_process(&m.data, "microphone.listen", ""), "no_card");
    // the second process wrote the real log file, private, and never any content
    let rows = FileLog::open(&m.data).recent(50);
    assert_eq!(rows.len(), 5, "{rows:?}");
    let reasons: Vec<&str> = rows.iter().rev().map(|r| r.reason.as_str()).collect();
    assert_eq!(reasons, ["", "", "not_granted", "unknown_capability", "no_card"]);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(m.data.join("access/log.jsonl")).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_revoke_over_the_real_socket_applies_at_the_next_call_of_a_second_process_and_every_call_is_logged() {
    let m = machine("revoke");
    approve(&m.data, &[req("camera.view"), req("notify")]);
    assert_eq!(ask_other_process(&m.data, "camera.view", "usb:video0"), "ok");
    // a plain account cannot take it away
    let bob = signed_in(&m, "bob", "bobpass12345");
    assert!(bob.helpers_b6().access_revoke(&m.data, INST, "camera.view").is_err());
    assert_eq!(ask_other_process(&m.data, "camera.view", "usb:video0"), "ok");
    // an administrator can, over the socket
    let ann = signed_in(&m, "ann", "annpass12345");
    assert_eq!(ann.helpers_b6().access_revoke(&m.data, INST, "camera.view"), Ok(true));
    assert_eq!(ask_other_process(&m.data, "camera.view", "usb:video0"), "revoked");
    assert_eq!(ask_other_process(&m.data, "notify", ""), "ok");
    // a second revoke changes nothing
    assert_eq!(ann.helpers_b6().access_revoke(&m.data, INST, "camera.view"), Ok(false));
    let held = held_list(&m.data);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].holds, vec!["notify".to_string()]);
    assert_eq!(held[0].revoked, vec!["camera.view".to_string()]);
    // each process has its own broker, so no call was folded into another: five lines, newest first
    let rows = FileLog::open(&m.data).recent(50);
    let seen: Vec<(String, String)> = rows.iter().rev().map(|r| (r.capability.clone(), r.reason.clone())).collect();
    let want: Vec<(String, String)> =
        [("camera.view", ""), ("camera.view", ""), ("camera.view", "revoked"), ("notify", "")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    assert_eq!(seen, want, "{rows:?}");
}

#[test]
fn a_time_limit_set_over_the_real_socket_ends_the_grant_for_a_second_process() {
    let m = machine("limit");
    approve(&m.data, &[req("camera.view"), req("notify")]);
    let ann = signed_in(&m, "ann", "annpass12345");
    assert!(ann.helpers_b6().access_limit(&m.data, INST, "camera.view", Some(0)).is_err(), "no limit of zero hours");
    let before = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    assert_eq!(ann.helpers_b6().access_limit(&m.data, INST, "camera.view", Some(1)), Ok(true));
    let end = *held_list(&m.data)[0].ends.get("camera.view").expect("the end is kept in the approvals file");
    assert!((before + 3600..=before + 3700).contains(&end), "{end} from {before}");
    assert_eq!(ask_other_process(&m.data, "camera.view", "usb:video0"), "ok", "inside the hour");
    // the hour passes: write an end in the past into the real file, as time would
    {
        let store = iyakki_agent::store::Store::open(&m.data);
        let mut book = iyakki_agent::store::approvals::FileBook(&store);
        let mut a = book.get(INST).unwrap();
        a.extra.insert("ends".into(), json!({ "camera.view": before - 10 }));
        book.put(INST, a);
    }
    let after = ask_other_process(&m.data, "camera.view", "usb:video0");
    assert!(after == "not_granted" || after == "revoked", "an ended grant is refused, got {after}");
    assert_eq!(ask_other_process(&m.data, "notify", ""), "ok", "the other grant is untouched");
    // taking the limit away over the socket does not give back a grant that already ended
    assert_eq!(ann.helpers_b6().access_limit(&m.data, INST, "camera.view", None), Ok(true));
    assert_eq!(ask_other_process(&m.data, "camera.view", "usb:video0"), "ok", "no end any more, still held");
}
