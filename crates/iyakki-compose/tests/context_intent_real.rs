//! The project-context instructions over the UI socket (KI-1097 `context_intent`): the AI IDE's "remember that we use pnpm" goes through the
//! facade's `context_intent()`. The program's end is `RemoteAgentApi` (it reads the message itself); the core's object writes the context file.
//! Real accounts (`ann` an administrator whose write scope is narrowed to two folders, `bob` a plain person), the real audit sink and the real
//! context files run behind the real UI socket. The setup is copied from `workspace_locks_real.rs`; it has not been compiled by the author.
//! Rules checked: an add is written and can be undone with the token the core gave, a credential is refused and reaches neither a file nor the
//! audit, a folder outside the write scope is refused, a token of another account or root is refused (and stays valid for its owner), the person
//! and the time the screen sends are ignored, the audit has names only.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacetsB1, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{PolicyOverride, Role};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// The audit sink of the core: every record as (user, event, detail).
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
    /// One line per record: "user event detail".
    fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect()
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
    /// A folder `ann` may write in.
    work: PathBuf,
    /// A second folder of `ann`'s scope (another workspace).
    work2: PathBuf,
    /// The core's own data folder: outside every account's write scope.
    data: PathBuf,
    sock: PathBuf,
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
    let d = iyakki_agent::testdir::short("iyakki-ci", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let work = d.join("work");
    let work2 = d.join("work2");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&work2).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
        let me = u.authenticate("ann", "annpass12345").unwrap();
        let ov = PolicyOverride { fs_write: Some(vec![work.display().to_string(), work2.display().to_string()]), ..Default::default() };
        u.set_overrides(&me, "ann", ov).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, work, work2, data, sock, _on: on, dir: d }
}

/// A connection signed in as `name` (the sign-in the page does), as the facade. Each call is one window of the IDE.
fn person(m: &Machine, name: &str, pw: &str) -> RemoteAgentApi {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteAgentApi::new(rpc)
}

/// A connection that never signed in, as the facade.
fn nobody(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()))
}

const NOW: i64 = 1_000_000;

/// Everything written under `dir`, as one text (the context file lives somewhere below the folder).
fn all_text(dir: &Path) -> String {
    let mut out = String::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.push_str(&all_text(&p));
            } else if let Ok(t) = std::fs::read_to_string(&p) {
                out.push_str(&t);
            }
        }
    }
    out
}

