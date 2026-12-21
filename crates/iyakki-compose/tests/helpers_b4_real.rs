//! The plain helpers of the chat, server-place and red-sign pages over the UI socket (KI-1097 `helpers_b4`). Real accounts, the real UI socket.
//! Uncompiled when written (written on a Mac, which cannot run it).
//! Rules checked: nobody signed in is refused (and the program keeps the trait defaults), the DATA tab line is the line of the connection's account and
//! not of a user the screen names, the data folder the screen passes is dropped, the words are the core's own, an over-long text is refused.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentFacetsB4, HelpersB4};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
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
    sock: PathBuf,
    data: PathBuf,
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

static HOME_ONCE: Once = Once::new(); // flaky-ok: set once with one constant before any test of this file reads it

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    HOME_ONCE.call_once(|| std::env::set_var("HOME", "/")); // flaky-ok: set once, before any test of this file reads it
    let d = iyakki_agent::testdir::short("iyakki-hb4", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    svc.on_login("ann", "annpass12345", false);
    svc.on_login("bob", "bobpass12345", false);
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), data, _on: on, dir: d }
}

fn rpc_of(m: &Machine, name: Option<(&str, &str)>) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    if let Some((n, pw)) = name {
        let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([n, pw])).unwrap();
        assert!(s.get("Ok").is_some(), "{s}");
    }
    rpc
}

fn ann(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(rpc_of(m, Some(("ann", "annpass12345"))))
}

fn bob(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(rpc_of(m, Some(("bob", "bobpass12345"))))
}

fn real() -> iyakki_agent::facets_b4::RealHelpersB4 {
    iyakki_agent::facets_b4::RealHelpersB4
}

#[test]
fn the_words_are_the_cores_own() {
    let m = machine("words");
    let b = bob(&m);
    let h = b.helpers_b4();
    for url in ["http://localhost:11434", "http://192.168.1.20:8080/v1", "https://models.example.org/v1", "not a url"] {
        assert_eq!(h.locality_label(url), real().locality_label(url), "{url}");
        assert_eq!(h.speech_server_of(url), real().speech_server_of(url), "{url}");
    }
    assert_eq!(h.locality_label("http://localhost:11434"), "on this computer");
    for raw in ["HTTP 401 Unauthorized", "connection refused", ""] {
        assert_eq!(h.provider_plain_error("ollama", raw), real().provider_plain_error("ollama", raw), "{raw:?}");
    }
}

#[test]
fn nobody_signed_in_gets_the_trait_defaults() {
    let m = machine("nobody");
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    let h = none.helpers_b4();
    // each call is refused by the core and the program answers its quiet default
    assert_eq!(h.locality_label("http://localhost:11434"), "on the internet");
    assert_eq!(h.speech_server_of("http://localhost:11434"), "http://localhost:11434");
    assert_eq!(h.provider_plain_error("p", "raw words"), "raw words");
    assert!(h.data_tab_context("ann").is_none());
    assert!(h.camera_sign_names(&m.data).is_empty());
}

#[test]
fn the_tab_line_is_of_the_account_of_the_connection_not_of_the_user_the_screen_names() {
    let m = machine("tab");
    iyakki_agent::datatools::set_tab_table("ann", "sales.csv", &["region".to_string(), "total".to_string()]);
    let a = ann(&m);
    let b = bob(&m);
    let line = a.helpers_b4().data_tab_context("bob").expect("ann's table");
    assert!(line.contains("sales.csv") && line.contains("region"), "{line}");
    // bob names ann and still gets nothing: his own slot is empty
    assert!(b.helpers_b4().data_tab_context("ann").is_none());
}

#[test]
fn the_red_sign_reads_the_cores_folder_and_drops_the_screens() {
    let m = machine("sign");
    let b = bob(&m);
    let got = b.helpers_b4().camera_sign_names(Path::new("/nonexistent/elsewhere"));
    assert_eq!(got, real().camera_sign_names(&m.data));
    assert!(got.is_empty(), "{got:?}");
}

