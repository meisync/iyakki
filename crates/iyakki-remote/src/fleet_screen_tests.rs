//! The real host side of the Machines switcher (F-FLEET-20, F-FLEET-21): a `ScreenSource` over the picture file of an `iyakki-ui` session and an
//! `InputSink` that turns the master's events into the session's `Op::Input`. The program's part is played by the test through the broker.

use std::path::PathBuf;
use std::sync::Arc;

use iyakki_agent::fleet_display::{InputEvent, InputSink, Rect, ScreenSource};
use iyakki_websession::frame::FrameWriter;
use iyakki_websession::{Broker, Op, RawInput};

use super::fleet_screen::{key_name, SessionInput, SessionScreen};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir(tag: &str) -> Dir {
    let p = PathBuf::from("/tmp").join(format!("iyk-fscr-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    Dir(p)
}

const SESSION: &str = "0123456789abcdef0123456789abcdef";

fn picture(w: u32, h: u32, v: u8) -> Vec<u8> {
    (0..w * h * 4).map(|i| (i as u8).wrapping_add(v)).collect()
}

fn key(code: &str, down: bool) -> InputEvent {
    InputEvent::Key { code: code.into(), down }
}

/// A broker whose program is "there" (it polled), a session of `who` opened and redeemed, and the program's picture file.
fn session(d: &Dir, who: &str) -> (Arc<Broker>, String, FrameWriter) {
    let b = Arc::new(Broker::new(d.0.clone()));
    b.poll();
    let id = b.open(who, None, 64, 32).ok().expect("a session opens while the program is there");
    let cmds = b.poll();
    let Op::Open { token, .. } = &cmds[0].op else { panic!("open first") };
    b.redeem(&id, who, token).unwrap();
    let fw = FrameWriter::create(&d.0, &id).unwrap();
    (b, id, fw)
}

fn ops(b: &Broker) -> Vec<Op> {
    b.poll().into_iter().map(|c| c.op).collect()
}

#[test]
fn keys_are_named_the_way_the_browser_names_them_and_shift_changes_the_letter() {
    assert_eq!(key_name("KeyA", false).as_deref(), Some("a"));
    assert_eq!(key_name("KeyA", true).as_deref(), Some("A"));
    assert_eq!(key_name("Digit1", false).as_deref(), Some("1"));
    assert_eq!(key_name("Digit1", true).as_deref(), Some("!"));
    assert_eq!(key_name("Space", false).as_deref(), Some(" "));
    assert_eq!(key_name("Enter", false).as_deref(), Some("Enter"));
    assert_eq!(key_name("ArrowLeft", false).as_deref(), Some("ArrowLeft"));
    assert_eq!(key_name("F5", false).as_deref(), Some("F5"));
    assert_eq!(key_name("Minus", true).as_deref(), Some("_"));
    assert_eq!(key_name("ShiftLeft", false), None, "a modifier alone is state, not a key");
    assert_eq!(key_name("NoSuchKey", false), None);
}

#[test]
fn typed_keys_reach_the_program_with_the_modifiers_held_and_a_key_up_sends_nothing() {
    let d = dir("keys");
    let (b, id, _fw) = session(&d, "admin");
    let sink = SessionInput::new(b.clone(), &id, "admin");
    for ev in [key("ShiftLeft", true), key("KeyA", true), key("KeyA", false), key("ShiftLeft", false), key("KeyB", true), key("KeyB", false), key("ControlLeft", true), key("KeyC", true)] {
        sink.apply(&ev).unwrap();
    }
    let got: Vec<RawInput> = ops(&b).into_iter().filter_map(|o| if let Op::Input(i) = o { Some(i) } else { None }).collect();
    let k = |key: &str, code: &str, ctrl: bool, shift: bool| RawInput::Key { key: key.into(), code: Some(code.into()), ctrl, alt: false, shift };
    assert_eq!(got, vec![k("A", "KeyA", false, true), k("b", "KeyB", false, false), k("c", "KeyC", true, false)]);
}

#[test]
fn typed_text_goes_in_one_key_per_character_and_never_shows_in_a_debug_line() {
    let d = dir("text");
    let (b, id, _fw) = session(&d, "admin");
    let sink = SessionInput::new(b.clone(), &id, "admin");
    sink.apply(&InputEvent::Text("pw!".into())).unwrap();
    let all = ops(&b);
    let keys: Vec<String> = all.iter().filter_map(|o| if let Op::Input(RawInput::Key { key, .. }) = o { Some(key.clone()) } else { None }).collect();
    assert_eq!(keys, ["p", "w", "!"]);
    for o in &all {
        let line = format!("{o:?}");
        assert!(!line.contains("pw!") && !line.contains("\"p\""), "{line}");
    }
}

#[test]
fn the_pointer_becomes_moves_and_button_edges_and_the_wheel_becomes_scroll() {
    let d = dir("ptr");
    let (b, id, _fw) = session(&d, "admin");
    let sink = SessionInput::new(b.clone(), &id, "admin");
    for ev in [
        InputEvent::Pointer { x: 5, y: 6, buttons: 0 },
        InputEvent::Pointer { x: 7, y: 8, buttons: 1 },
        InputEvent::Pointer { x: 7, y: 8, buttons: 1 },
        InputEvent::Pointer { x: 7, y: 8, buttons: 0 },
        InputEvent::Pointer { x: 9, y: 9, buttons: 2 },
        InputEvent::Wheel { dx: 0, dy: -3 },
    ] {
        sink.apply(&ev).unwrap();
    }
    let got: Vec<RawInput> = ops(&b).into_iter().filter_map(|o| if let Op::Input(i) = o { Some(i) } else { None }).collect();
    assert_eq!(
        got,
        vec![
            // the broker keeps only the newest of two pointer moves in a row: (5, 6) was overtaken by (7, 8)
            RawInput::MouseMove(7, 8),
            RawInput::MouseDown(7, 8),
            RawInput::MouseUp(7, 8),
            RawInput::MouseMove(9, 9),
            RawInput::MouseRight(9, 9),
            RawInput::Scroll(-3),
        ]
    );
}

#[test]
fn input_for_a_session_of_another_account_or_a_closed_one_is_refused_in_words() {
    let d = dir("acct");
    let (b, id, _fw) = session(&d, "admin");
    let other = SessionInput::new(b.clone(), &id, "someone-else");
    let e = other.apply(&key("KeyA", true)).unwrap_err();
    assert!(e.contains("not this computer's session") || e.contains("another account"), "{e}");
    let gone = SessionInput::new(b.clone(), "ffffffffffffffffffffffffffffffff", "admin");
    assert!(gone.apply(&key("KeyA", true)).unwrap_err().contains("no longer"), "an unknown session says it is gone");
}

#[test]
fn the_screen_gives_the_whole_picture_first_then_only_what_changed_and_nothing_when_still() {
    let d = dir("dmg");
    let (b, id, mut fw) = session(&d, "admin");
    let base = picture(64, 32, 0);
    fw.write(64, 32, &base).unwrap();
    let s = SessionScreen::open(&b, &id, "admin").unwrap();
    assert_eq!(s.size(), (64, 32));
    assert_eq!(s.take_damage(), vec![Rect { x: 0, y: 0, w: 64, h: 32 }], "the first look is the whole screen");
    assert!(s.take_damage().is_empty(), "nothing changed");
    let mut next = base.clone();
    for y in 10..14usize {
        for x in 20..30usize {
            next[(y * 64 + x) * 4] ^= 0xff;
        }
    }
    fw.write(64, 32, &next).unwrap();
    assert_eq!(s.take_damage(), vec![Rect { x: 20, y: 10, w: 10, h: 4 }]);
    let r = s.read(Rect { x: 20, y: 10, w: 10, h: 4 });
    assert_eq!(r.len(), 10 * 4 * 4);
    assert_eq!(&r[..4], &next[(10 * 64 + 20) * 4..(10 * 64 + 20) * 4 + 4]);
    // the whole read is the whole picture
    assert_eq!(s.read(Rect { x: 0, y: 0, w: 64, h: 32 }), next);
}

#[test]
fn a_resized_picture_is_a_new_whole_screen_and_a_missing_file_is_an_empty_screen_not_a_panic() {
    let d = dir("size");
    let (b, id, mut fw) = session(&d, "admin");
    fw.write(64, 32, &picture(64, 32, 0)).unwrap();
    let s = SessionScreen::open(&b, &id, "admin").unwrap();
    s.take_damage();
    fw.write(32, 16, &picture(32, 16, 1)).unwrap();
    assert_eq!(s.size(), (32, 16));
    assert_eq!(s.take_damage(), vec![Rect { x: 0, y: 0, w: 32, h: 16 }]);
    drop(fw);
    assert_eq!(s.size(), (0, 0), "the program is gone: no picture");
    assert!(s.take_damage().is_empty());
    assert!(s.read(Rect { x: 0, y: 0, w: 4, h: 4 }).is_empty());
    assert!(SessionScreen::open(&b, "not-hex", "admin").is_err());
}

#[test]
fn the_protected_fields_the_host_names_are_blank_in_previews_and_unknown_means_none_are_claimed() {
    let d = dir("sec");
    let (b, id, mut fw) = session(&d, "admin");
    fw.write(64, 32, &picture(64, 32, 0)).unwrap();
    let plain = SessionScreen::open(&b, &id, "admin").unwrap();
    assert!(plain.secret_rects().is_empty() && !plain.secret_focus());
    let marked = SessionScreen::open(&b, &id, "admin").unwrap().with_secrets(Arc::new(|| (vec![Rect { x: 4, y: 4, w: 8, h: 2 }], true)));
    assert_eq!(marked.secret_rects(), vec![Rect { x: 4, y: 4, w: 8, h: 2 }]);
    assert!(marked.secret_focus());
}

#[test]
fn attaching_asks_the_program_to_draw_and_detaching_stops_it() {
    let d = dir("att");
    let (b, id, mut fw) = session(&d, "admin");
    fw.write(64, 32, &picture(64, 32, 0)).unwrap();
    let hub = iyakki_agent::fleet_hub::Hub::load(&d.0.join("hub")).unwrap();
    let handle = super::fleet_screen::attach(&hub, b.clone(), &id, "admin").unwrap();
    let seen = ops(&b);
    assert!(seen.iter().any(|o| matches!(o, Op::Viewing(true))), "the program is told someone looks: {seen:?}");
    handle.detach();
    assert!(ops(&b).iter().any(|o| matches!(o, Op::Viewing(false))));
}

#[test]
fn two_changes_far_apart_are_two_small_rectangles_not_everything_between_them() {
    use crate::fleet_screen::changed_parts;
    let (w, h) = (640usize, 400usize);
    let old = vec![9u8; w * h * 4];
    let mut new = old.clone();
    let mut dot = |x: usize, y: usize| new[(y * w + x) * 4] = 200;
    // a letter typed at the top left and a clock that ticked at the bottom right
    for x in 10..18 {
        dot(x, 5);
        dot(x, 9);
    }
    for x in 600..630 {
        dot(x, 390);
    }
    let parts = changed_parts(&old, &new, w, h);
    assert_eq!(parts, vec![Rect { x: 10, y: 5, w: 8, h: 5 }, Rect { x: 600, y: 390, w: 30, h: 1 }]);
    let area: u32 = parts.iter().map(|r| r.w * r.h).sum();
    assert!(area < 100, "{area} pixels travel, not the {} of the one rectangle that holds both", 620 * 386);
    // a change that crosses two cells of one band is one rectangle; nothing changed is nothing; another size is the whole screen
    let mut wide = old.clone();
    for x in 120..140 {
        wide[(40 * w + x) * 4] = 1;
    }
    assert_eq!(changed_parts(&old, &wide, w, h), vec![Rect { x: 120, y: 40, w: 20, h: 1 }]);
    assert!(changed_parts(&old, &old, w, h).is_empty());
    assert_eq!(changed_parts(&old[..16], &new, w, h), vec![Rect { x: 0, y: 0, w: 640, h: 400 }]);
    // every changed pixel lies inside a rectangle
    let mut scattered = old.clone();
    for i in (0..w * h).step_by(977) {
        scattered[i * 4 + 1] = 77;
    }
    let parts = changed_parts(&old, &scattered, w, h);
    for i in (0..w * h).step_by(977) {
        let (x, y) = ((i % w) as u32, (i / w) as u32);
        assert!(parts.iter().any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h), "pixel {x},{y} is in no rectangle");
    }
}
