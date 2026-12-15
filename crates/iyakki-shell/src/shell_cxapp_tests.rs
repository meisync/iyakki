//! The machine handle an app is built with carries the app's OWN name (the access log and the table of what an app may do read it), not the name of
//! the screen the person came from: Settings built from the home screen asked the broker as `shell`, which may not use Bluetooth (HP laptop, 2026-12-02).

use super::tests::*;
use super::*;
use iyakki_core_api::btaudio::BtAudioAction;
use iyakki_core_fake::FakeOs;

#[test]
fn an_app_opened_from_the_home_screen_asks_the_broker_as_itself() {
    let (mut sh, _) = shell_with_users("cxapp");
    login(&mut sh, "root", "rootpass12");
    let fake = Arc::new(FakeOs::new());
    let dir = std::env::temp_dir().join(format!("iyakki-cxapp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    sh.osguard = osguard_impl::OsGuard::over(fake.clone(), &dir);
    sh.screen = Screen::Launcher;
    // what `open` builds an app with, from the home screen
    let cx = sh.cx_for(PApp::Settings).expect("signed in");
    cx.os.bt_audio().apply(&BtAudioAction::Pairing { on: true }).ok();
    let log = std::fs::read_to_string(dir.join("access").join("log.jsonl")).unwrap_or_default();
    assert!(log.contains("\"app\":\"settings\"") && !log.contains("\"app\":\"shell\""), "{log}");
    assert!(!log.contains("not_granted"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}
