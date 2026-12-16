//! F-DEV-27..31: what each test gesture becomes (pure: no shell, no screen), when its events are due, the two kinds that are not inputs, and the
//! smaller picture. The run through the real shell is in `shell_devgesture_tests.rs`. To remove: this file (see `devgesture.rs`).

use super::*;
use crate::devinput::{chord_event, events, key_of};
use crate::ui::{Key, Nav};

fn evs(e: &InputEv) -> Vec<Event> {
    plan(e).into_iter().map(|s| s.ev).collect()
}

#[test]
fn a_wheel_turn_moves_the_pointer_there_and_sends_one_notch_at_a_time() {
    let p = plan(&InputEv::Wheel(300, 400, -3, 0));
    assert_eq!(p.iter().map(|s| s.ev.clone()).collect::<Vec<_>>(), vec![Event::MouseMove(300, 400), Event::Scroll(-1), Event::Scroll(-1), Event::Scroll(-1)]);
    assert!(p.windows(2).all(|w| w[0].at_ms <= w[1].at_ms), "in order of time");
    assert_eq!(evs(&InputEv::Wheel(1, 2, 2, 0)), vec![Event::MouseMove(1, 2), Event::Scroll(1), Event::Scroll(1)]);
    assert_eq!(evs(&InputEv::Wheel(1, 2, 0, -2)), vec![Event::MouseMove(1, 2), Event::ScrollX(-1), Event::ScrollX(-1)]);
    assert!(!evs(&InputEv::Wheel(1, 2, 3, 0)).iter().any(|e| matches!(e, Event::MouseDown(..) | Event::MouseUp(..))), "a wheel never clicks");
}

#[test]
fn a_pinch_is_what_two_fingers_make_steps_zoom_keys_and_one_end() {
    let p = plan(&InputEv::Pinch(640, 360, 1000, 2000, 300));
    let scales: Vec<u32> = p.iter().filter_map(|s| if let Event::Pinch { scale_milli, x: 640, y: 360 } = s.ev { Some(scale_milli) } else { None }).collect();
    assert!(scales.len() >= 3, "{scales:?}");
    assert!(scales.windows(2).all(|w| w[0] < w[1]) && *scales.last().unwrap() == 2000, "the scale grows to twice: {scales:?}");
    let plus = p.iter().filter(|s| s.ev == Event::Key(Key::Ctrl('+'))).count();
    assert!((2..=4).contains(&plus), "a zoom key for every fifth of travel: {plus}");
    assert_eq!(p.iter().filter(|s| matches!(s.ev, Event::PinchEnd { .. })).count(), 1);
    assert_eq!(p.last().map(|s| s.ev.clone()), Some(Event::PinchEnd { scale_milli: 2000 }));
    assert!(p.last().unwrap().at_ms > 300, "the end comes after the travel");
    // closing: the scale falls, the keys are minus
    let p = evs(&InputEv::Pinch(10, 10, 1000, 500, 200));
    assert!(p.contains(&Event::Key(Key::Ctrl('-'))) && !p.contains(&Event::Key(Key::Ctrl('+'))));
    assert_eq!(p.last(), Some(&Event::PinchEnd { scale_milli: 500 }));
    assert!(!p.iter().any(|e| matches!(e, Event::MouseDown(..))), "a pinch never clicks");
}

