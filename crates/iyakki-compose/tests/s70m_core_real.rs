//! Lane s70m (2026-12-16): SDK and app rows against the REAL core objects in one process on a Mac build host (same world as lane mac70: real accounts, real services in a private temp folder, the account's real assistant tool chain).
#![cfg(unix)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::Rpc;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::agent::{Risk, Tools};
use serde_json::json;

struct Host;
impl iyakki_agent::HostApi for Host {
    fn detect_env(&self) -> String {
        "test".into()
    }
    fn net_status(&self) -> String {
        "none".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
}

/// The assistant host over the real services with an administrator `admin` and an ordinary user `una`.
fn assistant_world(tag: &str) -> (std::path::PathBuf, Arc<dyn iyakki_agent::embedassist::AssistantHost>, Arc<Mutex<Vec<String>>>, iyakki_shell::shell::ShellEnv) {
    use iyakki_shell::shell::{ShellEnv, ShellPaths};
    let d = iyakki_agent::testdir::short("iyakki-mac70", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("data")).unwrap();
    iyakki_compose::wire();
    let paths = ShellPaths { users: d.join("users.json").display().to_string(), audit: d.join("audit.log").display().to_string(), ai_conf: d.join("ai.conf").display().to_string(), data: d.join("data").display().to_string(), hwcheck: false, headless: true };
    let env: ShellEnv = ShellEnv::from_paths(&paths, Arc::new(Host)).expect("the environment");
    env.store.lock().unwrap().create_first_admin("admin", "test-password-1").unwrap();
    {
        let mut u = env.store.lock().unwrap();
        let admin = u.authenticate("admin", "test-password-1").unwrap();
        u.create_user(&admin, "una", "una-password-12", Role::User).unwrap();
    }
    let accounts = env.store.clone();
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(move |u: &str| accounts.lock().ok().and_then(|s| s.get(u).map(|r| r.policy())));
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = lines.clone();
    let audit: Arc<dyn iyakki_core_api::AuditSink> = Arc::new(Tee { real: Arc::new(iyakki_chatrun::apps::AuditLogSink(env.audit.clone())), lines: sink });
    let (_core, host) = iyakki_compose::embedded_assistant_core(&env, policy_of, audit);
    (d, host, lines, env)
}

/// The real audit sink, and a copy of every line for the test to read.
struct Tee {
    real: Arc<dyn iyakki_core_api::AuditSink>,
    lines: Arc<Mutex<Vec<String>>>,
}
impl iyakki_core_api::AuditSink for Tee {
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.lines.lock().unwrap().push(format!("{user} {event} {detail}"));
        self.real.record(user, event, detail);
    }
}

fn tools_of(host: &Arc<dyn iyakki_agent::embedassist::AssistantHost>, who: &str) -> Arc<dyn Tools> {
    host.account_tools(who, "chat", "", "hello").unwrap_or_else(|| panic!("no account tools for {who}")).tools
}


const ECHO_WAT: &str = include_str!("../../../tests/fixtures/tool_echo.wat");
const SPIN_WAT: &str = include_str!("../../../tests/fixtures/tool_spin.wat");

