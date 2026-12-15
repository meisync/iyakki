//! The eye on a secret text box (F-SDK-7530, F-SDK-7531, F-SDK-7532, F-WEB-60): one behaviour for every `TextField` with `mask`. Every time is on the toolkit's fake clock.

use crate::eye::{self, Eye, HIDE_AFTER_MS, HIDE_NAME, HIT_PX, SHOW_NAME};
use crate::gfx::{rgb, Face, Gfx};
use crate::ui::{clipboard, Event, Key, TextField, R};

const FIELD_R: R = R { x: 10.0, y: 10.0, w: 300.0, h: 40.0 };

fn typed(secret: bool, text: &str) -> TextField {
    let mut f = TextField::new("Password", secret);
    for c in text.chars() {
        f.handle(&Key::Char(c));
    }
    f
}

fn draw(f: &TextField, g: &mut Gfx, focused: bool) {
    g.hits.clear();
    g.clear(rgb(0, 0, 0));
    f.render(g, FIELD_R, focused, 1.0, false, Face::Sans, 7);
}

fn eye_hit(g: &Gfx) -> Option<(R, String)> {
    g.hits.iter().find(|h| h.label == SHOW_NAME || h.label == HIDE_NAME).map(|h| (h.rect, h.label.clone()))
}

/// Press at the middle of the eye the last frame drew (the shell turns the press into `FocusAt` with the distance from the field's left edge).
fn tap_eye(f: &mut TextField, g: &Gfx) {
    let (r, _) = eye_hit(g).expect("an eye was drawn");
    f.click(r.x + r.w / 2.0 - FIELD_R.x);
}

fn rows(g: &Gfx, x0: u32, x1: u32) -> Vec<u8> {
    let w = g.rgba().len() / 4 / 60;
    let mut out = Vec::new();
    for y in 14..46usize {
        for x in x0 as usize..x1 as usize {
            out.extend_from_slice(&g.rgba()[(y * w + x) * 4..(y * w + x) * 4 + 4]);
        }
    }
    out
}

#[test]
fn a_secret_box_has_an_eye_named_for_what_a_tap_does_and_a_plain_box_has_none() {
    clipboard::use_fake_clock(1_000);
    let mut g = Gfx::new(320, 60);
    let mut f = typed(true, "hunter2");
    draw(&f, &mut g, true);
    let (r, name) = eye_hit(&g).expect("the eye");
    assert_eq!(name, SHOW_NAME, "hidden by default: the button shows");
    assert!(r.w >= HIT_PX, "the hit area is at least {HIT_PX} px wide: {r:?}");
    assert!((r.x + r.w - (FIELD_R.x + FIELD_R.w)).abs() < 0.5, "at the right end of the box: {r:?}");
    assert!(!f.is_revealed());
    tap_eye(&mut f, &g);
    assert!(f.is_revealed());
    draw(&f, &mut g, true);
    assert_eq!(eye_hit(&g).unwrap().1, HIDE_NAME, "shown: the button hides");
    tap_eye(&mut f, &g);
    assert!(!f.is_revealed(), "the next tap hides it again");
    let plain = typed(false, "visible");
    draw(&plain, &mut g, true);
    assert!(eye_hit(&g).is_none(), "a plain box has no eye");
    clipboard::use_real_clock();
}

#[test]
fn the_hit_area_keeps_44_px_at_three_sizes_and_never_takes_more_than_half_the_box() {
    for s in [1.0f32, 1.5, 3.0] {
        let r = R::new(10.0, 10.0, 600.0 * s, 40.0 * s);
        let w = eye::button_rect(r, s, 0.0).w;
        assert!(w >= HIT_PX && w >= HIT_PX * s - 0.01, "size {s}: {w}");
    }
    assert!(eye::button_rect(R::new(0.0, 0.0, 60.0, 40.0), 1.0, 0.0).w <= 30.0, "a very narrow box keeps half for the text");
}

#[test]
fn ctrl_e_in_a_secret_box_does_the_same_as_a_tap_and_does_nothing_in_a_plain_one() {
    clipboard::use_fake_clock(5);
    let mut f = typed(true, "abc");
    f.handle(&Key::Ctrl('e'));
    assert!(f.is_revealed());
    f.handle(&Key::Ctrl('E'));
    assert!(!f.is_revealed());
    let mut plain = typed(false, "abc");
    plain.handle(&Key::Ctrl('e'));
    assert!(!plain.is_revealed() && plain.value == "abc");
    clipboard::use_real_clock();
}

#[test]
fn it_hides_again_when_the_box_loses_the_keyboard() {
    clipboard::use_fake_clock(5);
    let mut g = Gfx::new(320, 60);
    let mut f = typed(true, "abc");
    f.handle(&Key::Ctrl('e'));
    draw(&f, &mut g, true);
    assert!(f.is_revealed(), "still shown while it has the keyboard");
    draw(&f, &mut g, false);
    assert!(!f.is_revealed(), "drawn without the keyboard: hidden again");
    draw(&f, &mut g, true);
    assert!(!f.is_revealed(), "and it stays hidden when the keyboard comes back");
    clipboard::use_real_clock();
}