#[test]
fn a_drag_of_the_button_is_press_hold_moves_and_release_each_at_its_time() {
    let p = plan(&InputEv::Drag(100, 100, 400, 300, 600, 300, false));
    assert_eq!(p[0], Step { at_ms: 0, ev: Event::MouseMove(100, 100) });
    assert_eq!(p[1], Step { at_ms: 0, ev: Event::MouseDown(100, 100) });
    assert!(p[2].at_ms > 600, "nothing moves while the press is held: {:?}", p[2]);
    assert_eq!(p.last(), Some(&Step { at_ms: 900, ev: Event::MouseUp(400, 300) }));
    let moves: Vec<&Step> = p[2..p.len() - 1].iter().collect();
    assert!(moves.len() >= 5 && moves.iter().all(|s| matches!(s.ev, Event::MouseMove(..))), "{moves:?}");
    assert_eq!(moves.last().unwrap().ev, Event::MouseMove(400, 300));
    assert_eq!(p.iter().filter(|s| matches!(s.ev, Event::MouseDown(..))).count(), 1);
    assert_eq!(p.iter().filter(|s| matches!(s.ev, Event::MouseUp(..))).count(), 1);
    // a hold: down, and up at the same place when the time is over
    assert_eq!(plan(&InputEv::Drag(5, 6, 5, 6, 800, 0, false)), vec![Step { at_ms: 0, ev: Event::MouseMove(5, 6) }, Step { at_ms: 0, ev: Event::MouseDown(5, 6) }, Step { at_ms: 800, ev: Event::MouseUp(5, 6) }]);
    // by hand: three calls, three steps
    assert_eq!(evs(&InputEv::Pointer(PointerStep::Press, 1, 2)), vec![Event::MouseMove(1, 2), Event::MouseDown(1, 2)]);
    assert_eq!(evs(&InputEv::Pointer(PointerStep::Move, 3, 4)), vec![Event::MouseMove(3, 4)]);
    assert_eq!(evs(&InputEv::Pointer(PointerStep::Release, 5, 6)), vec![Event::MouseMove(5, 6), Event::MouseUp(5, 6)]);
}

#[test]
fn a_finger_drag_scrolls_and_tells_the_tile_and_never_clicks() {
    // up the screen by 300 pixels
    let p = evs(&InputEv::Drag(200, 500, 200, 200, 0, 300, true));
    assert_eq!(p[0], Event::Touch(TouchPhase::Down, 200, 500));
    assert_eq!(p[1], Event::MouseMove(200, 500), "the pointer sits where the finger landed");
    assert_eq!(p.last(), Some(&Event::Touch(TouchPhase::Up, 200, 200)));
    assert!(!p.iter().any(|e| matches!(e, Event::MouseDown(..) | Event::MouseUp(..) | Event::MouseRight(..))), "no click: a switch under the finger is not toggled");
    let px: i32 = p.iter().map(|e| if let Event::ScrollPx(d) = e { *d } else { 0 }).sum();
    assert_eq!(px, -300, "the page follows the finger");
    assert!(p.iter().filter(|e| matches!(e, Event::Touch(TouchPhase::Move, ..))).count() >= 5);
    assert!(!p.iter().any(|e| matches!(e, Event::Swipe { .. })), "an up and down travel is no sweep");
    // sideways and long: one sweep, towards the way the finger went
    let p = evs(&InputEv::Drag(900, 400, 300, 410, 0, 300, true));
    let sweeps: Vec<&Event> = p.iter().filter(|e| matches!(e, Event::Swipe { .. })).collect();
    assert_eq!(sweeps, vec![&Event::Swipe { back: false, at: Some((900, 400)) }]);
    // a finger that rested first is the mouse's drag: the tile's gesture is cancelled, the button goes down where it landed
    let p = plan(&InputEv::Drag(100, 100, 300, 100, 700, 200, true));
    assert_eq!(p[0].ev, Event::Touch(TouchPhase::Down, 100, 100));
    assert_eq!((p[1].at_ms, p[1].ev.clone()), (700, Event::Touch(TouchPhase::Cancel, 100, 100)));
    assert!(p.iter().any(|s| s.ev == Event::MouseDown(100, 100) && s.at_ms == 700));
    assert_eq!(p.last(), Some(&Step { at_ms: 900, ev: Event::MouseUp(300, 100) }));
    // held still and lifted: the menu; lifted at once: a tap
    assert!(evs(&InputEv::Drag(9, 9, 9, 9, 700, 0, true)).contains(&Event::MouseRight(9, 9)));
    let tap = evs(&InputEv::Drag(9, 9, 9, 9, 0, 0, true));
    assert!(tap.contains(&Event::MouseDown(9, 9)) && tap.contains(&Event::MouseUp(9, 9)) && !tap.contains(&Event::MouseRight(9, 9)));
}

