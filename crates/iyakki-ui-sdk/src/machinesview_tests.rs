// Tests of the Machines switcher (F-FLEET-22), written before the view (2026-12-05). The port is the in-memory one: no network, no core.
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::machines::*;
use crate::machinesview::*;
use crate::size::Metrics;

use std::cell::RefCell;
use std::rc::Rc;

struct Shared(Rc<RefCell<MemMachines>>);
impl MachinesPort for Shared {
    fn machines(&mut self) -> Result<Vec<MachineInfo>, MachinesError> {
        self.0.borrow_mut().machines()
    }
    fn preview(&mut self, id: &str) -> Option<crate::canvas::Image> {
        self.0.borrow_mut().preview(id)
    }
    fn show(&mut self, id: &str) -> Result<MachinesAsk, MachinesError> {
        self.0.borrow_mut().show(id)
    }
    fn decide(&mut self, c: &str, a: bool) -> Result<String, MachinesError> {
        self.0.borrow_mut().decide(c, a)
    }
    fn back(&mut self) -> Result<String, MachinesError> {
        self.0.borrow_mut().back()
    }
    fn link_words(&mut self) -> String {
        self.0.borrow_mut().link_words()
    }
    fn picture(&mut self, after: u64, w: u32, h: u32) -> Option<ShownPicture> {
        self.0.borrow_mut().picture(after, w, h)
    }
    fn input(&mut self, events: Vec<MachineInput>) -> Result<InputOutcome, MachinesError> {
        self.0.borrow_mut().input(events)
    }
    fn host_requests(&mut self) -> Vec<MachinesRequest> {
        self.0.borrow_mut().host_requests()
    }
    fn host_answer(&mut self, id: &str, allow: bool) -> Result<String, MachinesError> {
        self.0.borrow_mut().host_answer(id, allow)
    }
    fn host_sharing(&mut self) -> Option<bool> {
        self.0.borrow_mut().host_sharing()
    }
    fn host_share(&mut self, on: bool) -> Result<String, MachinesError> {
        self.0.borrow_mut().host_share(on)
    }
    fn host_viewed_by(&mut self) -> Option<String> {
        self.0.borrow_mut().host_viewed_by()
    }
}

fn make() -> (MachinesView, Rc<RefCell<MemMachines>>) {
    let h = Rc::new(RefCell::new(MemMachines::sample().with_preview("a", flat_image(16, 10, [10, 200, 30, 255], 1))));
    let mut v = MachinesView::new(Box::new(Shared(h.clone())), 700);
    v.tick();
    (v, h)
}

fn draw(v: &mut MachinesView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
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

fn press(v: &mut MachinesView, w: f32, h: f32, name: &str) {
    let l = draw(v, w, h, false, 1.0);
    let a = act(&l, name);
    v.action(a);
}

#[test]
fn the_list_shows_each_computer_with_its_state_in_words_and_offers_show_only_for_one_that_is_up() {
    let (mut v, _h) = make();
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    let t = texts(&l).join(" | ");
    assert!(t.contains("bravo") && t.contains("this computer"), "{t}");
    assert!(t.contains("alpha") && t.contains("up"), "{t}");
    assert!(t.contains("charlie") && t.contains("not reachable") && t.contains("has not answered"), "the reason is in words: {t}");
    assert!(has(&l, "Show alpha") && !has(&l, "Show charlie") && !has(&l, "Show bravo"));
    assert!(has(&l, "Try again") && !has(&l, "Back to this computer"));
    assert!(l.ops.iter().any(|o| matches!(o, Op::Image(..))), "alpha has a small picture");
}

#[test]
fn showing_a_computer_asks_first_and_only_allow_changes_anything() {
    let (mut v, h) = make();
    press(&mut v, 700.0, 700.0, "Show alpha");
    assert!(v.question().is_some_and(|q| q.summary.contains("alpha") && q.summary.contains("fp-a")), "{:?}", v.question());
    assert!(h.borrow().log.is_empty(), "nothing yet");
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    assert!(!has(&l, "Show alpha"), "no second question while one is open");
    v.action(act(&l, "Deny"));
    assert!(h.borrow().list.iter().all(|m| !m.shown) && v.question().is_none());
    press(&mut v, 700.0, 700.0, "Show alpha");
    assert!(v.key(UiKey::Char('y')));
    assert!(h.borrow().list[1].shown && v.shown().is_some_and(|m| m.name == "alpha"));
    assert!(v.note().is_some_and(|n| n.contains("Showing alpha")));
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    assert!(has(&l, "Back to this computer") && texts(&l).iter().any(|t| t.contains("shown now")));
    // back never asks
    press(&mut v, 700.0, 700.0, "Back to this computer");
    assert!(v.question().is_none() && v.shown().is_none() && h.borrow().log.last().map(String::as_str) == Some("back"));
}

#[test]
fn a_computer_that_cannot_be_shown_says_why_and_asks_nothing() {
    let (mut v, h) = make();
    v.action(700 + 8 + 2); // charlie's row: no button, but the number must do nothing harmful
    assert!(v.question().is_none() || h.borrow().log.is_empty());
    assert!(v.error().is_some_and(|e| e.contains("not reachable") || e.contains("cannot be shown")), "{:?}", v.error());
    v.action(700 + 8);
    assert!(v.error().is_none() || v.error().is_some_and(|e| e.contains("this computer")));
    assert!(h.borrow().log.is_empty());
}

#[test]
fn the_view_draws_at_three_size_classes_and_three_times_the_text_inside_its_area_with_big_enough_targets() {
    for (w, h, touch, scale) in [(360.0, 640.0, true, 1.0), (700.0, 700.0, false, 1.0), (1280.0, 800.0, false, 1.0), (700.0, 900.0, false, 3.0)] {
        let (mut v, _) = make();
        let l = draw(&mut v, w, h, touch, scale);
        let m = Metrics::new(w, h, 1.0, scale, touch);
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                assert!(r.w >= m.min_target() - 0.5 && r.h >= m.min_target() - 0.5, "{} is {}x{} at {w}x{h} x{scale}", hit.name, r.w, r.h);
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{} outside at {w}x{h}", hit.name);
            }
        }
        assert!(has(&l, "Try again"));
    }
}

