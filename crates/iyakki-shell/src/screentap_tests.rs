//! The tap of the own screen (F-FLEET-32) over a real shell drawn into memory: the picture file holds exactly what the shell drew (the sign-in
//! screen first), the password box is reported and shows dots, the rate and the lease bound it, and the master's input reaches the shell only
//! while somebody looks. The clock is passed in: no test waits for time.

use super::tests::*;
use super::*;
use crate::screentap::{ScreenTap, LEASE, MAX_EVENTS, MAX_FPS};
use iyakki_websession::frame::{changed_rect, FrameReader, Note};
use iyakki_websession::RawInput;
use std::time::{Duration, Instant};

const ID: &str = "00112233445566778899aabbccddeeff";

/// A short folder of this test alone for the picture file.
struct Dir(std::path::PathBuf);
impl Dir {
    fn new(tag: &str) -> Dir {
        let d = std::path::PathBuf::from("/tmp").join(format!("iyk-screentap-file-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn note_of(sh: &Shell) -> Note {
    let (protected, protected_focus) = sh.protected_fields();
    Note { protected, protected_focus }
}

fn raw_key(k: &str) -> RawInput {
    RawInput::Key { key: k.into(), code: None, ctrl: false, alt: false, shift: false }
}

/// The pixels of one rectangle of a picture `w` wide.
fn crop(rgba: &[u8], w: usize, r: (u32, u32, u32, u32)) -> Vec<u8> {
    let (x, y, rw, rh) = (r.0 as usize, r.1 as usize, r.2 as usize, r.3 as usize);
    let mut out = Vec::with_capacity(rw * rh * 4);
    for row in y..y + rh {
        out.extend_from_slice(&rgba[(row * w + x) * 4..(row * w + x + rw) * 4]);
    }
    out
}

#[test]
fn the_file_holds_exactly_the_sign_in_screen_the_shell_drew_and_the_password_box_is_reported_and_shows_dots() {
    let dir = Dir::new("signin");
    let (mut sh, _) = shell_with_users("tap-signin");
    let mut g = Gfx::new(800, 600);
    sh.render(&mut g);
    assert_eq!(sh.screen_name(), "login", "nobody is signed in: the screen is the sign-in screen");
    let t0 = Instant::now();
    let mut tap = ScreenTap::create(&dir.0, ID).unwrap();
    // nobody looks yet: nothing is written, whatever the screen shows
    assert_eq!(tap.feed(t0, g.width(), g.height(), g.rgba(), || note_of(&sh)).unwrap(), None);
    tap.set_rate(MAX_FPS, t0);
    let seq = tap.feed(t0, g.width(), g.height(), g.rgba(), || note_of(&sh)).unwrap().expect("somebody looks: the picture is written");
    let reader = FrameReader::open(&dir.0, ID).unwrap();
    let (head, pixels) = reader.read_all().unwrap();
    assert_eq!((head.w, head.h, head.seq), (800, 600, seq));
    assert_eq!(pixels, g.rgba(), "the file is the shell's own finished picture, pixel for pixel: nothing the screen does not show");
    // the password box of the sign-in form is reported with the picture
    let note = reader.note(seq).unwrap().expect("the note of this picture");
    assert_eq!(note.protected.len(), 1, "one protected field on the sign-in screen: {note:?}");
    let field = note.protected[0];
    assert!(field.2 > 40 && field.3 > 8 && field.0 + field.2 <= 800 && field.1 + field.3 <= 600, "{field:?}");
    assert!(!note.protected_focus, "the name has the focus first");

    // the person goes to the password: the focus is reported
    typ(&mut sh, "root");
    key(&mut sh, Key::Tab);
    sh.render(&mut g);
    let t1 = t0 + Duration::from_millis(100);
    let seq = tap.feed(t1, g.width(), g.height(), g.rgba(), || note_of(&sh)).unwrap().unwrap();
    assert!(reader.note(seq).unwrap().unwrap().protected_focus, "a protected field has the focus now");

    // two different passwords of the same length draw the same box (dots, as on the machine's own screen): at most the caret differs
    typ(&mut sh, "rootpass12");
    sh.render(&mut g);
    let a = crop(g.rgba(), 800, field);
    let seq_a = tap.feed(t1 + Duration::from_millis(100), g.width(), g.height(), g.rgba(), || note_of(&sh)).unwrap().unwrap();
    assert_eq!(reader.read_all().unwrap().1, g.rgba());
    for _ in 0..10 {
        sh.handle(&Event::Key(Key::Backspace));
    }
    typ(&mut sh, "ZZZZWWWWMM");
    sh.render(&mut g);
    let b = crop(g.rgba(), 800, field);
    if let Some((_, _, dw, _)) = changed_rect(&a, &b, field.2 as usize, field.3 as usize) {
        assert!(dw <= 8, "only a caret may differ between two passwords of one length, but {dw} columns do: the letters would be in the picture");
    }
    assert!(tap.written() >= 3 && seq_a >= 3);
}

#[test]
fn the_tap_is_bounded_by_its_rate_and_its_lease_and_a_preview_is_slower() {
    let dir = Dir::new("rate");
    let mut tap = ScreenTap::create(&dir.0, ID).unwrap();
    let pic = vec![7u8; 16 * 8 * 4];
    let note = Note::default;
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    // a rate above the limit is cut to the limit: 15 a second is one picture every 66 ms
    tap.set_rate(200, t0);
    assert!(tap.take_force(t0), "the first look asks for a fresh picture at once");
    assert!(!tap.take_force(t0), "once");
    assert!(tap.feed(t0, 16, 8, &pic, note).unwrap().is_some());
    assert!(tap.feed(t0 + ms(10), 16, 8, &pic, note).unwrap().is_none(), "a second picture 10 ms later is not written");
    assert!(tap.feed(t0 + ms(60), 16, 8, &pic, note).unwrap().is_none());
    assert!(tap.feed(t0 + ms(67), 16, 8, &pic, note).unwrap().is_some());
    // a whole second of pictures offered every 5 ms: never more than the limit
    let before = tap.written();
    let start = t0 + ms(200);
    tap.set_rate(MAX_FPS, start);
    for i in 0..200u64 {
        let _ = tap.feed(start + ms(i * 5), 16, 8, &pic, note).unwrap();
    }
    let n = tap.written() - before;
    assert!((14..=16).contains(&n), "{n} pictures in one second");
    // the preview of the switcher: one picture a second
    let p0 = start + ms(2000);
    tap.set_rate(1, p0);
    assert!(tap.feed(p0, 16, 8, &pic, note).unwrap().is_some());
    assert!(tap.feed(p0 + ms(500), 16, 8, &pic, note).unwrap().is_none());
    assert!(tap.feed(p0 + ms(1000), 16, 8, &pic, note).unwrap().is_some());
    // the core stopped renewing: after the lease nothing is written, and a note is not even asked for
    let late = p0 + LEASE + ms(1);
    assert!(!tap.wanted(late));
    assert!(tap.feed(late, 16, 8, &pic, || panic!("nobody looks: the fields are not asked")).unwrap().is_none());
    // and a while later the old picture is not left lying in the file (a reader finds none until somebody looks again)
    let reader = FrameReader::open(&dir.0, ID).unwrap();
    assert!(reader.head().is_ok());
    let idle = late + crate::screentap::KEEP_IDLE + ms(1000);
    assert!(tap.feed(idle, 16, 8, &pic, note).unwrap().is_none());
    assert!(reader.head().is_err(), "the idle mirror holds no picture");
    let late = idle;
    // stop now
    tap.set_rate(MAX_FPS, late);
    assert!(tap.wanted(late));
    tap.set_rate(0, late);
    assert!(!tap.wanted(late) && tap.feed(late + ms(100), 16, 8, &pic, note).unwrap().is_none());
    // somebody looks again: a picture with a new number
    tap.set_rate(MAX_FPS, late + ms(200));
    assert!(tap.feed(late + ms(200), 16, 8, &pic, note).unwrap().is_some());
    assert!(reader.head().is_ok());
    // the file goes with the tap
    let path = dir.0.join(format!("{ID}.fb"));
    assert!(path.exists());
    drop(tap);
    assert!(!path.exists(), "the picture file is removed when the tap ends");
}

#[test]
fn the_masters_keys_sign_in_on_the_real_sign_in_screen_only_while_somebody_looks_and_nothing_typed_is_kept() {
    let dir = Dir::new("input");
    let (mut sh, _) = shell_with_users("tap-input");
    let mut g = Gfx::new(800, 600);
    sh.render(&mut g);
    let mut tap = ScreenTap::create(&dir.0, ID).unwrap();
    let t0 = Instant::now();
    // nobody looks: a key is refused, not kept for later
    assert!(!tap.push_input(&raw_key("x"), t0));
    assert!(!tap.has_input());
    tap.set_rate(MAX_FPS, t0);
    // a key typed just before the lease ran out is dropped with it
    assert!(tap.push_input(&raw_key("q"), t0));
    assert!(tap.take_events(t0 + LEASE + Duration::from_millis(1)).is_empty(), "what waited when the lease ended is not handled later");
    assert!(!tap.has_input(), "and not kept");
    // somebody looks again: the name, Tab, the password and Enter, as the master's keyboard sent them
    let t1 = t0 + LEASE + Duration::from_secs(1);
    tap.set_rate(MAX_FPS, t1);
    for k in ["r", "o", "o", "t", "Tab"] {
        assert!(tap.push_input(&raw_key(k), t1));
    }
    for c in "rootpass12".chars() {
        assert!(tap.push_input(&raw_key(&c.to_string()), t1));
    }
    assert!(tap.push_input(&raw_key("Enter"), t1));
    let events = tap.take_events(t1);
    assert_eq!(events.len(), 16);
    assert!(!tap.has_input(), "nothing typed stays in the tap after it was handed over");
    for ev in &events {
        sh.handle_remote(ev);
    }
    for _ in 0..3 {
        sh.handle(&Event::Tick);
        sh.render(&mut g);
    }
    assert_eq!(sh.screen_name(), "launcher", "the person signed in on their own computer from the master's keyboard");
    // the pointer and the wheel are the shell's own events too
    assert!(tap.push_input(&RawInput::MouseMove(10, 20), t1) && tap.push_input(&RawInput::Scroll(2), t1));
    assert_eq!(tap.take_events(t1), vec![Event::MouseMove(10, 20), Event::Scroll(2)]);
    // a flood is cut at the limit
    let mut taken = 0;
    for _ in 0..MAX_EVENTS + 50 {
        taken += usize::from(tap.push_input(&RawInput::MouseDown(1, 1), t1));
    }
    assert_eq!(taken, MAX_EVENTS);
    tap.set_rate(0, t1);
    assert!(!tap.has_input(), "stopping drops what waited");
}

/// The pixels of a picture `w` wide inside the rectangle `(x, y, w, h)`.
fn area(g: &Gfx, r: (u32, u32, u32, u32)) -> Vec<u8> {
    crop(g.rgba(), g.width() as usize, r)
}

#[test]
fn while_the_screen_is_watched_a_sign_says_so_at_the_top_at_three_sizes_and_nothing_else_moves() {
    for (w, h) in [(640u32, 480u32), (1280, 720), (1920, 1080)] {
        let (mut sh, _) = shell_with_users(&format!("tap-sign-{w}"));
        let mut plain = Gfx::new(w, h);
        sh.render(&mut plain);
        sh.set_watched(true);
        let mut signed = Gfx::new(w, h);
        sh.render(&mut signed);
        // the sign is in the top centre, inside the picture
        let top = (w / 4, 0, w / 2, h / 10);
        assert_ne!(area(&plain, top), area(&signed, top), "{w}x{h}: no sign while watched");
        // the rest of the screen is the screen: below the top strip nothing is drawn over it
        let rest = (0, h / 4, w, h - h / 4);
        assert_eq!(area(&plain, rest), area(&signed, rest), "{w}x{h}: the sign covers more than its strip");
        assert!(sh.watched_words().len() <= 60, "one short sentence");
        // when nobody looks any more the sign goes
        sh.set_watched(false);
        let mut gone = Gfx::new(w, h);
        sh.render(&mut gone);
        assert_eq!(area(&plain, top), area(&gone, top), "{w}x{h}: the sign stays after the look ended");
    }
}

#[test]
fn the_display_loops_step_sets_the_sign_from_the_tap_and_clears_it_when_there_is_none() {
    let (mut sh, _) = shell_with_users("tap-sign-pump");
    sh.set_watched(true);
    // no tap is attached in this process: the step before drawing says nobody looks
    let _ = crate::screentap::pump(&mut sh);
    assert!(!sh.is_watched(), "no tap, no sign");
}