#[test]
fn the_older_inputs_are_due_at_once_and_are_what_they_were() {
    for e in [InputEv::Tap(5, 6), InputEv::Swipe(100, 500, 100, 100, 300), InputEv::Key("Enter".into()), InputEv::Text("ab".into())] {
        let p = plan(&e);
        assert!(p.iter().all(|s| s.at_ms == 0), "{e:?}");
        assert_eq!(p.into_iter().map(|s| s.ev).collect::<Vec<_>>(), events(&e));
    }
    assert!(plan(&InputEv::Surface(640, 480, 60)).is_empty() && plan(&InputEv::Shot(2, [0; 4])).is_empty(), "not inputs: no event reaches an app");
}

#[test]
fn key_chords_become_the_keys_the_keyboard_code_makes() {
    assert_eq!(key_of("ctrl+2"), Some(Key::Ctrl('2')));
    assert_eq!(key_of("ctrl+shift+l"), Some(Key::Ctrl('L')), "an upper-case letter means Shift was held too");
    assert_eq!(key_of("Ctrl+l"), Some(Key::Ctrl('l')), "the old chord is what it was");
    assert_eq!(key_of("alt+2"), Some(Key::Alt('2')));
    assert_eq!(key_of("alt+shift+f"), Some(Key::Alt('F')));
    assert_eq!(key_of("ctrl+tab"), Some(Key::CtrlTab { back: false }));
    assert_eq!(key_of("ctrl+shift+tab"), Some(Key::CtrlTab { back: true }));
    assert_eq!(key_of("shift+tab"), Some(Key::BackTab));
    assert_eq!(key_of("shift+left"), Some(Key::Nav { nav: Nav::Left, shift: true, ctrl: false }));
    assert_eq!(key_of("ctrl+shift+end"), Some(Key::Nav { nav: Nav::End, shift: true, ctrl: true }));
    assert_eq!(key_of("ctrl+right"), Some(Key::Nav { nav: Nav::Right, shift: false, ctrl: true }));
    assert_eq!(key_of("ctrl++"), Some(Key::Ctrl('+')));
    assert_eq!(key_of("shift+a"), Some(Key::Char('A')));
    assert_eq!(key_of("f11"), Some(Key::F(11)));
    for none in ["shift+f5", "ctrl+enter", "fn+power", "ctrl+alt+x"] {
        assert_eq!(key_of(none), None, "{none}");
        assert!(events(&InputEv::Key(none.into())).is_empty(), "{none} reaches nothing");
    }
    use crate::panes::{LayoutKey, Side};
    assert_eq!(events(&InputEv::Key("ctrl+alt+3".into())), vec![Event::Layout(LayoutKey::Apply(3))]);
    assert_eq!(events(&InputEv::Key("ctrl+alt+left".into())), vec![Event::Layout(LayoutKey::Snap(Side::Left))]);
    assert_eq!(events(&InputEv::Key("ctrl+alt+shift+right".into())), vec![Event::Layout(LayoutKey::Nudge(Side::Right))]);
    assert_eq!(events(&InputEv::Key("ctrl+alt+tab".into())), vec![Event::Layout(LayoutKey::Cycle { back: false })]);
    assert_eq!(events(&InputEv::Key("ctrl+alt+0".into())), vec![Event::Layout(LayoutKey::Picker)]);
    let vol = chord_event("fn+volumeup");
    assert_eq!(vol, vec![Event::Fn(crate::fnkeys::FnKey::VolumeUp, true), Event::Fn(crate::fnkeys::FnKey::VolumeUp, false)], "pressed, then released");
    assert!(chord_event("fn+sleep").is_empty() && chord_event("Enter").is_empty());
}

