//! F-SDK-7495: Ctrl+Tab and F6 as the second keyboard-walk key (`UiApp::wants_walk_keys`): they work while a text field has the keyboard, the app is never told
//! them, and an app that did not opt in is given every key as before.
use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role};
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Mods, Phase, UiEvent, UiKey};
use crate::geom::Rect;
use crate::host::{second_walk_key, Host};
use crate::look::Look;

struct Screen {
    opted: bool,
    tab_walk: bool,
    typing: bool,
    told: Vec<String>,
}

impl UiApp for Screen {
    fn id(&self) -> &'static str {
        "second-walk"
    }
    fn title(&self) -> String {
        "Second walk".into()
    }
    fn wants_walk_keys(&self) -> bool {
        self.opted
    }
    fn wants_walk(&self) -> bool {
        self.tab_walk
    }
    fn wants_keyboard(&self) -> bool {
        self.typing
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Action(a) => self.told.push(format!("action {a}")),
            UiEvent::Key(k) => self.told.push(format!("key {}", k.name())),
            UiEvent::KeyMod(k, m) => self.told.push(format!("keymod {} {}", k.name(), m.text())),
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, _cx: &UiCx) {
        let (w, h) = c.size();
        c.hit(Rect::new(0.0, 0.0, w, h), Hit::new(99, "Backdrop", Role::Button));
        c.hit(Rect::new(10.0, 10.0, 100.0, 40.0), Hit::new(1, "Send", Role::Button));
        c.hit(Rect::new(10.0, 60.0, 100.0, 40.0), Hit::new(2, "Clear", Role::Button));
        c.hit(Rect::new(10.0, 110.0, 100.0, 40.0), Hit::new(3, "Help", Role::Link));
        c.hit(Rect::new(10.0, 160.0, 100.0, 40.0), Hit::new(4, "Message", Role::Field));
    }
}

fn host(opted: bool, typing: bool) -> Host<Screen> {
    let mut h = Host::new(Screen { opted, tab_walk: false, typing, told: Vec::new() }, Look::default(), Arrangement::single(400, 300), Box::new(MemDock::knowing(&["second-walk"])), Box::new(MemWallpaper::default()));
    h.record();
    h
}

#[test]
fn f6_and_ctrl_tab_walk_the_controls_forward_and_shift_walks_back_even_while_a_field_has_the_keyboard() {
    let mut h = host(true, true);
    let mut seen = Vec::new();
    for _ in 0..4 {
        h.key(UiKey::F(6), Mods::NONE);
        seen.push(h.walk_name().unwrap());
    }
    assert_eq!(seen, ["Send", "Clear", "Help", "Send"], "the backdrop is the pane and the field is not a button");
    h.key(UiKey::Tab, Mods { ctrl: true, ..Mods::NONE });
    assert_eq!(h.walk_name().as_deref(), Some("Clear"));
    h.key(UiKey::F(6), Mods::SHIFT);
    assert_eq!(h.walk_name().as_deref(), Some("Send"));
    h.key(UiKey::Tab, Mods { ctrl: true, shift: true, alt: false });
    assert_eq!(h.walk_name().as_deref(), Some("Help"), "Shift+Ctrl+Tab goes back and wraps");
    assert!(h.app.told.is_empty(), "the app was told {:?}", h.app.told);
}

#[test]
fn with_the_ring_on_enter_uses_the_control_and_esc_takes_it_away_while_space_and_tab_stay_the_fields() {
    let mut h = host(true, true);
    h.key(UiKey::F(6), Mods::NONE);
    h.key(UiKey::F(6), Mods::NONE);
    h.event(&UiEvent::Key(UiKey::Char(' ')));
    h.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(h.app.told, vec!["key char", "key tab"], "typing is the field's");
    h.app.told.clear();
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.told, vec!["action 2"], "Enter pressed Clear, as a tap would tell it");
    h.app.told.clear();
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.walk_name(), None);
    assert!(h.app.told.is_empty(), "the first Esc was the walk's");
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.app.told, vec!["key esc"]);
    // with no ring Enter is the field's own
    h.app.told.clear();
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.told, vec!["key enter"]);
}

#[test]
fn a_pointer_press_takes_the_ring_away_and_no_other_extended_key_is_given_to_an_app_that_only_asked_for_the_walk() {
    let mut h = host(true, false);
    h.key(UiKey::F(6), Mods::NONE);
    assert!(h.walk_name().is_some());
    h.mouse(300.0, 250.0, Phase::Down, 0);
    h.mouse(300.0, 250.0, Phase::Up, 40);
    assert_eq!(h.walk_name(), None);
    h.app.told.clear();
    for k in [UiKey::F(5), UiKey::F(7), UiKey::Home, UiKey::PageDown] {
        h.key(k, Mods::NONE);
    }
    h.key(UiKey::Char('a'), Mods::CTRL);
    h.key(UiKey::Tab, Mods::ALT);
    assert!(h.app.told.is_empty(), "the walk opt-in gives no other extended key, got {:?}", h.app.told);
    h.key(UiKey::Char('x'), Mods::NONE);
    assert_eq!(h.app.told, vec!["key char"], "a plain key is still the app's");
}

#[test]
fn an_app_that_did_not_opt_in_is_given_what_it_always_was_and_f6_is_dropped_for_it() {
    let mut h = host(false, false);
    h.key(UiKey::F(6), Mods::NONE);
    h.key(UiKey::Tab, Mods::CTRL);
    assert_eq!(h.walk_name(), None);
    assert!(h.app.told.is_empty(), "an app without the opt-in is never given F6 or Ctrl+Tab by the one gate");
}

#[test]
fn an_app_with_the_tab_walk_keeps_it_and_both_walks_share_one_ring() {
    let mut h = host(true, false);
    h.app.tab_walk = true;
    h.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(h.walk_name().as_deref(), Some("Send"));
    h.key(UiKey::F(6), Mods::NONE);
    assert_eq!(h.walk_name().as_deref(), Some("Clear"));
    h.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(h.walk_name().as_deref(), Some("Help"));
    assert!(h.app.told.is_empty());
}

#[test]
fn the_second_key_is_f6_or_ctrl_tab_and_nothing_else() {
    assert_eq!(second_walk_key(UiKey::F(6), Mods::NONE), Some(false));
    assert_eq!(second_walk_key(UiKey::F(6), Mods::SHIFT), Some(true));
    assert_eq!(second_walk_key(UiKey::Tab, Mods::CTRL), Some(false));
    assert_eq!(second_walk_key(UiKey::Tab, Mods { ctrl: true, shift: true, alt: false }), Some(true));
    for (k, m) in [(UiKey::Tab, Mods::NONE), (UiKey::Tab, Mods::SHIFT), (UiKey::F(5), Mods::NONE), (UiKey::F(6), Mods::CTRL), (UiKey::F(6), Mods::ALT), (UiKey::Tab, Mods::ALT), (UiKey::Char('6'), Mods::CTRL)] {
        assert_eq!(second_walk_key(k, m), None, "{k:?} {m:?}");
    }
}

#[test]
fn the_shared_check_passes_for_an_app_that_opted_in() {
    crate::walktest::assert_second_key_walk(&mut host(true, true));
    crate::walktest::assert_second_key_walk(&mut host(true, false));
}
