//! F-SDK-2701: the shell opens the HOST FILES SDK app where the older dialog opened (save bytes to the computer, the options of a shared folder) only when the person chose it
//! (`display_sdk_apps_set` with app `hostfiles`); the usual dialog is the default until the owner has looked at the screens. How to remove: delete this file, its `mod` line,
//! `Shell::host_entry_in_sdk_app` and its two calls.

use super::tests::*;
use super::*;

fn signed(tag: &str) -> Shell {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    sh
}

#[test]
fn a_save_to_the_computer_opens_the_usual_dialog_until_the_person_chooses_the_sdk_app_and_then_the_sdk_app() {
    let before = iyakki_shared::hostfiles::enabled();
    iyakki_shared::hostfiles::set_enabled(true);
    let mut sh = signed("hostfiles-sdk");
    // the default: the older dialog, no app opened
    sh.host_save("a.txt", b"abc");
    assert!(sh.hostdlg.is_some(), "the usual dialog is the default");
    assert!(!matches!(sh.screen, Screen::App(_, PApp::HostFiles)));
    sh.hostdlg = None;
    sh.host_mount_menu("docs");
    assert!(sh.hostdlg.is_some(), "the shared folder's options too");
    sh.hostdlg = None;
    // chosen: the SDK app opens and no dialog does
    let cx = sh.cx().unwrap();
    cx.core.app_data().set(&cx.session.user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::HOSTFILES_KEY, "on").unwrap();
    sh.host_save("a.txt", b"abc");
    assert!(sh.hostdlg.is_none(), "no dialog when the SDK app is chosen");
    assert!(matches!(sh.screen, Screen::App(_, PApp::HostFiles)), "HOST FILES opened");
    sh.screen = Screen::Launcher;
    sh.host_mount_menu("docs");
    assert!(sh.hostdlg.is_none() && matches!(sh.screen, Screen::App(_, PApp::HostFiles)));
    // turned off again: the dialog is back
    sh.screen = Screen::Launcher;
    cx.core.app_data().set(&cx.session.user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::HOSTFILES_KEY, "off").unwrap();
    sh.host_save("a.txt", b"abc");
    assert!(sh.hostdlg.is_some());
    // and with the feature off nothing opens either way
    sh.hostdlg = None;
    iyakki_shared::hostfiles::set_enabled(false);
    sh.host_save("a.txt", b"abc");
    assert!(sh.hostdlg.is_none());
    iyakki_shared::hostfiles::set_enabled(before);
}