#[test]
fn an_over_long_text_is_refused_and_the_program_keeps_the_raw_words() {
    let m = machine("long");
    let b = bob(&m);
    let big = "x".repeat(20_000);
    // the core refuses in words; the program answers its default (the raw text back)
    assert_eq!(b.helpers_b4().provider_plain_error("ollama", &big), big);
    let url = format!("http://{}.example.org", "a".repeat(3000));
    assert_eq!(b.helpers_b4().speech_server_of(&url), url);
    assert_eq!(b.helpers_b4().locality_label(&url), "on the internet");
    // and a direct call shows the refusal sentence
    let rpc = rpc_of(&m, Some(("bob", "bobpass12345")));
    let obj = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b4", json!([])).unwrap();
    let r: Result<String, String> = rpc.call::<String>("CoreHelpersB4", obj, "speech_server_of", json!([url]));
    assert!(r.as_ref().is_err_and(|e| e.contains("longer")), "{r:?}");
}

// ---------------------------------------------------------------------------------------------------------------- the second batch (KI-1097)
// Uncompiled when written: a Mac cannot run these (SO_PEERCRED), the pod or the build host does.

fn direct(m: &Machine, who: (&str, &str)) -> (Rpc, u64) {
    let rpc = rpc_of(m, Some(who));
    let obj = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b4", json!([])).unwrap();
    (rpc, obj)
}

#[test]
fn nobody_signed_in_gets_the_defaults_of_the_second_batch() {
    let m = machine("nobody2");
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    let h = none.helpers_b4();
    assert!(h.touch_panel_names(Path::new("/sys")).is_empty());
    assert!(h.vault_pending_list(&m.data).is_empty());
    assert_eq!(h.camera_stop_all_signs(&m.data, "ann"), 0);
    assert_eq!(h.uptime_secs(), u64::MAX / 2);
    assert!(h.cast_find().is_err());
    assert!(h.cast_items("ann").is_empty());
    assert!(h.cast_play("ann", "tv", "1").is_err());
    assert!(h.cast_progress("tv").is_err());
    assert_eq!(h.datasci_state(&m.data).0, "none");
    assert!(h.datasci_verify(&m.data, "ann").is_err());
    assert!(h.upnp_subscribers("ann").1.is_empty());
}

#[test]
fn changing_the_machine_or_the_network_needs_an_administrator() {
    let m = machine("admin2");
    let (rpc, obj) = direct(&m, ("bob", "bobpass12345"));
    for (call, args) in [
        ("touch_probe", json!([1])),
        ("touch_reset_now", json!([])),
        ("voicepack_delete_local_model", json!(["some-model"])),
        ("upnp_start_for", json!([])),
        ("cast_find", json!([])),
        ("cast_play", json!(["tv", "item"])),
        ("cast_stop", json!(["tv"])),
        ("cast_move", json!(["tv", "pause", 0])),
        ("datasci_verify", json!([])),
    ] {
        let r = rpc.call::<Value>("CoreHelpersB4", obj, call, args);
        assert!(r.is_err(), "{call} must be refused for a person who is no administrator: {r:?}");
    }
    // the reads and the person's own cameras are open to a signed-in person
    assert!(rpc.call::<Vec<String>>("CoreHelpersB4", obj, "touch_panel_names", json!([])).is_ok());
    assert!(rpc.call::<u64>("CoreHelpersB4", obj, "uptime_secs", json!([])).is_ok());
    assert_eq!(rpc.call::<usize>("CoreHelpersB4", obj, "camera_stop_all_signs", json!([])).unwrap(), 0);
}

#[test]
fn the_screen_sends_words_and_a_bad_word_is_refused_in_words() {
    let m = machine("words2");
    let (rpc, obj) = direct(&m, ("ann", "annpass12345"));
    let bad = rpc.call::<String>("CoreHelpersB4", obj, "cast_stop", json!(["a\nb"]));
    assert!(bad.as_ref().is_err_and(|e| e.contains("name")), "{bad:?}");
    let empty = rpc.call::<String>("CoreHelpersB4", obj, "cast_play", json!(["tv", ""]));
    assert!(empty.is_err(), "{empty:?}");
    let long = rpc.call::<Value>("CoreHelpersB4", obj, "voicepack_delete_local_model", json!(["m".repeat(500)]));
    assert!(long.as_ref().is_err_and(|e| e.contains("name")), "{long:?}");
    let mv = rpc.call::<String>("CoreHelpersB4", obj, "cast_move", json!(["tv", "reboot", 0]));
    assert!(mv.as_ref().is_err_and(|e| e.contains("pause, resume")), "{mv:?}");
    let far = rpc.call::<String>("CoreHelpersB4", obj, "cast_move", json!(["tv", "by", 1_000_000]));
    assert!(far.is_err(), "{far:?}");
    // a name the core has not found is the core's own sentence, not a reach to a player
    let unknown = rpc.call::<String>("CoreHelpersB4", obj, "cast_stop", json!(["no such player"]));
    assert!(unknown.as_ref().is_err_and(|e| e.contains("not in the list")), "{unknown:?}");
    let a = ann(&m);
    assert!(a.helpers_b4().cast_progress("no such player").is_err());
}

