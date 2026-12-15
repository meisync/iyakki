//! The `host_access` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;

#[test]
fn changing_the_mode_of_a_shared_folder_is_audited_and_listed() {
    let _g = iyakki_shared::hostfiles::test_guard();
    let base = temp_dir("b-host-base");
    let p = FakeB::new(true, temp_dir("b-host-mode"));
    std::fs::create_dir_all(base.join("Music")).unwrap();
    iyakki_shared::hostfiles::set_enabled(true);
    iyakki_shared::hostfiles::set_host_home(Some(std::fs::canonicalize(&base).unwrap()));
    let mut m = iyakki_shared::hostfiles::HostMounts::load(&p.dir, &p.user);
    m.add(&std::fs::canonicalize(&base).unwrap(), "~/Music", None, false).unwrap();
    let mut a = app_on("b-host-mode-app", Tab::HostAccess);
    assert_eq!(SettingsApp::host_rows(&p).len(), 1);
    a.handle_host(&Key::Char('m'), &p);
    assert!(SettingsApp::host_rows(&p)[0].0.write);
    assert_eq!(p.audited(), vec![("host.mount.mode".to_string(), "host:Music read-write".to_string())]);
    a.handle_host(&Key::Char('m'), &p);
    assert!(!SettingsApp::host_rows(&p)[0].0.write);
    // the audit trail shows the lines the page's own port gives back
    a.handle_host(&Key::Char('l'), &p);
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_host(&mut g, r, 1.0, &p);
    }
    iyakki_shared::hostfiles::set_host_home(None);
    iyakki_shared::hostfiles::set_enabled(false);
}

#[test]
fn off_the_desktop_window_the_page_says_so_and_keys_do_nothing() {
    let _g = iyakki_shared::hostfiles::test_guard();
    iyakki_shared::hostfiles::set_enabled(false);
    let p = FakeB::new(true, temp_dir("b-host-off"));
    let mut a = app_on("b-host-off-app", Tab::HostAccess);
    a.handle_host(&Key::Char('a'), &p);
    a.handle_host(&Key::Char('m'), &p);
    assert!(!a.host_dialog_open() && p.audited().is_empty());
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_host(&mut g, r, 1.0, &p);
    }
}

#[test]
fn the_dialogs_get_the_fake_environment_of_the_person() {
    let _g = iyakki_shared::hostfiles::test_guard();
    iyakki_shared::hostfiles::set_enabled(true);
    let p = FakeB::new(true, temp_dir("b-host-env"));
    let mut a = app_on("b-host-env-app", Tab::HostAccess);
    a.handle_host(&Key::Char('a'), &p);
    assert!(a.host_dialog_open(), "the share dialog opens over the page");
    iyakki_shared::hostfiles::set_enabled(false);
}
