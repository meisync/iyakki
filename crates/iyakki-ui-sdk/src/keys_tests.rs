//! F-SDK-342: key modifiers and the keys beyond the plain ones (Home, End, Page Up, Page Down, F1 to F12), through the event types, the host's
//! one gate (`Host::key`), the input lines (`wire`) and the scroll area; and proof that an app that does not ask for them is given what it always was.

use std::cell::RefCell;
use std::rc::Rc;

use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Mods, UiEvent, UiKey};
use crate::host::Host;
use crate::look::Look;
use crate::wire::{parse_batch, parse_line, to_line, Input, Session};

type Log = Rc<RefCell<Vec<UiEvent>>>;

struct Keys {
    all: bool,
    log: Log,
}

impl UiApp for Keys {
    fn id(&self) -> &'static str {
        "keys"
    }
    fn title(&self) -> String {
        "Keys".into()
    }
    fn wants_all_keys(&self) -> bool {
        self.all
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        if !matches!(ev, UiEvent::Tick | UiEvent::Resized) {
            self.log.borrow_mut().push(ev.clone());
        }
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

fn host(all: bool) -> (Host<Keys>, Log) {
    let log: Log = Rc::default();
    (Host::new(Keys { all, log: log.clone() }, Look::default(), Arrangement::single(400, 300), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default())), log)
}

const CTRL_SHIFT: Mods = Mods { shift: true, ctrl: true, alt: false };

#[test]
fn a_plain_press_is_key_and_ctrl_alt_or_shift_with_a_named_key_is_keymod() {
    assert_eq!(UiEvent::key_with(UiKey::Char('a'), Mods::NONE), UiEvent::Key(UiKey::Char('a')));
    assert_eq!(UiEvent::key_with(UiKey::Char('A'), Mods::SHIFT), UiEvent::Key(UiKey::Char('A')), "shift only made the capital");
    assert_eq!(UiEvent::key_with(UiKey::Char('c'), Mods::CTRL), UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    assert_eq!(UiEvent::key_with(UiKey::Char('x'), Mods::ALT), UiEvent::KeyMod(UiKey::Char('x'), Mods::ALT));
    assert_eq!(UiEvent::key_with(UiKey::Tab, Mods::SHIFT), UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT));
    assert_eq!(UiEvent::key_with(UiKey::Up, Mods::NONE), UiEvent::Key(UiKey::Up));
    assert_eq!(UiEvent::key_with(UiKey::Home, CTRL_SHIFT), UiEvent::KeyMod(UiKey::Home, CTRL_SHIFT));
    assert_eq!(UiEvent::Key(UiKey::F(5)).key_parts(), Some((UiKey::F(5), Mods::NONE)));
    assert_eq!(UiEvent::KeyMod(UiKey::Left, Mods::CTRL).key_parts(), Some((UiKey::Left, Mods::CTRL)));
    assert_eq!(UiEvent::Tick.key_parts(), None);
}

#[test]
fn key_names_round_trip_and_only_f1_to_f12_exist() {
    let all = [UiKey::Enter, UiKey::Backspace, UiKey::Delete, UiKey::Esc, UiKey::Tab, UiKey::Up, UiKey::Down, UiKey::Left, UiKey::Right, UiKey::Home, UiKey::End, UiKey::PageUp, UiKey::PageDown];
    for k in all.into_iter().chain((1..=12).map(UiKey::F)) {
        assert_eq!(UiKey::from_name(&k.name()), Some(k), "{k:?}");
    }
    for bad in ["f0", "f13", "f01", "f", "fx", "F5", "page_up", "char", ""] {
        assert_eq!(UiKey::from_name(bad), None, "{bad}");
    }
    assert!(UiKey::Home.is_extended() && UiKey::F(1).is_extended() && UiKey::PageDown.is_extended());
    assert!(!UiKey::Up.is_extended() && !UiKey::Char('x').is_extended() && !UiKey::Tab.is_extended());
}

