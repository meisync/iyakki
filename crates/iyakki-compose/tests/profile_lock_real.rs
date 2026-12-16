//! The browser data around the screen lock over the UI socket (KI-1097 `profile_lock`). Real accounts (`ann` an administrator, `bob` a plain
//! person), the real vaults opened by `on_login`, the real audit sink and the real UI socket. Uncompiled when written.
//! Rules checked: the account comes from the connection (the name the screen sends is dropped), nobody signed in is refused, the lock seals only
//! when the person's policy says so, the unlock reads the browser key from the account's own vault (the screen sends none), the beat is the
//! core's, and the audit holds the account and an action word only.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::profilestore::ProfileStore;
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentFacetsB2, AgentFacetsB3, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_core_api::FileScope;
use iyakki_sec::policy::{PolicyOverride, Role};
use iyakki_shared::profilepolicy::Policy;
use iyakki_shared::profilestore::{Status, VAULT_SECRET};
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
    notes: Arc<Notes>,
    sock: PathBuf,
    svc: Arc<Services>,
    /// The core's own data folder.
    data: PathBuf,
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

static HOME_ONCE: Once = Once::new(); // flaky-ok: set once with one constant before any test of this file reads it

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    // the same constant for every test: the machine's own home is "/" and the people's folders come from the file scope
    HOME_ONCE.call_once(|| std::env::set_var("HOME", "/")); // flaky-ok: set once, before any test of this file reads it
    let d = iyakki_agent::testdir::short("iyakki-pl", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
        // the administrator sets the file scope of both accounts to their own home
        let me = u.authenticate("ann", "annpass12345").unwrap();
        for who in ["ann", "bob"] {
            let h = iyakki_agent::corehandle::LocalFileScope.home_root(who, &data).display().to_string();
            let ov = PolicyOverride { fs_read: Some(vec![h.clone()]), fs_write: Some(vec![h]), ..Default::default() };
            u.set_overrides(&me, who, ov).unwrap();
        }
    }
    // F-VAULT-21: a new account starts protected; these tests start from a plain browser profile, so the plain choice is recorded before the first sign-in
    for who in ["bob", "ann"] {
        iyakki_shared::profilestore::set_choice(&data, who, iyakki_shared::profilestore::Choice::Plain);
    }
    svc.on_login("bob", "bobpass12345", false);
    svc.on_login("ann", "annpass12345", true);
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, svc, data, _on: on, dir: d }
}

fn rpc_of(m: &Machine, name: Option<(&str, &str)>) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    if let Some((n, pw)) = name {
        let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([n, pw])).unwrap();
        assert!(s.get("Ok").is_some(), "{s}");
    }
    rpc
}

fn person(m: &Machine, name: &str, pw: &str) -> RemoteAgentApi {
    RemoteAgentApi::new(rpc_of(m, Some((name, pw))))
}

fn nobody(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(rpc_of(m, None))
}

/// A plain browser profile for the account, in the core's data folder.
fn plain_profile(m: &Machine, who: &str) {
    let p = ProfileStore::new(&m.data, who).profile_path();
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("Cookies"), b"a cookie").unwrap();
}

fn seal_on_lock(m: &Machine, who: &str) {
    Policy { lock_seal: true, ..Policy::default() }.save(&m.data, who).unwrap();
}

/// The account's data protected and open, with the lock policy on.
fn open_profile(m: &Machine, who: &str, pw: &str) -> RemoteAgentApi {
    plain_profile(m, who);
    let p = person(m, who, pw);
    p.profile_store().protect_for(&(), who).unwrap();
    seal_on_lock(m, who);
    assert_eq!(ProfileStore::new(&m.data, who).status(), iyakki_agent::profilestore::Status::Open);
    p
}

fn status(m: &Machine, who: &str) -> iyakki_agent::profilestore::Status {
    ProfileStore::new(&m.data, who).status()
}

