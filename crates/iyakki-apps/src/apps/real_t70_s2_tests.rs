//! Test 70 slice 2 (2026-12-16): SDK rows run over the REAL core of the shell (the real host-files rules over a real host folder, the real developer-mode engine on its own
//! state files) and not over an in-memory port. The stand-ins are only the outside network (`Offline`). Not covered: a model choosing the tools, a card on a screen,
//! real hardware, a real second computer pairing.
//! To remove: delete this file and its `mod` line.

use std::sync::Arc;

use super::AppCx;

fn real_cx(tag: &str) -> AppCx {
    let mut cx = super::tests::cx_with_admin_store(tag);
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)).with_policies(Arc::new(iyakki_chatrun::apps::StorePolicies(cx.store.clone()))));
    cx
}

/// A real host home with a few folders and files; the host-files rules point at it until the guard is dropped by the caller (who resets them).
fn host_home(tag: &str) -> (iyakki_testkit::TestRoot, std::path::PathBuf) {
    let root = iyakki_testkit::TestRoot::new(tag);
    let host = root.dir("host");
    for p in ["Documents", "Music/Album", ".ssh"] {
        std::fs::create_dir_all(host.join(p)).unwrap();
    }
    std::fs::write(host.join("Documents/a.csv"), "id\n1\n").unwrap();
    std::fs::write(host.join("notes.txt"), "hello").unwrap();
    std::fs::write(host.join(".ssh/id_rsa"), "secret").unwrap();
    let host = std::fs::canonicalize(host).unwrap();
    (root, host)
}

// ---- F-SDK-5903: the host place of the one Files app over the REAL core and a REAL host folder

