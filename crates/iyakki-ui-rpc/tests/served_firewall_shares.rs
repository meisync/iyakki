//! The core's firewall and the shared folders over the UI socket (F-SPLIT-10, KI-1088, KI-1089) on a real loopback socket with the real accounts
//! (`ann` administrator, `gus` guest): who may read, who may change, that the call is held to the account signed in on the connection (also when it is
//! sent raw, as a hostile program would), that every change is one audit line of the core and that the program's engine is a mirror of the core's.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::{AccountsApi, SharedFolderMgr};
use iyakki_core_api::contract::RateLimit;
use iyakki_fw::backend::FakeBackend;
use iyakki_fw::engine::{Clock, Engine, Resolver, Saved, Status, Store};
use iyakki_fw::model::Preset;
use iyakki_fw::remote::{FirewallApi, LocalFirewall};
use iyakki_fw::service::Handle;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::sharedfolder::{Draft, ShareCfg, ShareInfo};
use iyakki_shared::store_catalog::Fetch;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope as WireScope, Transport};
use iyakki_ui_rpc::{serve_core_firewall, serve_core_shares, Host, Obj, RemoteAny, RemoteFirewall, RemoteShares, Rpc, SharesOf};
use serde_json::{json, Value};

struct Table;
impl Fetch for Table {
    fn get(&self, _: &str, _: usize) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

struct Clk(Arc<AtomicI64>);
impl Clock for Clk {
    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}
struct NoDns;
impl Resolver for NoDns {
    fn resolve(&self, _: &str) -> Result<Vec<std::net::IpAddr>, String> {
        Err("no dns here".into())
    }
}
#[derive(Default)]
struct Mem(Mutex<Option<Saved>>);
impl Store for Mem {
    fn load(&self) -> Result<Option<Saved>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn save(&self, s: &Saved) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(s.clone());
        Ok(())
    }
}