#[test]
fn the_lock_seals_the_open_data_and_the_unlock_opens_it_again() {
    let m = machine("cycle");
    let bob = open_profile(&m, "bob", "bobpass12345");
    assert_eq!(bob.profile_lock().on_screen_lock(&m.data, "bob"), Ok(true));
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Sealed);
    assert_eq!(bob.profile_lock().on_screen_unlock(&m.data, "bob", None), Ok(true));
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Open);
    // the screen's own view of the state agrees with the core's
    assert_eq!(bob.profile_store().status(&m.data, "bob"), Status::Open);
}

#[test]
fn without_the_policy_the_lock_seals_nothing() {
    let m = machine("policy-off");
    plain_profile(&m, "bob");
    let bob = person(&m, "bob", "bobpass12345");
    bob.profile_store().protect_for(&(), "bob").unwrap();
    assert_eq!(bob.profile_lock().on_screen_lock(&m.data, "bob"), Ok(false));
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Open);
    assert_eq!(bob.profile_lock().on_screen_unlock(&m.data, "bob", None), Ok(false));
}

#[test]
fn the_unlock_reads_the_key_from_the_vault_of_the_account_and_the_screen_sends_none() {
    let m = machine("vault-key");
    let bob = open_profile(&m, "bob", "bobpass12345");
    // a sign-out seals the data and the core forgets the key it held: only the vault has it now
    assert_eq!(bob.profile_store().on_sign_out(&m.data, "bob"), Ok(true));
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Sealed);
    assert!(m.svc.user_get("bob", VAULT_SECRET).is_ok(), "the key is in the vault");
    // a wrong key from the screen is dropped; the core's vault opens it
    assert_eq!(bob.profile_lock().on_screen_unlock(&m.data, "bob", Some("00")), Ok(true));
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Open);
}

#[test]
fn the_unlock_with_no_key_in_the_vault_says_so_and_opens_nothing() {
    let m = machine("no-key");
    let bob = open_profile(&m, "bob", "bobpass12345");
    assert_eq!(bob.profile_store().on_sign_out(&m.data, "bob"), Ok(true));
    // ann never protected anything: her vault holds no browser key, and her own data is not bob's
    plain_profile(&m, "ann");
    let ann = person(&m, "ann", "annpass12345");
    seal_on_lock(&m, "ann");
    assert_eq!(ann.profile_lock().on_screen_unlock(&m.data, "ann", None), Ok(false), "plain data is not sealed: nothing to open");
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Sealed, "bob's data was opened by ann's call");
}

#[test]
fn the_name_the_screen_sends_is_not_used() {
    let m = machine("name");
    let bob = open_profile(&m, "bob", "bobpass12345");
    let ann = open_profile(&m, "ann", "annpass12345");
    // bob's connection names ann: bob's own data is sealed, ann's stays open
    assert_eq!(bob.profile_lock().on_screen_lock(&m.data, "ann"), Ok(true));
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Sealed);
    assert_eq!(status(&m, "ann"), iyakki_agent::profilestore::Status::Open, "ann was sealed by bob's call");
    assert_eq!(bob.profile_lock().on_screen_unlock(&m.data, "ann", None), Ok(true));
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Open);
    assert_eq!(ann.profile_lock().on_screen_lock(&m.data, "bob"), Ok(true));
    assert_eq!(status(&m, "ann"), iyakki_agent::profilestore::Status::Sealed);
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Open, "bob was sealed by ann's call");
}

#[test]
fn nobody_signed_in_is_refused_in_words_and_nothing_changes() {
    let m = machine("nobody");
    let _bob = open_profile(&m, "bob", "bobpass12345");
    let n = nobody(&m);
    for why in [n.profile_lock().on_screen_lock(&m.data, "bob"), n.profile_lock().on_screen_unlock(&m.data, "bob", None)] {
        assert!(why.unwrap_err().to_lowercase().contains("sign"));
    }
    n.profile_lock().tick_in_background(&m.data, "bob", 1_000_000, Box::new(|_| ()));
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Open);
    assert!(m.notes.0.lock().unwrap().iter().all(|(_, e, _)| !e.starts_with("profile.lock") && !e.starts_with("profile.unlock")));
}

