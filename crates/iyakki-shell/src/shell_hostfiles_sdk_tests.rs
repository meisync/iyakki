//! F-SDK-2701: the shell opens the HOST FILES SDK app where the older dialog opened (save bytes to the computer, the options of a shared folder) by default (owner 2026-12-08)
//! and the usual dialog only for a kept `off` (`display_sdk_apps_set` with app `hostfiles`). How to remove: delete this file, its `mod` line,
//! `Shell::host_entry_in_sdk_app` and its two calls.

use super::tests::*;
use super::*;

fn signed(tag: &str) -> Shell {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    sh
}

#[test]
fn a_save_to_the_computer_opens_the_sdk_app_by_default_and_the_usual_dialog_only_for_a_kept_off() {
    let before = iyakki_shared::hostfiles::enabled();
    iyakki_shared::hostfiles::set_enabled(true);
    let mut sh = signed("hostfiles-sdk");
    // Q-RETIRE-1208, the default: the SDK app opens and no dialog does
    sh.host_save("a.txt", b"abc");
    assert!(sh.hostdlg.is_none(), "no dialog by default");
    assert!(matches!(sh.screen, Screen::App(_, PApp::HostFiles)), "HOST FILES opened");
    sh.screen = Screen::Launcher;
    sh.host_mount_menu("docs");
    assert!(sh.hostdlg.is_none() && matches!(sh.screen, Screen::App(_, PApp::HostFiles)), "the shared folder's options too");
    // an earlier kept `off`: the dialog is back
    sh.screen = Screen::Launcher;
    let cx = sh.cx().unwrap();
    cx.core.app_data().set(&cx.session.user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::HOSTFILES_KEY, "off").unwrap();
    sh.host_save("a.txt", b"abc");
    assert!(sh.hostdlg.is_some(), "a kept off is the person's own choice");
    assert!(!matches!(sh.screen, Screen::App(_, PApp::HostFiles)));
    // on again: the SDK app
    sh.hostdlg = None;
    cx.core.app_data().set(&cx.session.user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::HOSTFILES_KEY, "on").unwrap();
    sh.host_save("a.txt", b"abc");
    assert!(sh.hostdlg.is_none() && matches!(sh.screen, Screen::App(_, PApp::HostFiles)));
    // and with the feature off nothing opens either way
    sh.screen = Screen::Launcher;
    iyakki_shared::hostfiles::set_enabled(false);
    sh.host_save("a.txt", b"abc");
    assert!(sh.hostdlg.is_none() && matches!(sh.screen, Screen::Launcher));
    iyakki_shared::hostfiles::set_enabled(before);
}
