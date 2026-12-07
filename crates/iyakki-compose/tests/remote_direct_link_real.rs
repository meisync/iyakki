//! The direct link (USB-C, Thunderbolt) over the real UI socket (KI-1097 `direct_link_b8`): the Developer page of the UI program read the agent facade's
//! `direct_link_b8()`, which answered the quiet default, so the page ran against a made-up cable. Here the core serves the engine's outputs as `CoreDirectLink`:
//! the real accounts (`ann` an administrator, `bob` a plain person), the real audit sink, the real UI socket and a MADE-UP MACHINE (`FakeEnv`: no interface, no
//! raw socket and no Thunderbolt file is touched) that records every change the core made on it. The program's end is `RemoteAgentApi::direct_link_b8()`, the
//! call the page makes.
//! Linux only: the UI socket reads the peer's credentials (SO_PEERCRED), which macOS does not give, so the server drops every connection there.
#![cfg(target_os = "linux")]

use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AgentFacetsB8, AuditApi, DirectLinkB8};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::directlink::checks::State;
use iyakki_shared::directlink::engine::LinkEngine;
use iyakki_shared::directlink::fake::{iface, FakeEnv};
use iyakki_shared::directlink::tb::{Device, Kind, TbView};
use iyakki_shared::directlink::{beacon::Beacon, Env, Hello, Peer, Snapshot, SpeedSample};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

