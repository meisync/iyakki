//! F-KBD-9985: a sideways scroll (a trackpad's two fingers, a tilt wheel) over Home turns the group once per gesture, like the Home swipe, with the
//! same slide; over an open app, a dialog, a field or the lock screen it does not. To remove: delete this file, its `mod` line in shell.rs,
//! `SideScroll` and `scroll_px_x` in shell_scroll.rs and the `ScrollPxX` line of `handle_event`.

use super::tests::*;
use super::*;

fn choose(on: bool, fingers: u8) {
    crate::input::home_swipe_for_this_thread(Some((on, fingers)));
}

fn home() -> (Shell, Gfx) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let (mut sh, _) = shell_with_users(&format!("hscroll{}", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let mut g = Gfx::new(1280, 720);
    login(&mut sh, "alice", "alicepass1");
    sh.render(&mut g);
    (sh, g)
}

/// Heartbeats between two gestures: longer than the quiet time that ends one.
fn quiet(sh: &mut Shell) {
    for _ in 0..15 {
        sh.handle(&Event::Tick);
    }
}

#[test]
fn a_sideways_scroll_over_home_turns_one_group_once_per_gesture() {
    choose(true, 3);
    let (mut sh, _) = home();
    let p = sh.home_page();
    // negative = towards the end (the fingers moved left): the next group, once, however long the gesture and its momentum go on
    for _ in 0..12 {
        sh.handle(&Event::ScrollPxX(-30));
        sh.handle(&Event::Tick);
    }
    assert_eq!(sh.home_page(), p + 1, "one gesture, one page");
    quiet(&mut sh);
    sh.handle(&Event::ScrollPxX(80));
    assert_eq!(sh.home_page(), p, "a new gesture the other way (towards the start) is the previous group");
    // a little movement is not a turn
    quiet(&mut sh);
    sh.handle(&Event::ScrollPxX(-10));
    assert_eq!(sh.home_page(), p, "under the distance nothing turns");
}

#[test]
fn the_page_slides_in_after_a_sideways_scroll_and_reduced_motion_removes_the_slide() {
    choose(true, 3);
    let (mut sh, _) = home();
    let was = crate::fx::reduced_motion();
    crate::fx::set_reduced_motion(false);
    sh.handle(&Event::ScrollPxX(-80));
    assert!(sh.slide_offset(1280.0) > 50.0, "the same slide as the Home swipe");
    quiet(&mut sh);
    crate::fx::set_reduced_motion(true);
    sh.handle(&Event::ScrollPxX(80));
    assert_eq!(sh.slide_offset(1280.0), 0.0, "reduced motion: no slide");
    crate::fx::set_reduced_motion(was);
}

#[test]
fn the_setting_off_two_finger_swipe_chosen_an_overlay_or_the_lock_stop_it() {
    let (mut sh, _) = home();
    let p = sh.home_page();
    choose(false, 3);
    sh.handle(&Event::ScrollPxX(-80));
    assert_eq!(sh.home_page(), p, "the Home swipe setting is off");
    quiet(&mut sh);
    choose(true, 2);
    sh.handle(&Event::ScrollPxX(-80));
    assert_eq!(sh.home_page(), p, "two fingers chosen for the swipe: the swipe turns the page, the scroll does not turn it twice");
    quiet(&mut sh);
    choose(true, 3);
    sh.help = true;
    sh.handle(&Event::ScrollPxX(-80));
    assert_eq!(sh.home_page(), p, "a card is up");
    sh.help = false;
    quiet(&mut sh);
    sh.lockui.active = true;
    sh.handle(&Event::ScrollPxX(-80));
    sh.lockui.active = false;
    assert_eq!(sh.home_page(), p, "locked");
    quiet(&mut sh);
    sh.handle(&Event::ScrollPxX(-80));
    assert_eq!(sh.home_page(), p + 1, "and with all of that gone it turns");
}

#[test]
fn an_open_app_does_not_turn_home() {
    choose(true, 3);
    let (mut sh, mut g) = home();
    let p = sh.home_page();
    sh.open_for_test(PApp::Chat);
    sh.render(&mut g);
    for _ in 0..3 {
        sh.handle(&Event::ScrollPxX(-80));
        quiet(&mut sh);
    }
    assert!(matches!(sh.screen, Screen::App(..)), "the app stays open");
    key(&mut sh, Key::Esc);
    assert_eq!(sh.home_page(), p, "and Home did not turn behind it");
}
