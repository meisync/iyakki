//! The eye on the sign-in password box (F-SDK-7530, F-SDK-7531, F-SDK-7532, F-WEB-60): while the password is shown, the person's screenshot (F12), the assistant's capture and
//! `iyakki dev screenshot` still get dots; the screen locking or signing out closes every eye. The clock is the toolkit's fake one.

use super::tests::*;
use super::*;
use iyakki_uikit::eye::{HIDE_NAME, SHOW_NAME};

fn key(sh: &mut Shell, k: Key) {
    sh.handle(&Event::Key(k));
}

/// The sign-in screen with a password typed: returns the box's frame and the eye's.
fn typed_password(tag: &str) -> Shell {
    let (mut sh, _) = shell_with_users(tag);
    if let Screen::Login(f) = &mut sh.screen {
        f.focus = 1;
    }
    typ(&mut sh, "hunter2-TOPSECRET");
    sh
}

fn eye_and_box(sh: &Shell) -> (R, R) {
    let eye = sh.hits().iter().find(|h| h.label == SHOW_NAME || h.label == HIDE_NAME).map(|h| h.rect).expect("the eye is drawn");
    let field = sh.hits().iter().filter(|h| h.label == "field").map(|h| h.rect).find(|r| r.y <= eye.y + 1.0 && r.y + r.h >= eye.y + eye.h - 1.0 && r.x + r.w >= eye.x + eye.w - 1.0).expect("its box");
    (eye, field)
}

/// The pixels of the first 80 px of the text part of the box (the dots of the closed box end well after that, where the caret is: a capture draws none).
fn text_part(buf: &[u8], width: usize, eye: R, field: R) -> Vec<u8> {
    let (x0, x1) = (field.x as usize + 20, (field.x as usize + 100).min((eye.x as usize).saturating_sub(40)));
    let (y0, y1) = (field.y as usize + 6, (field.y + field.h) as usize - 6);
    let mut out = Vec::new();
    for y in y0..y1 {
        out.extend_from_slice(&buf[(y * width + x0) * 4..(y * width + x1) * 4]);
    }
    out
}

#[test]
fn f12_and_dev_screenshot_draw_the_shown_password_as_dots_while_the_screen_shows_it() {
    iyakki_uikit::ui::clipboard::use_fake_clock(10_000);
    let mut g = Gfx::new(1280, 720);
    let mut sh = typed_password("eye-shot");
    sh.render(&mut g);
    let (eye, field) = eye_and_box(&sh);
    let hidden = g.rgba().to_vec();
    // open the eye (the shortcut, then a tap would do the same)
    key(&mut sh, Key::Ctrl('e'));
    sh.render(&mut g);
    let screen = g.rgba().to_vec();
    assert_eq!(sh.hits().iter().filter(|h| h.label == HIDE_NAME).count(), 1, "the button now says Hide password");
    assert!(text_part(&screen, 1280, eye, field) != text_part(&hidden, 1280, eye, field), "the person sees the text");
    // the device's own path: a paired computer waits in `request`, the next frame answers it
    let svc = sh.services_for_demo().clone();
    let t = std::thread::spawn(move || svc.screen().request(iyakki_shared::devmode::SCREEN_ANY, std::time::Duration::from_secs(20)));
    // each poll draws a frame (that is what answers the request); the wait is a wall-clock budget, not a count of beats
    iyakki_testkit::wait_until(std::time::Duration::from_secs(30), || {
        sh.render(&mut g);
        t.is_finished()
    });
    let f = t.join().unwrap().expect("the frame is served");
    assert!(text_part(&f.rgba, 1280, eye, field) == text_part(&hidden, 1280, eye, field), "dev screenshot: dots where the password is");
    assert!(text_part(g.rgba(), 1280, eye, field) != text_part(&hidden, 1280, eye, field), "while the screen itself still shows it");
    // F12: the frame kept for framing
    sh.shot = Shot::Snap;
    sh.render(&mut g);
    let Shot::Select { snap, .. } = &sh.shot else { panic!("the next frame is captured") };
    assert!(text_part(snap.data(), 1280, eye, field) == text_part(&hidden, 1280, eye, field), "F12: dots where the password is");
    iyakki_uikit::ui::clipboard::use_real_clock();
}

#[test]
fn locking_the_screen_or_signing_out_closes_every_eye() {
    iyakki_uikit::ui::clipboard::use_fake_clock(10_000);
    let (mut sh, _) = shell_with_users("eye-lock");
    login(&mut sh, "root", "rootpass12");
    let a = iyakki_uikit::eye::Eye::new();
    a.toggle();
    assert!(a.is_shown(), "open before the lock");
    assert!(sh.lock_screen("test"), "the screen locks");
    assert!(!a.is_shown(), "the lock closed it");
    let b = iyakki_uikit::eye::Eye::new();
    b.toggle();
    sh.lock_clear();
    sh.sign_out();
    assert!(!b.is_shown(), "the sign-out closed it");
    iyakki_uikit::ui::clipboard::use_real_clock();
}

#[test]
fn the_sign_in_box_closes_its_eye_when_the_lock_comes() {
    iyakki_uikit::ui::clipboard::use_fake_clock(10_000);
    let mut g = Gfx::new(1280, 720);
    let mut sh = typed_password("eye-close");
    key(&mut sh, Key::Ctrl('e'));
    sh.render(&mut g);
    assert!(sh.hits().iter().any(|h| h.label == HIDE_NAME), "shown");
    iyakki_uikit::eye::hide_all();
    sh.render(&mut g);
    assert!(sh.hits().iter().any(|h| h.label == SHOW_NAME), "closed");
    iyakki_uikit::ui::clipboard::use_real_clock();
}
