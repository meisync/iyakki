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
    /// The core's services (its vault holds the logins).
    svc: Arc<iyakki_agent::services::Services>,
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
    std::env::set_var("IYAKKI_AGENT_LOGIN_RUN", run_root()); // flaky-ok: one folder per process, the same value every test sets, never removed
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
            "if [ \"$2\" = logout ]; then echo \"$*\" > '{r}/logout'; echo \"$CLAUDE_CONFIG_DIR\" > '{r}/logout.cfg'; cat \"$CLAUDE_CONFIG_DIR/.credentials.json\" > '{r}/logout.cred' 2>/dev/null; rm -f \"$CLAUDE_CONFIG_DIR/.credentials.json\"; exit 0; fi\n\
             if [ \"$*\" = --version ]; then {{ echo \"HOME=$HOME\"; echo \"ARGS=$*\"; echo \"KEY=${{ANTHROPIC_API_KEY:-none}}\"; }} > '{r}/claude.probe'; echo '2.0.0 (Claude Code)'; exit 0; fi\n\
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
    Machine { notes, ann, bob, sock, rec, data, svc, _on: on, dir: d }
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
    let home = iyakki_agent::scope::home_root_for_writes("ann", &m.data);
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
    // the machine's own status probe (the installed version, `--version`) may run: with the account's own home, no requested value and no key
    if let Ok(probe) = std::fs::read_to_string(m.rec.join("claude.probe")) {
        let home = iyakki_agent::scope::home_root_for_writes("ann", &m.data);
        assert_eq!(probe, format!("HOME={}\nARGS=--version\nKEY=none\n", home.display()), "the probe ran with a requested value");
    }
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

/// The folder of the private homes of a vendor-side logout in these tests: one per process (the same value for every machine of the file).
fn run_root() -> PathBuf {
    std::env::temp_dir().join(format!("iyakki-extlogin-run-{}", std::process::id()))
}

const FAKE_CRED: &str = r#"{"claudeAiOauth":{"accessToken":"FAKE-ACCESS-TOKEN-0123456789","refreshToken":"FAKE-REFRESH-TOKEN-9876543210"}}"#;

/// F-SDK-9573 (test first): over the UI socket the core does the whole vendor-side revoke of a vaulted Claude Code login with ITS vault for the signed-in person and its OWN private home: the vendor's program
/// finds the credential where it looks, nothing is left in the run folder, the vault entry is kept for the caller to forget, a person with no login is "not held", a locked vault is a sentence without a
/// token, an agent that is not one of the two is refused, and the audit holds the fact only.
#[test]
fn the_vendor_side_revoke_of_a_vaulted_login_works_over_the_socket_with_the_cores_own_private_home() {
    use iyakki_extagentx::vaultlogin::{Revoked, CLAUDE_VAULT};
    let m = machine("revoke");
    let ext = m.ann.api.ext_login();
    // nobody has a login in the vault yet
    m.svc.on_login("ann", "annpass12345", false);
    assert_eq!(ext.revoke_vaulted("claude-code"), Some(Revoked::NotHeld));
    m.svc.user_set("ann", CLAUDE_VAULT, FAKE_CRED).unwrap();
    let r = ext.revoke_vaulted("claude-code").expect("the core did it");
    assert!(matches!(r, Revoked::Done(_)), "{r:?}");
    assert_eq!(seen(&m, "logout.cred"), FAKE_CRED, "the vendor's program found the vaulted credential where it looks");
    let cfg = PathBuf::from(seen(&m, "logout.cfg").trim());
    assert!(cfg.starts_with(run_root()), "a private folder of the core's, not the person's home: {cfg:?}");
    assert!(std::fs::read_dir(run_root()).map(|d| d.count()).unwrap_or(0) == 0, "no run folder and no private home is left");
    assert_eq!(&*m.svc.user_get("ann", CLAUDE_VAULT).unwrap(), FAKE_CRED, "the revoke never deletes the vault entry: the caller forgets it");
    // a facet in the core's own process leaves the steps to its caller
    assert_eq!(iyakki_agent_api::ExtLoginFacet::revoke_vaulted(&iyakki_agent_api::NoS6B, "claude-code"), None);
    // another person whose vault is locked: said in words, the vendor's program is not started and no token is in the sentence
    let bob = m.bob.api.ext_login();
    let ran = seen(&m, "logout.cred");
    match bob.revoke_vaulted("claude-code") {
        Some(Revoked::Failed(w)) => assert!(w.contains("locked") && !w.contains("FAKE-"), "{w}"),
        o => panic!("{o:?}"),
    }
    assert_eq!(seen(&m, "logout.cred"), ran, "a locked vault runs nothing");
    // unlocked and with no login: not held; Copilot has no command outside its program; an agent that is not one of the two is refused (the call fails, so the facet did not do it)
    m.svc.on_login("bob", "bobpass12345", false);
    assert_eq!(bob.revoke_vaulted("claude-code"), Some(Revoked::NotHeld));
    assert!(matches!(ext.revoke_vaulted("copilot"), Some(Revoked::NotHeld) | Some(Revoked::Failed(_))));
    assert_eq!(ext.revoke_vaulted("rm"), None);
    // only the fact is audited
    let log = m.notes.everything();
    assert!(log.contains("extlogin.revoke") && log.contains("ann via the UI program"), "{log}");
    assert!(!log.contains("FAKE-"), "{log}");
}


