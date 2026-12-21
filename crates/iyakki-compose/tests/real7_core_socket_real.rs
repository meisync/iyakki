//! Lane real7 (2026-12-16): SDK rows against the REAL core over its real UI socket on a Mac build host (unix socket, no Linux-only facts). Real accounts
//! (an administrator and a guest), the real services in a private temp folder, the real `uiserve` listener and the core's own `LocalHost`. The only
//! stand-in is the outside network (`Dead`). What a Mac cannot answer is hardware (no backlight, no radio): those tests judge the core's RULE, which
//! decides before any hardware is asked, and never the hardware.
#![cfg(unix)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_sec::policy::Role;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_compose::rpc::RpcRoots;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::Rpc;

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct Machine {
    sock: std::path::PathBuf,
    audit: Arc<iyakki_accounts::AuditLog>,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: std::path::PathBuf,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The real core with an administrator `ann` and a guest `gus`, served on a real unix socket (the machine's own screen).
fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    let d = iyakki_agent::testdir::short("iyakki-real7", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        let admin = u.authenticate("ann", "annpass12345").unwrap();
        u.create_user(&admin, "gus", "guspass12345", Role::Guest).unwrap();
    }
    let real: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let audit = Arc::new(iyakki_accounts::AuditLog::new(&d.join("audit.log")));
    let roots = RpcRoots::new().with_accounts(real).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_core(Arc::new(iyakki_agent::corehandle::AgentCore::new(svc.clone()))).with_audit(audit.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), audit, _on: on, dir: d }
}

fn rpc(m: &Machine) -> Rpc {
    Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap())
}