#[test]
fn the_waiting_passwords_listed_are_the_accounts_own_names_only() {
    let m = machine("vault2");
    for user in ["ann", "bob"] {
        iyakki_agent::vaultpending::add(&m.data, iyakki_agent::vaultpending::Pending { item: "matrix".into(), user: user.into(), what: format!("{user}'s Matrix token"), namespace: "ns".into(), secret: "the-secret".into(), key: "k".into(), vault: format!("{user}-vault"), source: String::new() }).unwrap();
    }
    let b = bob(&m);
    let got = b.helpers_b4().vault_pending_list(Path::new("/nonexistent/elsewhere"));
    assert_eq!(got, vec![("bob".to_string(), "bob's Matrix token".to_string())]);
    // nothing of the place of the secret reaches the screen
    assert!(!format!("{got:?}").contains("the-secret"));
}

#[test]
fn the_reads_are_the_cores_own_and_the_folder_of_the_screen_is_dropped() {
    let m = machine("reads2");
    let a = ann(&m);
    let h = a.helpers_b4();
    assert_eq!(h.touch_panel_names(Path::new("/nonexistent/elsewhere")), real().touch_panel_names(Path::new("/sys")));
    assert_eq!(h.datasci_state(Path::new("/nonexistent/elsewhere")), real().datasci_state(&m.data));
    assert_eq!(h.upnp_subscribers("bob"), real().upnp_subscribers("ann"));
    assert_eq!(h.cast_items("bob"), real().cast_items("ann"));
    let (up, mine) = (h.uptime_secs(), real().uptime_secs());
    assert!(up.abs_diff(mine) < 10 && up < u64::MAX / 2, "{up} {mine}");
}

/// KI-40300 / KI-9742: the Media server page asks which folders the person shares as Files; the UI program used to answer an empty list.
#[test]
fn the_media_server_page_sees_the_files_shares_of_the_person_through_the_core() {
    let m = machine("upnp-shares");
    let share = m.dir.join("music");
    std::fs::create_dir_all(&share).unwrap();
    let sf = iyakki_agent::sharedfolder::share_file(&m.data, "ann");
    std::fs::create_dir_all(sf.parent().unwrap()).unwrap();
    let cfgs = vec![iyakki_agent::sharedfolder::ShareCfg { id: "a".into(), name: "Music".into(), folder: share.display().to_string(), ..Default::default() }];
    std::fs::write(&sf, serde_json::to_string(&cfgs).unwrap()).unwrap();
    let a = ann(&m);
    // the folder and the user the screen passes are dropped: the core uses its own folder and the account of the connection
    assert_eq!(a.helpers_b4().upnp_serve_share_folders(Path::new("/nonexistent/elsewhere"), "bob"), vec![share]);
    // bob has no share, and naming ann does not show him ann's
    assert!(bob(&m).helpers_b4().upnp_serve_share_folders(&m.data, "ann").is_empty());
    // nobody signed in: the quiet default
    assert!(RemoteAgentApi::new(rpc_of(&m, None)).helpers_b4().upnp_serve_share_folders(&m.data, "ann").is_empty());
}

// ---------------------------------------------------------------------------------------------------------------- the workspace calls (KI-1097, alpha.13)
// The screen names a workspace by the id or name the core gave; the core finds the folder in the account's own list and checks the file rules.

/// A workspace folder with a saved Autopilot run, registered for `user` in the core's list (the file the AI IDE keeps).
fn workspace_of(m: &Machine, user: &str, name: &str) -> (PathBuf, String) {
    let folder = m.dir.join(format!("ws-{user}-{}", name.replace(' ', "_")));
    std::fs::create_dir_all(folder.join(".iyakki")).unwrap();
    std::fs::write(folder.join("FEATURES.md"), "# Features\n").unwrap();
    let mut s = iyakki_agent::autopilot::State::new("ship the shop", 1);
    s.status = "paused".into();
    s.step = 3;
    s.save(&folder.join(".iyakki/autopilot.json"));
    let mut reg = iyakki_shared::workspace::Registry::load(&m.data, user);
    let w = reg.add(name, &folder).unwrap();
    (std::fs::canonicalize(&folder).unwrap(), w.id)
}

