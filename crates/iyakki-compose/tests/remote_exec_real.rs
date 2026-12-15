//! Starting programs over the UI socket (KI-1106): the AI IDE's terminal and the Git, cluster and chat-link pages run programs through the
//! facade's `exec()`. The program's end is `RemoteAgentApi::exec()` (the `ExecFacet` the facade holds, a `RemoteExec` over `CoreExec`). The
//! real accounts (`ann` an administrator with the full terminal, `bob` a plain person), the real audit sink and the core's real runner run
//! behind the real UI socket. Nothing runs in the program itself: every command is the core's.
//! Linux only: the socket checks the peer with SO_PEERCRED, and the tests run `/bin/sh`, `/bin/echo` and `git`.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacets, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{PolicyOverride, Role};
use iyakki_shared::wsexec::Out;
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
    /// The one folder `ann` may write in: her write scope is narrowed to it.
    work: PathBuf,
    /// The core's own data folder: outside every account's write scope.
    data: PathBuf,
    /// Another account's folder (`bob`'s): outside `ann`'s write scope.
    bob_home: PathBuf,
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
    let d = iyakki_agent::testdir::short("iyakki-rx", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let work = d.join("work");
    let bob_home = d.join("bob-home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&bob_home).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
        // the administrator template writes everywhere: narrow ann's write scope to the one work folder, so the core's data folder
        // and bob's folder are outside it. The change is made by an administrator's own session (ann may manage users).
        let me = u.authenticate("ann", "annpass12345").unwrap();
        let ov = PolicyOverride { fs_write: Some(vec![work.display().to_string()]), ..Default::default() };
        u.set_overrides(&me, "ann", ov).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, work, data, bob_home, sock, _on: on, dir: d }
}

/// A connection signed in as `name` (the sign-in the page does), as the facade.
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

/// One run through the facade: `words` is the command line (program first), `env` the environment the screen sends.
fn run(api: &RemoteAgentApi, cwd: &Path, words: &[&str], env: &[(&str, &str)]) -> Out {
    let argv: Vec<String> = words.iter().map(|s| s.to_string()).collect();
    let env: Vec<(String, String)> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    api.exec().run_argv(cwd, &argv, &env, Duration::from_secs(10), 64 * 1024)
}

fn git_on_path() -> bool {
    std::process::Command::new("git").arg("--version").output().is_ok_and(|o| o.status.success())
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn nobody_signed_in_is_refused_in_words_and_no_program_runs() {
    let m = machine("nobody");
    let out = run(&nobody(&m), &m.work, &["/bin/sh", "-c", "touch marker"], &[]);
    assert_eq!(out.code, Some(126), "{}", out.stderr);
    assert!(out.stderr.contains("nobody is signed in"), "{}", out.stderr);
    assert!(!m.work.join("marker").exists(), "a program ran for nobody");
}

#[test]
fn a_person_whose_terminal_level_is_below_full_is_refused_in_words() {
    let m = machine("below-full");
    let bob = person(&m, "bob", "bobpass12345");
    let out = run(&bob, &m.work, &["/bin/echo", "hello"], &[]);
    assert_eq!(out.code, Some(126), "{}", out.stderr);
    assert!(out.stderr.contains("full terminal"), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "bob's program ran: {}", out.stdout);
}

#[test]
fn an_administrator_with_the_full_terminal_runs_echo_in_a_folder_of_its_scope() {
    let m = machine("echo");
    let ann = person(&m, "ann", "annpass12345");
    let out = run(&ann, &m.work, &["/bin/echo", "hello"], &[]);
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(out.stdout.trim(), "hello", "{}", out.stderr);
}

#[test]
fn a_working_folder_outside_the_write_scope_is_refused_and_no_program_runs() {
    let m = machine("scope");
    let ann = person(&m, "ann", "annpass12345");
    // the core's own data folder, then another account's folder: the program would write a marker there if it ran
    for folder in [m.data.clone(), m.bob_home.clone()] {
        let out = run(&ann, &folder, &["/bin/sh", "-c", "touch marker"], &[]);
        assert_eq!(out.code, Some(126), "{}", out.stderr);
        assert!(out.stderr.contains("permission denied"), "{}", out.stderr);
        assert!(!folder.join("marker").exists(), "a program ran in {}", folder.display());
    }
}

#[test]
fn loader_names_in_the_environment_are_refused_and_a_plain_name_is_passed() {
    let m = machine("env");
    let ann = person(&m, "ann", "annpass12345");
    for bad in ["LD_PRELOAD", "DYLD_INSERT_LIBRARIES", "BASH_ENV"] {
        let out = run(&ann, &m.work, &["/bin/echo", "hi"], &[(bad, "/nonexistent/x.so")]);
        assert_eq!(out.code, Some(126), "{bad}: {}", out.stderr);
        assert!(out.stderr.contains("cannot load code"), "{bad}: {}", out.stderr);
        assert!(out.stdout.is_empty(), "{bad}: a program ran: {}", out.stdout);
    }
    // a plain name is passed to the program
    let out = run(&ann, &m.work, &["/bin/sh", "-c", "printf %s \"$FOO\""], &[("FOO", "bar")]);
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    assert_eq!(out.stdout, "bar", "{}", out.stderr);
}

#[test]
fn the_audit_names_the_account_and_the_program_and_never_an_argument() {
    let m = machine("audit");
    let ann = person(&m, "ann", "annpass12345");
    let out = run(&ann, &m.work, &["/bin/echo", "token-abc123"], &[]);
    assert_eq!(out.code, Some(0), "{}", out.stderr);
    let lines = m.notes.lines();
    assert!(lines.iter().any(|l| l.contains("exec.run") && l.contains("ann") && l.contains("echo")), "no exec.run line for ann and echo:\n{}", lines.join("\n"));
    let text = lines.join("\n");
    assert!(!text.contains("token-abc123"), "an argument reached the audit:\n{text}");
    assert!(!text.contains("/bin/echo"), "a path reached the audit:\n{text}");
    assert!(!text.contains(&m.work.display().to_string()), "a folder reached the audit:\n{text}");
}

#[test]
fn has_answers_true_for_a_program_on_the_path_and_false_for_unknown_or_slashed_names() {
    let m = machine("has");
    let ann = person(&m, "ann", "annpass12345");
    assert!(ann.exec().on_path("sh"), "sh is not found");
    assert!(!ann.exec().on_path("no-such-program-xyz"), "an unknown program is found");
    assert!(!ann.exec().on_path("/bin/sh"), "a full path is answered as a name");
    assert!(!ann.exec().on_path("bin/sh"), "a name with a slash is answered");
}

#[test]
fn git_init_works_in_an_allowed_folder_and_is_refused_outside_it() {
    if !git_on_path() {
        eprintln!("skipped: git is not on PATH");
        return;
    }
    let m = machine("git");
    let ann = person(&m, "ann", "annpass12345");
    let repo = m.work.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    ann.exec().git_init(&repo).expect("git init in the allowed folder");
    assert!(repo.join(".git").exists(), "no .git folder was made");
    let outside = m.data.join("repo");
    let why = ann.exec().git_init(&outside).expect_err("git init outside the write scope was allowed");
    assert!(why.contains("permission denied"), "{why}");
    assert!(!outside.join(".git").exists(), "git init ran outside the write scope");
}