#[test]
fn modifiers_are_written_in_one_order_read_in_any_and_meta_is_left_out() {
    assert_eq!(CTRL_SHIFT.text(), "ctrl+shift");
    assert_eq!(Mods { shift: true, ctrl: true, alt: true }.text(), "ctrl+alt+shift");
    assert_eq!(Mods::NONE.text(), "");
    assert_eq!(Mods::parse("shift+ctrl"), Some(CTRL_SHIFT));
    for bad in ["", "ctrl+", "ctrl+ctrl", "meta", "ctrl+meta", "Ctrl"] {
        assert_eq!(Mods::parse(bad), None, "{bad:?}");
    }
    assert_eq!(Mods::from_abi(0b1111), Mods { shift: true, ctrl: true, alt: true }, "meta (8) is the host's");
    assert_eq!(Mods::from_abi(8), Mods::NONE);
    assert!(Mods::NONE.is_none() && !Mods::CTRL.is_none());
}

#[test]
fn the_host_gives_an_app_that_asked_every_key_and_any_other_app_what_it_always_got() {
    let (mut all, la) = host(true);
    let (mut old, lo) = host(false);
    for (k, m) in [(UiKey::Char('a'), Mods::NONE), (UiKey::Up, Mods::NONE), (UiKey::Up, Mods::SHIFT), (UiKey::Char('c'), Mods::CTRL), (UiKey::Home, Mods::NONE), (UiKey::F(5), Mods::NONE), (UiKey::Tab, Mods::SHIFT), (UiKey::Char('x'), Mods::ALT)] {
        all.key(k, m);
        old.key(k, m);
    }
    assert_eq!(
        *la.borrow(),
        vec![
            UiEvent::Key(UiKey::Char('a')),
            UiEvent::Key(UiKey::Up),
            UiEvent::KeyMod(UiKey::Up, Mods::SHIFT),
            UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL),
            UiEvent::Key(UiKey::Home),
            UiEvent::Key(UiKey::F(5)),
            UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT),
            UiEvent::KeyMod(UiKey::Char('x'), Mods::ALT),
        ]
    );
    assert_eq!(
        *lo.borrow(),
        vec![UiEvent::Key(UiKey::Char('a')), UiEvent::Key(UiKey::Up), UiEvent::Key(UiKey::Up), UiEvent::Key(UiKey::Tab)],
        "plain keys, Shift+Up as Up, Shift+Tab as Tab; Ctrl, Alt, Home and F5 are not given"
    );
}

#[test]
fn the_wire_writes_and_reads_the_new_keys_and_modifier_lines() {
    for (input, line) in [
        (Input::Event(UiEvent::Key(UiKey::Home)), "key home"),
        (Input::Event(UiEvent::Key(UiKey::PageDown)), "key pagedown"),
        (Input::Event(UiEvent::Key(UiKey::F(12))), "key f12"),
        (Input::KeyMods(UiKey::Up, Mods::SHIFT), "keym shift up"),
        (Input::KeyMods(UiKey::Char('c'), Mods::CTRL), "keym ctrl char c"),
        (Input::KeyMods(UiKey::Char('%'), CTRL_SHIFT), "keym ctrl+shift char %25"),
        (Input::KeyMods(UiKey::End, Mods { shift: true, ctrl: true, alt: true }), "keym ctrl+alt+shift end"),
    ] {
        assert_eq!(to_line(&input).as_deref(), Some(line));
        assert_eq!(parse_line(line, 1), Ok(input), "{line}");
    }
    assert_eq!(to_line(&Input::KeyMods(UiKey::Up, Mods::NONE)).as_deref(), Some("key up"), "no modifiers is the plain line");
}

#[test]
fn a_bad_modifier_line_is_refused_by_line_and_never_guessed() {
    for (line, why) in [
        ("keym meta up", "unknown modifiers"),
        ("keym ctrl+ctrl up", "unknown modifiers"),
        ("keym ctrl nope", "unknown key"),
        ("keym ctrl f13", "unknown key"),
        ("keym ctrl char ab", "one printable"),
        ("keym ctrl up extra", "malformed"),
        ("keym ctrl", "unknown or malformed"),
        ("key f0", "unknown key"),
    ] {
        let e = parse_line(line, 7).unwrap_err();
        assert!(e.contains("line 7") && e.contains(why), "{line}: {e}");
    }
}