fn manifest(name: &str, caps: &[&str], budget: serde_json::Value) -> String {
    json!({"name": name, "version": "1.0.0", "license": "MIT", "description": "test tool",
        "schema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}, "capabilities": caps, "budget": budget})
    .to_string()
}

fn install_tool_for(svc: &Arc<iyakki_agent::services::Services>, who: &str, name: &str, caps: &[&str], wat: &str, budget: serde_json::Value) {
    let text = iyakki_agent::pkg::build_tool(&manifest(name, caps, budget), wat.as_bytes(), None).unwrap();
    let r = svc.packages.review_tool(&text, &iyakki_agent::skills::Scope::User(who.into())).unwrap();
    svc.packages.install_tool(&r, true, false, true).unwrap();
}

/// F-APPS-03 through the account's real tool chain: a signed tool package installed in the real package store of the real services is offered as `pkg_<name>`
/// (asks every time, the capabilities in its words) to its own person only, runs its real WASM module under the budget, and goes away when removed.
#[test]
fn the_real_account_chain_offers_an_installed_tool_package_to_its_own_person_runs_it_under_its_budget_and_forgets_it_when_removed() {
    let (d, host, _l, env) = assistant_world("pkgtool");
    let svc = iyakki_compose::real_services(&env.services);
    assert!(!tools_of(&host, "admin").defs().iter().any(|t| t.spec.name.starts_with("pkg_")), "no package, no pkg_ tool");
    install_tool_for(&svc, "admin", "echo", &[], ECHO_WAT, json!({}));
    install_tool_for(&svc, "admin", "mailer", &["net:example.com"], ECHO_WAT, json!({}));
    install_tool_for(&svc, "admin", "spin", &[], SPIN_WAT, json!({"fuel": 100_000}));
    install_tool_for(&svc, "una", "unaonly", &[], ECHO_WAT, json!({}));
    let a = tools_of(&host, "admin");
    let defs = a.defs();
    let echo = defs.iter().find(|d| d.spec.name == "pkg_echo").expect("the installed tool is offered");
    assert_eq!(echo.risk, Risk::Ask, "every call asks, even with no capability");
    assert_eq!(echo.spec.schema["required"], json!(["text"]));
    assert!(echo.spec.description.contains("No access to files or the network"), "{}", echo.spec.description);
    let mailer = defs.iter().find(|d| d.spec.name == "pkg_mailer").unwrap();
    assert!(mailer.spec.description.contains("connect to example.com"), "{}", mailer.spec.description);
    assert!(!defs.iter().any(|d| d.spec.name == "pkg_unaonly"), "another person's package is not offered");
    let u = tools_of(&host, "una");
    assert!(u.defs().iter().any(|d| d.spec.name == "pkg_unaonly") && !u.defs().iter().any(|d| d.spec.name == "pkg_echo"));
    // the real module runs: the output is the input, a missing argument is refused in words before anything runs, an over-budget guest is stopped in words
    assert_eq!(a.call("pkg_echo", &json!({"text": "hi"})).unwrap(), r#"{"text":"hi"}"#);
    assert!(a.call("pkg_echo", &json!({"nope": 1})).unwrap_err().contains("missing argument `text`"));
    let e = a.call("pkg_spin", &json!({"text": "x"})).unwrap_err();
    assert!(e.contains("CPU budget of 100000"), "{e}");
    let log = svc.toollog.list(3, Some("admin"));
    assert!(log.iter().any(|e| e.tool == "pkg_echo" && e.ok && e.what.contains("run the tool package echo 1.0.0")), "{log:?}");
    assert!(log.iter().any(|e| e.tool == "pkg_spin" && !e.ok), "{log:?}");
    // removing the package removes the tool from the next chain
    svc.packages.remove_tool(&iyakki_agent::skills::Scope::User("admin".into()), "echo", false, true).unwrap();
    assert!(!tools_of(&host, "admin").defs().iter().any(|d| d.spec.name == "pkg_echo"));
    assert!(tools_of(&host, "admin").defs().iter().any(|d| d.spec.name == "pkg_mailer"), "the others stay");
    let _ = std::fs::remove_dir_all(&d);
}

/// F-SDK-1360: `ShellEnv::from_paths`, below the shell, builds the real parts: accounts on disk, an audit log that is written, the services in the data folder;
/// a second build on the same paths finds the same accounts (a restart).
#[test]
fn the_shell_free_environment_builds_real_accounts_audit_and_services_in_the_data_folder_and_a_second_build_finds_them_again() {
    let (d, _host, _l, env) = assistant_world("shellenv");
    let data = d.join("data");
    assert!(env.data_dir().starts_with(&d), "{:?}", env.data_dir());
    assert_eq!(iyakki_compose::real_services(&env.services).dir(), env.data_dir());
    assert!(!env.hostname.is_empty());
    // whether the data folder is in RAM is a fact of the machine's mount table (a Linux /tmp is a RAM disk, a Mac one is not): the environment must say what the table says
    let in_ram = iyakki_core_local::storage::data_location(&iyakki_core_local::storage::Roots::real(), &data) == iyakki_core_local::storage::DataLocation::Memory;
    assert_eq!(env.data_volatile, in_ram, "the environment reports the real place of the data folder");
    {
        let mut u = env.store.lock().unwrap();
        assert!(u.authenticate("admin", "wrong-password-1").is_err(), "a wrong password is refused");
        assert!(u.authenticate("admin", "test-password-1").is_ok());
    }
    env.audit.record("admin", "s70m.test", "a line of the real audit log");
    let log = std::fs::read_to_string(d.join("audit.log")).unwrap();
    assert!(log.contains("s70m.test") && log.contains("a line of the real audit log"), "{log}");
    assert!(!env.services.user_vault_unlocked("admin"), "nobody signed in: no vault open");
    // a restart: the same paths give the same people
    let paths = iyakki_shell::shell::ShellPaths { users: d.join("users.json").display().to_string(), audit: d.join("audit.log").display().to_string(), ai_conf: d.join("ai.conf").display().to_string(), data: data.display().to_string(), hwcheck: false, headless: true };
    let again = iyakki_shell::shell::ShellEnv::from_paths(&paths, Arc::new(Host)).expect("the environment again");
    let names: Vec<String> = again.store.lock().unwrap().list().into_iter().map(|u| u.name).collect();
    assert!(names.iter().any(|n| n == "admin") && names.iter().any(|n| n == "una"), "{names:?}");
    assert!(again.store.lock().unwrap().authenticate("una", "una-password-12").is_ok());
    let _ = std::fs::remove_dir_all(&d);
}

/// F-SDK-8306: the core's REAL My IYAKKI hook (`mine_hook` over the real account context) answers over the real UI socket: on a machine with no chat model the
/// reason comes back in the core's own words (not a lost call), for the person's own name only.
#[test]
fn the_real_my_iyakki_hook_says_over_the_real_socket_why_it_cannot_start_and_only_for_the_person_signed_in() {
    let (d, _host, _l, env) = assistant_world("mine");
    let svc = iyakki_compose::real_services(&env.services);
    let core = iyakki_agent::contract_local::core_for(&svc);
    let real: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(iyakki_agent_api::accounts_api::UsersAsApi(env.store.clone()));
    let roots = RpcRoots::new().with_accounts(real).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_core(Arc::new(iyakki_agent::corehandle::AgentCore::new(svc.clone()))).with_audit(env.audit.clone()).with_mine(iyakki_compose::mine_hook(&env));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    use iyakki_agent_api::ServicesHandle;
    let sh = iyakki_ui_rpc::RemoteServicesHandle::new(Rpc::new(Connection::unix(on.path(), Duration::from_secs(10)).unwrap()));
    let s: serde_json::Value = sh.rpc().call("AccountsApi", 0, "authenticate", json!(["una", "una-password-12"])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    let b4 = sh.b4();
    let model = b4.voice_assistant_model("una");
    let start = b4.voice_assistant_start("una");
    let e = model.expect_err("a machine with no chat model cannot name one");
    assert_eq!(e, "No chat model is set up for My IYAKKI. Add a provider and pick a chat model in Settings -> Models, or pick one in Chat.", "the core's own reason, not 'not served'");
    let e2 = start.err().expect("and cannot start");
    assert_eq!(e2, e, "the start gives the same reason");
    // another person's assistant is never started from this connection, and the hook is not asked
    let other = b4.voice_assistant_start("admin").err().expect("refused");
    assert!(other.contains("may not act as admin"), "{other}");
    drop(on);
    let _ = std::fs::remove_dir_all(&d);
}

/// F-SDK-8914 through the real account chain with a real saved camera (a network camera entry, never opened): the consent tools keep an Always, Session or
/// While-open yes for an app and a named camera on disk, list it, keep it per person, and take it back; Just this once stays refused.
#[test]
fn the_real_camera_consent_tools_keep_a_yes_per_app_scope_and_camera_on_disk_for_one_person_and_take_it_back() {
    let (d, host, _l, _env) = assistant_world("camkeep");
    let a = tools_of(&host, "admin");
    let added = a.call("cameras_add", &json!({"name": "front-door", "address": "http://127.0.0.1:9/mjpeg"}));
    added.expect("a saved network camera entry");
    let first = a.call("camera_consent_status", &json!({})).unwrap();
    assert!(!first.contains("stereo"), "{first}");
    let said = a.call("camera_consent_set", &json!({"app": "stereo", "scope": "always", "cameras": ["front-door"]}));
    said.expect("a named camera of the person's own can be kept");
    let st = a.call("camera_consent_status", &json!({})).unwrap();
    assert!(st.contains("stereo") && st.contains("front-door"), "{st}");
    // read from disk by a fresh chain; another person has none
    assert!(tools_of(&host, "admin").call("camera_consent_status", &json!({})).unwrap().contains("stereo"));
    assert!(!tools_of(&host, "una").call("camera_consent_status", &json!({})).unwrap().contains("stereo"));
    // a session yes for all cameras, then a while-open one; Just this once keeps nothing
    a.call("camera_consent_set", &json!({"app": "other", "scope": "session"})).expect("session for all cameras");
    assert!(a.call("camera_consent_status", &json!({})).unwrap().contains("other"));
    assert!(a.call("camera_consent_set", &json!({"app": "stereo", "scope": "once", "cameras": ["front-door"]})).unwrap_err().contains("nothing is kept"));
    // taking back
    let gone = a.call("camera_consent_revoke", &json!({"app": "stereo"}));
    gone.expect("revoked");
    let after = a.call("camera_consent_status", &json!({})).unwrap();
    assert!(!after.contains("stereo") && after.contains("other"), "{after}");
    let _ = std::fs::remove_dir_all(&d);
}
