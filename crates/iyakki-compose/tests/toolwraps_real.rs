//! The "Make an image app" button over the UI socket (F-SDK-6720, KI-1097 `tool_wraps`): the shell wraps the tools of the core to reuse their checks and
//! their approval card. The program's end is `RemoteAgentApi::tool_wraps()` (a `RemoteToolWraps` over `CoreToolWraps`). The real accounts (`ann` an
//! administrator, `bob` a plain person), the real audit sink and the real socket run the tests; the tool behind the socket is the core's real one in the
//! refusal test (the dev cluster is not running here, so the real plan refuses in words) and a counting fake in the card-token tests (a real image needs a
//! running dev cluster, which only a device has: that part is NOT run here).
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacets, AgentFacetsB2, AuditApi, ToolWrapFacet};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{PolicyOverride, Role};
use iyakki_shared::agent::{ToolDef, Tools};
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

fn machine(tag: &str, wraps: Option<Arc<dyn ToolWrapFacet>>) -> Machine {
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
    let roots = match wraps {
        Some(w) => roots.with_tool_wraps(w),
        None => roots,
    };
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

/// The core's tool for the card-token tests: a card for every request, a call counter, nothing made.
#[derive(Default)]
struct CountingTool {
    calls: Arc<Mutex<Vec<String>>>,
}
impl Tools for CountingTool {
    fn defs(&self) -> Vec<ToolDef> {
        Vec::new()
    }
    fn call(&self, _name: &str, args: &Value) -> Result<String, String> {
        self.calls.lock().unwrap().push(args["name"].as_str().unwrap_or("").to_string());
        Ok(format!("Made {}.", args["name"].as_str().unwrap_or("")))
    }
    fn describe(&self, _name: &str, _args: &Value) -> String {
        "make".into()
    }
    fn preview(&self, _name: &str, args: &Value) -> Option<String> {
        Some(format!("card for {}", args["name"].as_str().unwrap_or("")))
    }
    fn refusal(&self, _name: &str, args: &Value) -> Option<String> {
        args["name"].as_str().filter(|n| *n == "refuse-me").map(|_| "the core refuses this one".into())
    }
}
struct CountingWraps(Arc<Mutex<Vec<String>>>);
impl ToolWrapFacet for CountingWraps {
    fn linux_appimage_tools(&self, _inner: Arc<dyn Tools>, _svc: Arc<dyn std::any::Any + Send + Sync>, _policy: iyakki_sec::policy::Policy, _user: String, _audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn Tools> {
        Arc::new(CountingTool { calls: self.0.clone() })
    }
}

fn words(name: &str) -> Value {
    json!({"archive": "/home/ann/root.tar.gz", "name": name, "port": 8080, "licence": "MIT", "command": ["/usr/bin/myapp"]})
}

fn tools(api: &RemoteAgentApi) -> Arc<dyn Tools> {
    api.tool_wraps().linux_appimage_tools(Arc::new(iyakki_shared::agent::NoTools), Arc::new(()), iyakki_sec::policy::Role::User.template(), "whoever".into(), Arc::new(|_, _| {}))
}

const TOOL: &str = iyakki_shared::linuxappimagetools::TOOL;

#[test]
fn nobody_signed_in_is_refused_in_words_and_nothing_is_made() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let m = machine("tw-nobody", Some(Arc::new(CountingWraps(calls.clone()))));
    let t = tools(&nobody(&m));
    let why = t.refusal(TOOL, &words("app")).expect("a refusal");
    assert!(why.contains("nobody is signed in"), "{why}");
    assert!(t.preview(TOOL, &words("app")).is_none());
    assert!(t.call(TOOL, &words("app")).is_err());
    assert!(calls.lock().unwrap().is_empty(), "the tool ran for nobody");
}

#[test]
fn a_plain_person_is_refused_as_not_an_administrator_even_with_a_tool_that_would_say_yes() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let m = machine("tw-plain", Some(Arc::new(CountingWraps(calls.clone()))));
    let t = tools(&person(&m, "bob", "bobpass12345"));
    let why = t.refusal(TOOL, &words("app")).expect("a refusal");
    assert!(why.contains("administrator"), "{why}");
    assert!(t.preview(TOOL, &words("app")).is_none(), "a card for a plain person");
    assert!(t.call(TOOL, &words("app")).unwrap_err().contains("administrator"));
    assert!(calls.lock().unwrap().is_empty(), "the tool ran for a plain person");
}