fn add(w: &RemoteAgentApi, root: &Path, person: &str, msg: &str) -> iyakki_agent_api::ContextDone {
    let c = w.context_intent();
    let d = c.detect(msg).expect("an instruction");
    c.apply(root, person, &d, None, NOW)
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn an_add_is_written_and_undo_with_its_token_takes_it_back() {
    let m = machine("undo");
    let ann = person(&m, "ann", "annpass12345");
    let done = add(&ann, &m.work, "ann", "remember that we use tabs");
    assert!(done.reply.starts_with("Added to the project context"), "{}", done.reply);
    assert!(!done.refused);
    assert!(all_text(&m.work).to_lowercase().contains("we use tabs"), "the core wrote nothing in the folder");
    let u = done.undo.expect("an undo token");
    let said = ann.context_intent().undo(&m.work, &u).expect("undo");
    assert!(said.starts_with("Undone"), "{said}");
    assert!(!all_text(&m.work).to_lowercase().contains("we use tabs"), "the entry is still there");
    assert!(ann.context_intent().undo(&m.work, &u).is_err(), "a token works once");
}

#[test]
fn a_credential_is_refused_and_reaches_no_file_and_no_audit() {
    let m = machine("cred");
    let ann = person(&m, "ann", "annpass12345");
    let secret = format!("ghp_{}", "aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bC1dE3fG5".chars().take(36).collect::<String>());
    let done = add(&ann, &m.work, "ann", &format!("remember that the token is {secret}"));
    assert!(done.refused, "{}", done.reply);
    assert!(done.undo.is_none());
    assert!(!all_text(&m.work).to_lowercase().contains(&secret), "the credential was written");
    let text = m.notes.lines().join("\n");
    assert!(!text.contains(&secret), "the credential reached the audit:\n{text}");
    assert!(!done.reply.contains(&secret), "the reply repeats the credential");
}

#[test]
fn a_folder_outside_the_write_scope_is_refused() {
    let m = machine("scope");
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    let d = add(&ann, &m.data, "ann", "remember that we use tabs");
    assert!(!d.reply.starts_with("Added"), "ann wrote in the core's data folder: {}", d.reply);
    assert!(d.undo.is_none());
    assert!(!all_text(&m.data).to_lowercase().contains("we use tabs"));
    let d = add(&bob, &m.work, "bob", "remember that we use tabs");
    assert!(!d.reply.starts_with("Added"), "bob wrote in a folder he may not write: {}", d.reply);
    assert!(!all_text(&m.work).to_lowercase().contains("we use tabs"));
}

#[test]
fn nobody_signed_in_changes_nothing() {
    let m = machine("nobody");
    let w = nobody(&m);
    let d = add(&w, &m.work, "ann", "remember that we use tabs");
    assert!(!d.reply.starts_with("Added"), "{}", d.reply);
    assert!(d.undo.is_none());
    assert!(!all_text(&m.work).to_lowercase().contains("we use tabs"));
}

#[test]
fn a_token_of_another_account_or_root_is_refused_and_stays_valid_for_its_owner() {
    let m = machine("token");
    let w1 = person(&m, "ann", "annpass12345");
    let w2 = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    let done = add(&w1, &m.work, "ann", "remember that we use tabs");
    let u = done.undo.expect("an undo token");
    // another window of the same account: one table per connection, so the token is unknown there
    assert!(w2.context_intent().undo(&m.work, &u).is_err(), "a token of another connection worked");
    // bob has no handle of his own: the program's handle type is the same, the core must still refuse
    assert!(bob.context_intent().undo(&m.work, &u).is_err(), "a token of another account worked");
    // the right connection, another root: refused
    assert!(w1.context_intent().undo(&m.work2, &u).is_err(), "a token worked in another root");
    assert!(all_text(&m.work).to_lowercase().contains("we use tabs"), "a refused undo removed the entry");
    // and the refusals did not use it up
    assert!(w1.context_intent().undo(&m.work, &u).is_ok(), "the owner's token was spent by a refusal");
}

#[test]
fn the_person_and_the_time_of_the_screen_are_ignored() {
    let m = machine("spoof");
    let ann = person(&m, "ann", "annpass12345");
    let c = ann.context_intent();
    let d = c.detect("remember that we use tabs").unwrap();
    let done = c.apply(&m.work, "mallory", &d, None, 42);
    assert!(done.reply.starts_with("Added to the project context"), "{}", done.reply);
    let text = all_text(&m.work);
    assert!(text.contains("ann"), "the entry has no author:\n{text}");
    assert!(!text.contains("mallory"), "the core took the person from the screen:\n{text}");
    assert!(!text.contains("\"created\":42") && !text.contains(" 42"), "the core took the time from the screen:\n{text}");
}

#[test]
fn the_audit_names_the_account_and_never_text_folder_or_token() {
    let m = machine("audit");
    let ann = person(&m, "ann", "annpass12345");
    let done = add(&ann, &m.work, "ann", "remember that we use zebra-stripes");
    let u = done.undo.expect("an undo token");
    ann.context_intent().undo(&m.work, &u).unwrap();
    let text = m.notes.lines().join("\n");
    assert!(text.lines().any(|l| l.contains("contextintent.apply") && l.contains("ann")), "no apply line:\n{text}");
    assert!(text.lines().any(|l| l.contains("contextintent.undo") && l.contains("ann")), "no undo line:\n{text}");
    assert!(!text.contains("zebra-stripes"), "the text reached the audit:\n{text}");
    assert!(!text.contains(&m.work.display().to_string()), "a folder reached the audit:\n{text}");
}