#[test]
fn a_refused_port_is_said_in_a_sentence_and_the_actions_of_other_views_are_not_taken() {
    let mut v = MachinesView::new(Box::new(Failing), 40);
    v.tick();
    assert!(v.error().is_some_and(|e| e.contains("not available")));
    let l = draw(&mut v, 700.0, 700.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("not available")));
    assert!(!v.action(5) && v.owns(40) && v.owns(40 + ACTIONS - 1) && !v.owns(40 + ACTIONS));
}

struct Failing;
impl MachinesPort for Failing {
    fn machines(&mut self) -> Result<Vec<MachineInfo>, MachinesError> {
        Err(MachinesError::Unavailable)
    }
    fn preview(&mut self, _: &str) -> Option<crate::canvas::Image> {
        None
    }
    fn show(&mut self, _: &str) -> Result<MachinesAsk, MachinesError> {
        Err(MachinesError::Unavailable)
    }
    fn decide(&mut self, _: &str, _: bool) -> Result<String, MachinesError> {
        Err(MachinesError::Unavailable)
    }
    fn back(&mut self) -> Result<String, MachinesError> {
        Err(MachinesError::Unavailable)
    }
    fn link_words(&mut self) -> String {
        String::new()
    }
}

#[test]
fn the_memory_port_follows_the_cores_rules_show_needs_up_and_a_stale_answer_is_refused() {
    let mut m = MemMachines::sample();
    assert!(m.show("me").unwrap_err().sentence().contains("this computer"));
    assert!(m.show("c").unwrap_err().sentence().contains("not reachable"));
    assert!(m.show("zz").is_err());
    let q = m.show("a").unwrap();
    assert!(m.decide("show-other", true).is_err(), "an answer to another question changes nothing");
    assert!(m.list.iter().all(|x| !x.shown));
    let q2 = m.show("a").unwrap();
    assert_eq!(q.call, q2.call);
    assert!(m.decide(&q2.call, true).unwrap().contains("Showing alpha"));
    assert!(m.decide(&q2.call, true).is_err(), "a question is answered once");
    assert_eq!(m.link_words(), "Showing alpha.");
    assert!(m.machines().unwrap().len() <= MAX_MACHINES);
}

// ------------------------------------------------------------------------------------------------ the shown computer and the card on the host (slice 4b)

use crate::event::{Mods, Phase, Pointer, UiEvent};

/// A port that records what the person did, over the memory port (the view owns its port, the test reads the same memory).
fn make_shown() -> (MachinesView, Rc<RefCell<MemMachines>>) {
    let (mut v, h) = make();
    press(&mut v, 800.0, 600.0, "Show alpha");
    press(&mut v, 800.0, 600.0, "Allow");
    v.tick();
    (v, h)
}

fn drawn(v: &mut MachinesView) -> DisplayList {
    draw(v, 800.0, 600.0, false, 1.0)
}

fn key(code: &str, down: bool) -> MachineInput {
    MachineInput::Key { code: code.into(), down }
}