#[test]
fn the_wire_has_three_calls_and_no_arguments() {
    let m = machine("wire");
    let _bob = open_profile(&m, "bob", "bobpass12345");
    let rpc = rpc_of(&m, Some(("bob", "bobpass12345")));
    let obj = rpc.call::<u64>("ServicesHandle", 0, "core_profile_lock", json!([])).unwrap();
    assert_eq!(rpc.call::<bool>("CoreProfileLock", obj, "lock", json!([])), Ok(true));
    assert_eq!(rpc.call::<bool>("CoreProfileLock", obj, "unlock", json!([])), Ok(true));
    assert_eq!(rpc.call::<bool>("CoreProfileLock", obj, "beat", json!([])), Ok(true));
    let why = rpc.call::<bool>("CoreProfileLock", obj, "unlock_with", json!(["00"])).unwrap_err();
    assert!(why.contains("no call"), "{why}");
    // a connection that never signed in gets the object but not an answer
    let anon = rpc_of(&m, None);
    let obj = anon.call::<u64>("ServicesHandle", 0, "core_profile_lock", json!([])).unwrap();
    for call in ["lock", "unlock", "beat"] {
        assert!(anon.call::<bool>("CoreProfileLock", obj, call, json!([])).unwrap_err().to_lowercase().contains("sign"), "{call}");
    }
}

#[test]
fn the_beat_is_the_cores_and_the_screen_asks_about_once_in_five_seconds() {
    let m = machine("beat");
    let bob = open_profile(&m, "bob", "bobpass12345");
    // the closure of the screen never crosses and never runs; the call returns at once
    let ran = Arc::new(Mutex::new(false));
    let seen = ran.clone();
    bob.profile_lock().tick_in_background(&m.data, "bob", 1_000_000, Box::new(move |_| *seen.lock().unwrap() = true));
    bob.profile_lock().tick_in_background(&m.data, "bob", 1_000_001, Box::new(|_| ()));
    assert!(!*ran.lock().unwrap(), "the screen's closure was called");
    assert_eq!(status(&m, "bob"), iyakki_agent::profilestore::Status::Open);
}

#[test]
fn the_audit_holds_the_account_and_an_action_word_only() {
    let m = machine("audit");
    let bob = open_profile(&m, "bob", "bobpass12345");
    assert_eq!(bob.profile_lock().on_screen_lock(&m.data, "bob"), Ok(true));
    assert_eq!(bob.profile_lock().on_screen_unlock(&m.data, "bob", None), Ok(true));
    let key = m.svc.user_get("bob", VAULT_SECRET).unwrap().to_string().to_lowercase();
    let rows = m.notes.0.lock().unwrap();
    for word in ["profile.lock", "profile.unlock"] {
        assert!(rows.iter().any(|(_, e, d)| e.to_lowercase() == word && d.to_lowercase().contains("bob")), "no audit line {word}");
    }
    for (_, e, d) in rows.iter().filter(|(_, e, _)| e.starts_with("profile.lock") || e.starts_with("profile.unlock")) {
        let all = format!("{e} {d}").to_lowercase();
        assert!(!all.contains(&key), "the key is in the audit: {all}");
        assert!(!all.contains(&m.dir.to_string_lossy().to_lowercase()), "a path is in the audit: {all}");
    }
}

#[test]
fn a_lock_that_sealed_nothing_leaves_no_audit_line() {
    let m = machine("quiet");
    plain_profile(&m, "bob");
    let bob = person(&m, "bob", "bobpass12345");
    bob.profile_store().protect_for(&(), "bob").unwrap();
    let before = m.notes.0.lock().unwrap().len();
    assert_eq!(bob.profile_lock().on_screen_lock(&m.data, "bob"), Ok(false), "the policy is off");
    let rows = m.notes.0.lock().unwrap();
    assert!(!rows[before..].iter().any(|(_, e, _)| e.starts_with("profile.lock")));
}