#[test]
fn events_wait_for_their_time_and_a_later_input_never_overtakes_an_earlier_one() {
    clear();
    let t0 = Instant::now();
    assert!(queue(&InputEv::Drag(10, 10, 10, 10, 500, 0, false), "laptop", t0));
    assert!(queue(&InputEv::Key("a".into()), "laptop", t0));
    assert_eq!(pending(), 4);
    let first: Vec<Event> = due(t0).into_iter().map(|(e, _)| e).collect();
    assert_eq!(first, vec![Event::MouseMove(10, 10), Event::MouseDown(10, 10)], "the press is down, nothing else yet");
    assert!(due(t0 + Duration::from_millis(400)).is_empty(), "the press is still held, and the key waits behind it");
    let rest = due(t0 + Duration::from_millis(500));
    assert_eq!(rest.iter().map(|(e, _)| e.clone()).collect::<Vec<_>>(), vec![Event::MouseUp(10, 10), Event::Key(Key::Char('a'))]);
    assert!(rest.iter().all(|(_, who)| who == "laptop"), "every event keeps the computer that sent it");
    assert_eq!(pending(), 0);
    // more than the limit is refused whole
    let mut n = 0;
    while queue(&InputEv::Text("x".repeat(500)), "", t0) {
        n += 1;
        assert!(n < 100);
    }
    assert!(pending() <= MAX_PENDING && pending() % 500 == 0, "an input is queued whole or not at all");
    clear();
    assert_eq!(pending(), 0);
}

#[test]
fn a_test_surface_ends_by_itself_and_the_wish_for_a_small_picture_is_short() {
    clear();
    let t0 = Instant::now();
    assert_eq!(surface(t0), None);
    assert!(control(&InputEv::Surface(640, 480, 60), t0));
    assert_eq!(surface(t0 + Duration::from_secs(59)), Some((640, 480)));
    assert_eq!(surface(t0 + Duration::from_secs(60)), None, "its time is over");
    assert_eq!(surface(t0), None, "and it does not come back");
    assert!(control(&InputEv::Surface(360, 740, 600), t0));
    assert!(control(&InputEv::Surface(0, 0, 0), t0));
    assert_eq!(surface(t0), None, "0 0 is the real screen again");
    assert!(control(&InputEv::Surface(800, 480, 600), t0));
    assert!(surface_end() && !surface_end() && surface(t0).is_none());
    assert!(control(&InputEv::Shot(4, [0, 0, 100, 50]), t0));
    assert_eq!(shot_wanted(t0 + Duration::from_secs(1)), Some((4, [0, 0, 100, 50])));
    assert_eq!(shot_wanted(t0 + Duration::from_secs(5)), None);
    assert!(control(&InputEv::Shot(2, [0; 4]), t0));
    shot_done();
    assert_eq!(shot_wanted(t0), None);
    assert!(!control(&InputEv::Tap(1, 1), t0) && !control(&InputEv::Wheel(1, 1, 1, 0), t0), "an input is not taken here");
    assert_eq!(pending(), 0, "neither of the two queued an event");
}

#[test]
fn a_picture_is_cut_to_its_region_and_made_smaller_by_the_mean_of_each_block() {
    // 4 x 2: the left half is 100, the right half 200 (all four channels)
    let mut px = Vec::new();
    for _y in 0..2 {
        for x in 0..4 {
            px.extend([if x < 2 { 100u8 } else { 200 }; 4]);
        }
    }
    let (w, h, out) = shrink(4, 2, &px, 2, [0; 4]);
    assert_eq!((w, h), (2, 1));
    assert_eq!(out, vec![100, 100, 100, 100, 200, 200, 200, 200]);
    // the middle two columns: half of each, the mean is 150
    let (w, h, out) = shrink(4, 2, &px, 2, [1, 0, 2, 2]);
    assert_eq!((w, h, out), (1, 1, vec![150; 4]));
    // scale 1 and a region: only the cut
    let (w, h, out) = shrink(4, 2, &px, 1, [2, 1, 2, 1]);
    assert_eq!((w, h, out), (2, 1, vec![200; 8]));
    // a size that does not divide: the last column takes what is left; a region beyond the picture is cut to it
    let (w, h, _) = shrink(4, 2, &px, 3, [0; 4]);
    assert_eq!((w, h), (2, 1));
    let (w, h, out) = shrink(4, 2, &px, 1, [3, 1, 50, 50]);
    assert_eq!((w, h, out), (1, 1, vec![200; 4]));
    // a 4K frame at a quarter: 1/16 of the bytes
    let big = vec![7u8; 3840 * 2160 * 4];
    let (w, h, out) = shrink(3840, 2160, &big, 4, [0; 4]);
    assert_eq!((w, h, out.len()), (960, 540, 960 * 540 * 4));
    assert!(out.iter().all(|v| *v == 7));
    // bytes that do not fit the size are handed back untouched
    assert_eq!(shrink(4, 2, &px[..8], 2, [0; 4]), (4, 2, px[..8].to_vec()));
}