#[test]
fn it_hides_again_after_30_seconds_on_the_clock_the_test_moves() {
    clipboard::use_fake_clock(1_000);
    let mut g = Gfx::new(320, 60);
    let mut f = typed(true, "abc");
    f.handle(&Key::Ctrl('e'));
    clipboard::advance_clock(HIDE_AFTER_MS - 1);
    draw(&f, &mut g, true);
    assert!(f.is_revealed(), "one millisecond short of the time");
    clipboard::advance_clock(1);
    draw(&f, &mut g, true);
    assert!(!f.is_revealed(), "time is up");
    assert_eq!(eye_hit(&g).unwrap().1, SHOW_NAME);
    clipboard::use_real_clock();
}

#[test]
fn every_eye_closes_when_the_screen_locks_or_the_app_closes() {
    clipboard::use_fake_clock(5);
    let mut f = typed(true, "abc");
    let mut other = typed(true, "xyz");
    f.handle(&Key::Ctrl('e'));
    other.handle(&Key::Ctrl('e'));
    eye::hide_all();
    assert!(!f.is_revealed() && !other.is_revealed(), "the lock closed both");
    f.handle(&Key::Ctrl('e'));
    assert!(f.is_revealed(), "a new tap opens it again");
    let e = Eye::new();
    assert!(e.toggle_at(100) && e.is_shown_at(100));
    assert!(!e.is_shown_at(50), "a clock that went back closes it");
    clipboard::use_real_clock();
}

#[test]
fn the_state_machine_is_pure_on_the_clock_it_is_given() {
    let e = Eye::new();
    assert_eq!(e.name_at(0), SHOW_NAME);
    assert!(e.toggle_at(10));
    assert_eq!(e.name_at(10), HIDE_NAME);
    assert!(e.is_shown_at(10 + HIDE_AFTER_MS - 1));
    assert!(!e.is_shown_at(10 + HIDE_AFTER_MS));
    assert_eq!(e.name_at(10 + HIDE_AFTER_MS), SHOW_NAME);
    let clone = e.clone();
    clone.toggle_at(20);
    assert!(e.is_shown_at(20), "a clone (a form copied into its dialog) shares the state");
}

#[test]
fn a_shown_secret_is_dots_in_every_picture_taken_for_somebody_else_and_never_in_the_text_list() {
    clipboard::use_fake_clock(1_000);
    let mut hidden = Gfx::new(320, 60);
    let mut shown = Gfx::new(320, 60);
    let mut f = typed(true, "hunter2");
    draw(&f, &mut hidden, true);
    f.handle(&Key::Ctrl('e'));
    shown.text_cap = Some(Vec::new());
    draw(&f, &mut shown, true);
    // what the person sees: the text (the pixels differ from the dots)
    let (x0, x1) = (24, 250);
    assert_ne!(rows(&shown, x0, x1), rows(&hidden, x0, x1), "the screen shows the real text");
    assert_eq!(shown.revealed_count(), 1);
    // what the screenshot, the assistant's capture and developer mode get: the same pixels as the closed box
    let captured = shown.capture_pm();
    let mut cap_g = Gfx::new(320, 60);
    cap_g.pm_mut().data_mut().copy_from_slice(captured.data());
    assert_eq!(rows(&cap_g, x0, x1), rows(&hidden, x0, x1), "dots in the capture");
    assert_eq!(shown.capture_rgba(), captured.data().to_vec(), "the byte form is the same picture");
    // the screen itself is untouched by taking the picture
    assert_ne!(rows(&shown, x0, x1), rows(&hidden, x0, x1));
    // `dev state` never gets the text
    let cap = shown.text_cap.clone().unwrap();
    assert!(!cap.iter().any(|(_, _, t)| t.contains("hunter2")), "text list: {cap:?}");
    shown.clear_revealed();
    assert_eq!(shown.revealed_count(), 0);
    clipboard::use_real_clock();
}

#[test]
fn a_hidden_box_notes_nothing_and_its_capture_is_the_screen() {
    let mut g = Gfx::new(320, 60);
    let f = typed(true, "hunter2");
    draw(&f, &mut g, true);
    assert_eq!(g.revealed_count(), 0);
    assert_eq!(g.capture_rgba(), g.pm_mut().data().to_vec());
}

#[test]
fn a_tap_on_the_eye_of_a_box_without_the_keyboard_still_opens_it_and_a_tap_elsewhere_moves_the_caret() {
    clipboard::use_fake_clock(1_000);
    let mut g = Gfx::new(320, 60);
    let mut f = typed(true, "hunter2");
    draw(&f, &mut g, false);
    tap_eye(&mut f, &g);
    assert!(f.is_revealed());
    draw(&f, &mut g, true);
    f.click(40.0);
    assert!(f.is_revealed(), "a tap on the text does not close the eye");
    assert_eq!(f.value, "hunter2");
    // the labelled hit region is found by `iyakki dev input click "Hide password"` and ends in the same press
    assert_eq!(g.hits.iter().filter(|h| h.label == HIDE_NAME).count(), 1);
    assert!(g.hits.iter().any(|h| h.label == HIDE_NAME && matches!(h.ev, Event::FocusAt(7, x) if x > 200.0)));
    clipboard::use_real_clock();
}

#[test]
fn a_shown_secret_still_cannot_be_copied() {
    clipboard::use_fake_clock(1);
    clipboard::clear();
    let mut f = typed(true, "hunter2");
    f.handle(&Key::Ctrl('e'));
    f.handle(&Key::Ctrl('a'));
    f.handle(&Key::Ctrl('c'));
    assert!(clipboard::history().iter().all(|h| !h.contains("hunter2")), "copy stays refused while shown");
    clipboard::use_real_clock();
}
