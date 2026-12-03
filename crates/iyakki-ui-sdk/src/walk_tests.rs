//! The keyboard walk over the named controls (F-SDK-284): an app that says `wants_walk` has Tab and Shift+Tab move a focus ring over its buttons, links and tabs,
//! Enter or Space use the focused one as a tap does, Esc takes the ring away first, and a text field keeps its keys.

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role};
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Mods, Phase, UiEvent, UiKey};
use crate::geom::Rect;
use crate::host::Host;
use crate::list::Op;
use crate::look::Look;

/// Three buttons (the middle one disabled), a link, a field and a pane-wide backdrop; it counts what it was told.
struct Walker {
    walk: bool,
    typing: bool,
    told: Vec<String>,
}

impl UiApp for Walker {
    fn id(&self) -> &'static str {
        "walker"
    }
    fn title(&self) -> String {
        "Walker".into()
    }
    fn wants_walk(&self) -> bool {
        self.walk
    }
    fn wants_keyboard(&self) -> bool {
        self.typing
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Action(a) => self.told.push(format!("action {a}")),
            UiEvent::Key(k) => self.told.push(format!("key {}", k.name())),
            UiEvent::KeyMod(k, _) => self.told.push(format!("keymod {}", k.name())),
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, _cx: &UiCx) {
        let (w, h) = c.size();
        c.hit(Rect::new(0.0, 0.0, w, h), Hit::new(99, "Dialog backdrop", Role::Button));
        c.hit(Rect::new(10.0, 10.0, 100.0, 40.0), Hit::new(1, "Stop", Role::Button));
        let mut off = Hit::new(2, "Approve", Role::Button);
        off.state = Hit::DISABLED;
        c.hit(Rect::new(10.0, 60.0, 100.0, 40.0), off);
        c.hit(Rect::new(10.0, 110.0, 100.0, 40.0), Hit::new(3, "Deny", Role::Button));
        c.hit(Rect::new(10.0, 160.0, 100.0, 40.0), Hit::new(4, "Help", Role::Link));
        c.hit(Rect::new(10.0, 210.0, 100.0, 40.0), Hit::new(5, "Name", Role::Field));
    }
}

fn host(walk: bool) -> Host<Walker> {
    let mut h = Host::new(Walker { walk, typing: false, told: Vec::new() }, Look::default(), Arrangement::single(400, 300), Box::new(MemDock::knowing(&["walker"])), Box::new(MemWallpaper::default()));
    h.record();
    h
}

fn key(h: &mut Host<Walker>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

#[test]
fn tab_walks_the_enabled_named_controls_in_the_order_they_are_drawn_and_wraps_and_never_stops_on_a_backdrop_a_field_or_a_disabled_one() {
    let mut h = host(true);
    assert_eq!(h.walk_name(), None);
    let mut seen = Vec::new();
    for _ in 0..5 {
        key(&mut h, UiKey::Tab);
        seen.push(h.walk_name().unwrap());
    }
    assert_eq!(seen, ["Stop", "Deny", "Help", "Stop", "Deny"], "Approve is disabled, Name is a field, the backdrop is the pane");
    assert!(h.app.told.is_empty(), "the app was not told a key the walk used: {:?}", h.app.told);
}

#[test]
fn shift_tab_walks_back_and_starts_at_the_last_control() {
    let mut h = host(true);
    h.event(&UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT));
    assert_eq!(h.walk_name().as_deref(), Some("Help"));
    h.event(&UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT));
    assert_eq!(h.walk_name().as_deref(), Some("Deny"));
    assert!(h.app.told.is_empty());
}

#[test]
fn enter_and_space_use_the_focused_control_like_a_tap_and_do_nothing_with_no_focus() {
    let mut h = host(true);
    // no focus yet: Enter and Space are the app's own keys
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.told, vec!["key enter"]);
    h.app.told.clear();
    key(&mut h, UiKey::Tab);
    key(&mut h, UiKey::Tab);
    key(&mut h, UiKey::Enter);
    key(&mut h, UiKey::Char(' '));
    assert_eq!(h.app.told, vec!["action 3", "action 3"], "Deny, once for Enter and once for Space, as a tap would tell it");
}

#[test]
fn esc_takes_the_ring_away_first_and_then_reaches_the_app() {
    let mut h = host(true);
    key(&mut h, UiKey::Tab);
    assert!(h.walk_name().is_some());
    key(&mut h, UiKey::Esc);
    assert_eq!(h.walk_name(), None);
    assert!(h.app.told.is_empty(), "the first Esc was the walk's");
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.told, vec!["key esc"], "the second one is the app's");
}

#[test]
fn a_pointer_press_takes_the_ring_away_and_a_text_field_keeps_its_keys() {
    let mut h = host(true);
    key(&mut h, UiKey::Tab);
    h.mouse(300.0, 250.0, Phase::Down, 0);
    h.mouse(300.0, 250.0, Phase::Up, 40);
    assert_eq!(h.walk_name(), None, "the person is using the pointer now");
    h.app.told.clear();
    h.app.typing = true;
    key(&mut h, UiKey::Tab);
    assert_eq!(h.walk_name(), None, "while a field has the keys the walk does not take Tab");
    assert_eq!(h.app.told, vec!["key tab"]);
}

#[test]
fn an_app_that_did_not_ask_for_the_walk_is_given_every_key_as_before() {
    let mut h = host(false);
    key(&mut h, UiKey::Tab);
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.told, vec!["key tab", "key enter"]);
    assert_eq!(h.walk_name(), None);
}

#[test]
fn the_focus_ring_is_drawn_around_the_focused_control_on_the_next_frame_and_nowhere_else() {
    let mut h = host(true);
    let plain = h.record();
    let rings = |l: &crate::list::DisplayList| l.ops.iter().filter(|o| matches!(o, Op::Outline(..))).count();
    assert_eq!(rings(&plain), 0);
    key(&mut h, UiKey::Tab);
    let walked = h.record();
    assert_eq!(rings(&walked), 1);
    let ring = walked.ops.iter().find_map(|o| if let Op::Outline(r, _, _, _) = o { Some(*r) } else { None }).unwrap();
    assert!(ring.x < 10.0 && ring.y < 10.0 && ring.x + ring.w > 110.0 && ring.y + ring.h > 50.0, "the ring is a little bigger than the Stop button: {ring:?}");
    assert!(ring.w < 130.0 && ring.h < 60.0, "and not much bigger: {ring:?}");
}
