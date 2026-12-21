//! KI-3971: Settings, VPN, Import file and Settings, SSH tunnels, Add answered `unavailable: this core does not serve this call` in the UI program,
//! because the two managers (`vpn_manager`, `ssh_tunnels`) take an audit callback and so were never served. Over a real loopback socket with the real
//! accounts (`ann` administrator, `gus` guest) the program now gets the core's own manager of the person:
//!
//! * the person's NAME crosses and is held to the account signed in on the connection;
//! * the core's audit line is used, not one of the program's;
//! * every change is refused for a guest in words and never reaches the manager; reading is open;
//! * `import_file` is judged by the person's file rules of the core before the manager opens the file, and the program sends only the path.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::facets_b3::{AuditLine, VpnManager};
use iyakki_agent_api::facets_b4::{AuditLineB4, SshTunnels};
use iyakki_agent_api::{AccountsApi, ServicesFacetB3, ServicesFacetB4};
use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::FileScope;
use iyakki_sec::policy::Role;
use iyakki_shared::sshtunnel::Tunnel;
use iyakki_shared::sshtunnel_mgr::{Row as SshRow, TestReport};
use iyakki_shared::store_catalog::Fetch;
use iyakki_shared::vpn_mgr::{Imported, Row as VpnRow};
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope as WireScope, Transport};
use iyakki_ui_rpc::{Host, Obj, RemoteAny, Rpc};
use serde_json::{json, Value};