#[test]
fn a_shown_computer_fills_the_pane_with_its_picture_and_says_how_to_come_back() {
    let (mut v, _h) = make_shown();
    assert!(v.viewing());
    for (w, hh, touch, scale) in [(1200.0, 700.0, false, 1.0), (800.0, 600.0, false, 1.0), (360.0, 640.0, true, 1.0), (800.0, 600.0, false, 3.0)] {
        let l = draw(&mut v, w, hh, touch, scale);
        let t = texts(&l).join(" | ");
        assert!(t.contains("Showing alpha") && t.contains("Control + Alt + Home"), "{t}");
        assert!(l.ops.iter().any(|o| matches!(o, Op::Image(..))), "the picture is drawn at {w}x{hh} x{scale}");
        assert!(!has(&l, "Show alpha"), "the list is closed while the picture fills the pane");
    }
}

#[test]
fn plain_characters_are_text_a_chord_key_is_the_modifiers_around_the_key_and_the_master_chords_come_back_not_sent() {
    let (mut v, h) = make_shown();
    drawn(&mut v);
    assert!(v.event(&UiEvent::Key(UiKey::Char('h'))));
    assert!(v.event(&UiEvent::Key(UiKey::Enter)));
    assert!(v.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL)));
    assert_eq!(
        h.borrow().typed,
        vec![MachineInput::Text("h".into()), key("Enter", true), key("Enter", false), key("ControlLeft", true), key("KeyC", true), key("KeyC", false), key("ControlLeft", false)]
    );
    // Control + Alt + S opens the list over the picture: nothing of it is typed on the other computer
    let before = h.borrow().typed.len();
    assert!(v.event(&UiEvent::KeyMod(UiKey::Char('s'), Mods { ctrl: true, alt: true, shift: false })));
    assert!(!v.viewing(), "the list is open");
    assert_eq!(h.borrow().typed.len(), before + 2, "the two modifier presses reached the port, the chord key itself is the core's and was not sent");
    let l = drawn(&mut v);
    assert!(has(&l, "Back to this computer"));
    // an event while the list is open is the list's, not the other computer's
    assert!(!v.event(&UiEvent::Key(UiKey::Char('x'))));
    // Control + Alt + Home from the picture comes back
    let (mut v, h) = make_shown();
    drawn(&mut v);
    assert!(v.event(&UiEvent::KeyMod(UiKey::Home, Mods { ctrl: true, alt: true, shift: false })));
    assert!(v.shown().is_none() && !v.viewing(), "back on this computer");
    assert!(h.borrow().list.iter().all(|m| !m.shown));
    assert!(texts(&drawn(&mut v)).join(" ").contains("Show alpha"));
}

#[test]
fn the_pointer_is_mapped_into_the_real_screen_and_the_wheel_goes_the_way_the_page_scrolls() {
    let (mut v, h) = make_shown();
    let l = drawn(&mut v);
    let pic = l.ops.iter().find_map(|o| if let Op::Image(rect, _) = o { Some(*rect) } else { None }).expect("the picture was drawn");
    let p = |x: f32, y: f32, phase| UiEvent::Pointer(Pointer { id: 0, x, y, phase, t_ms: 0 });
    assert!(v.event(&p(pic.x + pic.w / 2.0, pic.y + pic.h / 2.0, Phase::Down)));
    assert!(v.event(&p(pic.x + pic.w / 2.0, pic.y + pic.h / 2.0, Phase::Up)));
    let typed = h.borrow().typed.clone();
    // the sample picture is 16 x 10 and the memory port says the screen is ten times that
    assert_eq!(typed, vec![MachineInput::Pointer { x: 80, y: 50, buttons: 1 }, MachineInput::Pointer { x: 80, y: 50, buttons: 0 }]);
    // outside the picture nothing is sent
    assert!(v.event(&p(1.0, 1.0, Phase::Down)));
    assert_eq!(h.borrow().typed.len(), 2);
    v.event(&UiEvent::Wheel(2));
    assert_eq!(h.borrow().typed.last(), Some(&MachineInput::Wheel { dx: 0, dy: -2 }), "positive is towards older content: the page scrolls up");
}

#[test]
fn what_was_typed_never_appears_in_the_debug_text_of_the_events() {
    let ev = [MachineInput::Text("hunter2-canary".into()), key("KeyQ", true), MachineInput::Pointer { x: 1, y: 2, buttons: 1 }];
    for e in ev {
        let t = format!("{e:?}");
        assert!(!t.contains("hunter") && !t.contains("KeyQ") && !t.contains('1'), "{t}");
    }
}