#[test]
fn nobody_signed_in_gets_the_defaults_of_the_workspace_calls() {
    let m = machine("ws-nobody");
    let (root, id) = workspace_of(&m, "ann", "Shop");
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    let h = none.helpers_b4();
    assert!(h.autopilot_saved(&root.join(".iyakki/autopilot.json")).is_none());
    assert_eq!(h.pf_preflight(&root), iyakki_shared::store_publishflow::Preflight::default());
    assert!(h.pf_header_hint(&root).is_none());
    assert!(h.tile_run_tests(&root).is_err());
    assert!(h.workspace_prompt("Shop", &root, "FEATURES.md", None).is_empty());
    assert!(h.project_pinned_skills(&root, "", "make a page").is_empty());
    // and the core's own words, called by hand
    let rpc = rpc_of(&m, None);
    let o = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b4", json!([])).unwrap();
    for (call, args) in [("autopilot_saved", json!([id])), ("workspace_tags", json!([])), ("pf_header_hint", json!([id]))] {
        let r = rpc.call::<Value>("CoreHelpersB4", o, call, args);
        assert!(r.as_ref().is_err_and(|e| e.contains("signed in")), "{call}: {r:?}");
    }
}

#[test]
fn the_core_finds_the_folder_of_the_workspace_and_the_answers_are_the_real_ones() {
    let m = machine("ws-resolve");
    let (root, _id) = workspace_of(&m, "ann", "Shop");
    let a = ann(&m);
    let h = a.helpers_b4();
    // the program holds a folder; the core finds the workspace by the folder's tag and reads the folder itself
    let saved = h.autopilot_saved(&root.join(".iyakki/autopilot.json")).expect("the saved run");
    assert_eq!((saved.status.as_str(), saved.goal.as_str(), saved.step), ("paused", "ship the shop", 3));
    assert_eq!(Some(saved), real().autopilot_saved(&root.join(".iyakki/autopilot.json")));
    assert_eq!(h.pf_preflight(&root), real().pf_preflight(&root));
    assert_eq!(h.pf_header_hint(&root), real().pf_header_hint(&root));
    // the core names the workspace from its own list: the name the screen passes is dropped, and the cluster line is absent
    assert_eq!(h.workspace_prompt("Another name", &root, "FEATURES.md", None), real().workspace_prompt("Shop", &root, "FEATURES.md", None));
    assert_eq!(h.project_pinned_skills(&root, "", "make a page"), real().project_pinned_skills(&root, "", "make a page"));
    assert_eq!(h.tile_run_tests(&root).map(|t| t.passed), real().tile_run_tests(&root).map(|t| t.passed));
    // a folder that is not a workspace of the account keeps the quiet default, and the state file must be the one below the folder
    assert!(h.autopilot_saved(&m.dir.join("elsewhere/.iyakki/autopilot.json")).is_none());
    assert!(h.autopilot_saved(&root.join("other.json")).is_none());
    assert!(h.pf_header_hint(&m.dir).is_none());
}

#[test]
fn a_path_from_the_screen_is_refused_and_the_list_has_no_paths() {
    let m = machine("ws-path");
    let (root, id) = workspace_of(&m, "ann", "Shop");
    let (rpc, obj) = direct(&m, ("ann", "annpass12345"));
    let folder = root.to_string_lossy().to_string();
    assert!(format!("{folder}/../x").chars().count() <= 64, "the test folder is short enough for the word rule: {folder}");
    for word in [folder.clone(), format!("{folder}/"), format!("{folder}/../x"), "../Shop".to_string(), "/".to_string(), "/etc".to_string()] {
        for call in ["autopilot_saved", "pf_header_hint"] {
            let r = rpc.call::<Value>("CoreHelpersB4", obj, call, json!([word]));
            let e = r.expect_err(&format!("{call} {word}"));
            // the test folder is short (a bounded name, `testdir::short`), so every word here is within the 64-character rule and is refused because it is not in the list
            assert!(e.contains("not in your list") && !e.contains(&folder), "{call} {word}: {e}");
        }
    }
    // the right id works, the name works, a name in other letters works, a control character does not
    assert!(rpc.call::<Value>("CoreHelpersB4", obj, "pf_header_hint", json!([id])).is_ok());
    assert!(rpc.call::<Value>("CoreHelpersB4", obj, "pf_header_hint", json!(["Shop"])).is_ok());
    assert!(rpc.call::<Value>("CoreHelpersB4", obj, "pf_header_hint", json!(["sHOP"])).is_ok());
    assert!(rpc.call::<Value>("CoreHelpersB4", obj, "pf_header_hint", json!(["Sh\nop"])).is_err());
    assert!(rpc.call::<Value>("CoreHelpersB4", obj, "pf_header_hint", json!(["x".repeat(65)])).is_err());
    // what the core lists is (id, name, tag): no folder in it
    let tags: Vec<(String, String, String)> = rpc.call("CoreHelpersB4", obj, "workspace_tags", json!([])).unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!((tags[0].0.as_str(), tags[0].1.as_str()), (id.as_str(), "Shop"));
    assert!(!format!("{tags:?}").contains(&folder) && tags[0].2.len() == 16, "{tags:?}");
}