struct Table;
impl Fetch for Table {
    fn get(&self, _: &str, _: usize) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

/// The core's file rules, reduced: a person may read what lies under one folder.
struct Under(PathBuf);
impl FileScope for Under {
    fn check_read(&self, _p: &iyakki_sec::policy::Policy, _user: &str, p: &Path) -> Result<(), String> {
        if p.starts_with(&self.0) {
            Ok(())
        } else {
            Err("permission denied".into())
        }
    }
}

fn fake_key(n: u8) -> String {
    iyakki_vpn::b64::encode(&[n; 32])
}

fn profile(name: &str) -> iyakki_shared::vpn_mgr::Imported {
    let conf = format!("[Interface]\nPrivateKey = {}\nAddress = 10.8.0.2/24\n\n[Peer]\nPublicKey = {}\nEndpoint = vpn.example.com:51820\nAllowedIPs = 0.0.0.0/0\n", fake_key(0x11), fake_key(0x22));
    let ctx = iyakki_vpn::net::Context { cluster: iyakki_vpn::net::default_cluster_cidrs(), lan: vec![], tunnel: vec![] };
    let (profile, _secrets, warnings) = iyakki_vpn::wgconf::parse(name, conf.as_bytes(), &ctx).unwrap().into_profile("v1");
    Imported { profile, warnings }
}

/// What the core's managers were asked, in order.
type Calls = Arc<Mutex<Vec<String>>>;

/// The core's VPN and SSH tunnel managers of one person: one double for both, as both only note what they were asked.
struct FakeVpn {
    user: String,
    calls: Calls,
    audit: AuditLine,
}
impl VpnManager for FakeVpn {
    fn rows(&self) -> Vec<VpnRow> {
        self.calls.lock().unwrap().push(format!("rows for {}", self.user));
        Vec::new()
    }
    fn import(&self, name: &str, input: &[u8]) -> Result<Imported, String> {
        self.calls.lock().unwrap().push(format!("import {name} {} bytes for {}", input.len(), self.user));
        (self.audit)("vpn.import", name);
        Ok(profile(name))
    }
    fn import_file(&self, name: &str, path: &str) -> Result<Imported, String> {
        self.calls.lock().unwrap().push(format!("import_file {name} {path} for {}", self.user));
        (self.audit)("vpn.import", name);
        Ok(profile(name))
    }
    fn set_enabled(&self, id: &str, on: bool, _now: u64) -> Result<iyakki_vpn::profile::Profile, String> {
        self.calls.lock().unwrap().push(format!("set_enabled {id} {on}"));
        Err("the fake does not connect".into())
    }
    fn remove(&self, id: &str) -> Result<Vec<String>, String> {
        self.calls.lock().unwrap().push(format!("remove {id}"));
        Ok(vec![])
    }
}

struct Core3 {
    calls: Calls,
}
impl ServicesFacetB3 for Core3 {
    fn vpn_manager(&self, user: &str, audit: AuditLine) -> Arc<dyn VpnManager> {
        Arc::new(FakeVpn { user: user.to_string(), calls: self.calls.clone(), audit })
    }
}

impl SshTunnels for FakeVpn {
    fn rows(&self) -> Vec<SshRow> {
        Vec::new()
    }
    fn key_ids(&self) -> Vec<String> {
        vec!["work-key".into()]
    }
    fn save(&self, mut t: Tunnel, new_key: bool) -> Result<Tunnel, String> {
        self.calls.lock().unwrap().push(format!("save {} {}@{}:{} new_key={new_key} for {}", t.name, t.user, t.host, t.port, self.user));
        (self.audit)("ssh.save", &t.name);
        t.id = "t1".into();
        t.local_port = 20022;
        Ok(t)
    }
    fn trust(&self, host: &str, port: u16, fingerprint: &str) -> Result<String, String> {
        self.calls.lock().unwrap().push(format!("trust {host}:{port} {fingerprint}"));
        Ok("trusted".into())
    }
    fn test(&self, id: &str, _now: u64) -> TestReport {
        self.calls.lock().unwrap().push(format!("test {id}"));
        TestReport { ok: true, lines: vec!["reached".into()], untrusted: Vec::new() }
    }
    fn set_enabled(&self, id: &str, on: bool) -> Result<Tunnel, String> {
        self.calls.lock().unwrap().push(format!("set_enabled {id} {on}"));
        Err("the fake does not start".into())
    }
}

struct Core4 {
    calls: Calls,
}
impl ServicesFacetB4 for Core4 {
    fn ssh_tunnels(&self, user: &str, audit: AuditLineB4) -> Arc<dyn SshTunnels> {
        Arc::new(FakeVpn { user: user.to_string(), calls: self.calls.clone(), audit })
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    data: PathBuf,
    audit: Arc<Mutex<Vec<String>>>,
    calls: Calls,
}
impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

fn machine(tag: &str) -> Machine {
    let data = std::env::temp_dir().join(format!("iyakki-vpnssh-wire-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("home")).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    let audit_fn: iyakki_shared::gitkeys::AuditFn = Arc::new(move |what, detail| sink.lock().unwrap().push(format!("{what} {detail}")));
    let calls: Calls = Arc::default();
    let host = Host::new()
        .with_root(Obj::AccountsApi(accounts.clone()))
        .with_root(Obj::ServicesFacetB3(Arc::new(Core3 { calls: calls.clone() })))
        .with_root(Obj::ServicesFacetB4(Arc::new(Core4 { calls: calls.clone() })));
    let scope: Arc<dyn FileScope> = Arc::new(Under(data.join("home")));
    let host = Arc::new(host.with_store_side(Arc::new(Table), audit_fn, accounts, Some(scope), data.clone()).with_login_binding());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(host), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[WireScope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, data, audit, calls }
}

fn rpc(m: &Machine) -> Rpc {
    Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap())
}

fn signed_in(m: &Machine, who: &str) -> Rpc {
    let r = rpc(m);
    let Some(RemoteAny::AccountsApi(a)) = r.root("AccountsApi") else { panic!("the trait is generated") };
    a.authenticate(who, &format!("pw-{who}-1234")).unwrap();
    r
}

fn vpn_of(r: &Rpc, user: &str) -> Arc<dyn VpnManager> {
    let Some(RemoteAny::ServicesFacetB3(b3)) = r.root("ServicesFacetB3") else { panic!("the trait is generated") };
    // the program's own audit callback is dropped on the way: the core passes its own
    b3.vpn_manager(user, Arc::new(|_, _| panic!("the program's audit callback must never run")))
}

fn ssh_of(r: &Rpc, user: &str) -> Arc<dyn SshTunnels> {
    let Some(RemoteAny::ServicesFacetB4(b4)) = r.root("ServicesFacetB4") else { panic!("the trait is generated") };
    b4.ssh_tunnels(user, Arc::new(|_, _| panic!("the program's audit callback must never run")))
}

fn calls(m: &Machine) -> Vec<String> {
    m.calls.lock().unwrap().clone()
}

#[test]
fn the_administrators_import_file_reaches_the_cores_manager_with_the_path_only_and_the_cores_own_audit() {
    let m = machine("vpn-admin");
    let r = signed_in(&m, "ann");
    let vpn = vpn_of(&r, "ann");
    let path = m.data.join("home/Documents/office.conf");
    let got = vpn.import_file("Office", path.to_str().unwrap()).expect("the call is served, not `does not serve this call`");
    assert_eq!(got.profile.name, "Office");
    assert_eq!(calls(&m), [format!("import_file Office {} for ann", path.display())], "the core's manager got the person's name and the path, nothing else");
    assert!(m.audit.lock().unwrap().iter().any(|l| l == "vpn.import Office"), "the core's own audit line was used: {:?}", m.audit.lock().unwrap());
    // pasted text (the clipboard route) travels as the bytes the person pasted
    vpn.import("Pasted", b"[Interface]\n").unwrap();
    assert!(calls(&m).iter().any(|c| c == "import Pasted 12 bytes for ann"));
    assert!(vpn.rows().is_empty(), "reading is served too");
}

#[test]
fn a_file_the_persons_file_rules_do_not_allow_is_refused_before_the_manager_hears_of_it() {
    let m = machine("vpn-scope");
    let r = signed_in(&m, "ann");
    let vpn = vpn_of(&r, "ann");
    for p in ["/etc/shadow", "/root/.ssh/id_ed25519", "/proc/self/environ"] {
        let e = vpn.import_file("X", p).unwrap_err();
        assert!(e.contains("not one this account may read"), "{p}: {e}");
    }
    assert!(calls(&m).is_empty(), "the manager was never asked: {:?}", calls(&m));
}

#[test]
fn a_guest_sees_the_vpn_list_but_every_change_is_refused_in_words_and_never_reaches_the_manager() {
    let m = machine("vpn-guest");
    let r = signed_in(&m, "gus");
    let vpn = vpn_of(&r, "gus");
    assert!(vpn.rows().is_empty());
    let path = m.data.join("home/Documents/a.conf");
    for (what, e) in [
        ("import_file", vpn.import_file("X", path.to_str().unwrap()).unwrap_err()),
        ("import", vpn.import("X", b"x").unwrap_err()),
        ("remove", vpn.remove("v1").unwrap_err()),
        ("set_enabled", vpn.set_enabled("v1", true, 1).unwrap_err()),
    ] {
        assert!(e.contains("Only administrators"), "{what}: {e}");
    }
    assert_eq!(calls(&m), ["rows for gus"], "only the read reached the manager");
}

#[test]
fn a_program_cannot_name_another_person_for_the_manager() {
    let m = machine("vpn-other");
    let r = signed_in(&m, "gus");
    let Some(RemoteAny::ServicesFacetB3(_)) = r.root("ServicesFacetB3") else { panic!("the trait is generated") };
    let mut c = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    let ok = c.call("rpc.call", json!({"obj": 0, "iface": "AccountsApi", "method": "authenticate", "args": ["gus", "pw-gus-1234"]})).unwrap();
    assert!(ok.get("Ok").is_some(), "{ok}");
    for (iface, method) in [("ServicesFacetB3", "vpn_manager"), ("ServicesFacetB4", "ssh_tunnels")] {
        let e = c.call("rpc.call", json!({"obj": 0, "iface": iface, "method": method, "args": ["ann"]})).map_err(|e| e.message).unwrap_err();
        assert!(e.contains("may not act as ann"), "{method}: {e}");
    }
    let v: Value = c.call("rpc.call", json!({"obj": 0, "iface": "ServicesFacetB3", "method": "vpn_manager", "args": ["gus"]})).unwrap();
    assert!(v.is_u64(), "naming oneself hands out a manager: {v}");
}

#[test]
fn the_administrators_tunnel_is_added_tested_trusted_and_switched_through_the_cores_manager_and_its_audit() {
    let m = machine("ssh-admin");
    let r = signed_in(&m, "ann");
    let ssh = ssh_of(&r, "ann");
    assert_eq!(ssh.key_ids(), ["work-key"], "the key names are the vault's, read by the core");
    let t = Tunnel { name: "Wiki".into(), host: "bastion.example.com".into(), port: 22, user: "deploy".into(), key: "work-key".into(), target_host: "wiki.internal".into(), target_port: 80, ..Default::default() };
    let saved = ssh.save(t, false).expect("the call is served, not `does not serve this call`");
    assert_eq!((saved.id.as_str(), saved.local_port), ("t1", 20022));
    assert!(m.audit.lock().unwrap().iter().any(|l| l == "ssh.save Wiki"), "{:?}", m.audit.lock().unwrap());
    let rep = ssh.test("t1", 5);
    assert!(rep.ok && rep.lines == ["reached"]);
    assert_eq!(ssh.trust("bastion.example.com", 22, "SHA256:abc").unwrap(), "trusted");
    assert!(ssh.set_enabled("t1", true).unwrap_err().contains("fake does not start"), "the answer is the manager's own words, not a lost call");
    assert_eq!(calls(&m), ["save Wiki deploy@bastion.example.com:22 new_key=false for ann", "test t1", "trust bastion.example.com:22 SHA256:abc", "set_enabled t1 true"]);
}

#[test]
fn a_guest_cannot_add_test_trust_or_switch_a_tunnel() {
    let m = machine("ssh-guest");
    let r = signed_in(&m, "gus");
    let ssh = ssh_of(&r, "gus");
    assert!(ssh.rows().is_empty() && ssh.key_ids() == ["work-key"]);
    let t = Tunnel { name: "Wiki".into(), host: "bastion.example.com".into(), port: 22, user: "deploy".into(), key: "work-key".into(), ..Default::default() };
    assert!(ssh.save(t, true).unwrap_err().contains("Only administrators"));
    assert!(ssh.trust("bastion.example.com", 22, "SHA256:abc").unwrap_err().contains("Only administrators"));
    assert!(ssh.set_enabled("t1", true).unwrap_err().contains("Only administrators"));
    let rep = ssh.test("t1", 5);
    assert!(!rep.ok && rep.lines[0].contains("Only administrators"));
    assert!(calls(&m).is_empty(), "nothing reached the manager: {:?}", calls(&m));
}
