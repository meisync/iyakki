//! Test 70, wave 2 slice 0 (2026-12-16): SDK apps over the REAL core of the shell and REAL folders on the Mac. The HOST FILES drop entry runs the real host-files rules,
//! the real copy engine and real files (a dropped folder lands in a folder of the person's own files, a dropped file in Uploads, nothing is replaced). Not covered: a real
//! window with a real drag, a real second computer, a screen drawing the overlay.
//! To remove: delete this file and its `mod` line.

use std::sync::Arc;

use iyakki_ui_sdk::app::UiApp;

use super::AppCx;

fn real_cx(tag: &str) -> AppCx {
    let mut cx = super::tests::cx_with_admin_store(tag);
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)).with_policies(Arc::new(iyakki_chatrun::apps::StorePolicies(cx.store.clone()))));
    cx
}

type H = iyakki_ui_sdk::host::Host<iyakki_app_hostfiles::HostFilesApp>;

fn hosted(app: iyakki_app_hostfiles::HostFilesApp) -> H {
    use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
    iyakki_ui_sdk::host::Host::new(app, iyakki_ui_sdk::look::Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[iyakki_app_hostfiles::ID])), Box::new(MemWallpaper::default()))
}

/// Tick the app until `done` says it is over (bounded); the copy runs on the core's own thread.
fn tick_until(h: &mut H, what: &str, done: impl Fn(&iyakki_app_hostfiles::HostFilesApp) -> bool) {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
        h.event(&iyakki_ui_sdk::event::UiEvent::Tick);
        if done(&h.app) { Ok(()) } else { Err(format!("{what}: {} / {}", h.app.screen_title(), h.app.dialog_text())) }
    });
}

// ---- F-SDK-2701 and F-SDK-921: files dropped on the HOST FILES window over the REAL core and REAL folders

#[test]
fn files_dropped_on_the_host_files_window_are_copied_by_the_real_core_into_uploads_or_a_named_folder_and_nothing_is_replaced() {
    use iyakki_shared::hostfiles as hf;
    let _g = hf::test_guard();
    let cx = real_cx("w20-hostdrop");
    let user = cx.session.user.clone();
    let root = iyakki_testkit::TestRoot::new("w20-hostdrop-home");
    let host = root.dir("host");
    std::fs::create_dir_all(host.join("Small")).unwrap();
    std::fs::write(host.join("Small/one.txt"), "1").unwrap();
    std::fs::write(host.join("Small/two.txt"), "22").unwrap();
    std::fs::write(host.join("a.csv"), "id\n1\n").unwrap();
    let host = std::fs::canonicalize(host).unwrap();
    hf::set_enabled(true);
    hf::set_host_home(Some(host.clone()));
    cx.core.host_files().consent(&user).unwrap();
    let home = iyakki_agent::scope::home_root_for_writes(&user, iyakki_agent::services::Services::from_handle(&cx.services).dir());
    std::fs::create_dir_all(home.join("Music")).unwrap();
    let port = || Box::new(super::hostfiles_sdk::CoreHostFilesPort::over(cx.core.clone(), &user)) as Box<dyn iyakki_ui_sdk::hostfiles::HostFilesPort>;

    // a folder named a destination: it is copied there at once, no question about linking
    let mut app = hosted(iyakki_app_hostfiles::HostFilesApp::new(port()));
    app.app.set_drop_hover(true);
    assert_eq!(app.app.import_into(&[host.join("Small").display().to_string()], "Music", "your music folder"), None);
    tick_until(&mut app, "the folder copy", |a| a.screen_title() == "Done" && !a.is_running());
    assert_eq!(std::fs::read_to_string(home.join("Music/Small/one.txt")).unwrap(), "1");
    assert_eq!(std::fs::read_to_string(home.join("Music/Small/two.txt")).unwrap(), "22");
    assert!(app.app.dialog_text().contains("your music folder"), "{}", app.app.dialog_text());

    // a window drop of one file with no folder named goes to Uploads, and the host file is untouched
    let mut app = hosted(iyakki_app_hostfiles::HostFilesApp::new(port()));
    assert_eq!(UiApp::drop_paths(&mut app.app, &[host.join("a.csv").display().to_string()]), Some(String::new()));
    tick_until(&mut app, "the file copy", |a| !a.is_running() && home.join("Uploads/a.csv").exists());
    assert_eq!(std::fs::read_to_string(home.join("Uploads/a.csv")).unwrap(), "id\n1\n");
    assert_eq!(std::fs::read_to_string(host.join("a.csv")).unwrap(), "id\n1\n");
    assert!(!home.join("Music/a.csv").exists(), "the next import went to Uploads, not to the folder of the one before");

    hf::set_host_home(None);
    hf::set_enabled(false);
}