#[test]
fn the_host_place_of_the_files_app_lists_a_real_host_folder_through_the_real_core_after_the_yes_and_never_a_hidden_one() {
    use iyakki_shared::hostfiles as hf;
    use iyakki_ui_sdk::files::FilesPort;
    use iyakki_ui_sdk::hostfiles::HostFilesPort;
    let _g = hf::test_guard();
    let cx = real_cx("t70s2-hostplace");
    let user = cx.session.user.clone();
    let (_root, host) = host_home("t70s2-hostplace-home");
    hf::set_enabled(true);
    hf::set_host_home(Some(host.clone()));
    let port = || Box::new(super::hostfiles_sdk::CoreHostFilesPort::over(cx.core.clone(), &user)) as Box<dyn HostFilesPort>;
    assert!(super::files_hostplace_port::host_place(port()).is_none(), "no place before the person accepted what host files allows");
    cx.core.host_files().consent(&user).unwrap();
    assert!(super::files_hostplace_port::host_place(port()).is_some(), "the place is offered after the yes");
    let mut folders = super::files_hostplace_port::HostFolders::new(port());
    let top = folders.list("").unwrap();
    let names: Vec<(String, bool)> = top.entries.iter().map(|e| (e.name.clone(), e.is_dir)).collect();
    assert_eq!(names, [("Documents".to_string(), true), ("Music".to_string(), true), ("notes.txt".to_string(), false)], "folders first, nothing hidden: {names:?}");
    let docs = folders.list("Documents").unwrap();
    assert_eq!(docs.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a.csv"]);
    assert!(folders.list("../etc").is_err() && folders.list(".ssh").is_err(), "a dotted path never reaches the core, a hidden folder is not the host's home");
    assert!(format!("{:?}", folders.read_text("notes.txt", 100).unwrap_err()).contains("do not cross"), "a file's bytes do not cross");
    hf::set_host_home(None);
    hf::set_enabled(false);
}

// ---- F-SDK-920: the HOST FILES app's tools over the REAL core and a REAL host folder

#[test]
fn the_host_files_app_tools_browse_copy_and_save_through_the_real_core_and_never_replace_a_real_file() {
    use iyakki_shared::hostfiles as hf;
    let _g = hf::test_guard();
    let cx = real_cx("t70s2-hostfiles-app");
    let user = cx.session.user.clone();
    let (_root, host) = host_home("t70s2-hostfiles-app-home");
    hf::set_enabled(true);
    hf::set_host_home(Some(host.clone()));
    let mut app = iyakki_app_hostfiles::HostFilesApp::new(Box::new(super::hostfiles_sdk::CoreHostFilesPort::over(cx.core.clone(), &user)));
    let before = app.run_tool("hostfiles_browse", "{}").unwrap_err();
    assert!(before.contains("not yet accepted"), "no browsing before the yes: {before}");
    assert_eq!(app.run_tool("hostfiles_shares_list", "{}").unwrap(), "No folder of the computer is shared.");
    cx.core.host_files().consent(&user).unwrap();
    let shown = app.run_tool("hostfiles_browse", "{}").unwrap();
    assert!(shown.contains("Documents/") && shown.contains("Music/") && shown.contains("notes.txt") && !shown.contains(".ssh"), "{shown}");
    let docs = app.run_tool("hostfiles_browse", &serde_json::json!({"dir": host.join("Documents").display().to_string()}).to_string()).unwrap();
    assert!(docs.contains("a.csv"), "{docs}");
    let src = host.join("Documents/a.csv").display().to_string();
    let said = app.run_tool("hostfiles_import", &serde_json::json!({"path": src}).to_string()).unwrap();
    assert!(said.contains("Copying 1 file"), "{said}");
    let uploaded = iyakki_agent::scope::home_root_for_writes(&user, iyakki_agent::services::Services::from_handle(&cx.services).dir()).join("Uploads/a.csv");
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if uploaded.exists() { Ok(()) } else { Err("not copied yet".to_string()) });
    assert_eq!(std::fs::read_to_string(&uploaded).unwrap(), "id\n1\n");
    // the same file again: a tool never replaces
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match app.run_tool("hostfiles_copy_status", "{}") {
        Ok(s) if s.contains("finished") || s.contains("No copy") => Ok(s),
        Ok(s) => Err(s),
        Err(e) => Err(e),
    });
    let refused = app.run_tool("hostfiles_import", &serde_json::json!({"path": src}).to_string()).unwrap_err();
    assert!(refused.contains("already exists"), "{refused}");
    // save text onto the host: a plain name, a real file, never over another
    let saved = app.run_tool("hostfiles_save", r#"{"name":"out.txt","text":"from the account"}"#);
    assert!(saved.is_ok(), "{saved:?}");
    let out = host.join("out.txt");
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if out.exists() { Ok(()) } else { Err("not saved yet".to_string()) });
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "from the account");
    assert!(app.run_tool("hostfiles_save", r#"{"name":"notes.txt","text":"overwrite"}"#).is_err() || std::fs::read_to_string(host.join("notes.txt")).unwrap() == "hello", "an existing host file is never replaced");
    assert_eq!(std::fs::read_to_string(host.join("notes.txt")).unwrap(), "hello");
    assert!(app.run_tool("hostfiles_save", r#"{"name":"../x","text":"t"}"#).is_err(), "a plain name only");
    hf::set_host_home(None);
    hf::set_enabled(false);
}

// ---- F-SDK-8801: the pairing presets over the REAL developer-mode engine (its own state files, its own audit)

#[test]
fn the_pairing_presets_pre_tick_the_scopes_the_real_engine_knows_and_the_real_engine_opens_the_pairing_with_exactly_those() {
    use iyakki_app_settings_developer::ports::DevAction;
    use iyakki_app_settings_developer::presets::{scopes_for, Presets};
    let cx = real_cx("t70s2-presets");
    let env = cx.settings_env();
    assert!(env.admin, "the test person is an administrator");
    let (dev, _git, _usbc) = super::settings_adapters::developer::ports(&env);
    dev.apply(&DevAction::Enable { hours: 1 }).unwrap();
    let known = dev.snapshot().scopes;
    assert!(known.iter().any(|s| s.id == "shell" && s.dangerous), "the real engine marks shell dangerous");
    let os = scopes_for(&Presets { os_dev: true, app_dev: false, custom: false }, &known);
    assert_eq!(os, known.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), "OS DEV ticks every scope the real engine knows");
    let app = scopes_for(&Presets { os_dev: false, app_dev: true, custom: false }, &known);
    for bad in ["input:password", "shell", "power", "update", "kube:write", "work"] {
        assert!(!app.iter().any(|s| s == bad), "APP DEV never ticks {bad}: {app:?}");
    }
    assert!(app.iter().any(|s| s == "install") && app.iter().any(|s| s == "debug"), "{app:?}");
    // the real engine opens the pairing with exactly the APP DEV scopes, then with exactly the custom one
    let said = dev.apply(&DevAction::StartPairingWith { scopes: app.clone() }).unwrap();
    assert!(said.contains("Type the code"), "{said}");
    let mut got = dev.snapshot().pairing.expect("a real pairing is open").scopes;
    let mut want = app.clone();
    got.sort();
    want.sort();
    assert_eq!(got, want, "the open code carries the preset's scopes and no more");
    let custom = scopes_for(&Presets { os_dev: false, app_dev: false, custom: true }, &known);
    assert_eq!(custom, ["install"]);
    dev.apply(&DevAction::SetPairingScopes { scopes: custom }).unwrap();
    assert_eq!(dev.snapshot().pairing.unwrap().scopes, ["install"]);
    // a person who is not an administrator is refused by the real engine's own check
    let mut plain = real_cx("t70s2-presets-plain");
    plain.session.policy.manage_settings = false;
    let penv = plain.settings_env();
    let (pdev, ..) = super::settings_adapters::developer::ports(&penv);
    assert!(pdev.apply(&DevAction::StartPairingWith { scopes: vec!["install".into()] }).is_err());
    dev.apply(&DevAction::Disable).unwrap();
    assert!(dev.snapshot().pairing.is_none(), "switching off closes the pairing");
    // the chat tool of the panel opens the OS DEV pairing in the real engine and the audit line names the preset
    dev.apply(&DevAction::Enable { hours: 1 }).unwrap();
    let (dev2, ..) = super::settings_adapters::developer::ports(&env);
    use iyakki_settings_panel::SettingsPanel;
    let mut panel = iyakki_app_settings_developer::developer::DeveloperPanel::new(dev2);
    panel.run_tool("devmode_pairing_offer", r#"{"os_dev":true}"#).unwrap();
    let open = dev.snapshot().pairing.expect("the real pairing is open");
    assert!(open.os_dev, "the OS DEV flag is on the real code");
    assert_eq!(open.scopes, known.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), "every scope the real engine knows");
    let lines = cx.audit.recent(200);
    assert!(lines.iter().any(|l| l.contains("devmode.pair.open") && l.contains("preset OS DEV")), "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains(&open.code)), "the code is in no audit line");
    dev.apply(&DevAction::Disable).unwrap();
}

// ---- F-SDK-2900: the panel tools of the Settings host over the REAL registry (every real panel of the areas, its real port, the person's real stores)

#[test]
fn every_free_status_and_list_tool_of_the_real_settings_panels_answers_in_words_and_no_asking_tool_is_run() {
    use iyakki_settings_panel::SettingsPanel;
    let cx = real_cx("t70s2-panel-tools");
    let env = cx.settings_env();
    let mut reg = super::settings_adapters::real_registry(&env);
    let (mut panels, mut ran, mut asked, mut words) = (0usize, 0usize, 0usize, Vec::new());
    for p in reg.panels_mut() {
        if !p.runs_tools() {
            continue;
        }
        let specs = p.tool_specs();
        if specs.is_empty() {
            continue;
        }
        panels += 1;
        for s in specs {
            if s.ask {
                asked += 1;
                continue;
            }
            if !(s.name.ends_with("_status") || s.name.ends_with("_list")) {
                continue;
            }
            // a read tool with no arguments answers a sentence, or refuses in a sentence; it never panics and never answers with nothing
            let said = match p.run_tool(&s.name, "{}") {
                Ok(t) | Err(t) => t,
            };
            assert!(!said.trim().is_empty(), "{} said nothing", s.name);
            words.push(said);
            ran += 1;
        }
    }
    assert!(panels >= 8, "the real registry offers tools in several panels: {panels}");
    assert!(ran >= 15, "free read tools were run over their real ports: {ran}");
    assert!(asked >= 8, "the registry also holds tools that ask, none of them was run: {asked}");
    // the password the test person signed in with is in no answer
    assert!(words.iter().all(|w| !w.contains("rootpass12")), "a secret reached a tool answer");
}

// ---- F-SDK-945: the CAMERAS management port over the REAL camera hub and the REAL vault of a signed-in account (no camera is reached; only the saved record and its password)

fn scan_for(dir: &std::path::Path, needle: &str, hits: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            scan_for(&p, needle, hits);
        } else if std::fs::read(&p).map(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes())).unwrap_or(false) {
            hits.push(p.display().to_string());
        }
    }
}

