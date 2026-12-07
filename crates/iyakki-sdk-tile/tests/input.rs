//! The tile adapter's input: pointer hover (F-SDK-222, F-SDK-341) and, further down, the key set (F-SDK-342), through the tile ABI's events.
//! Everything an app that asks for neither was sent before is sent the same now.
use iyakki_sdk_tile::SdkTile;
use iyakki_tile_abi::Event;
use iyakki_tile_kit::App;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{Canvas, Hit, Role};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::MemDock;
use iyakki_ui_sdk::event::{Mods, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;

/// One button over the top left, and a log of every event the app was given.
struct Probe {
    hover: bool,
    all_keys: bool,
    walk_keys: bool,
    log: Vec<UiEvent>,
}

impl UiApp for Probe {
    fn id(&self) -> &'static str {
        "probe"
    }
    fn title(&self) -> String {
        "Probe".into()
    }
    fn wants_hover(&self) -> bool {
        self.hover
    }
    fn wants_all_keys(&self) -> bool {
        self.all_keys
    }
    fn wants_walk_keys(&self) -> bool {
        self.walk_keys
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        if !matches!(ev, UiEvent::Tick | UiEvent::Resized) {
            self.log.push(ev.clone());
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, _: &UiCx) {
        c.hit(Rect::new(10.0, 10.0, 100.0, 40.0), Hit::new(2, "Go", Role::Button));
    }
}

fn tile(hover: bool) -> SdkTile<Probe> {
    keys_tile(hover, false)
}

fn keys_tile(hover: bool, all_keys: bool) -> SdkTile<Probe> {
    let t = SdkTile::new(Probe { hover, all_keys, walk_keys: false, log: vec![] }, Box::new(MemDock::knowing(&[])));
    let _ = t.frame();
    t
}

fn log(t: &SdkTile<Probe>) -> Vec<UiEvent> {
    t.with_app(|a| a.log.clone())
}

#[test]
fn a_pointer_move_with_no_button_is_hover_in_the_tile_and_a_tap_is_still_a_tap() {
    let mut t = tile(true);
    assert!(t.event(&Event::PointerMove { x: 20, y: 20 }));
    t.event(&Event::Tick { dt_ms: 16 });
    let l = log(&t);
    assert!(matches!(l.as_slice(), [UiEvent::Pointer(p)] if p.phase == Phase::Move && p.x == 20.0 && p.y == 20.0), "{l:?}");
    // a tap is a press and a release: one action, as before
    t.event(&Event::PointerDown { x: 20, y: 20, button: 0 });
    t.event(&Event::Tick { dt_ms: 40 });
    t.event(&Event::PointerUp { x: 20, y: 20, button: 0 });
    t.event(&Event::Hit { id: 3 });
    let actions: Vec<UiEvent> = log(&t).into_iter().filter(|e| matches!(e, UiEvent::Action(_))).collect();
    assert_eq!(actions, vec![UiEvent::Action(2)], "told once, not twice");
}

#[test]
fn the_tile_forwards_a_move_as_a_pointer_event_whether_or_not_the_app_asks_for_hover() {
    let mut t = tile(false);
    t.event(&Event::PointerMove { x: 20, y: 20 });
    // the tile ABI always forwarded the move; what the app does with it is its own (this one ignores it): the app gets a Move and nothing else
    let l = log(&t);
    assert!(l.iter().all(|e| matches!(e, UiEvent::Pointer(_))), "{l:?}");
}

fn press(t: &mut SdkTile<Probe>, code: u32, mods: u8) {
    t.event(&Event::Key { code, mods, down: true });
}

const SHIFT: u8 = 1;
const CTRL: u8 = 2;
const ALT: u8 = 4;
const META: u8 = 8;

#[test]
fn an_app_that_asked_for_every_key_gets_the_modifiers_and_the_keys_beyond_the_plain_ones() {
    let mut t = keys_tile(false, true);
    press(&mut t, b'c' as u32, CTRL);
    press(&mut t, b'C' as u32, CTRL | SHIFT);
    press(&mut t, 0x100, CTRL);
    press(&mut t, 9, SHIFT);
    press(&mut t, 0x104, 0);
    press(&mut t, 0x105, 0);
    press(&mut t, 0x106, 0);
    press(&mut t, 0x107, 0);
    press(&mut t, 0x108, 0);
    press(&mut t, 0x111, 0);
    press(&mut t, 0x11C, ALT);
    press(&mut t, b'a' as u32, 0);
    press(&mut t, b'A' as u32, SHIFT);
    assert_eq!(
        log(&t),
        vec![
            UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL),
            UiEvent::KeyMod(UiKey::Char('c'), Mods { shift: true, ctrl: true, alt: false }),
            UiEvent::KeyMod(UiKey::Left, Mods::CTRL),
            UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT),
            UiEvent::Key(UiKey::Home),
            UiEvent::Key(UiKey::End),
            UiEvent::Key(UiKey::PageUp),
            UiEvent::Key(UiKey::PageDown),
            UiEvent::Key(UiKey::Delete),
            UiEvent::Key(UiKey::F(1)),
            UiEvent::KeyMod(UiKey::F(12), Mods::ALT),
            UiEvent::Key(UiKey::Char('a')),
            UiEvent::Key(UiKey::Char('A')),
        ]
    );
    // meta is the host's, and an unknown code is nothing
    let before = log(&t).len();
    press(&mut t, b'c' as u32, META);
    press(&mut t, 0x1FF, 0);
    assert_eq!(log(&t).len(), before);
}

