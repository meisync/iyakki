//! The protected browser data over the UI socket (KI-1097 `profile_store`). Real accounts, the real vault, the real audit sink and the real UI
//! socket. Uncompiled when written.
//! Rules checked: the account comes from the connection (the name the screen sends is dropped), nobody signed in is refused, the browser key never
//! crosses (the key the screen sends is not used, and no file, answer or audit line holds it), the sealed file goes out only to a new file in the
//! account's write scope and comes in only from a plain file in its read scope (links, `..`, relative and outside paths are refused), a reset is
//! the account's own and audited by name, and the audit holds names only.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::profilestore::ProfileStore;
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentFacetsB2, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_core_api::FileScope;
use iyakki_sec::policy::Role;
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

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("HOME", "/"); // flaky-ok: one constant in every test; the core ignores "/", so each account gets its own folder under the data folder
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-ps", tag);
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
        // each account may read and write its own home folder only (the same folder the core resolves)
        let me = u.authenticate("ann", "annpass12345").unwrap();
        for who in ["ann", "bob"] {
            let h = iyakki_agent::corehandle::LocalFileScope.home_root(who, &data).display().to_string();
            let ov = iyakki_sec::policy::PolicyOverride { fs_read: Some(vec![h.clone()]), fs_write: Some(vec![h]), ..Default::default() };
            u.set_overrides(&me, who, ov).unwrap();
        }
    }
    // F-VAULT-21: a new account starts protected; these tests start from a plain browser profile, so the plain choice is recorded before the first sign-in
    for who in ["bob", "ann"] {
        iyakki_shared::profilestore::set_choice(&data, who, iyakki_shared::profilestore::Choice::Plain);
    }
    svc.on_login("bob", "bobpass12345", false);
    svc.on_login("ann", "annpass12345", true);
    assert!(svc.user_vault_unlocked("bob") && svc.user_vault_unlocked("ann"), "both vaults open after sign-in");
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, svc, data, _on: on, dir: d }
}

fn person(m: &Machine, name: &str, pw: &str) -> RemoteAgentApi {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteAgentApi::new(rpc)
}

fn nobody(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()))
}

/// A plain browser profile for the account, in the core's data folder.
fn plain_profile(m: &Machine, who: &str) {
    let p = ProfileStore::new(&m.data, who).profile_path();
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("Cookies"), b"a cookie").unwrap();
}

/// The account's own folder, where its files may be written.
fn home(m: &Machine, who: &str) -> PathBuf {
    let h = iyakki_agent::corehandle::LocalFileScope.home_root(who, &m.data);
    std::fs::create_dir_all(&h).unwrap();
    h
}

fn key_of(m: &Machine, who: &str) -> String {
    m.svc.user_get(who, VAULT_SECRET).expect("the key is in the vault").to_string()
}

/// bob's data protected and then sealed by a sign-out.
fn sealed_bob(m: &Machine) -> RemoteAgentApi {
    plain_profile(m, "bob");
    let bob = person(m, "bob", "bobpass12345");
    bob.profile_store().protect_for(&(), "bob").unwrap();
    assert_eq!(bob.profile_store().on_sign_out(&m.data, "bob"), Ok(true));
    bob
}

#[test]
fn the_state_reads_off_then_open_then_sealed() {
    let m = machine("state");
    plain_profile(&m, "bob");
    let bob = person(&m, "bob", "bobpass12345");
    assert_eq!(bob.profile_store().status_of(&(), "bob"), Status::Off);
    assert!(!bob.profile_store().is_protected(&m.data, "bob"));
    bob.profile_store().protect_for(&(), "bob").unwrap();
    assert_eq!(bob.profile_store().status(&m.data, "bob"), Status::Open);
    assert!(bob.profile_store().is_protected(&m.data, "bob"));
    assert_eq!(bob.profile_store().on_sign_out(&m.data, "bob"), Ok(true));
    assert_eq!(bob.profile_store().status(&m.data, "bob"), Status::Sealed);
}

