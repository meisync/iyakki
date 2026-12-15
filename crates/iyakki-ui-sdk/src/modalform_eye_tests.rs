//! The eye on a secret field of a `ModalForm` (F-SDK-7530, F-SDK-7531, F-SDK-7532, F-WEB-60): hidden by default, a button named for what it does, 44 px to press, closed by blur, by
//! time (the host's clock, `tick`) and by `hide_secrets`; while shown, a picture taken for somebody else still draws dots.

use crate::canvas::Hit;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::look::Look;
use crate::modalform::*;
use crate::raster::RasterCanvas;
use crate::widgetcheck_tests::*;
use iyakki_uikit::eye::{HIDE_AFTER_MS, HIDE_NAME, HIT_PX, SHOW_NAME};
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

const SECRET: &str = "hunter2-TOPSECRET";

fn form() -> ModalForm {
    let mut f = ModalForm::new(800, "Sign in").text("name", "work", "").secret("Password", "kept in your vault");
    f.set_focus(1);
    for c in SECRET.chars() {
        f.key(UiKey::Char(c));
    }
    f
}

fn draw(f: &ModalForm, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| f.draw(c, th, m, r))
}

#[test]
fn a_secret_field_has_an_eye_button_named_for_what_a_tap_does_at_every_size() {
    let mut f = form();
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let d = draw(&f, w, h, touch, scale);
            let (r, hit) = hit_named(&d, SHOW_NAME);
            assert!(r.w >= HIT_PX - 0.01, "{w}x{h} x{scale}: the eye is at least {HIT_PX} wide: {r:?}");
            assert!(!touch || r.h >= HIT_PX - 0.01, "{w}x{h} x{scale}: on a touch screen it is 44 high too: {r:?}");
            assert_eq!(hit.role, crate::canvas::Role::Button);
            let (field, _) = hit_named(&d, "Password");
            assert!((r.h - field.h).abs() < 0.5, "as high as the box");
            assert!((r.right() - field.right()).abs() < 1.0, "at the right end inside the box: {r:?} in {field:?}");
            assert!(r.x >= field.x, "inside the box");
        }
    }
    let d = draw(&ModalForm::new(0, "x").text("a", "", ""), 900.0, 600.0, false, 1.0);
    assert!(!d.a11y().iter().any(|n| n.name == SHOW_NAME), "a plain field has no eye");
    let eye = action_named(&draw(&f, 900.0, 600.0, false, 1.0), SHOW_NAME);
    assert_eq!(f.action(eye), FormEvent::None);
    assert!(f.is_revealed(1));
    assert!(draw(&f, 900.0, 600.0, false, 1.0).a11y().iter().any(|n| n.name == HIDE_NAME), "now the button says Hide password");
    f.action(eye);
    assert!(!f.is_revealed(1), "the next tap hides it again");
}

#[test]
fn hidden_by_default_and_a_shown_secret_is_still_not_in_a_name_a_value_or_debug() {
    let mut f = form();
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    assert!(!d.to_text().contains("hunter2"), "hidden: dots only");
    f.action(action_named(&d, SHOW_NAME));
    let d = draw(&f, 900.0, 600.0, false, 1.0);
    assert!(d.texts().iter().any(|t| *t == SECRET), "the person sees the text while the eye is open: {:?}", d.texts());
    for n in d.a11y() {
        assert!(!n.name.contains("hunter2"), "a name never holds it: {}", n.name);
    }
    let (_, hit) = hit_named(&d, "Password");
    assert!(hit.state & Hit::SECRET != 0 && hit.value.is_empty(), "still says secret and gives no value");
    assert!(!format!("{f:?}").contains("hunter2"));
}

#[test]
fn it_hides_again_when_the_field_loses_the_keyboard() {
    let mut f = form();
    f.action(action_named(&draw(&f, 900.0, 600.0, false, 1.0), SHOW_NAME));
    assert!(f.is_revealed(1));
    draw(&f, 900.0, 600.0, false, 1.0);
    assert!(f.is_revealed(1), "while it has the keyboard");
    f.set_focus(0);
    draw(&f, 900.0, 600.0, false, 1.0);
    assert!(!f.is_revealed(1), "drawn without the keyboard: hidden");
    f.set_focus(1);
    draw(&f, 900.0, 600.0, false, 1.0);
    assert!(!f.is_revealed(1), "and it stays hidden");
}

