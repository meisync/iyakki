//! The AUTH tile on the home screen: registered once, in Devices & System beside USERS, for everybody but guests, with its own accent,
//! a caption that fits the tile, and opened as the one-time codes page.

use super::*;
use iyakki_cloudmode as cloudmode;
use iyakki_cloudmode::{Class, Facts, Setting};
use iyakki_sec::policy::Role;

#[test]
fn the_auth_tile_is_registered_once_in_devices_and_system_for_everyone_but_guests() {
    assert_eq!(TILES.iter().filter(|t| t.app == PApp::Auth).count(), 1);
    let t = TILES.iter().find(|t| t.app == PApp::Auth).unwrap();
    assert_eq!((t.label, t.sub, t.icon), ("AUTH", "One-time codes", Icon::Lock));
    assert!(t.sub.chars().count() <= 19, "the caption fits the tile");
    assert_eq!(Group::of(PApp::Auth), Some(Group::System));
    assert!(Group::System.holds(PApp::Auth));
    assert_eq!((PApp::Auth.id(), PApp::Auth.label().as_str()), ("auth", "AUTH"));
    assert!(PApp::ALL.contains(&PApp::Auth));
    for r in [Role::Admin, Role::Operator, Role::User] {
        assert!(r.template().apps.contains(&PApp::Auth), "{r:?}");
    }
    assert!(!Role::Guest.template().apps.contains(&PApp::Auth), "a guest has the chat and the inbox only");
    assert_eq!(cloudmode::app_class(PApp::Auth), Class::Remote);
    assert_eq!(crate::memgate::class_of(PApp::Auth), crate::memgate::AppClass::Light);
    assert!(!cloudmode::cloud_mode(Setting::On, &Facts::full()).hides_app(PApp::Auth), "a cloud tenant keeps it like the other personal tiles");
    assert!(layout_tiles(true, &cloudmode::CloudMode::desktop()).iter().any(|t| t.1 == "AUTH" && t.2 == "system"));
}

#[test]
fn the_auth_accent_differs_from_every_other_tile_and_the_captions_are_unique() {
    let me = TILES.iter().find(|t| t.app == PApp::Auth).unwrap();
    for t in TILES.iter().filter(|t| t.app != PApp::Auth) {
        let d: i32 = (0..3).map(|i| (me.accent[i] as i32 - t.accent[i] as i32).abs()).sum();
        assert!(d >= 24, "AUTH and {} look alike ({d})", t.label);
        assert_ne!(t.sub, me.sub);
        assert_ne!(t.label, me.label);
    }
}

#[test]
fn an_administrator_made_from_outside_while_the_setup_card_shows_turns_it_into_the_sign_in_card() {
    // KI-3962: the adopt page (another program) creates the first administrator; the console must not stay on the first-account form
    use super::tests::env_store;
    let (mut e, _own, _h) = env_store("late-admin");
    let d = crate::apps::tests::temp_dir("late-admin-file");
    let path = d.join("users.json");
    let mine = Arc::new(Mutex::new(UserStore::open(&path).unwrap()));
    e.store = crate::accounts::UsersRef::of_store(&mine);
    let mut sh = Shell::new(e);
    assert_eq!(sh.screen_name(), "setup");
    for _ in 0..40 {
        sh.handle(&Event::Tick);
    }
    assert_eq!(sh.screen_name(), "setup", "nobody made an account yet");
    UserStore::open(&path).unwrap().create_first_admin("root", "rootpass12").unwrap();
    for _ in 0..40 {
        sh.handle(&Event::Tick);
    }
    assert_eq!(sh.screen_name(), "login", "the account exists now: the sign-in card");
}

/// KI-5975 (real use 2026-12-08, a team mate's HP on a lean USB 2.0 stick): the first start's data-volume format took 75 s and the sign-in
/// screen said only "storage error: The machine did not answer". While the first-start stage is on the line says so.
#[test]
fn the_storage_error_at_sign_in_says_the_first_start_is_in_progress_while_it_is() {
    let e = AccountError::Storage("The machine did not answer: timed out.".into());
    let hint = login_error_text(&e, true);
    assert!(hint.to_lowercase().contains("first start in progress") && hint.chars().count() < 120, "{hint}");
    assert!(!hint.contains("did not answer"), "the hint replaces the bare transport error: {hint}");
    assert_eq!(login_error_text(&e, false), e.to_string(), "no first start: the error as it was");
    let wrong = AccountError::InvalidCredentials;
    assert_eq!(login_error_text(&wrong, true), wrong.to_string(), "only the storage error is reworded");
}

#[test]
fn the_first_start_marker_is_one_path_the_core_writes_and_the_shell_reads() {
    assert!(iyakki_core_local::bootdisk::FIRST_START_MARKER.starts_with("/run/iyakki"));
    let d = std::env::temp_dir().join(format!("iyakki-fsm-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let m = d.join("first-start");
    assert!(!first_start_active_at(&m));
    std::fs::write(&m, "").unwrap();
    assert!(first_start_active_at(&m));
}
