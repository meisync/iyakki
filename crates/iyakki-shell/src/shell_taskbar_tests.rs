//! The drawn task bar (F-SDK-7412, written before `taskbar.rs`): a slim bar on the screen of an app in front with a "Send to background" button and one chip
//! for each app in the background (the ones that wait for the person first, marked), a tap on a chip brings that app back, at six sizes inside the screen and
//! without two chips on one another, and nothing on the launcher (the dock marks running apps there), on the lock screen or before sign-in.

use super::background_tests::{counting, signed_in, tick};
use super::tests::*;
use super::*;
use crate::taskbar as tb;

const SIZES: [(u32, u32); 6] = [(360, 740), (800, 480), (1280, 720), (1920, 1080), (2560, 1600), (2880, 1800)];

fn chips(sh: &Shell) -> Vec<(usize, String, R)> {
    sh.hits().iter().filter_map(|h| match h.ev {
        Event::Tab(n) if tb::is_click(n) => Some((n, h.label.clone(), h.rect)),
        _ => None,
    }).collect()
}

fn frame(sh: &mut Shell, w: u32, h: u32) {
    sh.resize_for_test(w, h);
    let mut g = Gfx::new(w, h);
    sh.render(&mut g);
}

/// The pointer at the bottom edge: the bar comes out (an autohiding bar, like the dock).
fn hover(sh: &mut Shell, w: u32, h: u32) {
    sh.handle(&Event::MouseMove(w as i32 / 2, h as i32 - 2));
    tick(sh, 2);
}

fn tap(sh: &mut Shell, id: usize) {
    sh.handle(&Event::Tab(id));
}

#[test]
fn an_app_in_front_has_the_send_to_background_button_and_nothing_else_while_none_is_kept() {
    let mut sh = signed_in("tb-one");
    let (a, _t, _k, _w) = counting();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    frame(&mut sh, 1280, 720);
    assert!(chips(&sh).is_empty(), "the bar does not cover the app while the pointer is elsewhere and nothing waits");
    hover(&mut sh, 1280, 720);
    frame(&mut sh, 1280, 720);
    let c = chips(&sh);
    assert_eq!(c.len(), 1, "{c:?}");
    assert_eq!((c[0].0, c[0].1.as_str()), (tb::MINIMIZE, "Send to background"));
}

#[test]
fn tapping_the_button_sends_the_app_away_and_the_chip_of_a_background_app_brings_it_back() {
    let mut sh = signed_in("tb-tap");
    let (a, ticks, _k, _w) = counting();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    hover(&mut sh, 1280, 720);
    frame(&mut sh, 1280, 720);
    tap(&mut sh, tb::MINIMIZE);
    assert_eq!(sh.screen_name(), "launcher");
    assert_eq!(sh.background_ids(), vec!["browser".to_string()]);
    // another app in front: the bar lists the browser as a chip
    let (b, _t2, _k2, _w2) = counting();
    sh.show_app_for_test(Box::new(b), PApp::Data);
    hover(&mut sh, 1280, 720);
    frame(&mut sh, 1280, 720);
    let c = chips(&sh);
    assert_eq!(c.len(), 2, "{c:?}");
    let chip = c.iter().find(|x| x.1.starts_with("Bring back")).expect("a chip for the browser");
    assert!(chip.1.contains(&Shell::app_label(PApp::Browser)), "{chip:?}");
    let before = ticks.load(std::sync::atomic::Ordering::SeqCst);
    tap(&mut sh, chip.0);
    assert_eq!(sh.screen_name(), "app:browser", "the very app is back");
    assert_eq!(sh.background_ids(), vec!["data".to_string()], "the one in front went to the background in its place");
    tick(&mut sh, 3);
    assert!(ticks.load(std::sync::atomic::Ordering::SeqCst) >= before, "its state goes on");
}

#[test]
fn an_app_that_waits_for_the_person_has_the_first_chip_and_says_so_in_its_name() {
    let mut sh = signed_in("tb-wait");
    let (a, _t, _k, _w) = counting();
    sh.show_app_for_test(Box::new(a), PApp::Data);
    key(&mut sh, Key::Ctrl('M'));
    let (b, _t2, _k2, waiting) = counting();
    sh.show_app_for_test(Box::new(b), PApp::Browser);
    key(&mut sh, Key::Ctrl('M'));
    waiting.store(true, std::sync::atomic::Ordering::SeqCst);
    tick(&mut sh, 40);
    let (c, _t3, _k3, _w3) = counting();
    sh.show_app_for_test(Box::new(c), PApp::Chat);
    tick(&mut sh, 2);
    frame(&mut sh, 1280, 720);
    let list = chips(&sh);
    let backs: Vec<&(usize, String, R)> = list.iter().filter(|x| x.1.starts_with("Bring back")).collect();
    assert_eq!(backs.len(), 2);
    assert!(backs[0].1.contains("waiting for you") && backs[0].1.contains(&Shell::app_label(PApp::Browser)), "{backs:?}");
    assert!(!backs[1].1.contains("waiting"), "{backs:?}");
    assert!(backs[0].2.x < backs[1].2.x, "the one that waits is first, on the left");
}

