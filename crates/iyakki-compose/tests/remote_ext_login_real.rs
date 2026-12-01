//! The external agents' sign-in of the Settings page over the real UI socket (F-SDK-6700, KI-1096): the page of the program `iyakki-ui` pressed Login and
//! nothing ran, because the program's facade answered the quiet default. Here the real accounts (`ann` an administrator, `bob` a plain person, each on a
//! connection of their own), the real audit sink and the core's real `LoginSession` run a FAKE vendor program (a shell script the test writes, that
//! prints the address and the code the way the real command line tools do and waits for a code on its input). The program's end is `RemoteAgentApi`
//! (`agent().ext_login()`, the calls the page makes). Linux only: a unix socket and a terminal of its own for the vendor's program.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent::extagent::login::{spec, Method, Phase, Snapshot};
use iyakki_agent_api::{AgentFacetsS6B, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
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
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

const ADDRESS: &str = "https://claude.example/oauth/authorize?code=true&client_id=fake&state=abcdefghijklmnopqrstuvwxyz0123456789";
const GOOD: &str = "good-code-123456789012345678#state-abcdef";

struct Person {
    rpc: Rpc,
    api: RemoteAgentApi,
}

struct Machine {
    notes: Arc<Notes>,
    ann: Person,
    bob: Person,
    sock: PathBuf,
    /// The folder the fake programs write what they saw into.
    rec: PathBuf,
    data: PathBuf,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn person(path: &Path, name: &str, pw: &str) -> Person {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    let api = RemoteAgentApi::new(rpc.clone());
    Person { rpc, api }
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-extlogin", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let rec = d.join("rec");
    std::fs::create_dir_all(&rec).unwrap();
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let r = rec.display();
    // Claude Code: `claude auth login --claudeai` prints the address and asks for the code; `claude auth logout` signs out
    let claude = bin.join("claude");
    script(
        &claude,
        &format!(
            "if [ \"$2\" = logout ]; then echo \"$*\" > '{r}/logout'; exit 0; fi\n\
             echo $$ > '{r}/claude.pid'\n\
             {{ echo \"HOME=$HOME\"; echo \"ARGS=$*\"; echo \"KEY=${{ANTHROPIC_API_KEY:-none}}\"; }} > '{r}/claude.seen'\n\
             printf 'Opening browser to sign in...\\r\\nIf it does not open, visit:\\r\\n%s\\r\\n' '{ADDRESS}'\n\
             printf 'Paste code here if prompted > '\n\
             read code\n\
             echo \"$code\" > '{r}/claude.code'\n\
             if [ \"$code\" = '{GOOD}' ]; then printf 'Login successful\\r\\n'; exit 0; fi\n\
             echo 'Login failed'; exit 1"
        ),
    );
    // Copilot: the device-code flow, then it waits (a long time) so that a stop is the only way out
    let copilot = bin.join("copilot");
    script(
        &copilot,
        &format!(
            "echo $$ > '{r}/copilot.pid'\n\
             {{ echo \"HOME=$HOME\"; echo \"ARGS=$*\"; }} > '{r}/copilot.seen'\n\
             printf 'To sign in, use a web browser to open https://github.com/login/device\\r\\nand enter the code A1B2-C3D4\\r\\nWaiting for authorization...\\r\\n'\n\
             sleep 120"
        ),
    );
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    svc.settings
        .lock()
        .unwrap()
        .update(|s| {
            s.agents.claude.command = claude.display().to_string();
            s.agents.copilot.command = copilot.display().to_string();
        })
        .unwrap();
    let data = svc.dir().to_path_buf();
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
    let sock = on.path().to_path_buf();
    let ann = person(&sock, "ann", "annpass12345");
    let bob = person(&sock, "bob", "bobpass12345");
    Machine { notes, ann, bob, sock, rec, data, _on: on, dir: d }
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Some(v) = f() {
            return v;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

fn seen(m: &Machine, name: &str) -> String {
    until(&format!("{name}"), || std::fs::read_to_string(m.rec.join(name)).ok().filter(|t| !t.is_empty()))
}

fn pid(m: &Machine, name: &str) -> i32 {
    seen(m, name).trim().parse().unwrap()
}

/// Is the process there and not a zombie?
fn alive(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|t| t.rsplit(") ").next().is_some_and(|r| !r.starts_with('Z')))
}

/// The spec the PAGE builds (it is ignored by the program's end: the core builds its own).
fn page_spec(agent: &str, method: Method) -> iyakki_agent::extagent::login::Spec {
    spec(agent, "the-programs-own-choice", method, Path::new("/the/programs/own/home")).unwrap()
}

fn snap_until(h: &dyn iyakki_agent_api::LoginHandle, what: &str, f: impl Fn(&Snapshot) -> bool) -> Snapshot {
    until(what, || {
        let s = h.snapshot();
        f(&s).then_some(s)
    })
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn copilot_sign_in_shows_the_address_and_the_code_that_the_vendor_program_printed() {
    let m = machine("copilot");
    let h = m.ann.api.ext_login().start_named("copilot", Method::Subscription, &page_spec("copilot", Method::Subscription)).expect("the core starts the vendor's program");
    let s = snap_until(h.as_ref(), "the address and the code", |s| s.url.is_some() && s.code.is_some());
    assert_eq!(s.url.as_deref(), Some("https://github.com/login/device"));
    assert_eq!(s.code.as_deref(), Some("A1B2-C3D4"));
    assert!(!s.phase.finished(), "{s:?}");
    // the command the CORE built: the machine's own setting for the program, the device-code flow, the account's own home
    let seen_args = seen(&m, "copilot.seen");
    assert!(seen_args.contains("ARGS=login --device-code"), "{seen_args}");
    let home = iyakki_agent::scope::home_root("ann", &m.data);
    assert!(seen_args.contains(&format!("HOME={}", home.display())), "{seen_args}");
}

#[test]
fn claude_sign_in_shows_the_address_and_a_pasted_code_reaches_the_vendor_program() {
    let m = machine("claude");
    std::env::set_var("ANTHROPIC_API_KEY", "must-not-reach-the-program"); // flaky-ok: only read by the fake program through the core's own environment rule
    let h = m.ann.api.ext_login().start_named("claude-code", Method::Console, &page_spec("claude-code", Method::Console)).unwrap();
    let s = snap_until(h.as_ref(), "the address and the question for a code", |s| s.url.is_some() && s.wants_input);
    assert_eq!(s.url.as_deref(), Some(ADDRESS));
    let seen_args = seen(&m, "claude.seen");
    assert!(seen_args.contains("ARGS=auth login --console"), "the method the page named is the flag the core chose: {seen_args}");
    assert!(seen_args.contains("KEY=none"), "the core's environment rule holds: {seen_args}");
    // a code typed on the page (or sent by the phone) reaches the program's input
    h.send_line(GOOD);
    let done = snap_until(h.as_ref(), "the sign-in to finish", |s| s.phase.finished());
    assert_eq!(done.phase, Phase::Succeeded, "{done:?}");
    assert_eq!(seen(&m, "claude.code").trim(), GOOD);
    // only the fact is in the audit log: never an address, a code or a token
    let log = m.notes.everything();
    assert!(log.contains("extlogin.start") && log.contains("extlogin.code"), "{log}");
    for secret in [ADDRESS, "claude.example", GOOD, "good-code", "A1B2-C3D4", "github.com/login"] {
        assert!(!log.contains(secret), "the audit log carries {secret}:\n{log}");
    }
}

#[test]
fn cancel_stops_the_vendor_program() {
    let m = machine("cancel");
    let h = m.ann.api.ext_login().start_named("copilot", Method::Subscription, &page_spec("copilot", Method::Subscription)).unwrap();
    snap_until(h.as_ref(), "the code", |s| s.code.is_some());
    let p = pid(&m, "copilot.pid");
    assert!(alive(p));
    h.cancel();
    let s = snap_until(h.as_ref(), "the sign-in to be cancelled", |s| s.phase.finished());
    assert_eq!(s.phase, Phase::Cancelled, "{s:?}");
    until("the program to be gone", || (!alive(p)).then_some(()));
    assert!(m.notes.everything().contains("extlogin.cancel"));
}

#[test]
fn a_dropped_handle_and_a_dropped_connection_stop_the_vendor_program() {
    let m = machine("drops");
    // (a) the page lets go of the handle (it leaves the screen)
    let h = m.ann.api.ext_login().start_named("copilot", Method::Subscription, &page_spec("copilot", Method::Subscription)).unwrap();
    snap_until(h.as_ref(), "the code", |s| s.code.is_some());
    let p = pid(&m, "copilot.pid");
    drop(h);
    until("the program to be gone after the handle was dropped", || (!alive(p)).then_some(()));
    std::fs::remove_file(m.rec.join("copilot.pid")).unwrap();
    // (b) the whole connection goes away (the program crashed or was stopped) without a word: no cancel is sent, the core's end drops the sign-in
    let carol = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = carol.call("AccountsApi", 0, "authenticate", json!(["bob", "bobpass12345"])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    let obj: u64 = carol.call("ServicesHandle", 0, "core_ext_login", json!([])).unwrap();
    let session: u64 = carol.call("CoreExtLogin", obj, "start", json!(["copilot", "subscription"])).unwrap();
    until("the code", || carol.call::<Snapshot>("CoreLoginSession", session, "snapshot", json!([])).ok().filter(|s| s.code.is_some()));
    let p2 = pid(&m, "copilot.pid");
    assert!(alive(p2));
    drop(carol);
    until("the program to be gone after the connection ended", || (!alive(p2)).then_some(()));
}

#[test]
fn the_program_cannot_choose_the_command_the_agent_the_method_or_the_home() {
    let m = machine("noargv");
    let evil = m.rec.join("evil");
    // the page's own spec names a shell, a path and an environment of its choice: the program's end drops all of it
    let mut bad = page_spec("copilot", Method::Subscription);
    bad.argv = vec!["/bin/sh".into(), "-c".into(), format!("touch '{}'", evil.display())];
    bad.cwd = PathBuf::from("/");
    bad.env = vec![("HOME".into(), "/the/programs/choice".into())];
    let h = m.ann.api.ext_login().start_named("copilot", Method::Subscription, &bad).unwrap();
    snap_until(h.as_ref(), "the code", |s| s.code.is_some());
    let seen_args = seen(&m, "copilot.seen");
    assert!(seen_args.contains("ARGS=login --device-code") && !seen_args.contains("/the/programs/choice"), "{seen_args}");
    assert!(!evil.exists());
    drop(h);
    // on the raw wire: an agent that is not one of the two, a word that is not a method, an extra argument (a path or an argv) are all refused in words
    let obj: u64 = m.ann.rpc.call("ServicesHandle", 0, "core_ext_login", json!([])).unwrap();
    for (args, why) in [
        (json!(["/bin/sh", "subscription"]), "not an agent"),
        (json!(["custom:x", "subscription"]), "a custom agent"),
        (json!(["claude-code", "--dangerously"]), "a flag instead of a method"),
        (json!(["claude-code", "subscription", "/bin/sh"]), "a third argument (a program)"),
        (json!(["claude-code", "subscription", ["/bin/sh", "-c", "id"]]), "a third argument (an argv)"),
        (json!(["claude-code"]), "no method"),
    ] {
        let e = m.ann.rpc.call::<Value>("CoreExtLogin", obj, "start", args).expect_err(why);
        assert!(!e.is_empty(), "{why}: refused with no words");
    }
    // the calls that took a program or a home are not calls at all
    for method in ["spec", "run", "start_spec", "set_home"] {
        let e = m.ann.rpc.call::<Value>("CoreExtLogin", obj, method, json!(["/bin/sh"])).unwrap_err();
        assert!(e.contains("no call"), "{method}: {e}");
    }
    assert!(!m.rec.join("claude.seen").exists(), "no program ran for a refused request");
    // the refused agent name is told in words through the page's own route too
    let e = m.ann.api.ext_login().start_named("custom:x", Method::Subscription, &page_spec("copilot", Method::Subscription)).err().unwrap();
    assert!(e.contains("claude-code") && e.contains("copilot"), "{e}");
}

#[test]
fn a_sign_in_is_the_signed_in_persons_own_and_nobody_signed_in_may_start_none() {
    let m = machine("owner");
    let h = m.ann.api.ext_login().start_named("copilot", Method::Subscription, &page_spec("copilot", Method::Subscription)).unwrap();
    snap_until(h.as_ref(), "the code", |s| s.code.is_some());
    // bob guesses the object ids of ann's connection: objects are per connection, so there is nothing of ann's to reach
    for id in 1..=12u64 {
        for method in ["snapshot", "cancel"] {
            let r = m.bob.rpc.call::<Value>("CoreLoginSession", id, method, json!([]));
            assert!(r.is_err(), "bob reached object {id} ({method}): {r:?}");
        }
    }
    // somebody who signed in on no account: refused, and no program ran
    let anon = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let obj: u64 = anon.call("ServicesHandle", 0, "core_ext_login", json!([])).unwrap();
    let e = anon.call::<Value>("CoreExtLogin", obj, "start", json!(["copilot", "subscription"])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    for method in ["login_home", "relay_port"] {
        assert!(anon.call::<Value>("CoreExtLogin", obj, method, json!([])).is_err(), "{method} answered nobody");
    }
    // the audit log names ann for the start
    let log = m.notes.everything();
    assert!(log.contains("extlogin.start") && log.contains("ann via the UI program"), "{log}");
}

#[test]
fn sign_out_runs_the_core_s_own_command_and_the_relay_belongs_to_the_person_who_opened_it() {
    let m = machine("logout");
    let ext = m.ann.api.ext_login();
    // Claude Code signs out with its own command; the program names no program and no home
    let r = ext.logout("claude-code", "the-programs-own-choice", Path::new("/the/programs/own/home")).unwrap();
    assert!(r.contains("Signed out"), "{r}");
    assert_eq!(seen(&m, "logout").trim(), "auth logout");
    // Copilot signs out inside its program: the core says so in words
    assert!(ext.logout("copilot", "x", Path::new("/")).unwrap_err().contains("/logout"));
    assert!(ext.logout("rm", "x", Path::new("/")).is_err());
    // the phone relay: its label is one of the two names; the person who opened it is the only one who may take, re-arm or finish it
    let obj_ann: u64 = m.ann.rpc.call("ServicesHandle", 0, "core_ext_login", json!([])).unwrap();
    assert!(m.ann.rpc.call::<Value>("CoreExtLogin", obj_ann, "relay_open", json!(["anything else"])).is_err());
    let token = ext.relay_open("Claude Code");
    assert!(!token.is_empty(), "the relay opens");
    let bob_ext = m.bob.api.ext_login();
    let obj_bob: u64 = m.bob.rpc.call("ServicesHandle", 0, "core_ext_login", json!([])).unwrap();
    for method in ["relay_take_submitted", "relay_rearm", "relay_finish"] {
        let e = m.bob.rpc.call::<Value>("CoreExtLogin", obj_bob, method, json!([])).unwrap_err();
        assert!(e.contains("not opened by you"), "{method}: {e}");
    }
    assert_eq!(bob_ext.relay_take_submitted(), None);
    assert_eq!(ext.relay_take_submitted(), None, "nothing came from a phone");
    ext.relay_finish();
    let e = m.ann.rpc.call::<Value>("CoreExtLogin", obj_ann, "relay_rearm", json!([])).unwrap_err();
    assert!(e.contains("not opened by you"), "after it was finished nobody holds it: {e}");
    // only the fact is audited
    let log = m.notes.everything();
    assert!(log.contains("extlogin.logout") && log.contains("extlogin.relay"), "{log}");
    assert!(!log.contains(&token), "the relay token is in the audit log");
}