/// A shared-folder manager that remembers what it was built for and what it was asked.
#[derive(Default)]
struct Folders {
    built: Mutex<Vec<(String, bool, Policy)>>,
    shares: Mutex<Vec<ShareInfo>>,
    calls: Mutex<Vec<String>>,
}
struct One(Arc<Folders>, String);
impl SharedFolderMgr for One {
    fn create(&self, d: &Draft) -> Result<String, String> {
        if d.folder.starts_with("/etc") {
            return Err("That folder is not one this account may share.".into());
        }
        let id = format!("s{}", self.0.shares.lock().unwrap().len() + 1);
        self.0.calls.lock().unwrap().push(format!("create {} by {} password={}", d.name, self.1, !d.password.is_empty()));
        let cfg = ShareCfg { id: id.clone(), name: d.name.clone(), folder: d.folder.clone(), ..Default::default() };
        self.0.shares.lock().unwrap().push(ShareInfo { cfg, running: false, urls: vec![], clients: 0, requests: 0, error: None, left: None });
        Ok(id)
    }
    fn update(&self, id: &str, _d: &Draft) -> Result<(), String> {
        self.0.calls.lock().unwrap().push(format!("update {id}"));
        Ok(())
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.0.calls.lock().unwrap().push(format!("delete {id}"));
        self.0.shares.lock().unwrap().retain(|s| s.cfg.id != id);
        Ok(())
    }
    fn start(&self, id: &str) -> Result<(), String> {
        self.0.calls.lock().unwrap().push(format!("start {id}"));
        self.0.shares.lock().unwrap().iter_mut().filter(|s| s.cfg.id == id).for_each(|s| s.running = true);
        Ok(())
    }
    fn stop(&self, id: &str) {
        self.0.calls.lock().unwrap().push(format!("stop {id}"));
        self.0.shares.lock().unwrap().iter_mut().filter(|s| s.cfg.id == id).for_each(|s| s.running = false);
    }
    fn new_token(&self, id: &str) -> Result<(), String> {
        self.0.calls.lock().unwrap().push(format!("new_token {id}"));
        Ok(())
    }
    fn list(&self) -> Vec<ShareInfo> {
        self.0.shares.lock().unwrap().clone()
    }
    fn get(&self, id: &str) -> Option<ShareCfg> {
        self.0.shares.lock().unwrap().iter().find(|s| s.cfg.id == id).map(|s| s.cfg.clone())
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    data: std::path::PathBuf,
    audit: Arc<Mutex<Vec<String>>>,
    core: Handle,
    clock: Arc<AtomicI64>,
    folders: Arc<Folders>,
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
    let data = std::env::temp_dir().join(format!("iyakki-served-fwsh-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    let audit_fn: iyakki_shared::gitkeys::AuditFn = Arc::new(move |what, detail| sink.lock().unwrap().push(format!("{what} {detail}")));
    // the core's firewall engine: a fake kernel, a clock we move, booted
    let clock = Arc::new(AtomicI64::new(1_000_000));
    let mut e = Engine::new(Box::new(FakeBackend::default()), Box::new(Clk(clock.clone())), Box::new(NoDns), Box::new(Mem::default()));
    e.sync_dns = false;
    e.boot(false);
    let core = Handle::Own(Arc::new(Mutex::new(e)));
    let api: Arc<dyn FirewallApi> = Arc::new(LocalFirewall::new(core.clone(), iyakki_fw::blocked::BlockLog::new()));
    let folders = Arc::new(Folders::default());
    let f2 = folders.clone();
    let sinks = audit.clone();
    let of = SharesOf {
        manager: Arc::new(move |user, admin, policy, _audit| {
            f2.built.lock().unwrap().push((user.to_string(), admin, policy.clone()));
            let _ = &sinks;
            Arc::new(One(f2.clone(), user.to_string()))
        }),
        lan: Arc::new(|| vec!["192.168.0.20".to_string()]),
    };
    let host = Host::new().with_root(Obj::AccountsApi(accounts.clone())).with_root(serve_core_firewall(api)).with_root(serve_core_shares(of));
    let host = Arc::new(host.with_store_side(Arc::new(Table), audit_fn, accounts, None, data.clone()).with_login_binding());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(host), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[WireScope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, data, audit, core, clock, folders }
}

fn rpc(m: &Machine) -> Rpc {
    Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap())
}

fn accounts(r: &Rpc) -> Arc<dyn AccountsApi> {
    match r.root("AccountsApi") {
        Some(RemoteAny::AccountsApi(a)) => a,
        _ => panic!("the trait is generated"),
    }
}

fn signed_in(m: &Machine, who: &str) -> Rpc {
    let r = rpc(m);
    accounts(&r).authenticate(who, &format!("pw-{who}-1234")).unwrap();
    r
}

fn firewall(r: &Rpc) -> Arc<RemoteFirewall> {
    RemoteFirewall::from_object(r, 0)
}

fn raw(m: &Machine) -> Connection {
    Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap()
}
fn raw_call(c: &mut Connection, iface: &str, method: &str, args: Value) -> Result<Value, String> {
    c.call("rpc.call", json!({"obj": 0, "iface": iface, "method": method, "args": args})).map_err(|e| e.message)
}
fn raw_signed_in(m: &Machine, who: &str) -> Connection {
    let mut c = raw(m);
    let v = raw_call(&mut c, "AccountsApi", "authenticate", json!([who, format!("pw-{who}-1234")])).unwrap();
    assert!(v.get("Ok").is_some(), "{v}");
    c
}

fn audit_has(m: &Machine, needle: &str) -> bool {
    m.audit.lock().unwrap().iter().any(|l| l.contains(needle))
}

// ---------------------------------------------------------------------------------------------------------------- the firewall

#[test]
fn the_administrators_program_reads_and_changes_the_cores_own_engine_with_its_keep_and_every_change_is_audited() {
    let m = machine("fw-admin");
    let r = signed_in(&m, "ann");
    let fw = firewall(&r);
    // the program's engine: nothing of its own, on the clock of the same machine
    let mut mirror = Engine::new(Box::new(iyakki_fw::service::ElsewhereBackend), Box::new(Clk(m.clock.clone())), Box::new(NoDns), Box::new(iyakki_fw::service::ElsewhereStore));
    mirror.set_remote(fw.clone());
    mirror.load_state(fw.state().unwrap()).unwrap();
    assert!(mirror.managed(), "the core's engine is booted, the mirror says so");
    assert_eq!(mirror.status(), m.core.lock().status());
    let mut cfg = mirror.config().clone();
    cfg.set_preset(Preset::WebServer, true);
    mirror.propose(cfg, "ann").unwrap();
    assert!(matches!(m.core.lock().status(), Status::Pending { .. }), "the CORE's table is waiting for Keep: {:?}", m.core.lock().status());
    assert!(m.core.lock().config().has(Preset::WebServer));
    m.clock.fetch_add(15, Ordering::SeqCst);
    assert_eq!(mirror.status(), Status::Pending { secs_left: 45 });
    mirror.keep("ann").unwrap();
    assert_eq!(m.core.lock().status(), Status::On);
    mirror.revert_by("ann", "ann pressed Revert").unwrap_err(); // nothing waits any more: the core's own words come back
    let mut cfg = mirror.config().clone();
    cfg.set_preset(Preset::MediaServer, true);
    mirror.propose(cfg, "ann").unwrap();
    mirror.revert_by("ann", "ann pressed Revert").unwrap();
    assert!(!m.core.lock().config().has(Preset::MediaServer));
    mirror.disable_now("ann").unwrap();
    assert_eq!(m.core.lock().status(), Status::Off, "the emergency switch took the core's table out");
    mirror.request_dns_refresh_by("ann").unwrap();
    fw.clear_blocked("ann").unwrap();
    for call in ["propose", "keep", "revert", "disable_now", "refresh_dns", "clear_blocked"] {
        assert!(audit_has(&m, &format!("firewall.ui.{call} ann via the UI program: done")), "{call}: {:?}", m.audit.lock().unwrap());
    }
    // the engine's own lines name the person too
    assert!(m.core.lock().state().events.iter().any(|l| l.contains("firewall.keep") && l.contains("ann")));
    assert!(!m.audit.lock().unwrap().iter().any(|l| l.contains("web") && l.contains("rule")), "a rule's text is not in the audit line");
}

#[test]
fn a_guest_sees_the_firewall_but_every_change_is_refused_in_words_audited_and_leaves_the_engine_alone() {
    let m = machine("fw-guest");
    let r = signed_in(&m, "gus");
    let fw = firewall(&r);
    let before = m.core.lock().state();
    assert!(fw.state().is_ok(), "the page shows the firewall to every signed-in person");
    let mut cfg = before.cfg.clone();
    cfg.set_preset(Preset::WebServer, true);
    for (name, e) in [("propose", fw.propose("gus", cfg).unwrap_err()), ("keep", fw.keep("gus").unwrap_err()), ("revert", fw.revert("gus", "x").unwrap_err()), ("disable_now", fw.disable_now("gus").unwrap_err())] {
        assert!(e.contains("Only administrators"), "{name}: {e}");
    }
    assert!(fw.refresh_dns("gus").unwrap_err().contains("Only administrators"));
    assert!(fw.clear_blocked("gus").unwrap_err().contains("Only administrators"));
    assert_eq!(m.core.lock().state().cfg, before.cfg, "the core's settings did not move");
    assert_eq!(m.core.lock().status(), before.status);
    assert!(audit_has(&m, "firewall.ui.propose gus via the UI program: refused: Only administrators"), "{:?}", m.audit.lock().unwrap());
}

#[test]
fn nobody_signed_in_reads_nothing_and_changes_nothing() {
    let m = machine("fw-nobody");
    let r = rpc(&m);
    let fw = firewall(&r);
    let e = fw.state().unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    assert!(fw.disable_now("ann").is_err());
    assert_eq!(m.core.lock().status(), Status::On, "still on");
}

#[test]
fn on_the_raw_wire_a_call_naming_another_account_or_a_guest_asking_as_an_administrator_is_refused() {
    let m = machine("fw-raw");
    let cfg = serde_json::to_value(m.core.lock().config().clone()).unwrap();
    // the administrator's connection names the guest, and the guest's connection names the administrator
    let mut a = raw_signed_in(&m, "ann");
    let e = raw_call(&mut a, "CoreFirewall", "disable_now", json!(["gus"])).unwrap_err();
    assert!(e.contains("may not act as gus"), "{e}");
    let mut g = raw_signed_in(&m, "gus");
    for (method, args) in [("propose", json!(["ann", cfg])), ("keep", json!(["ann"])), ("revert", json!(["ann", "x"])), ("disable_now", json!(["ann"])), ("refresh_dns", json!(["ann"])), ("clear_blocked", json!(["ann"]))] {
        let e = raw_call(&mut g, "CoreFirewall", method, args).unwrap_err();
        assert!(e.contains("may not act as ann"), "{method}: {e}");
    }
    // the guest naming itself is not an administrator
    let e = raw_call(&mut g, "CoreFirewall", "disable_now", json!(["gus"])).unwrap_err();
    assert!(e.contains("Only administrators"), "{e}");
    // a call with no name at all, and a call the object does not have
    assert!(raw_call(&mut g, "CoreFirewall", "disable_now", json!([])).is_err());
    assert!(raw_call(&mut g, "CoreFirewall", "set_everything", json!([])).unwrap_err().contains("no call"));
    assert_eq!(m.core.lock().status(), Status::On);
    // a name that is not one of the core's accounts
    let e = raw_call(&mut a, "CoreFirewall", "keep", json!(["mallory"])).unwrap_err();
    assert!(e.contains("may not act as mallory"), "{e}");
    assert!(m.audit.lock().unwrap().iter().any(|l| l.starts_with("ui.login.refused gus named ann")), "the refusal is in the audit log: {:?}", m.audit.lock().unwrap());
}

// ---------------------------------------------------------------------------------------------------------------- shared folders

fn draft(name: &str, folder: &str) -> Draft {
    Draft { name: name.into(), folder: folder.into(), password: "s3cret-pass".into(), ..Default::default() }
}

#[test]
fn a_person_makes_starts_and_stops_a_share_and_the_manager_is_built_in_the_core_from_the_account_never_the_programs_word() {
    let m = machine("sh-make");
    let r = signed_in(&m, "gus");
    let shares = RemoteShares::from_object(&r, 0, "gus");
    // the program passes whatever it likes as the admin flag and the policy: the shares object does not even take them
    let id = shares.create(&draft("photos", "/home/gus/photos")).unwrap();
    shares.start(&id).unwrap();
    assert!(shares.list().iter().any(|s| s.cfg.id == id && s.running), "{:?}", shares.list());
    assert_eq!(shares.get(&id).unwrap().name, "photos");
    shares.update(&id, &draft("photos 2", "/home/gus/photos")).unwrap();
    shares.stop(&id);
    assert!(shares.list().iter().all(|s| !s.running));
    shares.new_token(&id).unwrap();
    shares.delete(&id).unwrap();
    assert!(shares.list().is_empty());
    assert_eq!(shares.lan_addresses(), vec!["192.168.0.20".to_string()]);
    let built = m.folders.built.lock().unwrap().clone();
    assert!(built.iter().all(|(u, admin, policy)| u == "gus" && !admin && *policy == iyakki_sec::policy::Policy::resolve(Role::Guest, &Default::default())), "the guest's own role and policy: {built:?}");
    for call in ["create", "start", "update", "stop", "new_token", "delete"] {
        assert!(audit_has(&m, &format!("shares.ui.{call} gus via the UI program")), "{call}: {:?}", m.audit.lock().unwrap());
    }
    assert!(!m.audit.lock().unwrap().iter().any(|l| l.contains("s3cret-pass")), "a password is never in an audit line");
}

#[test]
fn an_administrators_manager_is_built_as_one_and_a_folder_the_manager_refuses_comes_back_in_its_words() {
    let m = machine("sh-admin");
    let r = signed_in(&m, "ann");
    let shares = RemoteShares::from_object(&r, 0, "ann");
    assert!(shares.create(&draft("etc", "/etc/secret")).unwrap_err().contains("not one this account may share"));
    assert!(audit_has(&m, "shares.ui.create ann via the UI program: new share \"etc\" refused"), "{:?}", m.audit.lock().unwrap());
    assert!(shares.list().is_empty());
    assert!(shares.create(&draft("docs", "/home/ann/docs")).is_ok());
    assert!(m.folders.built.lock().unwrap().iter().any(|(u, admin, _)| u == "ann" && *admin));
    // the package drop takes a folder the program would choose: not served, said in words
    let e = shares.create_package_drop(std::path::Path::new("/home/ann"), "pw").unwrap_err();
    assert!(e.contains("does not serve"), "{e}");
}

#[test]
fn shares_of_another_account_and_a_connection_nobody_signed_in_on_are_out_of_reach_also_on_the_raw_wire() {
    let m = machine("sh-raw");
    // nobody signed in
    let mut n = raw(&m);
    let e = raw_call(&mut n, "CoreShares", "list", json!(["gus"])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    let mut g = raw_signed_in(&m, "gus");
    let draft = serde_json::to_value(draft("x", "/home/gus/x")).unwrap();
    for (method, args) in [("list", json!(["ann"])), ("get", json!(["ann", "s1"])), ("create", json!(["ann", draft])), ("update", json!(["ann", "s1", draft])), ("delete", json!(["ann", "s1"])), ("start", json!(["ann", "s1"])), ("stop", json!(["ann", "s1"])), ("new_token", json!(["ann", "s1"])), ("tick", json!(["ann"])), ("lan_addresses", json!(["ann"])), ("running_total", json!(["ann"])), ("stop_everything", json!(["ann"]))] {
        let e = raw_call(&mut g, "CoreShares", method, args).unwrap_err();
        assert!(e.contains("may not act as ann"), "{method}: {e}");
    }
    assert!(m.folders.shares.lock().unwrap().is_empty() && m.folders.calls.lock().unwrap().is_empty(), "nothing reached a manager");
    // the guest itself works, and `create_package_drop` is not a call of the object at all
    assert!(raw_call(&mut g, "CoreShares", "list", json!(["gus"])).is_ok());
    assert!(raw_call(&mut g, "CoreShares", "create_package_drop", json!(["gus", "/x", "pw"])).unwrap_err().contains("no call"));
}

#[test]
fn stop_all_and_the_running_count_are_the_persons_own_over_the_socket_audited_and_never_another_accounts() {
    let m = machine("sh-stopall");
    let r = signed_in(&m, "gus");
    let shares = RemoteShares::from_object(&r, 0, "gus");
    assert_eq!(shares.running_total().unwrap(), 0);
    assert_eq!(shares.stop_everything().unwrap(), 0, "nothing runs: nothing stopped");
    let a = shares.create(&draft("a", "/home/gus/a")).unwrap();
    let b = shares.create(&draft("b", "/home/gus/b")).unwrap();
    let _c = shares.create(&draft("c", "/home/gus/c")).unwrap();
    shares.start(&a).unwrap();
    shares.start(&b).unwrap();
    assert_eq!(shares.running_total().unwrap(), 2);
    assert_eq!(shares.stop_everything().unwrap(), 2);
    assert!(shares.list().iter().all(|s| !s.running), "{:?}", shares.list());
    assert_eq!(shares.running_total().unwrap(), 0);
    assert!(audit_has(&m, "shares.ui.stop_everything gus via the UI program: 2 running share(s) done"), "{:?}", m.audit.lock().unwrap());
    // the raw wire: nobody signed in
    let mut n = raw(&m);
    for method in ["running_total", "stop_everything"] {
        let e = raw_call(&mut n, "CoreShares", method, json!(["gus"])).unwrap_err();
        assert!(e.contains("nobody is signed in"), "{method}: {e}");
    }
}

#[test]
fn a_program_asking_as_another_person_is_told_so_and_never_answers_nothing_was_running() {
    let m = machine("sh-stopall-other");
    let r = signed_in(&m, "gus");
    let shares = RemoteShares::from_object(&r, 0, "ann");
    let e = shares.stop_everything().unwrap_err();
    assert!(e.contains("may not act as ann"), "{e}");
    let e = shares.running_total().unwrap_err();
    assert!(e.contains("may not act as ann"), "{e}");
}