#[test]
fn it_hides_after_30_seconds_on_the_hosts_clock_and_by_clear_and_hide_secrets() {
    let mut f = form();
    // the host ticks every frame; the dialog is fully open a moment after its first tick
    f.tick(1_000);
    f.tick(9_000);
    f.action(action_named(&draw(&f, 900.0, 600.0, false, 1.0), SHOW_NAME));
    f.tick(9_000 + HIDE_AFTER_MS - 1);
    assert!(f.is_revealed(1), "one millisecond short");
    f.tick(9_000 + HIDE_AFTER_MS);
    assert!(!f.is_revealed(1), "time is up");
    f.action(action_named(&draw(&f, 900.0, 600.0, false, 1.0), SHOW_NAME));
    assert!(f.is_revealed(1));
    f.hide_secrets();
    assert!(!f.is_revealed(1));
    f.action(action_named(&draw(&f, 900.0, 600.0, false, 1.0), SHOW_NAME));
    f.clear_secrets();
    assert!(!f.is_revealed(1), "wiping the secret closes the eye");
}

fn pixels(f: &ModalForm) -> (Gfx, Vec<u8>) {
    let th = Look::default().theme;
    let m = metrics(900.0, 600.0, false, 1.0);
    let mut g = Gfx::new(900, 600);
    g.text_cap = Some(Vec::new());
    {
        let mut rc = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: 900.0, h: 600.0 }, 1.0);
        f.draw(&mut rc, &th, &m, Rect::new(0.0, 0.0, 900.0, 600.0));
        use crate::canvas::Canvas;
        rc.finish_frame();
    }
    let shot = g.capture_rgba();
    (g, shot)
}

/// The pixels of the text part of the box (inside its padding, left of the eye).
fn text_part(buf: &[u8], f: &ModalForm) -> Vec<u8> {
    let (r, _) = hit_named(&draw(f, 900.0, 600.0, false, 1.0), "Password");
    let (x0, x1, y0, y1) = (r.x as usize + 14, (r.right() - HIT_PX - 6.0) as usize, r.y as usize + 4, (r.bottom() - 4.0) as usize);
    let mut out = Vec::new();
    for y in y0..y1 {
        out.extend_from_slice(&buf[(y * 900 + x0) * 4..(y * 900 + x1) * 4]);
    }
    out
}

#[test]
fn a_shown_secret_is_dots_in_the_picture_taken_for_somebody_else_and_not_in_the_text_list() {
    let mut f = form();
    let (g, hidden_shot) = pixels(&f);
    assert_eq!(g.revealed_count(), 0, "nothing noted while hidden");
    assert_eq!(hidden_shot, g.rgba().to_vec());
    drop(g);
    // the reference: the same box closed and without the keyboard (no caret; the capture draws none either)
    let mut other = form();
    other.set_focus(0);
    let hidden_text = text_part(&pixels(&other).1, &other);
    f.action(action_named(&draw(&f, 900.0, 600.0, false, 1.0), SHOW_NAME));
    let (mut g, shot) = pixels(&f);
    assert_eq!(g.revealed_count(), 1);
    assert_ne!(text_part(g.rgba(), &f), hidden_text, "the screen shows the text");
    assert_eq!(text_part(&shot, &f), hidden_text, "the capture has the dots of the closed box in the same place");
    assert!(!g.text_cap.as_ref().unwrap().iter().any(|(_, _, t)| t.contains("hunter2")), "the text list never holds it");
    assert_eq!(g.capture_pm().data().to_vec(), shot);
}

#[test]
fn a_tap_on_the_eye_reaches_the_eye_not_the_box_under_it() {
    // KI-19101 (found on the Mac mini 2018, 2026-12-14): the box's hit region was registered after the eye's and covers it (the last region wins),
    // so on a device a tap on the eye only put the keyboard in the box and `Show password` never turned into `Hide password`.
    let f = form();
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let d = draw(&f, w, h, touch, scale);
            let (r, eye) = hit_named(&d, SHOW_NAME);
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            let top = d.hit_test(cx, cy).expect("something is at the middle of the eye");
            assert_eq!(top.name, SHOW_NAME, "{w}x{h} x{scale}: the topmost region at the eye is {:?}", top.name);
            assert_eq!(top.action, eye.action);
            // the rest of the box is still the box
            let (b, _) = hit_named(&d, "Password");
            let left = d.hit_test(b.x + 4.0, b.y + b.h / 2.0).expect("the left of the box");
            assert_eq!(left.name, "Password", "{w}x{h} x{scale}");
        }
    }
}
