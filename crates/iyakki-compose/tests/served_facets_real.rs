//! The facets of the `Core` handle for SDK apps, served by the REAL core over the real UI socket (F-SDK-723, D-SPLIT-10-FACETS): app data kept by the
//! core across a restart of the program (a new connection), the person's home with links and `..` refused by the core's own walk, a change that only
//! asks until the person says yes, and a line terminal. Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::sync::Arc;
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_compose::rpc::RpcRoots;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteServicesHandle, Rpc};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct TestHost;
impl iyakki_core_api::HostApi for TestHost {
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
    svc: Arc<iyakki_agent::services::Services>,
    sock: std::path::PathBuf,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: std::path::PathBuf,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The real core with one account (`ann`), the real accounts, the file rules and the core handle of the machine.
fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-facets", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(std::sync::Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    let real: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new().with_accounts(real).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(TestHost)).with_core(Arc::new(iyakki_agent::corehandle::AgentCore::new(svc.clone())));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { svc, sock: on.path().to_path_buf(), _on: on, dir: d }
}

/// A connection with `who` signed in by password (the program, or the program after a restart).
fn program(m: &Machine, who: &str, pass: &str) -> iyakki_ui_rpc::UiFacets {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let session: serde_json::Value = rpc.call("AccountsApi", 0, "authenticate", serde_json::json!([who, pass])).unwrap();
    assert!(session.get("Ok").is_some(), "{session}");
    RemoteServicesHandle::new(rpc).ui_facets()
}

#[test]
fn app_data_is_kept_by_the_core_and_found_again_by_the_program_after_a_restart() {
    let m = machine("data");
    let f = program(&m, "ann", "annpass12345");
    assert!(f.app_data.is_some() && f.files.is_some() && f.home_files.is_some() && f.desktop.is_some() && f.monitors.is_some() && f.app_actions.is_some() && f.app_events.is_some() && f.terminal.is_some(), "the real core serves every facet");
    f.app_data.as_ref().unwrap().set("ann", "calendar", "report", "kept by the core").unwrap();
    f.desktop.as_ref().unwrap().set_wallpaper("ann", "dusk").unwrap();
    drop(f); // the program ends
    let again = program(&m, "ann", "annpass12345");
    assert_eq!(again.app_data.as_ref().unwrap().get("ann", "calendar", "report").as_deref(), Some("kept by the core"));
    assert_eq!(again.desktop.as_ref().unwrap().wallpaper("ann").as_deref(), Some("dusk"));
    assert!(again.app_data.as_ref().unwrap().set("nobody", "calendar", "k", "v").is_err(), "an account the connection did not sign in");
    assert!(again.app_data.as_ref().unwrap().set("ann", "../x", "k", "v").is_err(), "an app name that walks out is refused by the core");
    assert_eq!(again.app_data.as_ref().unwrap().keys("ann", "calendar"), ["report"]);
}

