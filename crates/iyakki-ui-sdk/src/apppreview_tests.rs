//! The previews of the running-apps switcher: refresh rate, private placeholder, dropped on close, sign-out and lock, reads that never wait
//! (written before the code, TDD-RULE.md). HOW TO REMOVE: with `apppreview.rs`.

use crate::apppreview::*;

fn px(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
    (0..w * h).flat_map(|_| c).collect()
}

#[test]
fn a_frame_is_kept_downscaled_to_the_thumbnail_size_and_never_larger() {
    let mut c = PreviewCache::default();
    assert!(c.offer("ide", None, 1920, 1080, &px(1920, 1080, [10, 20, 30, 255]), 0));
    let Preview::Pic(t) = c.get("ide", None) else { panic!("a picture") };
    assert!(t.w <= THUMB_W && t.h <= THUMB_H && t.w > 0 && t.h > 0);
    assert_eq!(t.rgba.len(), (t.w * t.h * 4) as usize);
    assert_eq!(&t.rgba[0..4], &[10, 20, 30, 255]);
    // a small frame is not blown up
    assert!(c.offer("small", None, 100, 50, &px(100, 50, [1, 2, 3, 255]), 0));
    let Preview::Pic(t) = c.get("small", None) else { panic!() };
    assert_eq!((t.w, t.h), (100, 50));
}

#[test]
fn a_picture_is_refreshed_at_most_every_two_seconds_but_at_once_when_the_instance_stops_being_active() {
    let mut c = PreviewCache::default();
    let a = px(64, 64, [1, 1, 1, 255]);
    let b = px(64, 64, [2, 2, 2, 255]);
    assert!(c.offer("edit", Some("f1"), 64, 64, &a, 1000));
    assert!(!c.offer("edit", Some("f1"), 64, 64, &b, 2999), "less than two seconds: the cached one stays");
    let Preview::Pic(t) = c.get("edit", Some("f1")) else { panic!() };
    assert_eq!(t.rgba[0], 1);
    assert!(c.due("edit", Some("f1"), 3000));
    assert!(c.offer("edit", Some("f1"), 64, 64, &b, 3000));
    // leaving the instance takes a fresh picture whatever the clock says
    assert!(c.offer_on_leave("edit", Some("f1"), 64, 64, &a, 3001));
    let Preview::Pic(t) = c.get("edit", Some("f1")) else { panic!() };
    assert_eq!(t.rgba[0], 1);
    assert!(matches!(c.get("edit", Some("other")), Preview::None), "no picture yet: the host shows the icon and the name");
}

#[test]
fn a_private_app_never_keeps_a_picture_and_shows_a_placeholder() {
    let mut c = PreviewCache::default();
    c.offer("vault", None, 64, 64, &px(64, 64, [9, 9, 9, 255]), 0);
    c.set_private("vault", None, true);
    assert!(matches!(c.get("vault", None), Preview::Private), "a picture taken before the flag went up is gone");
    assert!(!c.offer("vault", None, 64, 64, &px(64, 64, [9, 9, 9, 255]), 10_000), "nothing is kept for a private one");
    assert!(matches!(c.get("vault", None), Preview::Private));
    assert_eq!(c.bytes(), 0);
}

#[test]
fn an_unknown_app_is_private_until_it_says_otherwise() {
    assert!(PreviewPolicy::default().private("thirdparty.app"), "the safe default");
    let mut p = PreviewPolicy::default();
    p.allow("chat");
    assert!(!p.private("chat"));
    assert!(p.private("vault") && p.private("settings-account") && p.private("login"), "the secret screens stay private even when allowed");
    p.allow("vault");
    assert!(p.private("vault"), "the built-in secret screens cannot be allowed");
}

#[test]
fn pictures_go_with_the_instance_the_app_the_sign_out_and_the_lock_and_are_zeroed() {
    let mut c = PreviewCache::default();
    for (a, i) in [("edit", Some("f1")), ("edit", Some("f2")), ("browser", None)] {
        c.offer(a, i, 32, 32, &px(32, 32, [7, 7, 7, 255]), 0);
    }
    assert!(c.bytes() > 0);
    c.drop_instance("edit", "f1");
    assert!(matches!(c.get("edit", Some("f1")), Preview::None));
    assert!(matches!(c.get("edit", Some("f2")), Preview::Pic(_)));
    c.drop_app("edit");
    assert!(matches!(c.get("edit", Some("f2")), Preview::None), "the app closed: all its instances");
    assert!(matches!(c.get("browser", None), Preview::Pic(_)));
    let seen = c.get("browser", None);
    let Preview::Pic(t) = seen else { panic!() };
    let weak = std::sync::Arc::downgrade(&t);
    drop(t);
    c.clear();
    assert_eq!(c.bytes(), 0);
    assert!(weak.upgrade().is_none(), "nothing keeps the pixels alive");
    assert!(matches!(c.get("browser", None), Preview::None));
}

#[test]
fn zeroing_overwrites_the_pixels_before_they_are_freed() {
    let mut t = Thumb { w: 2, h: 2, rgba: vec![255; 16] };
    t.zero();
    assert!(t.rgba.iter().all(|b| *b == 0));
}

#[test]
fn the_switcher_reads_through_a_mailbox_and_never_waits_for_a_slow_writer() {
    let shared = SharedPreviews::default();
    shared.with(|c| {
        c.offer("ide", None, 64, 64, &px(64, 64, [5, 5, 5, 255]), 0);
    });
    assert!(matches!(shared.peek("ide", None), Preview::Pic(_)));
    // a writer is in the middle of a slow job and holds the cache: the reader gets "busy" at once (the icon and the name), not a wait
    let held = shared.hold_for_test();
    assert!(matches!(shared.peek("ide", None), Preview::Busy));
    assert!(!shared.try_offer("ide", None, 64, 64, &px(64, 64, [6, 6, 6, 255]), 99_999), "a refresh that would wait is skipped");
    drop(held);
    assert!(matches!(shared.peek("ide", None), Preview::Pic(_)));
}