fn signed_in(m: &Machine, who: &str, pass: &str) -> Rpc {
    let r = rpc(m);
    let s: serde_json::Value = r.call("AccountsApi", 0, "authenticate", serde_json::json!([who, pass])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    r
}

fn host_of(m: &Machine, who: Option<(&str, &str)>) -> Arc<dyn iyakki_core_api::HostFacts> {
    let r = match who {
        Some((w, p)) => signed_in(m, w, p),
        None => rpc(m),
    };
    iyakki_ui_rpc::RemoteServicesHandle::new(r).ui_facets().host.expect("the real core serves the host facet")
}

fn refused(e: &str) -> bool {
    e.contains("not served over the UI socket")
}

#[test]
fn the_real_core_lets_a_guest_at_the_machines_screen_use_the_device_keys_and_refuses_the_radio_key_at_the_sign_in_screen() {
    use iyakki_core_api::{LightKind, LightOp, PanelOp, RadioKind};
    let m = machine("keys");
    let gus = host_of(&m, Some(("gus", "guspass12345")));
    let nobody = host_of(&m, None);
    // a guest at the screen: the core's rule lets the keys through (what the hardware answers on this machine is its own business, never the refusal)
    for e in [gus.backlight_step(LightKind::Panel, LightOp::Up).map(|_| ()), gus.backlight_set(LightKind::Keyboard, 10).map(|_| ()), gus.radio_toggle(RadioKind::Wifi).map(|_| ())].into_iter().filter_map(Result::err) {
        assert!(!refused(&e), "a guest at the machine's own screen is refused by the core's rule: {e}");
    }
    // nobody signed in at the sign-in screen: the brightness keys and the dim pass the rule, the radio key does not
    if let Err(e) = nobody.backlight_set(LightKind::Panel, 10) {
        assert!(!refused(&e), "{e}");
    }
    if let Err(e) = nobody.backlight_step(LightKind::Panel, LightOp::Up) {
        assert!(!refused(&e), "{e}");
    }
    if let Err(e) = nobody.panel_hold(PanelOp::Dim(25)) {
        assert!(!refused(&e), "{e}");
    }
    let e = nobody.radio_toggle(RadioKind::Wifi).unwrap_err();
    assert!(refused(&e) && e.contains("needs somebody signed in"), "{e}");
    // the keys that are not the screen's stay an administrator's: the keyboard-light TEST by a guest is refused, in words, and audited by names
    let e = gus.backlight_test(LightKind::Keyboard).unwrap_err();
    assert!(refused(&e) && e.contains("only an administrator"), "{e}");
    let a = std::fs::read_to_string(m.audit.path_buf()).unwrap_or_default();
    assert!(a.contains("\"event\":\"host.refused\",\"detail\":\"nobody signed in asked to switch a radio at the sign-in screen\""), "{a}");
    assert!(a.contains("\"detail\":\"gus asked to test a backlight and is not an administrator\""), "{a}");
    // the guest's key presses reached the hardware step (this Mac has none, so the line says refused by the hardware, and the radio key was done)
    assert!(a.contains("gus stepped the Panel light Up via the UI program") && a.contains("gus pressed the Wifi radio key via the UI program"), "{a}");
}

/// The run engine's base tools of the test: one free tool of the account's own.
struct Base;
impl iyakki_shared::agent::Tools for Base {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![iyakki_shared::agent::ToolDef { spec: iyakki_shared::chat::ToolSpec { name: "time_now".into(), description: "x".into(), schema: serde_json::json!({"type": "object"}) }, risk: iyakki_shared::agent::Risk::Safe, untrusted: false }]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("unknown tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.into()
    }
}

#[test]
fn the_run_engine_offers_the_tools_a_program_published_over_the_real_socket_by_policy_and_a_call_goes_back_and_is_audited_by_name() {
    use iyakki_core_api::apptools::ProgramTool;
    use iyakki_shared::agent::Risk;
    let m = machine("apptools");
    let program = signed_in(&m, "ann", "annpass12345");
    let tools_facet = iyakki_ui_rpc::RemoteServicesHandle::new(program).ui_facets().app_tools.expect("the real core serves the facet");
    let spec = |app: &str, name: &str, ask: bool| ProgramTool { app: app.into(), name: name.into(), description: "a tool".into(), schema: r#"{"type":"object"}"#.into(), ask };
    assert_eq!(tools_facet.publish("ann", &[spec("pdf", "pdf_view_status", false), spec("pdf", "pdf_view_open", true), spec("mesh", "mesh_status", false), spec("pdf", "bad name!", false)]).unwrap(), 3, "the tool that does not fit is left out and counted");
    assert!(tools_facet.publish("gus", &[spec("pdf", "pdf_view_status", false)]).is_err(), "a list for an account the connection did not sign in is refused by the core");
    // the installed host of this process is the broker the socket fed; a policy that does not hold the Mesh app is never offered its tool, even published
    let mut policy = iyakki_sec::policy::Role::Admin.template();
    policy.apps.remove(&iyakki_sec::policy::App::Mesh);
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    let chain = iyakki_chatrun::apps::app_tools::wrap_installed_for(Arc::new(Base), "ann", Arc::new(move |a, d| sink.lock().unwrap().push(format!("{a} {d}"))), None, &policy);
    let defs = chain.defs();
    let names: Vec<&str> = defs.iter().map(|d| d.spec.name.as_str()).collect();
    assert_eq!(names, ["time_now", "pdf__pdf_view_status", "pdf__pdf_view_open"], "{names:?}");
    assert_eq!(defs[2].risk, Risk::Ask, "the program's word about asking becomes the card");
    assert!(chain.call("mesh__mesh_status", &serde_json::json!({})).is_err(), "a name the policy does not offer cannot be called");
    // the assistant calls one: the program takes the call by polling over the socket and answers it
    let c2 = chain.clone();
    let call = std::thread::spawn(move || c2.call("pdf__pdf_view_status", &serde_json::json!({})));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let got = loop {
        if let Some(c) = tools_facet.next_call("ann") {
            break c;
        }
        assert!(std::time::Instant::now() < deadline, "the call never reached the program");
        std::thread::yield_now();
    };
    assert_eq!((got.app.as_str(), got.tool.as_str()), ("pdf", "pdf_view_status"));
    tools_facet.answer("ann", &got.id, Ok("No PDF is open in the reader.".into())).unwrap();
    assert_eq!(call.join().unwrap().unwrap(), "No PDF is open in the reader.");
    assert!(tools_facet.answer("ann", &got.id, Ok("again".into())).is_err(), "a call is answered once");
    let log = audit.lock().unwrap().join("\n");
    assert!(log.contains("app.tool pdf:pdf__pdf_view_status done") && !log.contains("No PDF"), "{log}");
}

// ---- the account's assistant tools on the real services (the same chain every app's assistant is given) ----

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

/// The assistant host over the real services with an administrator `admin` and an ordinary user `una` (what every app's assistant is given).
fn assistant_world(tag: &str) -> (std::path::PathBuf, Arc<dyn iyakki_agent::embedassist::AssistantHost>) {
    use iyakki_shell::shell::{ShellEnv, ShellPaths};
    let d = iyakki_agent::testdir::short("iyakki-real7", tag);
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
    let audit: Arc<dyn iyakki_core_api::AuditSink> = Arc::new(iyakki_chatrun::apps::AuditLogSink(env.audit.clone()));
    let (_core, host) = iyakki_compose::embedded_assistant_core(&env, policy_of, audit);
    (d, host)
}

fn tools_of(host: &Arc<dyn iyakki_agent::embedassist::AssistantHost>, who: &str) -> Arc<dyn iyakki_shared::agent::Tools> {
    host.account_tools(who, "chat", "", "hello").unwrap_or_else(|| panic!("no account tools for {who}")).tools
}

#[test]
fn the_real_services_say_which_web_engine_variant_fits_when_the_helper_is_missing_and_never_a_page_or_a_script() {
    let (d, host) = assistant_world("webeng");
    let t = tools_of(&host, "admin");
    let defs = t.defs();
    assert_eq!(defs.iter().find(|x| x.spec.name == "web_engine_status").expect("offered").risk, iyakki_shared::agent::Risk::Safe, "free, read only");
    let said = t.call("web_engine_status", &serde_json::json!({})).unwrap();
    // an Apple-silicon Mac has no Linux image variant with the engine, so the honest answer is the reader and the way to a Linux window; a Linux PC without the engine names
    // the image variant that carries it (the `web` image) and where to read more
    if cfg!(target_os = "macos") {
        assert!(said.contains("not available") && said.contains("built-in reader") && said.contains("No image variant has the full web engine for this machine"), "{said}");
    } else {
        assert!(said.contains("not available") && said.contains("not installed in this image") && said.contains("`web`"), "{said}");
    }
    assert!(!said.contains("http") && !said.contains("<script"), "{said}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_cluster_setup_and_upgrade_tools_ask_every_time_and_the_real_core_refuses_in_words_where_it_cannot_set_up() {
    let (d, host) = assistant_world("cluster");
    let t = tools_of(&host, "admin");
    let defs = t.defs();
    for name in ["cluster_setup", "cluster_upgrade"] {
        let def = defs.iter().find(|x| x.spec.name == name).unwrap_or_else(|| panic!("{name} is offered to an administrator"));
        assert_eq!(def.risk, iyakki_shared::agent::Risk::Ask, "{name} asks on the person's screen every time");
    }
    assert!(iyakki_shared::toolpolicy::hard_ask("cluster_setup", &serde_json::json!({})).is_some() && iyakki_shared::toolpolicy::hard_ask("cluster_upgrade", &serde_json::json!({})).is_some(), "no session grant covers them");
    // a machine that already runs a k3s cluster (a developer PC) says so in words instead; one without says it cannot set one up here
    let has_cluster = std::path::Path::new("/usr/local/bin/k3s").exists() || std::path::Path::new("/etc/rancher/k3s/k3s.yaml").exists();
    let e = t.call("cluster_setup", &serde_json::json!({"registry": "none"})).unwrap_err();
    if has_cluster {
        assert!(e.contains("already has a cluster"), "{e}");
    } else {
        assert!(e.contains("cannot set up here") && e.contains("not running as root"), "{e}");
    }
    let e = t.call("cluster_upgrade", &serde_json::json!({})).unwrap_err();
    if has_cluster {
        assert!(!e.is_empty(), "an upgrade where a cluster exists is refused or fails in words: {e}");
    } else {
        assert!(e.contains("has not installed a cluster here"), "{e}");
    }
    let e = t.call("cluster_setup", &serde_json::json!({"registry": "no-such-kind"})).unwrap_err();
    assert!(!e.is_empty(), "a bad registry word is refused in words: {e}");
    // an ordinary user is not offered the tools, and cannot call them by name
    let u = tools_of(&host, "una");
    assert!(!u.defs().iter().any(|x| x.spec.name == "cluster_setup" || x.spec.name == "cluster_upgrade"), "an ordinary user is not offered the cluster set-up");
    assert!(u.call("cluster_setup", &serde_json::json!({"registry": "none"})).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_person_who_is_not_an_administrator_chooses_their_own_remote_client_mode_and_it_is_kept_for_them_alone() {
    let (d, host) = assistant_world("modes");
    let u = tools_of(&host, "una");
    assert!(u.defs().iter().any(|x| x.spec.name == "remote_mode_set") && u.defs().iter().any(|x| x.spec.name == "remote_mode_status"), "an ordinary user is offered the two tools");
    assert!(u.call("remote_mode_status", &serde_json::json!({})).unwrap().contains("Machine default: Screen picture. You follow the machine default."));
    let done = u.call("remote_mode_set", &serde_json::json!({"mode": "frame"})).unwrap();
    assert!(done.contains("Your own choice: Frame"), "{done}");
    // the choice is the person's own: the administrator still follows the machine default
    let a = tools_of(&host, "admin");
    assert!(a.call("remote_mode_status", &serde_json::json!({})).unwrap().contains("You follow the machine default"), "another account's choice never changes mine");
    // and it is on disk: a fresh tool chain for the same person reads it back
    let again = tools_of(&host, "una");
    assert!(again.call("remote_mode_status", &serde_json::json!({})).unwrap().contains("Your own choice: Frame"));
    assert!(u.call("remote_mode_set", &serde_json::json!({"mode": "no-such-mode"})).is_err(), "a word that is not a mode is refused");
    let _ = std::fs::remove_dir_all(&d);
}