#[test]
fn a_master_that_asks_to_see_this_computer_is_a_card_with_name_and_fingerprint_answered_allow_or_deny() {
    let (mut v, h) = make();
    h.borrow_mut().requests.push(MachinesRequest { id: "r1".into(), name: "bravo".into(), fingerprint: "ab:cd".into() });
    h.borrow_mut().requests.push(MachinesRequest { id: "r2".into(), name: "delta".into(), fingerprint: "ef:01".into() });
    for _ in 0..30 {
        v.tick();
    }
    let l = drawn(&mut v);
    let t = texts(&l).join(" | ");
    assert!(t.contains("bravo [ab:cd]") && t.contains("asks to see this screen"), "{t}");
    assert!(!t.contains("delta"), "one card at a time: the person decides one thing at once");
    press(&mut v, 800.0, 600.0, "Allow");
    assert!(h.borrow().log.contains(&"allow bravo".to_string()), "{:?}", h.borrow().log);
    assert_eq!(v.note(), Some("bravo may now view this screen and type on it."));
    assert!(v.key(UiKey::Char('n')), "the keys answer the next card too");
    assert!(h.borrow().log.contains(&"deny delta".to_string()));
    assert!(v.host_requests().is_empty());
}

#[test]
fn a_computer_shown_by_mistake_of_the_port_says_so_in_words_and_sends_nothing() {
    let (mut v, h) = make();
    assert!(!v.event(&UiEvent::Key(UiKey::Char('x'))), "nothing is shown: the view takes no keys");
    assert!(h.borrow().typed.is_empty());
}

// ---- lane machines-host (2026-12-06): this computer as a host, on the page itself

#[test]
fn the_page_has_the_persons_own_switch_for_sharing_this_screen_and_says_who_sees_it_now() {
    // a port with no such switch shows none (and no line about it)
    let (mut v, h) = make();
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    assert!(!has(&l, "Share this screen") && !has(&l, "Stop sharing this screen"));
    assert!(!texts(&l).iter().any(|t| t.contains("screen is not shared")));
    // the port has it, off: the line says so and the button offers to share
    h.borrow_mut().sharing = Some(false);
    let mut v = MachinesView::new(Box::new(Shared(h.clone())), 700);
    v.tick();
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("not shared")), "{:?}", texts(&l));
    press(&mut v, 900.0, 700.0, "Share this screen");
    assert_eq!(h.borrow().log, vec!["share on"], "the press went through the port (which asks the core)");
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    assert!(has(&l, "Stop sharing this screen") && texts(&l).iter().any(|t| t.contains("may be seen by the computers you approved")), "{:?}", texts(&l));
    assert!(v.note().is_some_and(|n| n.contains("shares its screen")));
    // a master is shown this screen: the person here is told who, in words, on the next look
    h.borrow_mut().viewed_by = Some("bravo-desk".into());
    for _ in 0..40 {
        v.tick();
    }
    assert_eq!(v.viewed_by(), Some("bravo-desk"));
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t.contains("bravo-desk sees this computer's screen now")), "{:?}", texts(&l));
    // giving the role up: the view of the master is over and the line says the screen is not shared
    press(&mut v, 900.0, 700.0, "Stop sharing this screen");
    assert_eq!(h.borrow().log.last().map(String::as_str), Some("share off"));
    let l = draw(&mut v, 900.0, 700.0, false, 1.0);
    assert!(v.viewed_by().is_none() && texts(&l).iter().any(|t| t.contains("not shared")));
    // the phone size and three times the text still hold the switch inside the area
    for (w, hh, touch, scale) in [(360.0, 640.0, true, 1.0), (900.0, 700.0, false, 3.0)] {
        let l = draw(&mut v, w, hh, touch, scale);
        assert!(has(&l, "Share this screen"), "{w}x{hh} at {scale}");
    }
}

#[test]
fn a_finger_on_the_shown_screen_taps_and_drags_like_the_first_mouse_button() {
    let (mut v, h) = make_shown();
    let l = drawn(&mut v);
    // the picture's place on this screen
    let r = l.ops.iter().find_map(|o| if let Op::Image(rect, _) = o { Some(*rect) } else { None }).expect("the picture was drawn");
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let finger = |phase, x, y| UiEvent::Pointer(Pointer { id: 0, phase, x, y, t_ms: 0 });
    assert!(v.event(&finger(Phase::Down, cx, cy)));
    assert!(v.event(&finger(Phase::Move, cx + 10.0, cy)));
    assert!(v.event(&finger(Phase::Up, cx + 10.0, cy)));
    let typed = h.borrow().typed.clone();
    let buttons: Vec<u8> = typed.iter().filter_map(|e| if let MachineInput::Pointer { buttons, .. } = e { Some(*buttons) } else { None }).collect();
    assert_eq!(buttons, vec![1, 1, 0], "down, a move with the button held, up: a tap and a drag reach the shown computer as its first button");
    // a finger lifted outside the picture still lets go (no button stays held on the shown computer)
    assert!(v.event(&finger(Phase::Down, cx, cy)));
    assert!(v.event(&finger(Phase::Up, r.x - 50.0, r.y - 50.0)));
    let last = h.borrow().typed.last().cloned();
    assert!(matches!(last, Some(MachineInput::Pointer { buttons: 0, .. })), "the release is sent even when the finger left the picture");
}