#[test]
fn the_real_tool_of_the_core_refuses_in_words_when_the_dev_cluster_is_not_running() {
    let m = machine("tw-real", None);
    let t = tools(&person(&m, "ann", "annpass12345"));
    let why = t.refusal(TOOL, &words("app")).expect("a refusal");
    assert!(why.contains("dev cluster is not running"), "{why}");
    assert!(t.preview(TOOL, &words("app")).is_none(), "a card for a refused request");
    assert!(t.call(TOOL, &words("app")).is_err());
}

#[test]
fn bad_words_are_refused_by_the_core_before_any_tool_is_built() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let m = machine("tw-words", Some(Arc::new(CountingWraps(calls.clone()))));
    let t = tools(&person(&m, "ann", "annpass12345"));
    let mut bad = words("app");
    bad["command"] = json!([]);
    assert!(t.refusal(TOOL, &bad).is_some());
    bad = words("app");
    bad["name"] = json!("a\nb");
    assert!(t.refusal(TOOL, &bad).is_some());
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn the_image_is_made_only_after_the_card_and_only_once_per_card() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let m = machine("tw-card", Some(Arc::new(CountingWraps(calls.clone()))));
    let t = tools(&person(&m, "ann", "annpass12345"));
    // a screen that skips the card is refused and nothing is made
    let why = t.call(TOOL, &words("app")).unwrap_err();
    assert!(why.contains("card was not shown"), "{why}");
    assert!(calls.lock().unwrap().is_empty(), "made without a card");
    // the card for one app does not open another
    assert_eq!(t.preview(TOOL, &words("app")).as_deref(), Some("card for app"));
    assert!(t.call(TOOL, &words("other")).unwrap_err().contains("card was not shown"));
    assert!(calls.lock().unwrap().is_empty(), "made with the card of another request");
    // a fresh card, then the call goes through, once
    assert_eq!(t.preview(TOOL, &words("app")).as_deref(), Some("card for app"));
    assert_eq!(t.call(TOOL, &words("app")), Ok("Made app.".into()));
    assert_eq!(calls.lock().unwrap().as_slice(), ["app"]);
    assert!(t.call(TOOL, &words("app")).is_err(), "the card worked twice");
    assert_eq!(calls.lock().unwrap().len(), 1);
    // the core's own refusal reaches the program
    assert_eq!(t.refusal(TOOL, &words("refuse-me")).as_deref(), Some("the core refuses this one"));
}

#[test]
fn another_connection_cannot_use_a_card_shown_to_this_one() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let m = machine("tw-two", Some(Arc::new(CountingWraps(calls.clone()))));
    let first = tools(&person(&m, "ann", "annpass12345"));
    let second = tools(&person(&m, "ann", "annpass12345"));
    assert!(first.preview(TOOL, &words("app")).is_some());
    assert!(second.call(TOOL, &words("app")).is_err(), "a second connection used the first one's card");
    assert!(calls.lock().unwrap().is_empty());
    assert!(first.call(TOOL, &words("app")).is_ok());
}

#[test]
fn the_audit_names_the_account_and_the_app_and_never_the_archive_the_command_or_a_token() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let m = machine("tw-audit", Some(Arc::new(CountingWraps(calls.clone()))));
    let t = tools(&person(&m, "ann", "annpass12345"));
    let _ = t.call(TOOL, &words("app"));
    let _ = t.preview(TOOL, &words("app"));
    let _ = t.call(TOOL, &words("app"));
    let text = m.notes.lines().join("\n");
    assert!(text.contains("toolwraps.image.preview") && text.contains("toolwraps.image.run") && text.contains("toolwraps.image.refused"), "{text}");
    assert!(text.contains("ann"), "{text}");
    for secret in ["root.tar.gz", "/usr/bin/myapp", "/home/ann"] {
        assert!(!text.contains(secret), "{secret} reached the audit:\n{text}");
    }
}