#[test]
fn a_network_camera_is_saved_edited_and_removed_through_the_real_hub_with_its_password_in_the_real_vault_and_in_no_file() {
    use iyakki_ui_sdk::camadmin::{CamerasAdminPort, NewCam};
    let cx = super::conformance_real::cx("t70s2-cams-admin");
    let hub = super::cameras::hub_for(&cx).downcast::<iyakki_agent::cameras::Hub>().expect("the agent's hub");
    let src = iyakki_agent::camsource::HubSource::new(hub, super::cameras::who_for(&cx));
    let mut p = super::cameras_admin_port::CoreCamerasAdmin::over(Arc::new(src));
    const PW: &str = "pw-t70s2-camera-secret-91";
    let cam = NewCam { name: "Hall".into(), address: "rtsp://127.0.0.1:1/x".into(), user: "admin".into(), allowed: vec![] };
    assert!(p.save(None, &NewCam { address: "ftp://host/x".into(), ..cam.clone() }, Some(PW)).is_err(), "only the camera schemes");
    // a password typed into the address (the fake refuses it, the real hub moves it out of the address into the vault) is stored nowhere in clear
    const PW2: &str = "pw-t70s2-in-the-address-77";
    let moved = NewCam { name: "Yard".into(), address: format!("rtsp://admin:{PW2}@127.0.0.1:1/y"), user: String::new(), allowed: vec![] };
    p.save(None, &moved, None).expect("the real hub saves it");
    let yard = p.cameras().into_iter().find(|c| c.name == "Yard").expect("listed");
    assert!(!yard.address.contains(PW2) && !yard.address.contains("admin:") && yard.has_password, "{yard:?}");
    let said = p.save(None, &cam, Some(PW)).expect("the real hub saves the camera for a signed-in person");
    assert!(!said.contains(PW));
    let listed = p.cameras().into_iter().find(|c| c.name == "Hall").expect("the camera is listed");
    assert!(listed.has_password && listed.manage && listed.address == "rtsp://127.0.0.1:1/x", "{listed:?}");
    assert!(!format!("{:?}", p.cameras()).contains(PW), "the list never gives the password back");
    // an edit without a new password keeps the stored one
    let renamed = NewCam { name: "Hall door".into(), ..cam.clone() };
    p.save(Some(&listed.id), &renamed, None).expect("the edit is saved");
    let after = p.cameras().into_iter().find(|c| c.id == listed.id).expect("still there");
    assert!(after.name == "Hall door" && after.has_password, "{after:?}");
    // the password is in no file of the account or the services (only the encrypted vault holds it)
    let svc = iyakki_agent::services::Services::from_handle(&cx.services);
    let mut hits = Vec::new();
    for pw in [PW, PW2] {
        scan_for(svc.dir(), pw, &mut hits);
        scan_for(cx.data_dir(), pw, &mut hits);
    }
    assert!(hits.is_empty(), "the camera password is on disk in clear: {hits:?}");
    assert!(!cx.audit.recent(200).iter().any(|l| l.contains(PW) || l.contains(PW2)), "nor in the audit");
    p.remove(&yard.id).expect("removed");
    p.remove(&listed.id).expect("removed");
    assert!(p.cameras().iter().all(|c| c.id != listed.id), "the record is gone");
    assert!(p.remove(&listed.id).is_err(), "once");
}