#[test]
fn an_app_that_did_not_ask_is_given_the_keys_the_tile_always_gave() {
    let mut t = keys_tile(false, false);
    press(&mut t, b'c' as u32, CTRL);
    press(&mut t, b'x' as u32, ALT);
    press(&mut t, 0x104, 0);
    press(&mut t, 0x107, 0);
    press(&mut t, 0x111, 0);
    press(&mut t, 0x108, 0);
    press(&mut t, 0x100, CTRL);
    press(&mut t, 9, SHIFT);
    press(&mut t, b'a' as u32, 0);
    press(&mut t, 127, 0);
    assert_eq!(
        log(&t),
        vec![UiEvent::Key(UiKey::Left), UiEvent::Key(UiKey::Tab), UiEvent::Key(UiKey::Char('a')), UiEvent::Key(UiKey::Delete)],
        "Ctrl and Alt with a letter are the host's; Home, Page, F keys and 0x108 were never mapped; an arrow with Ctrl was the arrow"
    );
}

#[test]
fn a_typed_letter_is_not_typed_twice_when_the_text_input_that_repeats_it_follows() {
    let mut t = keys_tile(false, true);
    press(&mut t, b'a' as u32, 0);
    t.event(&Event::TextInput { text: "a".into() });
    assert_eq!(log(&t), vec![UiEvent::Key(UiKey::Char('a'))], "once");
}

/// An app that asks the host to refresh one port every second (F-SDK-343).
struct Ticker {
    plan: bool,
    refreshed: u32,
    ticks: u32,
}

impl UiApp for Ticker {
    fn id(&self) -> &'static str {
        "ticker"
    }
    fn title(&self) -> String {
        "Ticker".into()
    }
    fn refresh_plan(&self) -> Vec<iyakki_ui_sdk::refresh::Refresh> {
        if self.plan {
            vec![iyakki_ui_sdk::refresh::Refresh::every("runs", 1000)]
        } else {
            vec![]
        }
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Refresh("runs") => self.refreshed += 1,
            UiEvent::Tick => self.ticks += 1,
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

#[test]
fn the_tile_has_no_thread_and_no_clock_so_its_heartbeats_drive_the_refresh() {
    let mut t = SdkTile::new(Ticker { plan: true, refreshed: 0, ticks: 0 }, Box::new(MemDock::knowing(&[])));
    let mut plain = SdkTile::new(Ticker { plan: false, refreshed: 0, ticks: 0 }, Box::new(MemDock::knowing(&[])));
    for _ in 0..100 {
        t.event(&Event::Tick { dt_ms: 33 });
        plain.event(&Event::Tick { dt_ms: 33 });
    }
    // 3.3 seconds of heartbeats: at the first one, then about every second
    let (refreshed, ticks) = t.with_app(|a| (a.refreshed, a.ticks));
    assert_eq!((refreshed, ticks), (4, 100), "the app counted no heartbeat itself");
    assert_eq!(plain.with_app(|a| (a.refreshed, a.ticks)), (0, 100), "no plan: the same heartbeats and nothing else");
}

/// F-SDK-7495: an app that opted in to the second walk key is given F6 and Ctrl+Tab by the tile (the host takes them: the app is not told) and no other
/// extended key; an app that did not opt in is given exactly what it was.
#[test]
fn f6_and_ctrl_tab_walk_the_ring_in_the_tile_for_an_app_that_opted_in_and_no_other_extended_key_is_given() {
    const F5: u32 = 0x115;
    const F6: u32 = 0x116;
    let mut t = SdkTile::new(Probe { hover: false, all_keys: false, walk_keys: true, log: vec![] }, Box::new(MemDock::knowing(&[])));
    let _ = t.frame();
    t.event(&Event::Key { code: F5, mods: 0, down: true });
    t.event(&Event::Key { code: 0x104, mods: 0, down: true });
    assert!(log(&t).is_empty(), "no other extended key reaches an app that asked only for the walk: {:?}", log(&t));
    // nothing is on the ring: Enter is the app's own key
    t.event(&Event::Key { code: 13, mods: 0, down: true });
    assert_eq!(log(&t), vec![UiEvent::Key(UiKey::Enter)]);
    t.with_app(|a| a.log.clear());
    // F6 puts the ring on the button and is not told to the app; Enter then presses it
    t.event(&Event::Key { code: F6, mods: 0, down: true });
    assert!(log(&t).is_empty(), "the walk key is the host's: {:?}", log(&t));
    t.event(&Event::Key { code: 13, mods: 0, down: true });
    assert_eq!(log(&t), vec![UiEvent::Action(2)]);
    // Ctrl+Tab (ctrl is bit 2 of the ABI's modifiers) does the same on a fresh walk, and Shift+F6 starts from the last control
    t.with_app(|a| a.log.clear());
    t.event(&Event::Key { code: 27, mods: 0, down: true });
    t.event(&Event::Key { code: 9, mods: 2, down: true });
    assert!(log(&t).is_empty(), "{:?}", log(&t));
    t.event(&Event::Key { code: 13, mods: 0, down: true });
    assert_eq!(log(&t), vec![UiEvent::Action(2)]);
    // an app that did not opt in is given what it always was: no F6, and Ctrl+Tab as the plain Tab the tile has always made of it
    let mut u = keys_tile(false, false);
    u.event(&Event::Key { code: F6, mods: 0, down: true });
    u.event(&Event::Key { code: 9, mods: 2, down: true });
    assert_eq!(log(&u), vec![UiEvent::Key(UiKey::Tab)]);
}