/// Lane devverbs (KI-22201, F-SDK-6200, KI-19102): a right click, a mouse drag with its own steps, the text size wish and the media key names.
#[test]
fn a_right_click_is_a_move_then_the_menu_button_and_never_a_left_click() {
    assert_eq!(evs(&InputEv::RightClick(9, 8)), vec![Event::MouseMove(9, 8), Event::MouseRight(9, 8)]);
}

#[test]
fn a_stepped_drag_is_press_n_moves_that_leave_the_spot_and_release_where_it_ends() {
    let p = plan(&InputEv::Stepped(0, 0, 100, 0, 5, 500));
    let e: Vec<Event> = p.iter().map(|s| s.ev.clone()).collect();
    assert_eq!(&e[..2], &[Event::MouseMove(0, 0), Event::MouseDown(0, 0)]);
    let moves: Vec<(i32, i32)> = e[2..].iter().filter_map(|x| if let Event::MouseMove(x, y) = x { Some((*x, *y)) } else { None }).collect();
    assert_eq!(moves.len(), 5, "{e:?}");
    assert!(moves.windows(2).all(|w| w[0].0 < w[1].0) && moves[0].0 > 0 && moves[4] == (100, 0), "{moves:?}");
    assert_eq!(e.last(), Some(&Event::MouseUp(100, 0)));
    assert_eq!(e.iter().filter(|x| matches!(x, Event::MouseDown(..))).count(), 1);
    assert!(p.windows(2).all(|w| w[0].at_ms <= w[1].at_ms) && p.last().unwrap().at_ms >= 500 && p[1].at_ms == 0);
    // the first step already leaves the press place, even on a short travel
    let short = evs(&InputEv::Stepped(10, 10, 12, 10, 4, 100));
    assert!(short.iter().any(|x| matches!(x, Event::MouseMove(x, _) if *x != 10 && *x != 12)) || short.iter().filter(|x| matches!(x, Event::MouseMove(..))).count() >= 5, "{short:?}");
}

#[test]
fn the_text_size_wish_is_taken_once_and_reaches_no_app() {
    let now = Instant::now();
    clear();
    assert_eq!(text_size_wanted(), None);
    assert!(control(&InputEv::TextSize(3), now));
    assert_eq!(text_size_wanted(), Some(3));
    assert_eq!(text_size_wanted(), None, "taken once");
    assert!(plan(&InputEv::TextSize(3)).is_empty());
}

#[test]
fn media_keys_by_their_short_names_press_and_release_the_function_key() {
    use crate::fnkeys::FnKey;
    for (name, k) in [("MediaPlayPause", FnKey::PlayPause), ("MediaNext", FnKey::Next), ("MediaPrevious", FnKey::Prev), ("VolumeUp", FnKey::VolumeUp), ("VolumeDown", FnKey::VolumeDown), ("VolumeMute", FnKey::VolumeMute)] {
        assert_eq!(evs(&InputEv::Key(name.into())), vec![Event::Fn(k, true), Event::Fn(k, false)], "{name}");
    }
}

#[test]
fn the_text_size_words_are_the_ones_of_the_display_settings() {
    for (i, (name, factor)) in iyakki_uikit::uisize::LEVELS.iter().enumerate() {
        assert_eq!(iyakki_shared::devmode::input::text_size_level(name), Some(i as u8), "{name}");
        assert_eq!(iyakki_shared::devmode::input::TEXT_SIZES[i], (*name, *factor));
    }
    assert_eq!(iyakki_shared::devmode::input::TEXT_SIZES.len(), iyakki_uikit::uisize::LEVELS.len());
}