#[test]
fn the_name_the_screen_sends_is_not_used() {
    let m = machine("name");
    plain_profile(&m, "bob");
    let bob = person(&m, "bob", "bobpass12345");
    let ann = person(&m, "ann", "annpass12345");
    bob.profile_store().protect_for(&(), "ann").unwrap();
    assert_ne!(bob.profile_store().status_of(&(), "ann"), Status::Off, "bob's own data was not protected");
    assert_eq!(ann.profile_store().status_of(&(), "bob"), Status::Off, "ann was shown bob's state");
    assert_eq!(ProfileStore::new(&m.data, "ann").status(), iyakki_agent::profilestore::Status::Off);
}

#[test]
fn nobody_signed_in_is_refused() {
    let m = machine("nobody");
    plain_profile(&m, "bob");
    let n = nobody(&m);
    assert_eq!(n.profile_store().status_of(&(), "bob"), Status::Off);
    assert!(!n.profile_store().is_protected(&m.data, "bob"));
    assert!(n.profile_store().tenant_carriers().is_empty());
    assert!(n.profile_store().protect_for(&(), "bob").unwrap_err().to_lowercase().contains("sign"));
    assert!(n.profile_store().unprotect_for(&(), "bob").is_err());
    assert!(n.profile_store().reset_for(&(), "bob").to_lowercase().contains("sign"));
    assert!(n.profile_store().on_sign_out(&m.data, "bob").is_err());
    assert!(n.profile_store().on_screen_unlock(&m.data, "bob", None).is_err());
    assert_eq!(ProfileStore::new(&m.data, "bob").status(), iyakki_agent::profilestore::Status::Off);
}

#[test]
fn the_sealed_file_goes_to_a_new_file_in_the_write_scope_and_holds_no_key() {
    let m = machine("export");
    let bob = sealed_bob(&m);
    let to = home(&m, "bob").join("out.sealed");
    let n = bob.profile_store().export_sealed(&m.data, "bob", &to, 0).unwrap();
    assert!(n > 0);
    let bytes = std::fs::read(&to).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains(&key_of(&m, "bob")), "the key is in the sealed file");
    // a second export to the same file is refused: it is a new file or nothing
    assert!(bob.profile_store().export_sealed(&m.data, "bob", &to, 0).is_err());
}

#[test]
fn an_export_outside_the_write_scope_is_refused_and_writes_nothing() {
    let m = machine("export-out");
    let bob = sealed_bob(&m);
    let outside = m.dir.join("outside.sealed");
    assert!(bob.profile_store().export_sealed(&m.data, "bob", &outside, 0).is_err());
    assert!(!outside.exists(), "a file was written outside the account's folders");
    // another account's folder is outside bob's scope
    let ann_file = home(&m, "ann").join("bob-wrote-this.sealed");
    assert!(bob.profile_store().export_sealed(&m.data, "bob", &ann_file, 0).is_err());
    assert!(!ann_file.exists());
}

#[test]
fn relative_and_dotted_paths_are_refused() {
    let m = machine("dots");
    let bob = sealed_bob(&m);
    let h = home(&m, "bob");
    assert!(bob.profile_store().export_sealed(&m.data, "bob", std::path::Path::new("rel.sealed"), 0).is_err());
    assert!(bob.profile_store().export_sealed(&m.data, "bob", &h.join("..").join("x.sealed"), 0).is_err());
    assert!(bob.profile_store().import_sealed(&m.data, "bob", &h.join("..").join("x.sealed"), "", 0).is_err());
}

#[test]
fn an_import_comes_from_a_plain_file_in_the_read_scope_with_the_core_s_own_key() {
    let m = machine("import");
    let bob = sealed_bob(&m);
    let h = home(&m, "bob");
    let file = h.join("in.sealed");
    bob.profile_store().export_sealed(&m.data, "bob", &file, 0).unwrap();
    // the key the screen sends is not used: a wrong one still opens, because the core reads the vault's
    bob.profile_store().import_sealed(&m.data, "bob", &file, "00", 0).unwrap();
    // a file outside the account's folders is refused
    let outside = m.dir.join("outside.sealed");
    std::fs::copy(&file, &outside).unwrap();
    assert!(bob.profile_store().import_sealed(&m.data, "bob", &outside, "", 0).is_err());
    // a link is refused, even to a good file inside the folder
    let link = h.join("link.sealed");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(bob.profile_store().import_sealed(&m.data, "bob", &link, "", 0).unwrap_err().to_lowercase().contains("link"));
}

