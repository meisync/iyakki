//! The Machines pane of SAMPLE (F-FLEET-22): an embedded `MachinesView` over the SDK's in-memory port, driven through the SDK host with taps and
//! keys. The core-backed port and the real hubs are tested where they live (`iyakki-apps` `machines_port`, `iyakki-agent` `fleettools_machines`).

use std::cell::RefCell;
use std::rc::Rc;

use iyakki_ui_sdk::canvas::Image;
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

fn host(w: u32, h: u32) -> (Host<SampleApp>, Rc<RefCell<MemMachines>>) {
    let m = Rc::new(RefCell::new(MemMachines::sample().with_preview("a", flat_image(16, 10, [10, 200, 30, 255], 1))));
    (Host::new(SampleApp::new().with_machines(Box::new(Shared(m.clone()))), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), m)
}

fn centre(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with(name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<SampleApp>, name: &str) {
    let l = h.record();
    let (x, y) = centre(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_app_has_a_machines_tab_only_when_the_host_gave_it_the_port() {
    let mut plain = Host::new(SampleApp::new(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(!plain.record().a11y().iter().any(|n| n.name == "Machines"));
    let (mut h, _) = host(800, 480);
    assert!(h.record().a11y().iter().any(|n| n.name == "Machines" && n.role == iyakki_ui_sdk::canvas::Role::Tab));
}

#[test]
fn a_person_shows_a_computer_types_on_it_and_comes_back_with_the_masters_chord() {
    let (mut h, m) = host(900, 600);
    h.record();
    tap(&mut h, "Machines");
    assert_eq!(h.app.pane, Pane::Machines);
    h.tick(10);
    tap(&mut h, "Show alpha");
    tap(&mut h, "Allow");
    h.tick(20);
    h.record();
    assert!(m.borrow().list.iter().any(|x| x.shown), "the computer is shown");
    assert!(h.wants_all_keys() && h.wants_pointer(), "while it is shown, every key and the pointer are its");
    // typing and Esc go to the shown computer (Esc does not leave the app)
    h.key(UiKey::Char('x'), Mods::NONE);
    h.key(UiKey::Esc, Mods::NONE);
    assert_eq!(h.app.pane, Pane::Machines);
    assert_eq!(m.borrow().typed.first(), Some(&MachineInput::Text("x".into())));
    assert!(m.borrow().typed.iter().any(|e| matches!(e, MachineInput::Key { code, down: true } if code == "Escape")));
    // the chord brings the person back; the keys of the chord are not typed there
    h.key(UiKey::Home, Mods { ctrl: true, alt: true, shift: false });
    assert!(m.borrow().list.iter().all(|x| !x.shown));
    assert!(!h.wants_all_keys(), "back on this computer: the app asks for no extra keys");
    assert!(!m.borrow().typed.iter().any(|e| matches!(e, MachineInput::Key { code, .. } if code == "Home")));
}

#[test]
fn the_card_on_the_host_is_in_the_same_pane_and_leaving_the_pane_stops_the_looking() {
    let (mut h, m) = host(900, 600);
    m.borrow_mut().requests.push(MachinesRequest { id: "r".into(), name: "bravo".into(), fingerprint: "ab:cd".into() });
    h.record();
    tap(&mut h, "Machines");
    h.tick(10);
    let l = h.record();
    assert!(l.ops.iter().any(|o| matches!(o, Op::Text { text, .. } if text.contains("bravo [ab:cd]"))), "the card names the master and its fingerprint");
    tap(&mut h, "Allow");
    assert!(m.borrow().log.contains(&"allow bravo".to_string()));
    tap(&mut h, "Notes");
    assert_eq!(h.app.pane, Pane::Notes);
    assert!(!h.wants_all_keys());
}