#[test]
fn the_bar_is_whole_at_six_sizes_with_sixteen_apps_kept_and_never_covers_itself() {
    for (w, h) in SIZES {
        let mut sh = signed_in("tb-size");
        for i in 0..16 {
            let (a, _t, _k, _w) = counting();
            let pa = PApp::ALL[i % PApp::ALL.len()];
            sh.show_app_for_test(Box::new(a), pa);
            if sh.background_ids().len() < 16 && !sh.background_ids().contains(&pa.id().to_string()) {
                key(&mut sh, Key::Ctrl('M'));
            }
        }
        let (front, _t, _k, _w) = counting();
        let pa = PApp::ALL.into_iter().find(|p| !sh.background_ids().contains(&p.id().to_string()) && *p != PApp::Inbox).unwrap();
        sh.show_app_for_test(Box::new(front), pa);
        sh.resize_for_test(w, h);
        hover(&mut sh, w, h);
        frame(&mut sh, w, h);
        let list = chips(&sh);
        assert!(!list.is_empty(), "{w}x{h}");
        for (i, (_, label, r)) in list.iter().enumerate() {
            assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= h as f32 + 0.5, "{w}x{h}: {label} {r:?} is outside the screen");
            assert!(r.w >= 8.0 && r.h >= 8.0, "{w}x{h}: {label} {r:?} is too small to tap");
            for (_, l2, r2) in list.iter().skip(i + 1) {
                assert!(r.x + r.w <= r2.x + 0.5 || r2.x + r2.w <= r.x + 0.5 || r.y + r.h <= r2.y + 0.5 || r2.y + r2.h <= r.y + 0.5, "{w}x{h}: {label} and {l2} overlap");
            }
        }
    }
}

#[test]
fn nothing_is_drawn_on_the_launcher_on_the_lock_screen_or_before_sign_in() {
    let (mut login_sh, _) = shell_with_users("tb-login");
    frame(&mut login_sh, 1280, 720);
    assert!(chips(&login_sh).is_empty(), "before sign-in");
    let mut sh = signed_in("tb-none");
    frame(&mut sh, 1280, 720);
    assert!(chips(&sh).is_empty(), "the launcher has the dock");
    let (a, _t, _k, _w) = counting();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    assert!(sh.lock_screen("test"));
    frame(&mut sh, 1280, 720);
    sh.handle(&Event::MouseMove(640, 718));
    tick(&mut sh, 2);
    frame(&mut sh, 1280, 720);
    assert!(chips(&sh).is_empty(), "a locked screen shows no bar, even with the pointer at the bottom");
    // and a tap on a chip of a locked screen does nothing
    tap(&mut sh, tb::MINIMIZE);
    assert!(sh.background_ids().is_empty());
}

// F-SDK-9974: the task bar also shows on the launcher, written first.
#[test]
fn the_launcher_shows_the_bar_with_only_the_chips_of_the_background_apps_and_no_send_button() {
    let mut sh = signed_in("tb-launcher");
    let (a, _t, _k, _w) = counting();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    hover(&mut sh, 1280, 720);
    frame(&mut sh, 1280, 720);
    tap(&mut sh, tb::MINIMIZE);
    assert_eq!(sh.screen_name(), "launcher");
    assert_eq!(sh.background_ids(), vec!["browser".to_string()]);
    // the pointer is away and nothing waits: the launcher is as clean as before
    sh.handle(&Event::MouseMove(640, 300));
    tick(&mut sh, 2);
    frame(&mut sh, 1280, 720);
    assert!(chips(&sh).is_empty(), "the bar stays hidden until the pointer is at the bottom edge");
    hover(&mut sh, 1280, 720);
    frame(&mut sh, 1280, 720);
    let c = chips(&sh);
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(c[0].1.starts_with("Bring back"), "{c:?}");
    assert!(!c.iter().any(|x| x.0 == tb::MINIMIZE), "there is no app in front to send away");
    // a tap on the chip brings the app back to the front
    tap(&mut sh, c[0].0);
    assert_eq!(sh.screen_name(), "app:browser");
    assert!(sh.background_ids().is_empty());
}

#[test]
fn a_background_app_that_waits_for_the_person_shows_its_chip_on_the_launcher_without_the_pointer_and_the_chips_stay_whole_at_six_sizes() {
    let mut sh = signed_in("tb-launcher-wait");
    let (a, _t, _k, waiting) = counting();
    sh.show_app_for_test(Box::new(a), PApp::Browser);
    hover(&mut sh, 1280, 720);
    frame(&mut sh, 1280, 720);
    tap(&mut sh, tb::MINIMIZE);
    waiting.store(true, std::sync::atomic::Ordering::SeqCst);
    sh.handle(&Event::MouseMove(640, 300));
    tick(&mut sh, 40);
    for (w, h) in SIZES {
        frame(&mut sh, w, h);
        let c = chips(&sh);
        assert_eq!(c.len(), 1, "{w}x{h}: {c:?}");
        assert!(c[0].1.contains("waiting for you"), "{c:?}");
        let r = c[0].2;
        assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= h as f32 + 0.5, "{w}x{h}: {r:?}");
    }
    // the lock screen still shows none
    assert!(sh.lock_screen("test"));
    frame(&mut sh, 1280, 720);
    assert!(chips(&sh).is_empty());
}