/// F-SDK-9955a (test first): over the UI socket the core keeps several accounts of one agent kind for the signed-in person: it lists them (the default first), adds one by a checked label, refuses a bad,
/// used or `default` label, keeps the default account (an account id), removes an account and deletes its login from THAT person's vault, and the audit holds names only. An agent with no kept login has
/// no accounts. A facet that does not serve the calls says so in words.
#[test]
fn the_core_keeps_several_accounts_of_one_agent_for_each_person_and_audits_names_only() {
    let m = machine("accounts");
    let ext = m.ann.api.ext_login();
    m.svc.on_login("ann", "annpass12345", false);
    m.svc.on_login("bob", "bobpass12345", false);
    let ids = |v: Vec<iyakki_extagentx::agentaccounts::Account>| v.into_iter().map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(ids(ext.accounts("claude-code").unwrap()), vec!["claude-code"]);
    let work = ext.add_account("claude-code", "work").unwrap();
    assert_eq!((work.id.as_str(), work.entry.as_str()), ("claude-code@work", "cloud/agents/claude-code/work"));
    ext.add_account("claude-code", "home_2").unwrap();
    assert_eq!(ids(ext.accounts("claude-code").unwrap()), vec!["claude-code", "claude-code@work", "claude-code@home_2"]);
    assert_eq!(ids(ext.accounts("copilot").unwrap()), vec!["copilot"], "another kind has its own list");
    // a person's accounts are their own
    assert_eq!(ids(m.bob.api.ext_login().accounts("claude-code").unwrap()), vec!["claude-code"]);
    // refused in words
    assert!(ext.add_account("claude-code", "work").unwrap_err().contains("already"));
    assert!(ext.add_account("claude-code", "default").unwrap_err().contains("first account"));
    assert!(ext.add_account("claude-code", "Bad Name").unwrap_err().contains("1 to 28"));
    assert!(ext.add_account("custom:x", "a").unwrap_err().contains("no kept login"));
    assert!(ext.accounts("rm").unwrap_err().contains("no kept login"));
    // the default account
    assert_eq!(ext.default_account().unwrap(), "claude-code");
    ext.set_default_account("claude-code@work").unwrap();
    assert_eq!(ext.default_account().unwrap(), "claude-code@work");
    assert!(ext.set_default_account("claude-code@nobody").unwrap_err().contains("no account"));
    assert_eq!(m.bob.api.ext_login().default_account().unwrap(), "claude-code");
    // removing deletes the login of that account from the vault, never the default's, and the default falls back
    m.svc.user_set("ann", "cloud/agents/claude-code/work", "FAKE-WORK-LOGIN-1234567890").unwrap();
    let said = ext.remove_account("claude-code", "work").unwrap();
    assert!(said.contains("removed") && !said.contains("FAKE-"), "{said}");
    assert!(m.svc.user_get("ann", "cloud/agents/claude-code/work").is_err(), "the login of the removed account is gone");
    assert_eq!(ext.default_account().unwrap(), "claude-code");
    assert!(ext.remove_account("claude-code", "default").unwrap_err().contains("cannot be removed"));
    assert!(ext.remove_account("claude-code", "work").unwrap_err().contains("no account"));
    // names only in the audit
    let log = m.notes.everything();
    for line in ["extlogin.account_add", "extlogin.account_remove", "extlogin.account_default"] {
        assert!(log.contains(line) && log.contains("ann via the UI program"), "{line}: {log}");
    }
    assert!(log.contains("work") && !log.contains("FAKE-"), "{log}");
    // a facet that does not serve accounts says so
    let none = iyakki_agent_api::NoS6B;
    assert!(iyakki_agent_api::ExtLoginFacet::accounts(&none, "claude-code").unwrap_err().contains("unavailable"));
    // nobody signed in: refused
    let anon = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let obj: u64 = anon.call("ServicesHandle", 0, "core_ext_login", json!([])).unwrap();
    let e = anon.call::<Value>("CoreExtLogin", obj, "accounts", json!(["claude-code"])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
}

/// F-SDK-9955a (test first): the sign-in of one account runs in THE ACCOUNT'S own home folder (the core builds it: the program names the account by its label only), the default account keeps the
/// person's home, and an account that was never added is refused before any program runs.
#[test]
fn the_sign_in_of_an_account_runs_in_the_accounts_own_home_and_an_unknown_account_runs_nothing() {
    let m = machine("account-home");
    m.svc.on_login("ann", "annpass12345", false);
    let ext = m.ann.api.ext_login();
    let spec = page_spec("claude-code", Method::Console);
    let e = ext.start_account_named("claude-code", "work", Method::Console, &spec).err().expect("an account that was never added");
    assert!(e.contains("no account"), "{e}");
    assert!(!m.rec.join("claude.seen").exists(), "no program ran");
    ext.add_account("claude-code", "work").unwrap();
    let h = ext.start_account_named("claude-code", "work", Method::Console, &spec).unwrap();
    snap_until(h.as_ref(), "the address", |s| s.url.is_some());
    let home = iyakki_agent::scope::home_root_for_writes("ann", &m.data).join(".iyakki/agents/claude-code/work");
    let seen_args = seen(&m, "claude.seen");
    assert!(seen_args.contains(&format!("HOME={}", home.display())), "{seen_args}");
    assert!(m.notes.everything().contains("the sign-in of claude-code@work started"), "{}", m.notes.everything());
    h.cancel();
    // the account's folder path can be asked for, and is the same one
    assert_eq!(ext.account_home("ann", &m.data, "claude-code", "work"), home);
}

/// F-SDK-9955a (test first): removing an account of Claude Code first runs the vendor's own logout against THAT account's vaulted login in a private home of the core's (the fake program records what it found),
/// then forgets the vault entry; the default account's login is never touched, an account with no login is removed without running the program, and the words and the audit never carry a token.
#[test]
fn removing_an_account_signs_the_vendor_out_of_that_accounts_login_and_forgets_it() {
    let m = machine("account-remove");
    m.svc.on_login("ann", "annpass12345", false);
    m.svc.user_set("ann", iyakki_extagentx::vaultlogin::CLAUDE_VAULT, FAKE_CRED).unwrap();
    let ext = m.ann.api.ext_login();
    ext.add_account("claude-code", "work").unwrap();
    ext.add_account("claude-code", "idle").unwrap();
    const WORK: &str = r#"{"claudeAiOauth":{"accessToken":"FAKE-WORK-ACCESS-0123456789","refreshToken":"FAKE-WORK-REFRESH-9876543210"}}"#;
    m.svc.user_set("ann", "cloud/agents/claude-code/work", WORK).unwrap();
    // an account with no login: removed, the program is not run
    let said = ext.remove_account("claude-code", "idle").unwrap();
    assert!(said.contains("removed") && !m.rec.join("logout.cred").exists(), "{said}");
    let said = ext.remove_account("claude-code", "work").unwrap();
    assert!(said.contains("removed") && said.contains("signed the account out") && !said.contains("FAKE-"), "{said}");
    assert_eq!(seen(&m, "logout.cred"), WORK, "the vendor's program was given the account's own login, not the default's");
    let cfg = PathBuf::from(seen(&m, "logout.cfg").trim());
    assert!(cfg.starts_with(run_root()), "a private folder of the core's: {cfg:?}");
    assert!(m.svc.user_get("ann", "cloud/agents/claude-code/work").is_err(), "the account's login is forgotten");
    assert_eq!(&*m.svc.user_get("ann", iyakki_extagentx::vaultlogin::CLAUDE_VAULT).unwrap(), FAKE_CRED, "the default account's login is untouched");
    let log = m.notes.everything();
    assert!(!log.contains("FAKE-"), "{log}");
}