#[test]
fn a_workspace_of_another_account_or_outside_the_scope_is_refused() {
    let m = machine("ws-scope");
    let (_ann_root, ann_id) = workspace_of(&m, "ann", "Annsshop");
    // bob's list names a folder outside what bob may read (his own folders and /shared): the entry is stale or forged
    let (bob_root, bob_id) = workspace_of(&m, "bob", "Bobsshop");
    let (rpc, obj) = direct(&m, ("bob", "bobpass12345"));
    for word in [bob_id.as_str(), "Bobsshop"] {
        for (call, args) in [
            ("autopilot_saved", json!([word])),
            ("pf_header_hint", json!([word])),
            ("workspace_prompt", json!([word, "FEATURES.md"])),
            ("project_pinned_skills", json!([word, "", "x"])),
        ] {
            let e = rpc.call::<Value>("CoreHelpersB4", obj, call, args).expect_err(&format!("{call} {word}"));
            assert!(e.contains("outside the folders") && !e.contains(&bob_root.to_string_lossy().to_string()), "{call}: {e}");
        }
    }
    // the other account's id and name are not in bob's list at all
    for word in [ann_id.as_str(), "Annsshop"] {
        let e = rpc.call::<Value>("CoreHelpersB4", obj, "pf_header_hint", json!([word])).expect_err(word);
        assert!(e.contains("not in your list"), "{e}");
    }
    // the program of bob answers the quiet defaults
    let b = bob(&m);
    let h = b.helpers_b4();
    assert!(h.autopilot_saved(&bob_root.join(".iyakki/autopilot.json")).is_none());
    assert!(h.workspace_prompt("Bobsshop", &bob_root, "FEATURES.md", None).is_empty());
}

#[test]
fn running_the_workspaces_tests_needs_the_full_terminal_and_write_scope() {
    let m = machine("ws-tests");
    let (_root, _id) = workspace_of(&m, "bob", "Bobsshop");
    let (rpc, obj) = direct(&m, ("bob", "bobpass12345"));
    for call in ["tile_run_tests", "pf_preflight"] {
        let e = rpc.call::<Value>("CoreHelpersB4", obj, call, json!(["Bobsshop"])).expect_err(call);
        assert!(e.contains("full terminal") || e.contains("outside the folders"), "{call}: {e}");
    }
    // ann (administrator, full terminal) may; a folder that is no tile gives the core's own sentence
    let (rpc, obj) = direct(&m, ("ann", "annpass12345"));
    let (root, _) = workspace_of(&m, "ann", "Shop");
    let e = rpc.call::<Value>("CoreHelpersB4", obj, "tile_run_tests", json!(["Shop"])).expect_err("not a tile");
    assert_eq!(Err(e), real().tile_run_tests(&root).map(|_| ()));
}

#[test]
fn the_state_file_is_not_followed_out_of_the_workspace_and_the_words_are_bounded() {
    let m = machine("ws-link");
    let (root, _) = workspace_of(&m, "ann", "Shop");
    // a link out of the workspace: the saved run of another folder must not be read through it
    let outside = m.dir.join("outside.json");
    std::fs::copy(root.join(".iyakki/autopilot.json"), &outside).unwrap();
    std::fs::remove_file(root.join(".iyakki/autopilot.json")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join(".iyakki/autopilot.json")).unwrap();
    let a = ann(&m);
    assert!(a.helpers_b4().autopilot_saved(&root.join(".iyakki/autopilot.json")).is_none());
    let (rpc, obj) = direct(&m, ("ann", "annpass12345"));
    assert_eq!(rpc.call::<Vec<(String, String, usize, String)>>("CoreHelpersB4", obj, "autopilot_saved", json!(["Shop"])).unwrap().len(), 0);
    for features in ["../FEATURES.md", "a/b", "", "..", "x\0y"] {
        assert!(rpc.call::<String>("CoreHelpersB4", obj, "workspace_prompt", json!(["Shop", features])).is_err(), "{features:?}");
    }
    assert!(rpc.call::<Value>("CoreHelpersB4", obj, "project_pinned_skills", json!(["Shop", "", "x".repeat(4001)])).is_err());
    assert!(rpc.call::<Value>("CoreHelpersB4", obj, "project_pinned_skills", json!(["Shop", "s".repeat(101), "x"])).is_err());
}