#[test]
fn files_stay_inside_the_home_no_link_is_followed_and_a_change_only_asks_until_the_person_says_yes() {
    let m = machine("files");
    let f = program(&m, "ann", "annpass12345");
    let home = iyakki_agent::scope::home_root_for_writes("ann", m.svc.dir());
    std::fs::create_dir_all(home.join("docs")).unwrap();
    std::fs::write(home.join("docs/a.txt"), "inside").unwrap();
    std::fs::write(home.join("notes.md"), "# notes").unwrap();
    let outside = home.parent().unwrap().join(format!("outside-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(&outside, home.join("linkdir")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), home.join("linkfile.txt")).unwrap();
    let files = f.files.as_ref().unwrap();
    let names: Vec<String> = files.list("ann", "").unwrap().entries.into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"docs".to_string()) && !names.iter().any(|n| n.starts_with("link")), "{names:?}");
    assert_eq!(files.read_text("ann", "docs/a.txt", 1000).unwrap(), "inside");
    for bad in ["linkfile.txt", "linkdir/secret.txt", "../outside", "docs/../../x", "/etc/passwd", "docs/../linkdir/secret.txt"] {
        assert!(files.read_text("ann", bad, 1000).is_err() && files.read_bytes("ann", bad, 1000).is_err(), "{bad}");
    }
    assert!(files.list("ann", "linkdir").is_err() && files.list("ann", "..").is_err());
    assert_eq!(f.home_files.as_ref().unwrap().list_markdown("ann"), ["notes.md"]);
    assert!(f.home_files.as_ref().unwrap().read_markdown("ann", "../outside/secret.txt").is_err());
    // a change asks first; the person's yes does it inside the home; a link as the target is refused
    let ask = files.change("ann", &iyakki_core_api::FileChange::Save { path: "docs/new.txt".into(), text: "made".into() }).unwrap();
    assert!(!home.join("docs/new.txt").exists(), "asking changed nothing");
    files.decide("ann", &ask.call, true).unwrap();
    assert_eq!(std::fs::read_to_string(home.join("docs/new.txt")).unwrap(), "made");
    let ask = files.change("ann", &iyakki_core_api::FileChange::Save { path: "linkfile.txt".into(), text: "overwrite".into() }).unwrap();
    assert!(files.decide("ann", &ask.call, true).is_err(), "a save through a link is refused by the core");
    assert_eq!(std::fs::read_to_string(outside.join("secret.txt")).unwrap(), "outside");
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn the_terminal_of_the_core_runs_a_line_for_the_signed_in_person() {
    let m = machine("terminal");
    let f = program(&m, "ann", "annpass12345");
    let t = f.terminal.as_ref().unwrap();
    let open = t.open("ann", "sample").unwrap();
    assert!(!t.run("ann", &open.id, "help").unwrap().text.is_empty());
    assert!(t.open("nobody", "sample").is_err());
    t.close("ann", &open.id);
}

#[test]
fn the_real_core_serves_host_cloud_braille_media_and_browser_to_the_signed_in_program() {
    let m = machine("part2");
    let f = program(&m, "ann", "annpass12345");
    assert!(f.host.is_some() && f.cloud.is_some() && f.braille.is_some() && f.media.is_some() && f.browser.is_some(), "the real core serves every facet of part 2");
    // the machine's own facts, read by the core from its own /proc (the roots the program passes are not read)
    let host = f.host.as_ref().unwrap();
    assert!(host.uptime_secs() > 0, "the real core answers its uptime");
    assert!(host.memory().total > 0, "and its memory");
    let made_up = iyakki_core_api::sysinfo::SysRoots { proc: "/nonexistent".into(), sys: "/nonexistent".into(), passwd: "/nonexistent".into() };
    assert!(host.cpu_count(&made_up) > 0 && host.memory_of(&made_up).total > 0, "a root the program names is not the one read");
    // the administrator may use the System app: the list of programs comes, a signal at process 1 is refused by the core's own rule
    assert!(!host.processes(&made_up).is_empty());
    assert!(host.signal(1, false).is_err(), "the core never signals process 1");
    // the cloud mode is the core's decision: whatever it is, it carries its reason
    assert!(!f.cloud.as_ref().unwrap().detect().why.is_empty());
    // no display is connected here: the core says so in words, and opening finds none
    assert!(!f.braille.as_ref().unwrap().status().is_empty());
    assert!(f.braille.as_ref().unwrap().open().is_none());
    // the person's own switches and views, as the core's real facets answer them; an account the connection did not sign in is refused
    let media = f.media.as_ref().unwrap();
    assert_eq!(media.open_sessions("ann"), 0);
    assert!(media.set_enabled("nobody", true).is_err());
    let browser = f.browser.as_ref().unwrap();
    assert_eq!(browser.open_views("ann"), 0);
    assert!(browser.set_enabled("nobody", true).is_err());
    // a program of the next restart finds the same
    drop(f);
    assert!(program(&m, "ann", "annpass12345").host.is_some());
}

#[test]
fn the_real_core_serves_the_ui_socket_state_read_only_and_refuses_to_be_switched_from_the_program() {
    let m = machine("uisock");
    let f = program(&m, "ann", "annpass12345");
    let s = f.ui_socket.as_ref().expect("the real core serves the facet");
    assert!(!s.switchable_here(), "the program cannot cut itself off");
    // the page shows the core's own reading of its switch file, not a made-up value
    assert_eq!(s.enabled(), iyakki_agent::contract_local::uiserve::load(m.svc.dir()).enabled);
    let mut cfg = iyakki_agent::contract_local::uiserve::load(m.svc.dir());
    cfg.enabled = true;
    iyakki_agent::contract_local::uiserve::save(m.svc.dir(), &cfg).unwrap();
    assert!(s.enabled(), "the core's switch is on: the page says so");
    assert!(s.status().contains("on"), "{}", s.status());
    // a switch from the program is refused in words and the core's file does not change
    let e = s.set_enabled(false).unwrap_err();
    assert!(e.contains("switch it on the machine itself, or with a chat tool"), "{e}");
    assert!(iyakki_agent::contract_local::uiserve::load(m.svc.dir()).enabled, "unchanged");
    let e = s.set_enabled(true).unwrap_err();
    assert!(e.contains("machine itself"), "{e}");
}

#[test]
fn the_real_core_serves_its_start_up_registry_and_the_program_mirrors_it() {
    let m = machine("startup");
    let f = program(&m, "ann", "annpass12345");
    let s = f.startup.as_ref().expect("the real core serves the facet");
    // the real core answers one row per service of the catalogue, from the core process's own registry
    let rows = s.rows();
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), iyakki_shared::startup::CATALOGUE.iter().map(|d| d.id).collect::<Vec<_>>());
    // (the poller of the core may move a row between two looks, so the mirror is compared with the rows it was given)
    // and a program registry that mirrors it shows the same state
    let ui = iyakki_shared::startup::Registry::new(|| 0);
    ui.mirror(&rows, iyakki_shared::startup::UI_OWN);
    for r in rows.iter().filter(|r| !iyakki_shared::startup::UI_OWN.contains(&r.id.as_str())) {
        assert_eq!(ui.state(&r.id).map(|st| st.word()), Some(r.state.as_str()), "{}", r.id);
    }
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
fn the_tools_a_program_publishes_over_the_real_socket_reach_the_run_engines_list_and_a_call_goes_back_to_the_program() {
    use iyakki_core_api::apptools::ProgramTool;
    use iyakki_shared::agent::Risk;
    let m = machine("apptools");
    let f = program(&m, "ann", "annpass12345");
    let tools_facet = f.app_tools.as_ref().expect("the real core serves the facet");
    let spec = |name: &str, ask: bool| ProgramTool { app: "pdf".into(), name: name.into(), description: "a PDF tool".into(), schema: r#"{"type":"object"}"#.into(), ask };
    assert_eq!(tools_facet.publish("ann", &[spec("pdf_view_status", false), spec("pdf_view_open", true), spec("bad name!", false)]).unwrap(), 2, "the tool that does not fit is left out and counted");
    assert!(tools_facet.publish("nobody", &[spec("pdf_view_status", false)]).is_err(), "a list for an account the connection did not sign in is refused by the core");
    assert!(tools_facet.next_call("nobody").is_none());
    // the run engine of this program (the host `wire` installed) offers them, with the app in front of the name and the program's word about asking
    let audit: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    let chain = iyakki_chatrun::apps::app_tools::wrap_installed_for(Arc::new(Base), "ann", Arc::new(move |a, d| sink.lock().unwrap().push(format!("{a} {d}"))), None, &iyakki_sec::policy::Role::Admin.template());
    let defs = chain.defs();
    let names: Vec<&str> = defs.iter().map(|d| d.spec.name.as_str()).collect();
    assert_eq!(names, ["time_now", "pdf__pdf_view_status", "pdf__pdf_view_open"], "{names:?}");
    assert_eq!(defs[2].risk, Risk::Ask);
    // the assistant calls one: the program (over the socket) takes the call by polling and answers it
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
    assert_eq!((got.app.as_str(), got.tool.as_str()), ("pdf", "pdf_view_status"), "the app is called by its own name");
    tools_facet.answer("ann", &got.id, Ok("No PDF is open in the reader.".into())).unwrap();
    assert_eq!(call.join().unwrap().unwrap(), "No PDF is open in the reader.");
    assert!(tools_facet.answer("ann", &got.id, Ok("again".into())).is_err(), "a call is answered once");
    let log = audit.lock().unwrap().join("\n");
    assert!(log.contains("app.tool pdf:pdf__pdf_view_status done") && !log.contains("No PDF"), "{log}");
}
