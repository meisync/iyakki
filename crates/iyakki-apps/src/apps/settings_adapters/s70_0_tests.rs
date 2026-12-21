//! Test 70, lane s70-0 (2026-12-16): ports of the SDK apps over the REAL files and the REAL core of a temporary data folder, not over an in-memory port.
//! Not covered: a locked real vault on a device, a real SFTP or FTPS server, a real microphone or engine, a person at a screen.
//! To remove: delete this file and its `mod` line.

use std::sync::Arc;

use iyakki_app_settings_voice::ports as vp;
use iyakki_app_settings_voice::ports::GeminiVoicePort as _;

use crate::apps::conformance_real::cx;

/// F-SDK-3704: the passwords that wait for a locked vault are read from the real pending file of the data folder (`quickinstall` state), as names only and for this person only;
/// an open vault has nothing waiting; a finished move takes the line away.
#[test]
fn the_vault_port_lists_what_waits_from_the_real_pending_file_for_this_person_only() {
    use crate::apps::settings::account_port::VaultPort as _;
    let cx = cx("s70-vaultwait");
    let data = cx.data_dir().to_path_buf();
    let user = cx.session.user.clone();
    let p = |u: &str, what: &str, vault: &str| iyakki_agent::vaultpending::Pending {
        item: "gitea".into(),
        user: u.into(),
        what: what.into(),
        namespace: "iyakki-gitea".into(),
        secret: "gitea-admin".into(),
        key: "password".into(),
        vault: vault.into(),
        source: String::new(),
    };
    assert!(cx.vault_waiting_items(false).is_empty() && cx.vault_waiting_line(false).is_none(), "nothing waits on a fresh data folder");
    iyakki_agent::vaultpending::add(&data, p(&user, "Gitea admin", "gitea-admin")).unwrap();
    iyakki_agent::vaultpending::add(&data, p(&user, "Matrix registration token", "matrix-token")).unwrap();
    iyakki_agent::vaultpending::add(&data, p("somebody-else", "ClickHouse", "ch")).unwrap();
    assert!(data.join("pending-vault.json").exists() || std::fs::read_dir(&data).unwrap().count() > 0);
    let locked = cx.vault_waiting_items(false);
    assert_eq!(locked.len(), 2, "{locked:?}");
    assert!(locked.contains(&"Gitea admin password".to_string()) && locked.contains(&"Matrix registration token password".to_string()), "{locked:?}");
    assert!(locked.iter().all(|l| !l.contains("ClickHouse")), "another person's line is not shown: {locked:?}");
    let line = cx.vault_waiting_line(false).unwrap();
    assert!(line.contains("Gitea admin") && !line.contains("gitea-admin"), "names, never the Secret or its place: {line}");
    assert!(cx.vault_waiting_items(true).is_empty(), "an open vault has nothing waiting");
    iyakki_agent::vaultpending::remove(&data, &user, "gitea-admin").unwrap();
    assert_eq!(cx.vault_waiting_items(false), vec!["Matrix registration token password".to_string()], "the real file was rewritten");
}

/// F-SDK-563 (in part): the Gemini voice and Alexa ports over the real settings files of a data folder: a change is written to the file, a second port built on the same folder
/// reads it back (as after a restart), no change carries the person's yes, and a person who is not an administrator is refused.
#[test]
fn the_gemini_voice_and_alexa_ports_keep_their_settings_in_real_files_that_a_second_port_reads_back() {
    let cx = cx("s70-voiceports");
    let env = cx.settings_env();
    let ports = super::voice::ports(&env);
    let g = &ports.geminivoice;
    assert!(!g.state().enabled);
    g.apply(&vp::GvChange::Enabled(true)).unwrap();
    g.apply(&vp::GvChange::SessionSecs(600)).unwrap();
    g.apply(&vp::GvChange::Language("hi-IN".into())).unwrap();
    g.apply(&vp::GvChange::Shortcut("Super+G".into())).unwrap();
    assert!(g.apply(&vp::GvChange::SessionSecs(5)).is_err(), "the limits of the settings engine hold");
    // a port built again on the same folder (a restart reads the same files)
    let again = super::voice::ports(&cx.settings_env());
    let s = again.geminivoice.state();
    assert!(s.enabled && s.session_secs == 600 && s.language == "hi-IN" && s.shortcut == "Super+G", "{s:?}");
    assert_eq!(s.consent, vp::LiveConsent::Missing, "no change of the settings is a yes");
    let on_disk = walk_text(env.dir.as_path());
    assert!(on_disk.contains("hi-IN"), "the language is in a file of the data folder");
    again.geminivoice.give_consent().unwrap();
    assert!(matches!(super::voice::ports(&cx.settings_env()).geminivoice.state().consent, vp::LiveConsent::Given(_)), "the yes was written to a file too");
    assert!(again.geminivoice.revoke_consent().is_ok());
    assert_eq!(super::voice::ports(&cx.settings_env()).geminivoice.state().consent, vp::LiveConsent::Missing);
    // Alexa: nothing to switch on while the owner's product is not set up, in words, and the file stays as it was
    let a = &ports.alexa;
    assert!(!a.state().configured);
    assert!(a.give_consent().is_err());
    assert!(a.set_enabled(true).unwrap_err().contains("not set up"));
    // a person without the right to manage settings changes nothing
    let mut plain = cx.settings_env();
    plain.admin = false;
    assert!(super::voice::ports(&plain).geminivoice.apply(&vp::GvChange::Enabled(false)).unwrap_err().contains("Only administrators"));
    assert!(super::voice::ports(&cx.settings_env()).geminivoice.state().enabled, "still on");
}