#[derive(Default)]
struct Notes(Mutex<Vec<(String, String, String)>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
}
impl Notes {
    fn everything(&self) -> String {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect::<Vec<_>>().join("\n")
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

fn beacon() -> Beacon {
    Beacon { host: "other-box".into(), version: "0.1.0-test".into(), role: "target".into(), dev_on: true, pairing_open: true, mac: "02:aa:bb:cc:dd:ee".into(), id: "ffeeddccbbaa99887766554433221100".into(), port: 7979, ip6: None }
}

/// A Thunderbolt cable to a computer that runs IYAKKI with developer mode on and a pairing code open.
fn cable() -> Arc<FakeEnv> {
    let env = Arc::new(FakeEnv::new());
    env.with(|s| {
        let mut i = iface("thunderbolt0", "thunderbolt-net", "02:11:22:33:44:55", true, true);
        i.ipv4 = vec![Ipv4Addr::new(169, 254, 5, 6)];
        s.ifaces = vec![i];
        s.tb = TbView { controller_present: true, driver_loaded: true, security: "user".into(), devices: vec![Device { name: "0-1".into(), kind: Kind::XDomain, authorized: None, vendor: "IYAKKI".into(), model: "other-box".into(), unique_id: "aa-bb".into(), rx_gbps: Some(20.0), tx_gbps: Some(20.0), lanes: Some(2) }], ..TbView::default() };
        s.snapshot = Some(Snapshot { at: 1000, links: vec![], peers: vec![Peer { iface: "thunderbolt0".into(), addr: Ipv4Addr::new(169, 254, 7, 7), addr6: None, beacon: beacon(), last_seen: 999 }] });
        s.hello = Ok(Hello { name: "other-box".into(), version: "0.1.0-test".into(), fingerprint: "AA:BB:CC:DD".into(), pairing_open: true });
        s.speed = Ok(SpeedSample { bytes: 64 << 20, secs: 0.5 });
    });
    env
}

/// The core's machine in the tests: the made-up cable, and the folders the core asked it to be made over.
struct MadeUp {
    env: Arc<FakeEnv>,
    asked: Mutex<Vec<(PathBuf, PathBuf)>>,
}
impl DirectLinkB8 for MadeUp {
    fn real_env(&self, data: &Path, home: &Path) -> Option<Arc<dyn Env>> {
        self.asked.lock().unwrap().push((data.to_path_buf(), home.to_path_buf()));
        Some(self.env.clone())
    }
}

struct Machine {
    notes: Arc<Notes>,
    made: Arc<MadeUp>,
    svc: Arc<Services>,
    sock: PathBuf,
    dir: PathBuf,
    _on: UiServer,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn signed_in(path: &Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-dl", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let made = Arc::new(MadeUp { env: cable(), asked: Mutex::new(Vec::new()) });
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_direct_link(made.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, made, svc, sock, dir: d, _on: on }
}

const ANN: (&str, &str) = ("ann", "annpass12345");
const BOB: (&str, &str) = ("bob", "bobpass12345");

/// The engine the page gets from the program's facade, with the folders the screen would have named (the core must not use them).
fn engine_of(m: &Machine, who: (&str, &str)) -> Arc<dyn LinkEngine> {
    let api = RemoteAgentApi::new(signed_in(&m.sock, who.0, who.1));
    api.direct_link_b8().engine(Path::new("/the/screens/data"), Path::new("/the/screens/home")).expect("the core serves a direct link")
}

#[test]
fn a_signed_in_person_gets_the_check_list_of_the_cables_engine_and_the_core_made_it_over_its_own_folders() {
    let m = machine("check");
    let bob = engine_of(&m, BOB);
    let r = bob.check();
    assert!(r.peer.is_some(), "the page got no peer: {}", r.last);
    assert_eq!(r.checks.len(), 7);
    assert!(r.checks.iter().any(|c| c.state == State::Pass), "no step passed: {:?}", r.checks);
    let asked = m.made.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, m.svc.dir(), "the core used a data folder other than its own");
    assert_eq!(asked[0].1, m.svc.dir().join("devmode").join("client").join("bob"), "the home was not the account's own under the core's folder");
    assert!(!asked[0].0.starts_with("/the/screens") && !asked[0].1.starts_with("/the/screens"), "the screen's folders reached the core");
    // the diagnostic is the core's own text of the last check
    assert!(bob.diagnostic().unwrap().contains("IYAKKI direct link report"));
}

#[test]
fn nobody_signed_in_gets_no_answer_and_the_machine_is_not_touched() {
    let m = machine("nobody");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_direct_link", json!([])).unwrap();
    for (call, args) in [("state", json!([])), ("start", json!(["check", ""])), ("config", json!([])), ("diagnostic", json!([]))] {
        let e = rpc.call::<Value>("CoreDirectLink", id, call, args).expect_err("nobody is signed in");
        assert!(e.contains("sign in"), "{call}: {e}");
    }
    assert!(m.made.asked.lock().unwrap().is_empty(), "the core made a machine for nobody");
    assert!(m.made.env.calls().is_empty());
}

#[test]
fn a_plain_person_cannot_authorize_pair_measure_or_save_and_the_machine_stays_as_it_was() {
    let m = machine("plain");
    let bob = engine_of(&m, BOB);
    bob.check();
    assert!(bob.authorize().unwrap_err().contains("administrator"));
    assert!(bob.pair("K7QFM-2XPRT").unwrap_err().contains("administrator"));
    assert!(bob.speed().unwrap_err().contains("administrator"));
    let c = bob.config();
    let mut asked = c;
    asked.allow_more = true;
    assert!(bob.save_config(&asked).unwrap_err().contains("administrator"));
    assert_eq!(m.made.env.calls(), Vec::<String>::new(), "a plain person's button changed the machine: {:?}", m.made.env.calls());
    assert_eq!(m.made.env.config(), c, "the settings changed");
    assert!(m.notes.everything().contains("directlink.authorize"), "the refusal is not audited: {}", m.notes.everything());
}

#[test]
fn an_administrator_pairs_with_the_code_authorizes_measures_and_saves_and_the_audit_holds_no_code_or_key() {
    let m = machine("admin");
    let ann = engine_of(&m, ANN);
    ann.check();
    // a wrong code reaches the machine once and fails; the right one pairs
    assert!(ann.pair("wrong-code").unwrap_err().contains("wrong"));
    assert_eq!(ann.pair("K7QFM-2XPRT").unwrap(), "Paired with other-box.");
    // a code with a control character never reaches the machine
    let before = m.made.env.calls().iter().filter(|c| c.starts_with("pair ")).count();
    assert!(ann.pair("a\u{7}b").is_err());
    assert_eq!(m.made.env.calls().iter().filter(|c| c.starts_with("pair ")).count(), before);
    // a device that waits for approval is on the cable (no computer joined yet): the core approves the one its own last check offered
    let host = m.made.env.with(|st| std::mem::take(&mut st.tb.devices));
    m.made.env.with(|st| {
        let mut waiting = host[0].clone();
        waiting.kind = Kind::Router;
        waiting.authorized = Some(0);
        st.tb.devices = vec![waiting];
    });
    ann.check();
    let done = ann.authorize().expect("an administrator authorizes");
    assert!(done.contains("approved"), "{done}");
    assert!(m.made.env.calls().iter().any(|c| c.starts_with("authorize 0-1")), "{:?}", m.made.env.calls());
    // the other computer is joined now: the speed run goes through the paired link
    m.made.env.with(|st| st.tb.devices = host);
    ann.check();
    let s = ann.speed().expect("speed after pairing");
    assert!(s.sample.gbit_per_s() > 1.0);
    // the settings are saved on the machine
    let mut c = ann.config();
    c.allow_more = true;
    ann.save_config(&c).unwrap();
    assert!(m.made.env.config().allow_more);
    assert!(ann.config().allow_more, "the program kept an old answer after saving");
    let all = m.notes.everything();
    for word in ["directlink.pair", "directlink.authorize", "directlink.speed", "directlink.config"] {
        assert!(all.contains(word), "no audit line {word}: {all}");
    }
    assert!(!all.contains("K7QFM") && !all.contains("wrong-code"), "the audit holds a pairing code: {all}");
    assert!(!all.contains("aa-bb") && !all.contains(&"ab".repeat(8)), "the audit holds a device or a key: {all}");
}

#[test]
fn the_screen_cannot_reach_the_machines_own_calls_or_name_a_job_the_core_does_not_have() {
    let m = machine("calls");
    let rpc = signed_in(&m.sock, ANN.0, ANN.1);
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_direct_link", json!([])).unwrap();
    // the machine's own calls are not served: no Thunderbolt key, no key store, no raw socket, no pairing call
    for call in ["tb_key", "tb_store_key", "tb_write_authorized", "random_hex32", "arp_probe", "beacon_send", "pair", "real_env", "snapshot", "set_up"] {
        let e = rpc.call::<Value>("CoreDirectLink", id, call, json!(["aa-bb", "k", 1])).expect_err(call);
        assert!(e.contains("has no call"), "{call}: {e}");
    }
    let e = rpc.call::<bool>("CoreDirectLink", id, "start", json!(["format-disk", ""])).unwrap_err();
    assert!(e.contains("not a direct link job"), "{e}");
    assert!(m.made.env.calls().is_empty(), "{:?}", m.made.env.calls());
}

#[test]
fn the_replug_watch_is_a_job_the_program_polls_for_and_its_note_names_the_other_computer() {
    let m = machine("watch");
    let rpc = signed_in(&m.sock, BOB.0, BOB.1);
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_direct_link", json!([])).unwrap();
    // the other computer is on the cable: the watch finds it at once; the answer is a note the program polls for
    assert!(rpc.call::<bool>("CoreDirectLink", id, "start", json!(["watch", "5"])).unwrap());
    let mut note = None;
    iyakki_testkit::wait::wait_until(Duration::from_secs(10), || {
        let st: Value = rpc.call("CoreDirectLink", id, "state", json!([])).unwrap();
        if st["running"].is_null() && st["done"].as_u64() == Some(1) {
            note = Some(st["note"].clone());
            return true;
        }
        false
    });
    let note = note.expect("the watch did not finish");
    assert_eq!(note[0], json!(true), "{note}");
    assert!(note[1].as_str().unwrap().contains("other-box"), "{note}");
}