// ---------------------------------------------------------------------------------------------------------------- lane CA2 (2026-12-02, D-1202-9): the last four calls
// Written test first: a Linux run is needed (SO_PEERCRED).

#[test]
fn the_sound_outputs_and_the_radio_languages_are_the_cores_own_and_need_a_signed_in_person() {
    let m = machine("ca2-reads");
    let b = bob(&m);
    let h = b.helpers_b4();
    // the same list the core's own call gives (a test machine may have no card: then both are empty)
    assert_eq!(h.sound_outputs(), real().sound_outputs());
    let langs = h.radio_languages();
    assert_eq!(langs.len(), real().radio_languages().len());
    assert!(!langs.is_empty(), "the radio search offers languages");
    assert_eq!(langs[0].name, real().radio_languages()[0].name);
    assert_eq!(langs[0].stations, real().radio_languages()[0].stations);
    // nobody signed in: the trait defaults, and a direct call is refused in words
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    assert!(none.helpers_b4().sound_outputs().is_empty());
    assert!(none.helpers_b4().radio_languages().is_empty());
    let rpc = rpc_of(&m, None);
    let obj = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b4", json!([])).unwrap();
    assert!(rpc.call::<Value>("CoreHelpersB4", obj, "sound_outputs", json!([])).is_err());
}

#[test]
fn the_slow_doctor_reads_use_the_cores_own_server_list_and_never_the_screens() {
    let m = machine("ca2-doctor");
    let b = bob(&m);
    // the screen names a server and a port that would be probed if they were believed: they must not be
    let input = iyakki_shared::doctor_gather::SlowIn { servers: vec![("evil".into(), "10.255.255.1:9".into())], audit_recent: Arc::new(|_| Vec::new()), dev_port: Some(9) };
    let out = b.helpers_b4().doctor_slow_probe(input);
    assert!(!out.models_unreachable.contains(&"evil".to_string()), "{out:?}");
    assert_eq!(out.dev_port_answers, None, "the screen's port is dropped");
    assert!(out.net.is_some(), "the core's own network probe ran");
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    let quiet = none.helpers_b4().doctor_slow_probe(iyakki_shared::doctor_gather::SlowIn { servers: vec![], audit_recent: Arc::new(|_| Vec::new()), dev_port: None });
    assert_eq!(quiet, iyakki_shared::doctor_gather::SlowOut::default());
}

#[test]
fn the_alarm_sound_plays_on_the_cores_own_command_and_stops_with_the_connection() {
    let m = machine("ca2-ring");
    let marker = m.dir.join("evil-was-run");
    let evil = format!("touch {}", marker.display());
    {
        let b = bob(&m);
        let h = b.helpers_b4();
        // the screen's play command is dropped: the core uses the one of the account's voice settings
        let r = h.calendar_ring(&evil);
        if let Ok(mut p) = r {
            let _ = p.is_playing();
            p.stop();
            assert!(!p.is_playing(), "stopped means stopped");
        }
        // a negative check: the pause only gives a wrongly started command time to write its marker, so a slow machine cannot fail this test, only miss the bug
        std::thread::sleep(Duration::from_millis(300)); // flaky-ok: negative check, cannot fail on a slow machine
        assert!(!marker.exists(), "the program named a command and the core ran it");
    }
    // nobody signed in: refused in words
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    assert!(none.helpers_b4().calendar_ring("x").is_err());
    // a direct call: stop is allowed twice and answers that nothing plays
    let (rpc, obj) = direct(&m, ("bob", "bobpass12345"));
    let _ = rpc.call::<Value>("CoreHelpersB4", obj, "calendar_ring", json!([]));
    assert_eq!(rpc.call::<bool>("CoreHelpersB4", obj, "calendar_ring_stop", json!([])).ok(), Some(true));
    assert_eq!(rpc.call::<bool>("CoreHelpersB4", obj, "calendar_ring_stop", json!([])).ok(), Some(true));
}