fn walk_text(d: &std::path::Path) -> String {
    let mut out = String::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.push_str(&walk_text(&p));
        } else if let Ok(t) = std::fs::read_to_string(&p) {
            out.push_str(&t);
        }
    }
    out
}

/// F-SDK-5903 (the host-folder part): the one Files app's place of the computer's own folders over the REAL core and a real folder: it is not offered before the person accepted what
/// host files allows, then lists folders first, never shows a hidden folder, refuses a path that leaves the home and a read of file bytes.
#[test]
fn the_files_place_of_the_computers_folders_lists_a_real_folder_through_the_real_core_after_the_yes() {
    use iyakki_shared::hostfiles as hf;
    use iyakki_ui_sdk::files::{FilesError, FilesPort as _};
    let _g = hf::test_guard();
    let mut c = crate::apps::tests::cx_with_admin_store("s70-hostplace");
    c.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&c.services)).with_policies(Arc::new(iyakki_chatrun::apps::StorePolicies(c.store.clone()))));
    let user = c.session.user.clone();
    let root = iyakki_testkit::TestRoot::new("s70-hostplace-home");
    let host = root.dir("host");
    for p in ["Documents", "Music/Album", ".ssh"] {
        std::fs::create_dir_all(host.join(p)).unwrap();
    }
    std::fs::write(host.join("Documents/a.csv"), "id\n1\n").unwrap();
    std::fs::write(host.join("Documents/b.txt"), "hello").unwrap();
    std::fs::write(host.join("Music/Album/t0.mp3"), [1u8; 100]).unwrap();
    let host = std::fs::canonicalize(host).unwrap();
    hf::set_enabled(true);
    hf::set_host_home(Some(host.clone()));
    let port = || Box::new(crate::apps::hostfiles_sdk::CoreHostFilesPort::over(c.core.clone(), &user)) as Box<dyn iyakki_ui_sdk::hostfiles::HostFilesPort>;
    assert!(crate::apps::files_hostplace_port::host_place(port()).is_none(), "not offered before the person accepted what host files allows");
    c.core.host_files().consent(&user).unwrap();
    assert!(crate::apps::files_hostplace_port::host_place(port()).is_some(), "offered after the yes");
    let mut f = crate::apps::files_hostplace_port::HostFolders::new(port());
    let top = f.list("").unwrap();
    let names: Vec<(&str, bool)> = top.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect();
    assert_eq!(names, [("Documents", true), ("Music", true)], "folders only, no hidden folder: {names:?}");
    let docs = f.list("Documents").unwrap();
    assert_eq!(docs.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a.csv", "b.txt"]);
    assert_eq!(f.list("Music/Album").unwrap().entries.len(), 1);
    assert!(matches!(f.list("../etc"), Err(FilesError::Refused(_))), "a path that leaves the home is refused before the core is asked");
    assert!(matches!(f.list(".ssh"), Err(FilesError::Refused(_))), "a hidden folder is not the home's");
    let e = f.read_text("Documents/b.txt", 100).unwrap_err();
    assert!(matches!(e, FilesError::Refused(ref s) if s.contains("copy")), "{e:?}");
    hf::set_host_home(None);
    hf::set_enabled(false);
}

/// F-SDK-9999d (Test 70, 2026-12-16): the watch list of the Desktop widgets page over the REAL port and the person's real `desktop-widgets.json`: a symbol is cleaned to upper case and added
/// at the end, a repeat, a word that is no symbol and a full list are refused in words, the last symbol stays, and a port built again on the same folder reads the list back from the file.
#[test]
fn the_watch_list_is_added_to_and_taken_from_in_the_real_widgets_file_and_read_back_by_a_second_port() {
    use iyakki_app_settings_look::ports::WidgetsPort as _;
    let cx = cx("s70-symbols");
    let env = cx.settings_env();
    let mut p = super::look::RealWidgets::new(&env);
    let start = p.state().symbols;
    assert!(!start.is_empty());
    let first = start[0].clone();
    p.add_symbol(" pypl ").unwrap();
    let s = p.state().symbols;
    assert_eq!(s.last().map(String::as_str), Some("PYPL"), "cleaned to upper case and put at the end: {s:?}");
    assert!(p.add_symbol("PYPL").unwrap_err().len() > 5, "a repeat is refused in words");
    assert!(p.add_symbol("!!! ???").is_err(), "nothing is left of it after cleaning");
    assert!(p.add_symbol(&"A".repeat(16)).is_err(), "16 characters are too long");
    assert!(p.add_symbol("").is_err());
    // a second port on the same folder reads the file
    let again = super::look::RealWidgets::new(&cx.settings_env());
    assert!(again.state().symbols.contains(&"PYPL".to_string()), "the list is in the file");
    assert!(walk_text(env.dir.as_path()).contains("PYPL"));
    // fill the list: the one after the last place is refused
    let mut n = 0;
    while p.add_symbol(&format!("AB{}", ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T"][n % 20])).is_ok() && n < 100 {
        n += 1;
    }
    assert!(n < 100, "the list has an end");
    assert!(p.add_symbol("ZZZZ").is_err(), "a full list refuses one more");
    p.remove_symbol("PYPL").unwrap();
    assert!(!p.state().symbols.contains(&"PYPL".to_string()));
    // at least one symbol stays
    for s in p.state().symbols {
        let _ = p.remove_symbol(&s);
    }
    assert_eq!(p.state().symbols.len(), 1, "the last symbol is never taken off");
    let _ = first;
}