#[test]
fn every_input_line_version_one_wrote_still_reads_the_same() {
    // what a client of the first release wrote: the new reader takes all of it, and nothing in it changed meaning
    let v1 = "ptr 0 down 1.5 2 99\nptr 3 move -4 0.5 7\nkey enter\nkey backspace\nkey delete\nkey esc\nkey tab\nkey up\nkey down\nkey left\nkey right\nkey char x\nkey char %25\ntext a%20b\naction 4\nwheel -2\nresize 360 740\ntick 1000\n";
    let got = parse_batch(v1).unwrap();
    assert_eq!(got.len(), 18);
    assert_eq!(got[2], Input::Event(UiEvent::Key(UiKey::Enter)));
    assert_eq!(got[10], Input::Event(UiEvent::Key(UiKey::Right)));
    assert_eq!(got[11], Input::Event(UiEvent::Key(UiKey::Char('x'))));
    assert_eq!(got[12], Input::Event(UiEvent::Key(UiKey::Char('%'))));
    // the old reader refused what it did not know by name: this one still refuses what it does not know
    assert!(parse_line("key pageup2", 1).is_err());
}

#[test]
fn a_session_gives_the_new_keys_only_to_an_app_that_asked_for_them() {
    let (h, log) = host(true);
    let mut s = Session::new(h);
    s.apply("key home\nkeym ctrl char c\nkeym shift tab\nkey char a\n").unwrap();
    assert_eq!(*log.borrow(), vec![UiEvent::Key(UiKey::Home), UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL), UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT), UiEvent::Key(UiKey::Char('a'))]);
    let (h, log) = host(false);
    let mut s = Session::new(h);
    s.apply("key home\nkey f5\nkeym ctrl char c\nkeym shift tab\nkey char a\n").unwrap();
    assert_eq!(*log.borrow(), vec![UiEvent::Key(UiKey::Tab), UiEvent::Key(UiKey::Char('a'))], "as before: the page sent no Ctrl key and no Home");
}

#[test]
fn the_scroll_area_pages_and_jumps_with_the_new_keys() {
    use crate::canvas::TextStyle;
    use crate::geom::Rect;
    use crate::list::ListCanvas;
    use crate::scrollarea::ScrollArea;
    use crate::size::Metrics;
    let th = Look::default().theme;
    let m = Metrics::new(400.0, 200.0, 1.0, 1.0, false);
    let mut s = ScrollArea::new(900);
    for _ in 0..2 {
        s.draw(&mut ListCanvas::new(400.0, 200.0), &th, &m, Rect::new(0.0, 0.0, 400.0, 200.0), &mut |c, _| {
            c.text(0.0, 0.0, 14.0, th.text, "x", TextStyle::Regular);
            1000.0
        });
    }
    assert!(s.key(UiKey::PageDown));
    assert_eq!(s.offset(), 180.0);
    assert!(s.key(UiKey::PageUp));
    assert_eq!(s.offset(), 0.0);
    assert!(!s.key(UiKey::PageUp) && !s.key(UiKey::Home), "already at the top: the app's key");
    assert!(s.key(UiKey::End));
    assert_eq!(s.offset(), 800.0);
    assert!(!s.key(UiKey::End));
    assert!(s.key(UiKey::Home));
    assert_eq!(s.offset(), 0.0);
    assert!(s.event(&UiEvent::KeyMod(UiKey::End, Mods::CTRL)));
    assert_eq!(s.offset(), 800.0, "Ctrl+End is the end too");
    assert!(!s.event(&UiEvent::KeyMod(UiKey::Home, Mods::ALT)), "Alt+Home is not the area's");
    assert!(s.event(&UiEvent::Key(UiKey::Home)));
    assert!(s.key(UiKey::Down), "Up and Down are as before");
}
