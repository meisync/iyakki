//! The Settings, Developer mode page over the real UI socket (F-SDK-720): the six `DevModeApi` objects against the real developer mode, the real accounts
//! (`ann` an administrator, `bob` a plain person, each on a connection of their own) and the real audit sink. Allowed, refused and audited, for every
//! object; a plain person can neither pair nor change a scope nor answer a card; a policy the program forges is never read. Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent::devmode::DevMode;
use iyakki_agent_api::{AuditApi, DevPairing, DevRelay, DevTrust};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::devmode::scopes::Scope;
use iyakki_shared::devmode_types::trusted::{TrustFor, TrustLevel};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteDevModeApi, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// An audit log that keeps what it was given.
#[derive(Default)]
struct Notes(Mutex<Vec<(String, String, String)>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> std::path::PathBuf {
        std::path::PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<std::path::PathBuf, String> {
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
    fn lines(&self, event: &str) -> Vec<String> {
        self.0.lock().unwrap().iter().filter(|(_, e, _)| e == event).map(|(_, _, d)| d.clone()).collect()
    }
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
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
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
    core_dev: DevMode,
    ann: Person,
    bob: Person,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: std::path::PathBuf,
}

/// One person on a connection of their own: the remote developer mode, the raw connection and the objects' ids.
struct Person {
    rpc: Rpc,
    dev: Arc<RemoteDevModeApi>,
    ids: Vec<u64>,
    policy: Policy,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn person(path: &std::path::Path, name: &'static str, pw: &str, role: Role) -> Person {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    let ids = rpc.call::<Vec<u64>>("ServicesHandle", 0, "dev_mode_api", json!([])).unwrap();
    let dev = RemoteDevModeApi::connect(&rpc).expect("the core serves developer mode").with_keep(Duration::ZERO);
    Person { rpc, dev, ids, policy: role.template() }
}

impl Person {
    /// A call as a hostile UI would send it: object index, method, arguments as they go on the wire.
    fn raw(&self, obj: usize, iface: &str, method: &str, args: Value) -> Result<Value, String> {
        self.rpc.call::<Value>(iface, self.ids[obj], method, args)
    }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-devapi", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let ann = person(on.path(), "ann", "annpass12345", Role::Admin);
    let bob = person(on.path(), "bob", "bobpass12345", Role::User);
    Machine { notes, core_dev: DevMode::open(svc.dir()), ann, bob, _on: on, dir: d }
}

/// Developer mode on, a computer paired as `ann` through the on-screen code (the way `iyakki dev pair` finishes it).
fn paired(m: &Machine, computer: &str) -> String {
    m.ann.dev.enable(&m.ann.policy, "ann", 4).unwrap();
    let p = m.ann.dev.start_pairing(&m.ann.policy, "ann").unwrap();
    let k = iyakki_agent::pkg::new_signing_key().unwrap();
    let hex = iyakki_shared::pkg::public_key_hex(&k);
    let fp = "AA:BB";
    let proof = iyakki_agent::devmode::auth::pair_proof(&iyakki_agent::devmode::auth::pair_key(&p.code, fp).unwrap(), fp, &hex, computer);
    m.core_dev.complete_pairing(fp, computer, &hex, &proof).unwrap();
    p.code
}

const OBJECTS: [&str; 6] = ["DevModeSwitch", "DevModePairing", "DevModeScopes", "DevModeTrust", "DevModeRelay", "DevModeActivity"];

// ---------------------------------------------------------------------------------------------------------------- DevModeSwitch

#[test]
fn the_switch_is_the_administrators_and_every_change_is_one_audit_line() {
    let m = machine("switch");
    assert!(!m.ann.dev.is_on());
    assert!(m.bob.dev.enable(&m.bob.policy, "bob", 4).is_err(), "a plain person cannot switch it on");
    assert!(!m.ann.dev.is_on());
    let st = m.ann.dev.enable(&m.ann.policy, "ann", 4).unwrap();
    assert!(st.enabled && st.until > st.since);
    assert!(m.ann.dev.is_on() && m.bob.dev.is_on(), "is_on is the one answer anybody may have");
    assert!(m.ann.dev.now() > 0 && !m.ann.dev.status_text().is_empty());
    assert_eq!(m.bob.dev.now(), 0, "the rest of the state is for the administrator");
    assert!(m.bob.dev.status_text().is_empty() && !m.bob.dev.state().enabled);
    assert!(m.ann.dev.extend(&m.ann.policy, "ann", 2).unwrap().until > st.until);
    m.ann.dev.disable(&m.ann.policy, "ann").unwrap();
    assert!(!m.ann.dev.is_on());
    let l = m.notes.lines("devmode.ui.enable");
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(l[0].starts_with("bob via the UI program: refused"), "{l:?}");
    assert_eq!(l[1], "ann via the UI program: done");
    assert_eq!(m.notes.lines("devmode.ui.disable"), vec!["ann via the UI program: done".to_string()]);
    assert_eq!(m.notes.lines("devmode.ui.extend").len(), 1);
}

// ---------------------------------------------------------------------------------------------------------------- DevModePairing

#[test]
fn a_computer_pairs_through_the_code_and_only_the_administrator_sees_the_code() {
    let m = machine("pairing");
    assert!(m.bob.dev.start_pairing(&m.bob.policy, "bob").is_err());
    m.ann.dev.enable(&m.ann.policy, "ann", 4).unwrap();
    assert!(m.bob.dev.start_pairing(&m.bob.policy, "bob").is_err(), "a plain person cannot pair, with developer mode on");
    let p = m.ann.dev.start_pairing(&m.ann.policy, "ann").unwrap();
    assert!(!p.code.is_empty());
    assert_eq!(m.ann.dev.pairing().map(|x| x.code), Some(p.code.clone()));
    assert_eq!(m.bob.dev.pairing(), None, "the code is not shown to a plain person");
    assert!(m.bob.raw(1, "DevModePairing", "pairing", json!([])).unwrap_err().contains("administrators"));
    // a plain person cannot cancel it either, and the refusal is a line
    m.bob.dev.cancel_pairing();
    assert!(m.ann.dev.pairing().is_some());
    assert_eq!(m.notes.lines("devmode.ui.cancel_pairing").len(), 1);
    assert!(m.notes.lines("devmode.ui.cancel_pairing")[0].starts_with("bob via the UI program: refused"));
    // the computer pairs; the administrator sees the key, a plain person does not
    let k = iyakki_agent::pkg::new_signing_key().unwrap();
    let hex = iyakki_shared::pkg::public_key_hex(&k);
    let proof = iyakki_agent::devmode::auth::pair_proof(&iyakki_agent::devmode::auth::pair_key(&p.code, "AA:BB").unwrap(), "AA:BB", &hex, "laptop");
    m.core_dev.complete_pairing("AA:BB", "laptop", &hex, &proof).unwrap();
    assert_eq!(m.ann.dev.keys().iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec!["laptop".to_string()]);
    assert!(m.bob.dev.keys().is_empty());
    assert_eq!(m.ann.dev.paired_computer("laptop").map(|p| p.account), Some("ann".to_string()));
    assert!(m.bob.dev.paired_computer("laptop").is_none());
    // a second code, cancelled
    m.ann.dev.start_pairing(&m.ann.policy, "ann").unwrap();
    m.ann.dev.cancel_pairing();
    assert!(m.ann.dev.pairing().is_none());
    // the diagnostic scopes
    assert!(m.bob.dev.grant_diagnostic(&m.bob.policy, "bob", "laptop").is_err());
    let key = m.ann.dev.grant_diagnostic(&m.ann.policy, "ann", "laptop").unwrap();
    assert!(key.scopes.iter().any(|s| s == "debug") && !key.scopes.iter().any(|s| s == "update"));
    // removing it
    assert!(m.bob.dev.remove_pairing(&m.bob.policy, "bob", "laptop").is_err());
    assert!(m.ann.dev.remove_pairing(&m.ann.policy, "ann", "laptop").is_ok());
    assert!(m.ann.dev.keys().is_empty());
    for c in ["start_pairing", "remove_pairing", "grant_diagnostic"] {
        let l = m.notes.lines(&format!("devmode.ui.{c}"));
        assert!(l.iter().any(|x| x.starts_with("bob via the UI program: refused")), "{c}: {l:?}");
        assert!(l.iter().any(|x| x == "ann via the UI program: done"), "{c}: {l:?}");
    }
    // no pairing code, key or fingerprint is in any audit line
    let all = m.notes.everything();
    assert!(!all.contains(&p.code) && !all.contains(&hex), "a secret reached the audit log");
}

// ---------------------------------------------------------------------------------------------------------------- DevModeScopes

#[test]
fn a_scope_toggle_is_the_administrators_and_lands_in_the_activity_log() {
    let m = machine("scopes");
    paired(&m, "laptop");
    assert!(m.bob.dev.set_scope(&m.bob.policy, "bob", "laptop", Scope::Files, true).is_err(), "a plain person cannot change a scope");
    assert!(!m.core_dev.keys()[0].scopes.iter().any(|s| s == "files"));
    let k = m.ann.dev.set_scope(&m.ann.policy, "ann", "laptop", Scope::Files, true).unwrap();
    assert!(k.scopes.iter().any(|s| s == "files"));
    assert!(m.core_dev.keys()[0].scopes.iter().any(|s| s == "files"), "the core's own state changed");
    let k = m.ann.dev.set_scope(&m.ann.policy, "ann", "laptop", Scope::Files, false).unwrap();
    assert!(!k.scopes.iter().any(|s| s == "files"));
    assert!(m.ann.dev.set_scope(&m.ann.policy, "ann", "nobody", Scope::Files, true).is_err());
    // a scope the core does not know is refused by name, never guessed
    assert!(m.ann.raw(2, "DevModeScopes", "set_scope", json!(["ann", m.ann.policy, "laptop", "root", true])).unwrap_err().contains("not a developer-mode scope"));
    // the scopes of the open pairing
    m.ann.dev.start_pairing(&m.ann.policy, "ann").unwrap();
    assert!(m.bob.dev.set_pairing_scope(&m.bob.policy, "bob", Scope::Debug, true).is_err());
    assert!(m.ann.dev.set_pairing_scope(&m.ann.policy, "ann", Scope::Debug, true).unwrap().iter().any(|s| s == "debug"));
    // the web service and core contract scopes and the contract switch
    assert!(m.bob.dev.set_core_enabled(&m.bob.policy, "bob", true).is_err());
    assert!(!m.ann.dev.core_enabled());
    m.ann.dev.set_core_enabled(&m.ann.policy, "ann", true).unwrap();
    assert!(m.ann.dev.core_enabled() && m.core_dev.core_enabled());
    let api = m.ann.dev.api_scopes("laptop");
    assert!(api.is_empty(), "{api:?}");
    assert!(m.bob.dev.set_api_scope(&m.bob.policy, "bob", "laptop", "settings:read", true).is_err());
    assert!(m.bob.dev.set_core_scope(&m.bob.policy, "bob", "laptop", "settings:read", true).is_err());
    let now = m.ann.dev.set_core_scope(&m.ann.policy, "ann", "laptop", "settings:read", true).unwrap();
    assert!(now.iter().any(|s| s == "settings:read"), "{now:?}");
    assert_eq!(m.ann.dev.core_scopes("laptop"), now);
    assert!(m.bob.dev.core_scopes("laptop").is_empty() && m.bob.raw(2, "DevModeScopes", "core_scopes", json!(["laptop"])).is_err());
    // the engine's own log line and the core's audit lines
    assert!(m.ann.dev.activity(50).iter().any(|a| a.action == "devmode.scope.grant" && a.detail.contains("files")));
    for c in ["set_scope", "set_pairing_scope", "set_core_enabled", "set_api_scope", "set_core_scope"] {
        let l = m.notes.lines(&format!("devmode.ui.{c}"));
        assert!(l.iter().any(|x| x.starts_with("bob via the UI program: refused")), "{c}: {l:?}");
    }
    assert!(m.notes.lines("devmode.ui.set_scope").iter().any(|x| x == "ann via the UI program: done"));
}

// ---------------------------------------------------------------------------------------------------------------- DevModeTrust

#[test]
fn the_trust_switch_the_cards_and_the_automatic_approvals_are_the_administrators() {
    let m = machine("trust");
    paired(&m, "laptop");
    m.ann.dev.set_scope(&m.ann.policy, "ann", "laptop", Scope::Shell, true).unwrap();
    // the trusted-computer switch
    assert!(m.bob.dev.trusted_on(&m.bob.policy, "bob", "laptop", TrustLevel::Everything, TrustFor::Kept).is_err());
    assert!(m.ann.dev.trusted_list().is_empty());
    let t = m.ann.dev.trusted_on(&m.ann.policy, "ann", "laptop", TrustLevel::Everything, TrustFor::Hours(4)).unwrap();
    assert_eq!((t.computer.as_str(), t.by.as_str(), t.level), ("laptop", "ann", TrustLevel::Everything));
    assert_eq!(m.ann.dev.trusted_list(), vec![t.clone()]);
    assert!(m.bob.dev.trusted_list().is_empty(), "the list is not shown to a plain person");
    assert!(m.bob.dev.trusted_off(&m.bob.policy, "bob", "laptop").is_err());
    assert_eq!(m.ann.dev.trusted_list().len(), 1);
    m.ann.dev.trusted_off(&m.ann.policy, "ann", "laptop").unwrap();
    assert!(m.ann.dev.trusted_list().is_empty());
    // an approval card: queued by the computer's own request in the core, answered only by the administrator
    let key = m.core_dev.keys().remove(0);
    m.core_dev.shell_request(&key, false, 10, "look at the logs").unwrap();
    assert_eq!(m.ann.dev.shell_pending().len(), 1);
    assert!(m.bob.dev.shell_pending().is_empty(), "the card is not shown to a plain person");
    assert!(m.bob.dev.shell_approve(&m.bob.policy, "bob", "laptop", 10).is_err(), "a plain person cannot answer a card");
    assert!(m.bob.dev.shell_deny(&m.bob.policy, "bob", "laptop").is_err());
    assert_eq!(m.core_dev.shell_pending().len(), 1, "the card is still open");
    // a forged policy changes nothing: the core reads the account's own
    assert!(m.bob.raw(3, "DevModeTrust", "shell_approve", json!(["bob", Role::Admin.template(), "laptop", 10])).is_err());
    assert_eq!(m.core_dev.shell_pending().len(), 1);
    // naming the administrator on a plain person's connection is refused before the call runs
    assert!(m.bob.raw(3, "DevModeTrust", "shell_approve", json!(["ann", m.ann.policy, "laptop", 10])).is_err());
    assert_eq!(m.core_dev.shell_pending().len(), 1);
    let g = m.ann.dev.shell_approve(&m.ann.policy, "ann", "laptop", 10).unwrap();
    assert_eq!((g.computer.as_str(), g.by.as_str()), ("laptop", "ann"));
    assert!(m.ann.dev.shell_pending().is_empty());
    m.ann.dev.shell_end(&m.ann.policy, "ann", "laptop").unwrap();
    m.core_dev.shell_request(&key, false, 10, "again").unwrap();
    m.ann.dev.shell_deny(&m.ann.policy, "ann", "laptop").unwrap();
    assert!(m.ann.dev.shell_pending().is_empty(), "the refused card is gone");
    // the automatic approvals
    assert!(m.bob.dev.shell_auto_on(&m.bob.policy, "bob", "laptop", 4).is_err());
    let a = m.ann.dev.shell_auto_on(&m.ann.policy, "ann", "laptop", 4).unwrap();
    assert_eq!(m.ann.dev.shell_auto_list(), vec![a]);
    assert!(m.bob.dev.shell_auto_list().is_empty());
    assert!(m.bob.dev.shell_auto_off(&m.bob.policy, "bob", "laptop").is_err());
    m.ann.dev.shell_auto_off(&m.ann.policy, "ann", "laptop").unwrap();
    assert!(m.ann.dev.shell_auto_list().is_empty());
    // the restart grant
    assert!(m.bob.dev.restart_grant_on(&m.bob.policy, "bob", "laptop").is_err());
    let r = m.ann.dev.restart_grant_on(&m.ann.policy, "ann", "laptop").unwrap();
    assert_eq!(r.computer, "laptop");
    assert_eq!(m.ann.dev.restart_grant_list().len(), 1);
    assert!(m.ann.dev.restart_grant_active("laptop") || m.ann.dev.restart_grant_list()[0].awaiting_start);
    assert!(m.bob.dev.restart_grant_list().is_empty() && !m.bob.dev.restart_grant_active("laptop"));
    assert!(m.bob.dev.restart_grant_persist(&m.bob.policy, "bob", "laptop").is_err());
    assert!(m.bob.dev.restart_grant_off(&m.bob.policy, "bob", "laptop").is_err());
    m.ann.dev.restart_grant_off(&m.ann.policy, "ann", "laptop").unwrap();
    assert!(m.ann.dev.restart_grant_list().is_empty());
    for c in ["trusted_on", "trusted_off", "shell_approve", "shell_deny", "shell_auto_on", "shell_auto_off", "restart_grant_on", "restart_grant_persist", "restart_grant_off"] {
        assert!(m.notes.lines(&format!("devmode.ui.{c}")).iter().any(|x| x.starts_with("bob via the UI program: refused")), "{c}");
    }
    for c in ["trusted_on", "trusted_off", "shell_approve", "shell_end", "shell_auto_on", "shell_auto_off", "restart_grant_on", "restart_grant_off"] {
        assert!(m.notes.lines(&format!("devmode.ui.{c}")).iter().any(|x| x == "ann via the UI program: done"), "{c}");
    }
}

// ---------------------------------------------------------------------------------------------------------------- DevModeRelay

#[test]
fn the_relay_the_certificate_and_the_firewall_questions_are_the_administrators() {
    let m = machine("relay");
    paired(&m, "laptop");
    assert!(m.bob.dev.cert_fingerprint().is_none());
    assert!(m.bob.raw(4, "DevModeRelay", "cert_fingerprint", json!([])).is_err());
    assert!(m.bob.dev.set_relay_enabled(&m.bob.policy, "bob", true).is_err());
    assert!(!m.ann.dev.relay_enabled());
    m.ann.dev.set_relay_enabled(&m.ann.policy, "ann", true).unwrap();
    assert!(m.ann.dev.relay_enabled() && m.core_dev.relay_enabled());
    assert!(!m.bob.dev.relay_enabled(), "the answer is not shown to a plain person");
    assert_eq!(m.ann.dev.relay_url(), m.core_dev.relay_url());
    assert_eq!(m.ann.dev.relay_summary(), m.core_dev.relay_summary());
    // the certificate fingerprint of the relay: 64 hex digits or refused; never in an audit line
    let pin = "ab".repeat(32);
    assert!(m.bob.dev.set_relay_pin(&m.bob.policy, "bob", &pin).is_err());
    assert!(m.ann.dev.set_relay_pin(&m.ann.policy, "ann", "not a fingerprint").is_err());
    m.ann.dev.set_relay_pin(&m.ann.policy, "ann", &pin).unwrap();
    assert_eq!(m.ann.dev.relay_pin(), pin.to_uppercase());
    assert!(m.bob.dev.relay_pin().is_empty());
    assert!(!m.notes.everything().contains(&pin));
    // the firewall
    assert!(!m.ann.dev.network_wide());
    assert!(m.bob.dev.set_network_wide(&m.bob.policy, "bob", true).is_err());
    m.ann.dev.set_network_wide(&m.ann.policy, "ann", true).unwrap();
    assert!(m.ann.dev.network_wide() && m.ann.dev.fw_want().network_wide);
    assert_eq!(m.ann.dev.fw_want(), m.core_dev.fw_want());
    assert!(!m.bob.dev.fw_want().on, "the firewall's want is not shown to a plain person");
    assert!(m.bob.dev.allow_peer(&m.bob.policy, "bob", "192.168.1.9").is_err());
    assert!(m.bob.dev.allow_pairing_through_firewall(&m.bob.policy, "bob").is_err());
    // open sessions
    assert!(m.ann.dev.sessions().is_empty());
    assert_eq!(m.ann.dev.end_sessions_of("laptop"), 0);
    assert_eq!(m.bob.dev.end_sessions_of("laptop"), 0);
    let ended = m.notes.lines("devmode.ui.end_sessions_of");
    assert!(ended.iter().any(|l| l.starts_with("bob via the UI program: refused")) && ended.iter().any(|l| l == "ann via the UI program: done"), "{ended:?}");
    for c in ["set_relay_enabled", "set_relay_pin", "set_network_wide", "allow_peer", "allow_pairing_through_firewall"] {
        assert!(m.notes.lines(&format!("devmode.ui.{c}")).iter().any(|x| x.starts_with("bob via the UI program: refused")), "{c}");
    }
}

// ---------------------------------------------------------------------------------------------------------------- DevModeActivity

#[test]
fn the_activity_log_is_the_administrators_and_newest_first() {
    let m = machine("activity");
    paired(&m, "laptop");
    m.ann.dev.set_scope(&m.ann.policy, "ann", "laptop", Scope::Files, true).unwrap();
    let a = m.ann.dev.activity(60);
    assert_eq!(a, m.core_dev.activity(60), "the same lines the core wrote");
    assert_eq!(a[0].action, "devmode.scope.grant", "newest first");
    assert!(a.iter().any(|x| x.action == "devmode.on"));
    assert_eq!(m.ann.dev.activity(1).len(), 1);
    assert!(m.bob.dev.activity(60).is_empty());
    assert!(m.bob.raw(5, "DevModeActivity", "activity", json!([60])).unwrap_err().contains("administrators"));
}

// ---------------------------------------------------------------------------------------------------------------- the rest

#[test]
fn a_connection_nobody_signed_in_on_reads_nothing_and_changes_nothing_but_the_flag_is_open() {
    let m = machine("nobody");
    paired(&m, "laptop");
    let rpc = Rpc::new(Connection::unix(m._on.path(), Duration::from_secs(10)).unwrap());
    let ids = rpc.call::<Vec<u64>>("ServicesHandle", 0, "dev_mode_api", json!([])).unwrap();
    let call = |o: usize, method: &str, args: Value| rpc.call::<Value>(OBJECTS[o], ids[o], method, args);
    assert_eq!(call(0, "is_on", json!([])), Ok(json!(true)));
    assert!(call(1, "keys", json!([])).unwrap_err().contains("nobody is signed in"));
    assert!(call(0, "disable", json!(["ann", m.ann.policy])).is_err(), "naming the administrator without signing in is refused");
    assert!(m.ann.dev.is_on());
}

#[test]
fn the_page_reads_the_core_through_the_host_probe_of_the_program() {
    let m = machine("probe");
    paired(&m, "laptop");
    // the agent facade of the program (`iyakki_apps::agent().host_probe().devmode(..)`) is the same six objects
    let api = iyakki_ui_rpc::RemoteAgentApi::new(m.ann.rpc.clone());
    use iyakki_agent_api::AgentFacetsS6B;
    let d = api.host_probe().devmode(std::path::Path::new("/ignored"));
    assert_eq!(d.keys().len(), 1);
    assert!(api.host_probe().devmode_is_on(std::path::Path::new("/ignored")));
    let bob = iyakki_ui_rpc::RemoteAgentApi::new(m.bob.rpc.clone());
    assert!(bob.host_probe().devmode(std::path::Path::new("/ignored")).keys().is_empty());
}