#[test]
fn an_import_with_no_key_in_the_vault_is_refused_in_words() {
    let m = machine("nokey");
    let bob = sealed_bob(&m);
    let file = home(&m, "bob").join("k.sealed");
    bob.profile_store().export_sealed(&m.data, "bob", &file, 0).unwrap();
    // ann never protected anything: her vault has no browser key
    let ann = person(&m, "ann", "annpass12345");
    std::fs::copy(&file, home(&m, "ann").join("k.sealed")).unwrap();
    let why = ann.profile_store().import_sealed(&m.data, "ann", &home(&m, "ann").join("k.sealed"), "", 0).unwrap_err();
    assert!(why.to_lowercase().contains("key"), "{why}");
}

#[test]
fn a_reset_is_the_accounts_own_and_audited_by_name() {
    let m = machine("reset");
    let bob = sealed_bob(&m);
    plain_profile(&m, "ann");
    let ann = person(&m, "ann", "annpass12345");
    ann.profile_store().protect_for(&(), "ann").unwrap();
    // the screen names ann: bob's own data is reset, ann's stays
    bob.profile_store().reset_for(&(), "ann");
    assert_eq!(ProfileStore::new(&m.data, "bob").status(), iyakki_agent::profilestore::Status::Off);
    assert_ne!(ProfileStore::new(&m.data, "ann").status(), iyakki_agent::profilestore::Status::Off, "bob reset ann's data");
    let rows = m.notes.0.lock().unwrap();
    let row = rows.iter().find(|(_, e, d)| e.to_lowercase().contains("profile.reset") && d.to_lowercase().contains("bob")).expect("no audit line for the reset");
    assert!(!row.2.to_lowercase().contains("ann"), "{}", row.2);
}

#[test]
fn the_audit_holds_names_only() {
    let m = machine("audit");
    let bob = sealed_bob(&m);
    let file = home(&m, "bob").join("a.sealed");
    bob.profile_store().export_sealed(&m.data, "bob", &file, 0).unwrap();
    bob.profile_store().import_sealed(&m.data, "bob", &file, "", 0).unwrap();
    let key = key_of(&m, "bob");
    let rows = m.notes.0.lock().unwrap();
    for word in ["profile.protect", "profile.export", "profile.import"] {
        assert!(rows.iter().any(|(_, e, d)| e.to_lowercase().contains(word) && d.to_lowercase().contains("bob")), "no audit line {word}");
    }
    for (_, e, d) in rows.iter() {
        let all = format!("{e} {d}").to_lowercase();
        assert!(!all.contains(&key.to_lowercase()), "the key is in the audit: {all}");
        assert!(!all.contains(&m.dir.to_string_lossy().to_lowercase()), "a path is in the audit: {all}");
        assert!(!all.contains("a.sealed"), "a file name is in the audit: {all}");
    }
}

#[test]
fn a_refused_export_leaves_no_audit_line() {
    let m = machine("refused");
    let bob = sealed_bob(&m);
    let before = m.notes.0.lock().unwrap().len();
    assert!(bob.profile_store().export_sealed(&m.data, "bob", &m.dir.join("no.sealed"), 0).is_err());
    let rows = m.notes.0.lock().unwrap();
    assert!(!rows[before..].iter().any(|(_, e, _)| e.to_lowercase().contains("export")));
}

#[test]
fn a_tenant_is_named_in_plain_words_and_an_unknown_one_is_refused() {
    let m = machine("tenant");
    let bob = sealed_bob(&m);
    assert!(bob.profile_store().tenant_carriers().is_empty());
    assert!(bob.profile_store().send_to_tenant(&m.data, "bob", "../etc", 0).is_err());
    assert!(bob.profile_store().send_to_tenant(&m.data, "bob", "nobody-here", 0).is_err());
    assert!(bob.profile_store().fetch_from_tenant(&m.data, "bob", "nobody-here", "", 0).is_err());
}

#[test]
fn the_unlock_is_answered_by_the_core_with_no_key_from_the_screen() {
    let m = machine("unlock");
    let bob = sealed_bob(&m);
    // sealed by a sign-out, not by the lock: nothing to open again, and no error; the screen holds no key and sends none
    assert_eq!(bob.profile_store().on_screen_unlock(&m.data, "bob", None), Ok(false));
    assert_eq!(bob.profile_store().status(&m.data, "bob"), Status::Sealed);
}
