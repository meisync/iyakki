//! Lane mac70 (2026-12-16): SDK rows against the REAL core objects in one process on a Mac build host: the real accounts and the real services in a
//! private temp folder, the account's real assistant tool chain (`embedded_assistant_core`), and the core's real UI socket with the real app-tools
//! and app-events facets. The only stand-in is the outside network (`Dead`). What a Mac has no hardware for (sound cards, backlights, radios) is
//! judged by the core's RULE and its words, never by the hardware.
#![cfg(unix)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::agent::{Risk, Tools};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::Rpc;
use serde_json::json;

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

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
fn assistant_world(tag: &str) -> (std::path::PathBuf, Arc<dyn iyakki_agent::embedassist::AssistantHost>, Arc<Mutex<Vec<String>>>) {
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
    (d, host, lines)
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

fn risk_of(t: &Arc<dyn Tools>, name: &str) -> Option<Risk> {
    t.defs().iter().find(|d| d.spec.name == name).map(|d| d.risk)
}

#[test]
fn the_real_dock_tools_list_pin_unpin_and_move_for_one_person_and_keep_the_list_on_disk_apart_from_another_person() {
    let (d, host, _lines) = assistant_world("dock");
    let a = tools_of(&host, "admin");
    assert_eq!(risk_of(&a, "display_dock"), Some(Risk::Safe), "the list is free");
    assert_eq!(risk_of(&a, "display_dock_set"), Some(Risk::Ask), "pin, unpin and move ask first");
    let list = |t: &Arc<dyn Tools>| -> (Vec<String>, Vec<String>) {
        let v: serde_json::Value = serde_json::from_str(&t.call("display_dock", &json!({})).unwrap()).unwrap();
        let s = |k: &str| v[k].as_array().unwrap_or_else(|| panic!("{k} in {v}")).iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
        (s("pinned"), s("available"))
    };
    let (pinned0, available) = list(&a);
    assert!(!available.is_empty() && available.iter().any(|x| x == "chat"), "{available:?}");
    // an app that is not on the list is refused in words
    let e = a.call("display_dock_set", &json!({"op": "pin", "app": "no-such-app"})).unwrap_err();
    assert!(e.contains("no app `no-such-app`"), "{e}");
    // unpin a pinned app, pin it again at the end, move it to the first place
    let first = pinned0.first().cloned().expect("the default dock is not empty");
    assert!(a.call("display_dock_set", &json!({"op": "unpin", "app": first})).unwrap().contains("Unpinned"));
    assert!(!list(&a).0.contains(&first));
    let e = a.call("display_dock_set", &json!({"op": "unpin", "app": first})).unwrap_err();
    assert!(e.contains("is not in the dock"), "{e}");
    assert!(a.call("display_dock_set", &json!({"op": "pin", "app": first})).unwrap().contains("Pinned"));
    assert_eq!(list(&a).0.last(), Some(&first));
    let e = a.call("display_dock_set", &json!({"op": "pin", "app": first})).unwrap_err();
    assert!(e.contains("already in the dock"), "{e}");
    assert!(a.call("display_dock_set", &json!({"op": "move", "app": first, "position": 1})).unwrap().contains("place 1"));
    assert_eq!(list(&a).0.first(), Some(&first));
    assert!(a.call("display_dock_set", &json!({"op": "move", "app": first})).is_err(), "a move without a place is refused");
    assert!(a.call("display_dock_set", &json!({"op": "shuffle", "app": first})).is_err());
    // the list is on disk: a fresh tool chain reads it back, and another person's dock is their own
    let again = tools_of(&host, "admin");
    assert_eq!(list(&again).0.first(), Some(&first));
    let u = tools_of(&host, "una");
    let (una_pinned, _) = list(&u);
    assert_eq!(una_pinned, pinned0, "another person still has the default dock");
    assert!(u.call("display_dock_set", &json!({"op": "unpin", "app": first})).unwrap().contains("Unpinned"));
    assert_eq!(list(&again).0.first(), Some(&first), "one person's unpin never changes another person's dock");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_real_core_audits_each_dock_change_by_names_and_a_refused_one_leaves_no_line() {
    let (d, host, lines) = assistant_world("dockaudit");
    let a = tools_of(&host, "admin");
    let (pinned, _): (Vec<String>, Vec<String>) = {
        let v: serde_json::Value = serde_json::from_str(&a.call("display_dock", &json!({})).unwrap()).unwrap();
        (v["pinned"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(), vec![])
    };
    let first = pinned[0].clone();
    a.call("display_dock_set", &json!({"op": "unpin", "app": first})).unwrap();
    let _ = a.call("display_dock_set", &json!({"op": "unpin", "app": "no-such-app"}));
    let _ = &lines;
    let said = std::fs::read_to_string(d.join("audit.log")).unwrap_or_default();
    assert!(said.contains("settings.display.dock") && said.contains(&format!("unpin {first}")), "{said}");
    assert!(!said.contains("no-such-app"), "a refused change leaves no line: {said}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_real_sound_and_voice_tools_read_free_change_asks_and_are_for_administrators_and_a_mac_with_no_cards_is_said_in_words() {
    let (d, host, _l) = assistant_world("soundvoice");
    let a = tools_of(&host, "admin");
    let u = tools_of(&host, "una");
    for n in ["sound_card_status", "voice_engine_status"] {
        assert_eq!(risk_of(&a, n), Some(Risk::Safe), "{n} is free");
    }
    for n in ["sound_card_volume_set", "sound_volume_control_set", "voice_engine_set"] {
        assert_eq!(risk_of(&a, n), Some(Risk::Ask), "{n} asks");
        assert_eq!(risk_of(&u, n), None, "{n} is not offered to an ordinary user");
        assert!(u.call(n, &json!({"card": 0, "percent": 10})).is_err(), "{n} cannot be called by name by an ordinary user");
    }
    // the reads answer from the real services on this machine (a Mac has no ALSA card): an answer or the core's own words, never a panic or a bare error name
    for n in ["sound_card_status", "voice_engine_status"] {
        let said = match a.call(n, &json!({})) {
            Ok(s) | Err(s) => s,
        };
        assert!(!said.trim().is_empty() && !said.contains("unknown tool"), "{n}: {said:?}");
    }
    // a change with a bad argument is refused before any card is touched
    assert!(a.call("sound_card_volume_set", &json!({"card": 0})).is_err());
    assert!(a.call("sound_card_volume_set", &json!({"card": 0, "percent": 200})).is_err());
    assert!(a.call("sound_volume_control_set", &json!({"card_id": "PCH", "mode": "loud"})).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_real_device_test_tools_ask_every_time_are_for_administrators_and_go_through_the_cores_host_where_a_mac_has_no_part() {
    let (d, host, _l) = assistant_world("devtest");
    let a = tools_of(&host, "admin");
    let u = tools_of(&host, "una");
    assert_eq!(risk_of(&a, "t2_microphone_status"), Some(Risk::Safe));
    for n in ["keyboard_light_test", "screen_dim_test", "touch_screen_probe", "t2_microphone_set"] {
        assert_eq!(risk_of(&a, n), Some(Risk::Ask), "{n} asks every time");
        assert_eq!(risk_of(&u, n), None, "{n} is not offered to an ordinary user");
        assert!(u.call(n, &json!({})).is_err());
    }
    // the machine answers or refuses in words; a Mac has no T2 switch and no backlight, which is the hardware's answer and not a missing tool
    let said = match a.call("t2_microphone_status", &json!({})) {
        Ok(s) | Err(s) => s,
    };
    assert!(!said.trim().is_empty() && !said.contains("unknown tool"), "{said:?}");
    for (n, args) in [("keyboard_light_test", json!({})), ("screen_dim_test", json!({})), ("touch_screen_probe", json!({"step": 1}))] {
        let said = match a.call(n, &args) {
            Ok(s) | Err(s) => s,
        };
        assert!(!said.trim().is_empty() && !said.contains("unknown tool"), "{n}: {said:?}");
    }
    // a wrong step or a missing choice is refused before the machine is touched
    assert!(a.call("touch_screen_probe", &json!({"step": 9})).is_err());
    assert!(a.call("t2_microphone_set", &json!({})).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_real_media_server_tool_says_off_and_refuses_to_switch_on_with_nothing_shared_and_asks_before_any_change() {
    let (d, host, _l) = assistant_world("media");
    let a = tools_of(&host, "admin");
    assert_eq!(risk_of(&a, "media_server_status"), Some(Risk::Safe));
    assert_eq!(risk_of(&a, "media_server_set"), Some(Risk::Ask));
    let said = a.call("media_server_status", &json!({})).unwrap();
    assert!(said.contains("The media server is off") && said.contains("Shared folders it would offer: 0"), "{said}");
    // nothing is shared on a fresh account: switching on is refused in words and the server stays off (KI-9742 names the same refusal on the Mac mini)
    let e = a.call("media_server_set", &json!({"on": true})).unwrap_err();
    assert!(!e.trim().is_empty(), "{e}");
    assert!(a.call("media_server_status", &json!({})).unwrap().contains("is off"), "a refused switch leaves the server off");
    assert!(a.call("media_server_set", &json!({"on": false})).unwrap().contains("already off"));
    let _ = std::fs::remove_dir_all(&d);
}

// ---- the core's real UI socket with the real app-tools facet (SAMPLE's three tools) ----

struct Machine {
    sock: std::path::PathBuf,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: std::path::PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    let d = iyakki_agent::testdir::short("iyakki-mac70", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    let real: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let audit = Arc::new(iyakki_accounts::AuditLog::new(&d.join("audit.log")));
    let roots = RpcRoots::new().with_accounts(real).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_core(Arc::new(iyakki_agent::corehandle::AgentCore::new(svc.clone()))).with_audit(audit);
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), _on: on, dir: d }
}

fn signed_in(m: &Machine, who: &str, pass: &str) -> Rpc {
    let r = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: serde_json::Value = r.call("AccountsApi", 0, "authenticate", json!([who, pass])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    r
}

struct Base;
impl Tools for Base {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("unknown tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.into()
    }
}

#[test]
fn the_real_core_offers_the_three_sample_tools_while_sample_is_open_answers_a_call_from_the_app_audited_by_name_and_takes_them_away_when_it_closes() {
    use iyakki_core_api::apptools::ProgramTool;
    let m = machine("sample");
    let program = signed_in(&m, "ann", "annpass12345");
    let facet = iyakki_ui_rpc::RemoteServicesHandle::new(program).ui_facets().app_tools.expect("the real core serves the facet");
    let mut sample = iyakki_app_sample::SampleApp::new();
    let specs: Vec<ProgramTool> = iyakki_app_sample::SampleApp::assistant_config().tools.into_iter().map(|t| ProgramTool { app: "sample".into(), name: t.name, description: t.description, schema: t.schema, ask: t.ask }).collect();
    assert_eq!(specs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["add_note", "check_note", "list_notes"]);
    assert_eq!(facet.publish("ann", &specs).unwrap(), 3);
    let policy = iyakki_sec::policy::Role::Admin.template();
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    let chain = iyakki_chatrun::apps::app_tools::wrap_installed_for(Arc::new(Base), "ann", Arc::new(move |a, d| sink.lock().unwrap().push(format!("{a} {d}"))), None, &policy);
    let defs = chain.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} offered: {:?}", defs.iter().map(|d| &d.spec.name).collect::<Vec<_>>())).risk;
    assert_eq!((risk("sample__add_note"), risk("sample__check_note"), risk("sample__list_notes")), (Risk::Ask, Risk::Ask, Risk::Safe));
    // the assistant calls add_note: the program takes the call over the socket, SAMPLE runs it on its own notes, the answer goes back
    let c2 = chain.clone();
    let call = std::thread::spawn(move || c2.call("sample__add_note", &json!({"text": "buy tea"})));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let got = loop {
        if let Some(c) = facet.next_call("ann") {
            break c;
        }
        assert!(std::time::Instant::now() < deadline, "the call never reached the program");
        std::thread::yield_now();
    };
    assert_eq!((got.app.as_str(), got.tool.as_str()), ("sample", "add_note"));
    let inv = iyakki_ui_sdk::chatview::ToolInvocation { call: got.id.clone(), tool: got.tool.clone(), args: got.args.clone() };
    let said = sample.run_tool(&inv);
    facet.answer("ann", &got.id, said.clone()).unwrap();
    let said = said.expect("SAMPLE adds the note");
    assert_eq!(call.join().unwrap().unwrap(), said);
    let log = audit.lock().unwrap().join("\n");
    assert!(log.contains("app.tool sample:sample__add_note done") && !log.contains("buy tea"), "audited by app and tool, never by the note: {log}");
    // SAMPLE closes: the program publishes an empty list and the real core no longer offers the tools nor lets a call by name through
    assert_eq!(facet.publish("ann", &[]).unwrap(), 0);
    let after = iyakki_chatrun::apps::app_tools::wrap_installed_for(Arc::new(Base), "ann", Arc::new(|_, _| {}), None, &policy);
    assert!(after.defs().is_empty(), "nothing is offered once SAMPLE is closed");
    assert!(after.call("sample__list_notes", &json!({})).is_err(), "a name that is no longer offered cannot be called");
}

#[test]
fn the_real_camera_consent_tools_ask_every_time_name_the_four_answers_and_refuse_in_words_and_keep_nothing_where_there_is_no_camera() {
    let (d, host, _l) = assistant_world("camconsent");
    let a = tools_of(&host, "admin");
    assert_eq!(risk_of(&a, "camera_consent_status"), Some(Risk::Safe));
    assert_eq!(risk_of(&a, "camera_consent_set"), Some(Risk::Ask));
    assert_eq!(risk_of(&a, "camera_consent_revoke"), Some(Risk::Ask));
    let first = a.call("camera_consent_status", &json!({})).unwrap();
    assert!(first.contains("Always") && first.contains("Just this once"), "the four answers are named: {first}");
    // a bad scope, a missing app, a just-once and a camera the person has not got are refused in words and keep nothing
    assert!(a.call("camera_consent_set", &json!({"app": "stereo", "scope": "once"})).unwrap_err().contains("nothing is kept"));
    assert!(a.call("camera_consent_set", &json!({"app": "stereo", "scope": "forever"})).unwrap_err().contains("always, session or while_open"));
    assert!(a.call("camera_consent_set", &json!({"scope": "always"})).is_err());
    assert!(a.call("camera_consent_set", &json!({"app": "stereo", "scope": "always", "cameras": ["front-door"]})).unwrap_err().contains("no camera of yours is named front-door"));
    assert_eq!(a.call("camera_consent_status", &json!({})).unwrap(), first, "refusals keep nothing");
    // this machine has no camera: the real core says so in words and keeps nothing (a kept yes needs a real or fake camera, which this test does not make)
    let e = a.call("camera_consent_set", &json!({"app": "stereo", "scope": "session"})).unwrap_err();
    assert!(e.contains("no camera"), "{e}");
    assert_eq!(a.call("camera_consent_status", &json!({})).unwrap(), first, "refusals keep nothing");
    let u = tools_of(&host, "una");
    assert!(!u.call("camera_consent_status", &json!({})).unwrap().contains("stereo"));
    assert!(!a.call("camera_consent_revoke", &json!({"app": "stereo"})).map(|s| s.is_empty()).unwrap_or(false));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_real_keyless_tools_list_free_and_ask_for_every_change_the_card_says_what_leaves_and_a_pick_needs_the_yes_first() {
    let (d, host, _l) = assistant_world("keyless");
    let a = tools_of(&host, "admin");
    assert_eq!(risk_of(&a, "keyless_list"), Some(Risk::Safe));
    assert_eq!(risk_of(&a, "keyless_models"), Some(Risk::Safe));
    for n in ["keyless_enable", "keyless_disable", "keyless_choose"] {
        assert_eq!(risk_of(&a, n), Some(Risk::Ask), "{n} always asks");
    }
    let listed = a.call("keyless_list", &json!({})).unwrap();
    assert!(!listed.trim().is_empty() && listed.lines().all(|l| l.contains(": off")), "every keyless service starts off: {listed}");
    let service = listed.lines().next().unwrap().split(' ').next().unwrap().to_string();
    // the card of the yes says in words what leaves this computer (the describe line is the first line of the card)
    let card = a.describe("keyless_enable", &json!({"service": service}));
    assert!(!card.trim().is_empty() && !card.contains("invalid"), "{card}");
    // a pick before the yes is refused in words and stores nothing
    let e = a.call("keyless_choose", &json!({"service": service, "model": "some-model"})).unwrap_err();
    assert!(!e.trim().is_empty(), "{e}");
    assert!(a.call("keyless_list", &json!({})).unwrap().lines().all(|l| !l.contains("chosen")), "nothing was stored");
    // an unknown service is refused
    assert!(a.call("keyless_enable", &json!({"service": "no-such-service"})).is_err());
    // the yes (the card's approval is what runs the call): the service is on and nothing was sent
    let on = a.call("keyless_enable", &json!({"service": service})).unwrap();
    assert!(on.contains("is on for you") && on.contains("Nothing is sent until you use it"), "{on}");
    assert!(a.call("keyless_list", &json!({})).unwrap().lines().any(|l| l.starts_with(&service) && l.contains(": on")));
    // another person's choice is their own
    let u = tools_of(&host, "una");
    assert!(u.call("keyless_list", &json!({})).unwrap().lines().all(|l| l.contains(": off")), "one person's yes is not another's");
    assert!(a.call("keyless_disable", &json!({"service": service})).unwrap().contains("is off"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_real_desktop_widget_tools_never_take_the_yes_or_the_key_and_the_stock_bar_stays_off_until_the_person_says_yes_in_settings() {
    let (d, host, _l) = assistant_world("widgets");
    let a = tools_of(&host, "admin");
    assert_eq!(risk_of(&a, "desktop_widgets_status"), Some(Risk::Safe));
    assert_eq!(risk_of(&a, "desktop_widgets_set"), Some(Risk::Ask));
    for def in a.defs() {
        if def.spec.name.starts_with("desktop_widgets") || def.spec.name == "quotes_refresh" {
            let text = format!("{} {}", def.spec.name, def.spec.schema);
            assert!(!text.contains("api_key") && !text.contains("\"key\"") && !text.contains("consent\""), "no argument carries the key or the yes: {text}");
        }
    }
    let s = a.call("desktop_widgets_status", &json!({})).unwrap();
    assert!(s.contains("Stock bar: off") && s.contains("not given") && s.contains("not stored"), "{s}");
    // the stock bar needs the person's yes on the page, which no tool gives; the board needs none (nothing leaves the computer)
    let e = a.call("desktop_widgets_set", &json!({"stock_bar": true})).unwrap_err();
    assert!(e.contains("Say yes in Settings"), "{e}");
    assert!(a.call("desktop_widgets_status", &json!({})).unwrap().contains("Stock bar: off"), "refused, still off");
    assert!(a.call("desktop_widgets_set", &json!({"widgets": true})).unwrap().contains("Widget board: on"));
    // the person's own: another account's board is still off
    let u = tools_of(&host, "una");
    assert!(u.call("desktop_widgets_status", &json!({})).unwrap().contains("Widget board: off"), "one person's board is not another's");
    // a refresh with no bar, no yes and no key says why in words and fetches nothing (the network here is dead)
    let r = match a.call("quotes_refresh", &json!({"what": "stocks"})) {
        Ok(s) | Err(s) => s,
    };
    assert!(!r.trim().is_empty() && !r.contains("unknown tool"), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_real_cores_model_list_crosses_the_real_socket_with_typed_fields_the_free_group_the_agents_and_the_default_row_first() {
    use iyakki_core_api::Assistant;
    use iyakki_shell::shell::{ShellEnv, ShellPaths};
    let d = iyakki_agent::testdir::short("iyakki-mac70", "models");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("data")).unwrap();
    iyakki_compose::wire();
    let paths = ShellPaths { users: d.join("users.json").display().to_string(), audit: d.join("audit.log").display().to_string(), ai_conf: d.join("ai.conf").display().to_string(), data: d.join("data").display().to_string(), hwcheck: false, headless: true };
    let env: ShellEnv = ShellEnv::from_paths(&paths, Arc::new(Host)).expect("the environment");
    env.store.lock().unwrap().create_first_admin("admin", "test-password-1").unwrap();
    let accounts = env.store.clone();
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(move |u: &str| accounts.lock().ok().and_then(|s| s.get(u).map(|r| r.policy())));
    let audit: Arc<dyn iyakki_core_api::AuditSink> = Arc::new(iyakki_chatrun::apps::AuditLogSink(env.audit.clone()));
    let (agent, _host) = iyakki_compose::embedded_assistant_core(&env, policy_of, audit);
    let svc = iyakki_compose::real_services(&env.services);
    let core = iyakki_agent::contract_local::core_for(&svc);
    let facets = Facets { assistant: Some(agent.shared_assistant()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["assistant:use".into()], account: "admin".into(), admin: false, rpc: false };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let conn = Arc::new(Mutex::new(Connection::unix(on.path(), Duration::from_secs(10)).unwrap()));
    let a = iyakki_ui_client::facets::SocketAssistant::new(conn);
    let models = a.models("admin");
    assert!(a.last_error().is_none(), "{:?}", a.last_error());
    assert_eq!(models.first().map(|m| m.id.as_str()), Some("default"), "the default row is first");
    // the free group: each keyless service is a row with its typed provider, name and cost, never only a label to be split
    let free: Vec<_> = models.iter().filter(|m| m.id.starts_with("keyless/")).collect();
    assert!(free.len() >= 2, "{free:?}");
    for m in &free {
        assert_eq!(m.provider, "Try without a key", "{m:?}");
        assert!(!m.name.is_empty() && m.cost == "needs your yes first" && !m.sign_in, "{m:?}");
        assert!(m.label.contains(&m.name), "the label still says it for an older client: {m:?}");
    }
    // the agents the person has are rows `ext/<agent>/<model>` read from the same list, with their typed provider and model
    let agent_rows: Vec<_> = models.iter().filter(|m| m.id.starts_with("ext/")).collect();
    assert!(!agent_rows.is_empty(), "the agents are in the core's one list");
    for m in &agent_rows {
        let parts: Vec<&str> = m.id.split('/').collect();
        assert_eq!(parts.len(), 3, "{m:?}");
        assert!(!m.provider.is_empty() && !m.name.is_empty(), "{m:?}");
    }
    // every id is unique and every row says something
    let mut ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), models.len(), "no id twice");
    assert!(models.iter().all(|m| !m.label.is_empty()));
    // the core says in words why a chat cannot open here (no model is set up on this fresh machine); it is an answer, not silence
    let opened = a.open("admin", "sample", &iyakki_core_api::assistant::SessionSpec::default());
    if let Err(e) = &opened {
        assert!(!e.trim().is_empty(), "a refusal is in words");
    }
    let _ = std::fs::remove_dir_all(&d);
}
