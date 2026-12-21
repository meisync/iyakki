//! EDIT and CLI on the UI SDK next to the old screens (F-SDK-34): the old screen opens until the person chooses the SDK version, the choice
//! is the person's own, and the tile that opens keeps the old app's id (so the policy, the dock and the audit are the old app's own).

use super::tests::*;
use super::*;

fn hint(sh: &Shell) -> String {
    match &sh.screen {
        Screen::App(a, _) => a.hint(),
        _ => panic!("no app is open"),
    }
}

fn choose(sh: &Shell, user: &str, text: &str) {
    sh.cx_for_test().unwrap().core.app_data().set(user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, text).unwrap();
}

#[test]
fn the_new_screen_opens_by_default_except_for_the_apps_that_wait_and_the_choice_is_per_app() {
    let (mut sh, _) = shell_with_users("sdkapps-open");
    login(&mut sh, "root", "rootpass12");
    // owner 2026-12-16: EDIT opens the new screens with no choice made; CLI waits for the person (sdkapps::OPT_IN, KI-4040)
    sh.open_for_test(PApp::Edit);
    assert!(hint(&sh).starts_with("SDK version"), "EDIT is the new screen by default: {}", hint(&sh));
    sh.open_for_test(PApp::Cli);
    assert!(!hint(&sh).starts_with("SDK version"), "CLI waits for the person: {}", hint(&sh));
    choose(&sh, "root", "cli");
    sh.open_for_test(PApp::Cli);
    assert!(hint(&sh).starts_with("SDK version"), "the SDK version of CLI: {}", hint(&sh));
    assert!(matches!(&sh.screen, Screen::App(a, PApp::Cli) if a.title() == "CLI"), "it is the CLI app of the same id");
    sh.open_for_test(PApp::Edit);
    assert!(hint(&sh).starts_with("SDK version") && matches!(&sh.screen, Screen::App(a, PApp::Edit) if a.title() == "EDIT"));
    // going back for EDIT opens the usual screen, and CLI is untouched
    choose(&sh, "root", "cli classic-edit");
    sh.open_for_test(PApp::Edit);
    assert!(!hint(&sh).starts_with("SDK version"), "EDIT went back: {}", hint(&sh));
    sh.open_for_test(PApp::Cli);
    assert!(hint(&sh).starts_with("SDK version"));
    // taking every choice back is the default again
    choose(&sh, "root", "");
    sh.open_for_test(PApp::Edit);
    assert!(hint(&sh).starts_with("SDK version"));
    sh.open_for_test(PApp::Cli);
    assert!(!hint(&sh).starts_with("SDK version"));
}

#[test]
fn the_choice_of_one_person_does_not_change_another_persons_apps_and_the_open_is_audited_as_the_old_app() {
    let (mut sh, _) = shell_with_users("sdkapps-person");
    login(&mut sh, "root", "rootpass12");
    choose(&sh, "alice", "cli");
    sh.open_for_test(PApp::Cli);
    assert!(!hint(&sh).starts_with("SDK version"), "root did not choose it: {}", hint(&sh));
    choose(&sh, "root", "cli");
    sh.open_for_test(PApp::Cli);
    assert!(hint(&sh).starts_with("SDK version"));
    let log = sh.env.audit.recent(40).join("\n");
    assert!(log.contains("app.open cli"), "{log}");
}

/// What the open SDK tile draws (the frame's text), read the way the device UI tests read it.
fn drawn_text(sh: &mut Shell, g: &mut Gfx) -> String {
    sh.render(g);
    let cx = sh.cx_for_test().unwrap();
    let (w, h) = sh.size;
    match &mut sh.screen {
        Screen::App(a, _) => a.list_frame(w as f32, h as f32, &cx).unwrap_or_default(),
        _ => panic!("no app is open"),
    }
}

#[test]
fn the_sdk_settings_areas_tree_scrolls_to_its_last_row_with_the_wheel_through_the_shell() {
    for (w, h) in [(1280u32, 800u32), (1920, 1080)] {
        for px in [false, true] {
            let (mut sh, _) = shell_with_users("sdkapps-wheel");
            login(&mut sh, "root", "rootpass12");
            choose(&sh, "root", "settings");
            sh.resize_for_test(w, h);
            sh.open_for_test(PApp::Settings);
            let mut g = Gfx::new(w, h);
            assert!(hint(&sh).starts_with("SDK version") || !hint(&sh).is_empty());
            let first = drawn_text(&mut sh, &mut g);
            assert!(first.contains("Account"), "{w}x{h}: the top rows first: {first}");
            for _ in 0..200 {
                // what the guest gets from one wheel step: whole notches, or the scroll engine's pixels
                sh.handle(&if px { Event::ScrollPx(-(crate::scrolleng::NOTCH_PX as i32)) } else { Event::Scroll(-1) });
                drawn_text(&mut sh, &mut g);
            }
            let last = drawn_text(&mut sh, &mut g);
            assert!(last.contains("Cluster") && !last.contains("Vault state"), "{w}x{h} px={px}: the wheel reaches the last row of the areas tree");
        }
    }
}

#[test]
fn the_sdk_settings_areas_tree_still_scrolls_after_a_finger_swipe_over_its_rows_through_the_shell() {
    for (w, h) in [(1280u32, 800u32), (1920, 1080)] {
        let (mut sh, _) = shell_with_users("sdkapps-swipe");
        login(&mut sh, "root", "rootpass12");
        choose(&sh, "root", "settings");
        sh.resize_for_test(w, h);
        sh.open_for_test(PApp::Settings);
        let mut g = Gfx::new(w, h);
        drawn_text(&mut sh, &mut g);
        // what `dev input swipe` sends over the tree's rows: press, ten moves, release and one wheel step
        let (x, y1, y2) = (150, (h as i32) * 3 / 5, (h as i32) / 5);
        for ev in crate::devinput::events(&iyakki_shared::devmode::input::InputEv::Swipe(x, y1, x, y2, 300)) {
            sh.handle(&ev);
            sh.render(&mut g);
        }
        for _ in 0..200 {
            sh.handle(&Event::Scroll(-1));
            drawn_text(&mut sh, &mut g);
        }
        let last = drawn_text(&mut sh, &mut g);
        assert!(last.contains("Cluster") && !last.contains("Vault state"), "{w}x{h}: the wheel reaches the last row after a swipe");
    }
}

/// F-SDK-7503 / Q-HP-CHECK-1203: Settings opens as the SDK Settings for everyone with no choice made (the Desktop widgets page and its switches live there),
/// and the classic screen opens only for the person who went back to it (the word `classic-settings`) or for one request of the host's "Open this page".
#[test]
fn settings_opens_as_the_sdk_version_for_everyone_and_the_classic_screen_for_the_person_who_went_back() {
    let (mut sh, _) = shell_with_users("sdkapps-settings-default");
    login(&mut sh, "root", "rootpass12");
    sh.open_for_test(PApp::Settings);
    assert!(hint(&sh).contains("Type to search"), "no choice made: the SDK Settings opens");
    choose(&sh, "root", "classic-settings");
    sh.open_for_test(PApp::Settings);
    assert!(!hint(&sh).contains("Type to search"), "the person went back: the classic screen opens");
    choose(&sh, "root", "");
    sh.open_for_test(PApp::Settings);
    assert!(hint(&sh).contains("Type to search"), "an empty choice is the default again");
}
