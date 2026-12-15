//! The one Files app on the UI SDK is what the FILES tile opens (F-SDK-5900): no switch, no older screen. With the fake core serving a Google registration and two service
//! accounts, the places strip shows My files and the two kinds of Google Drive place at the three sizes the owner's machines use, and the older DATA viewer is not what opens.

use super::tests::*;
use super::*;
use iyakki_core_fake::FakeCore;

fn drawn(sh: &mut Shell, g: &mut Gfx) -> String {
    sh.render(g);
    let cx = sh.cx_for_test().unwrap();
    let (w, h) = sh.size;
    match &mut sh.screen {
        Screen::App(a, _) => a.list_frame(w as f32, h as f32, &cx).unwrap_or_default(),
        _ => panic!("no app is open"),
    }
}

fn rig(tag: &str) -> Shell {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    let core = Arc::new(FakeCore::new());
    let drive = &core.file_tree_fake().cloud;
    drive.register();
    drive.add_account("work", "work@p.iam.example");
    drive.add_account("family", "fam@p.iam.example");
    sh.set_core_for_test(core);
    sh
}

#[test]
fn the_files_tile_and_the_look_menu_open_the_sdk_files_app_with_every_google_drive_place_at_three_sizes() {
    for (w, h) in [(1280u32, 720u32), (800, 480), (360, 740)] {
        let mut sh = rig("files-reach");
        sh.resize_for_test(w, h);
        sh.open_for_test(PApp::Files);
        let mut g = Gfx::new(w, h);
        assert!(matches!(&sh.screen, Screen::App(a, PApp::Files) if a.title() == "Files"), "{w}x{h}: the tile opens the Files app: {}", sh.screen_name());
        // the frame dump writes text percent-encoded
        let t = drawn(&mut sh, &mut g).replace("%20", " ").replace("%3A", ":").replace("%28", "(").replace("%29", ")").replace("%40", "@");
        for want in ["My files", "Google Drive", "family (fam@p.iam.example)", "work (work@p.iam.example)"] {
            assert!(t.contains(want), "{w}x{h}: the places strip shows `{want}`: {t}");
        }
        // the Look menu's Files entry and a chat link to `files` land on the same app
        sh.screen = Screen::Launcher;
        sh.jump_to("files", "");
        assert!(matches!(&sh.screen, Screen::App(_, PApp::Files)), "{w}x{h}: jump_to(files) opens it");
    }
}

#[test]
fn files_has_no_per_app_switch_because_there_is_no_older_screen_to_go_back_to() {
    assert!(!iyakki_shared::sdkapps::IDS.contains(&"files"), "FILES is the SDK app only, like RADIO");
}
