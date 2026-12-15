//! The Machines app (F-FLEET-33): the SDK's `MachinesView` as an app of its own, driven through the SDK host over the in-memory port. The core-backed port
//! and the hubs are tested where they live (`iyakki-apps` `machines_port`, `iyakki-agent` `fleettools_machines`).

use std::cell::RefCell;
use std::rc::Rc;

use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, Phase, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::machines::*;

use super::*;

struct Shared(Rc<RefCell<MemMachines>>);
impl MachinesPort for Shared {
    fn machines(&mut self) -> Result<Vec<MachineInfo>, MachinesError> {
        self.0.borrow_mut().machines()
    }
    fn preview(&mut self, id: &str) -> Option<Image> {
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
    fn input(&mut self, e: Vec<MachineInput>) -> Result<InputOutcome, MachinesError> {
        self.0.borrow_mut().input(e)
    }
    fn host_requests(&mut self) -> Vec<MachinesRequest> {
        self.0.borrow_mut().host_requests()
    }
    fn host_answer(&mut self, id: &str, allow: bool) -> Result<String, MachinesError> {
        self.0.borrow_mut().host_answer(id, allow)
    }
}

fn host(w: u32, h: u32) -> (Host<MachinesApp>, Rc<RefCell<MemMachines>>) {
    let pic = Image { format: ImageFormat::Rgba, width: 16, height: 10, seq: 1, data: std::sync::Arc::new([10u8, 200, 30, 255].repeat(160)) };
    let m = Rc::new(RefCell::new(MemMachines::sample().with_preview("a", pic)));
    (Host::new(MachinesApp::new(Box::new(Shared(m.clone()))), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), m)
}

fn centre(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with(name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<MachinesApp>, name: &str) {
    let l = h.record();
    let (x, y) = centre(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_app_is_named_machines_and_the_hint_says_how_to_come_back_and_open_the_list() {
    let a = MachinesApp::empty();
    assert_eq!((a.id(), a.title().as_str()), ("machines", "Machines"));
    assert!(a.hint().contains("Control + Alt + Home") && a.hint().contains("Control + Alt + S"), "{}", a.hint());
    assert!(a.help().iter().any(|l| l.contains("Control + Alt + Home")));
}

#[test]
fn the_list_is_drawn_and_a_person_shows_a_computer_types_on_it_and_comes_back_with_the_chord() {
    let (mut h, m) = host(900, 600);
    let l = h.record();
    assert!(l.ops.iter().any(|o| matches!(o, Op::Text { text, .. } if text.contains("alpha"))), "the list names the other computer");
    h.tick(10);
    tap(&mut h, "Show alpha");
    tap(&mut h, "Allow");
    h.tick(20);
    h.record();
    assert!(m.borrow().list.iter().any(|x| x.shown), "the computer is shown");
    assert!(h.wants_all_keys() && h.wants_pointer(), "while it is shown, every key and the pointer are its");
    h.key(UiKey::Char('x'), Mods::NONE);
    h.key(UiKey::Esc, Mods::NONE);
    assert_eq!(m.borrow().typed.first(), Some(&MachineInput::Text("x".into())));
    assert!(m.borrow().typed.iter().any(|e| matches!(e, MachineInput::Key { code, down: true } if code == "Escape")), "Esc is the shown computer's, it does not leave the app");
    h.key(UiKey::Home, Mods { ctrl: true, alt: true, shift: false });
    assert!(m.borrow().list.iter().all(|x| !x.shown));
    assert!(!h.wants_all_keys());
    assert!(!m.borrow().typed.iter().any(|e| matches!(e, MachineInput::Key { code, .. } if code == "Home")), "the keys of the chord are not typed there");
}

#[test]
fn a_finger_on_the_shown_screen_is_the_pointer_and_the_app_asks_for_touch_and_hover() {
    let (h, _) = host(900, 600);
    assert!(h.app.wants_touch(), "a touch screen drives the shown computer");
    assert!(h.app.wants_hover());
    assert!(h.app.wants_walk(), "the buttons are reached by the keyboard walk while no computer is shown");
}

#[test]
fn esc_with_no_computer_shown_leaves_the_app() {
    let (mut h, _) = host(900, 600);
    h.record();
    assert_eq!(h.key(UiKey::Esc, Mods::NONE), Flow::Back, "Esc on the list goes back");
}

#[test]
fn the_card_of_a_master_that_asks_to_see_this_computer_is_answered_in_the_app() {
    let (mut h, m) = host(900, 600);
    m.borrow_mut().requests.push(MachinesRequest { id: "r".into(), name: "bravo".into(), fingerprint: "ab:cd".into() });
    h.tick(40);
    let l = h.record();
    assert!(l.ops.iter().any(|o| matches!(o, Op::Text { text, .. } if text.contains("bravo [ab:cd]"))));
    tap(&mut h, "Allow");
    assert!(m.borrow().log.contains(&"allow bravo".to_string()));
}

#[test]
fn the_app_draws_at_three_sizes_inside_its_area() {
    for (w, hh) in [(360u32, 640u32), (900, 600), (1600, 900)] {
        let (mut h, _) = host(w, hh);
        let l = h.record();
        assert!(l.ops.iter().all(|o| !matches!(o, Op::Hit(r, _) if r.x + r.w > w as f32 + 1.0 || r.y + r.h > hh as f32 + 1.0)), "{w}x{hh}");
    }
}

#[test]
fn open_item_tab_machines_is_taken_and_any_other_item_does_nothing() {
    let (mut h, _) = host(900, 600);
    h.app.open_item("tab:machines");
    h.app.open_item("whatever");
    assert!(h.record().ops.len() > 3);
}

#[test]
fn the_chord_from_the_shell_opens_the_list_over_the_shown_computer_and_types_nothing_there() {
    let (mut h, m) = host(900, 600);
    h.tick(10);
    tap(&mut h, "Show alpha");
    tap(&mut h, "Allow");
    h.tick(20);
    h.record();
    assert!(h.wants_all_keys(), "a computer is shown");
    // the shell takes Control + Alt + S before any app and tells the app with this item
    h.app.open_item("chord:machines");
    h.tick(30);
    h.record();
    assert!(!h.wants_all_keys(), "the list is open over the picture: the keys are this computer's again");
    assert!(!m.borrow().typed.iter().any(|e| matches!(e, MachineInput::Key { code, .. } if code == "KeyS" || code == "s")), "the chord's key is not typed there: {:?}", m.borrow().typed);
}

#[test]
fn the_shells_back_chord_comes_back_to_this_computer_with_the_picture_up_or_the_list_open_over_it() {
    // KI-5995: the shell takes Control + Alt + Home (its key type has no Alt with Home) and tells the app with this item
    let (mut h, m) = host(900, 600);
    h.tick(10);
    tap(&mut h, "Show alpha");
    tap(&mut h, "Allow");
    h.tick(20);
    h.record();
    assert!(h.wants_all_keys(), "a computer is shown");
    h.app.open_item("chord:back");
    h.tick(30);
    h.record();
    assert!(!h.wants_all_keys(), "back on this computer");
    assert!(m.borrow().list.iter().all(|x| !x.shown), "the view ended");
    // the list open over the picture: the chord still comes back
    tap(&mut h, "Show alpha");
    tap(&mut h, "Allow");
    h.tick(40);
    h.record();
    assert!(h.wants_all_keys(), "shown again");
    h.app.open_item("chord:machines");
    h.tick(50);
    h.record();
    assert!(!h.wants_all_keys());
    h.app.open_item("chord:back");
    h.tick(60);
    h.record();
    assert!(m.borrow().list.iter().all(|x| !x.shown), "back from the list too");
}

#[test]
fn the_back_chord_with_no_computer_shown_changes_nothing() {
    let (mut h, m) = host(900, 600);
    h.record();
    h.app.open_item("chord:back");
    h.record();
    assert!(m.borrow().typed.is_empty() && m.borrow().list.iter().all(|x| !x.shown));
}

#[test]
fn the_chord_with_no_computer_shown_changes_nothing() {
    let (mut h, m) = host(900, 600);
    h.record();
    h.app.open_item("chord:machines");
    h.record();
    assert!(m.borrow().typed.is_empty());
    assert!(!h.wants_all_keys());
}
