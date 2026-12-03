// Tests of the Hands-off screen (F-IDE-41), written before the view, lane I 2026-12-02.
use crate::event::UiKey;
use crate::geom::Rect;
use crate::handsoff::*;
use crate::handsoffview::*;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

use std::cell::RefCell;
use std::rc::Rc;

struct Shared(Rc<RefCell<MemHandsOff>>);
impl HandsOffPort for Shared {
    fn state(&mut self) -> Result<HandsOffState, HandsOffError> {
        self.0.borrow_mut().state()
    }
    fn propose(&mut self, on: bool, s: &[String], ns: Option<&str>) -> Result<HandsOffAsk, HandsOffError> {
        self.0.borrow_mut().propose(on, s, ns)
    }
    fn decide(&mut self, c: &str, a: bool) -> Result<String, HandsOffError> {
        self.0.borrow_mut().decide(c, a)
    }
}

fn make(admin: bool, trusted: bool) -> (HandsOffView, Rc<RefCell<MemHandsOff>>) {
    let h = Rc::new(RefCell::new(MemHandsOff::new(admin, trusted, &["deploy-token", "registry-pass", "db-url"])));
    let mut v = HandsOffView::new(Box::new(Shared(h.clone())), 900);
    v.tick();
    (v, h)
}

fn draw(v: &mut HandsOffView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn act(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn has(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn ticking_names_and_apply_ask_first_and_only_allow_changes_anything() {
    let (mut v, h) = make(true, true);
    press(&mut v, 700.0, 700.0, false, 1.0, "Switch on");
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    v.action(act(&l, "Secret deploy-token"));
    v.action(act(&l, "Secret db-url"));
    assert_eq!(v.ticked(), ["deploy-token", "db-url"]);
    v.action(act(&l, "Apply"));
    assert!(v.question().is_some_and(|q| q.summary.contains("deploy-token, db-url") && q.summary.contains("shop-dev")), "{:?}", v.question());
    assert!(!h.borrow().state.on, "nothing changed yet");
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    v.action(act(&l, "Deny"));
    assert!(!h.borrow().state.on && v.question().is_none());
    press(&mut v, 700.0, 700.0, false, 1.0, "Apply");
    press(&mut v, 700.0, 700.0, false, 1.0, "Allow");
    assert!(h.borrow().state.on && h.borrow().state.secrets == ["deploy-token", "db-url"]);
    assert!(v.is_on() && v.note().is_some_and(|n| n.contains("is on")));
    // Off takes nothing else with it
    press(&mut v, 700.0, 700.0, false, 1.0, "Switch off");
    press(&mut v, 700.0, 700.0, false, 1.0, "Apply");
    assert!(v.key(UiKey::Char('y')));
    assert!(!v.is_on() && h.borrow().log.last().map(String::as_str) == Some("off"));
}

#[test]
fn a_person_who_is_not_an_administrator_sees_why_and_cannot_change_anything() {
    let (mut v, h) = make(false, true);
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("Only an administrator")));
    assert!(!has(&l, "Apply") && !has(&l, "Switch on"));
    v.action(900);
    v.action(901);
    assert!(h.borrow().log.is_empty() && v.question().is_none());
}

#[test]
fn a_computer_that_is_not_trusted_refuses_to_switch_on_in_words() {
    let (mut v, _h) = make(true, false);
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("not a trusted dev computer")));
    v.action(act(&l, "Switch on"));
    press(&mut v, 700.0, 700.0, false, 1.0, "Apply");
    assert!(v.error().is_some_and(|e| e.contains("trusted dev computer")), "{:?}", v.error());
    assert!(v.question().is_none());
}

#[test]
fn only_a_developer_namespace_is_accepted_and_only_names_from_the_vault() {
    let mut m = MemHandsOff::new(true, true, &["a"]);
    assert!(m.propose(true, &["not-in-vault".into()], None).unwrap_err().sentence().contains("not a secret in the vault"));
    for bad in ["default", "kube-system", "iyakki-core", "prod", "-x-dev", "Shop-dev"] {
        assert!(m.propose(true, &[], Some(bad)).is_err(), "{bad}");
    }
    assert!(m.propose(true, &["a".into()], Some("dev-mac")).is_ok());
    assert!(m.propose(false, &["a".into()], None).is_err(), "off takes nothing else");
    let many: Vec<String> = (0..33).map(|i| format!("s{i}")).collect();
    assert!(m.propose(true, &many, None).is_err());
}

#[test]
fn the_namespace_can_be_typed_and_a_missing_core_is_one_sentence() {
    let (mut v, _h) = make(true, true);
    press(&mut v, 700.0, 700.0, false, 1.0, "Switch on");
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    v.action(act(&l, "Namespace"));
    assert!(v.wants_keyboard());
    for _ in 0..8 {
        v.key(UiKey::Backspace);
    }
    v.text("dev-mac");
    v.key(UiKey::Enter);
    press(&mut v, 700.0, 700.0, false, 1.0, "Apply");
    assert!(v.question().is_some_and(|q| q.summary.contains("dev-mac")), "{:?}", v.question());
    let mut u = HandsOffView::new(Box::new(MemHandsOff::unavailable()), 0);
    u.tick();
    u.tick();
    assert_eq!(u.error(), Some("Hands-off settings are not available here."));
}

#[test]
fn every_control_has_a_name_stays_inside_the_area_and_is_big_enough_at_every_size() {
    for (w, h, touch, scale) in [(320.0f32, 480.0f32, true, 1.0f32), (400.0, 300.0, false, 1.0), (900.0, 700.0, false, 1.5), (320.0, 480.0, true, 2.0), (800.0, 600.0, false, 3.0)] {
        let (mut v, _h) = make(true, true);
        press(&mut v, w, h, touch, scale, "Switch on");
        let m = Metrics::new(w, h, 1.0, scale, touch);
        let l = draw(&mut v, w, h, touch, scale);
        let mut seen = 0;
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                seen += 1;
                assert!(!hit.name.is_empty() && v.owns(hit.action));
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{} outside at {w}x{h}: {r:?}", hit.name);
                assert!(r.h >= m.min_target() - 0.5, "{} too low at {w}x{h}", hit.name);
            }
        }
        assert!(seen >= 2, "{w}x{h}");
    }
}

/// Draws, finds the control by its name and presses it (one borrow at a time).
fn press(v: &mut HandsOffView, w: f32, h: f32, touch: bool, scale: f32, name: &str) {
    let l = draw(v, w, h, touch, scale);
    let a = act(&l, name);
    v.action(a);
}
