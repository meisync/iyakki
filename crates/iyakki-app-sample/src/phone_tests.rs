//! F-NET-36 (lane phoneui, 2026-12-09): the Phone pane of SAMPLE: an embedded `PhoneView` over the SDK's in-memory phone port, driven through the SDK host
//! with taps, text and keys. Written before the pane (red first). The core-backed port is the shell's `CorePhonePort` (iyakki-apps).
//! HOW TO REMOVE: delete this file, the `mod phone_tests;` line and the Phone pane of lib.rs.

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::phone::{MemPhone, PhoneCard, PhoneError, PhonePort, PhoneResult};
use iyakki_ui_sdk::phoneview::PhoneScreen;

use std::cell::RefCell;
use std::rc::Rc;

use super::*;

struct Shared(Rc<RefCell<MemPhone>>);
impl PhonePort for Shared {
    fn state(&mut self) -> PhoneResult<iyakki_ui_sdk::phone::PhoneState> {
        self.0.borrow_mut().state()
    }
    fn messages(&mut self) -> PhoneResult<Vec<iyakki_ui_sdk::phone::PhoneMsg>> {
        self.0.borrow_mut().messages()
    }
    fn calls(&mut self) -> PhoneResult<Vec<iyakki_ui_sdk::phone::PhoneCall>> {
        self.0.borrow_mut().calls()
    }
    fn allowed(&mut self) -> PhoneResult<Vec<iyakki_ui_sdk::phone::AllowedEntry>> {
        self.0.borrow_mut().allowed()
    }
    fn plan_send(&mut self, to: &str, text: &str) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_send(to, text)
    }
    fn plan_call(&mut self, to: &str) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_call(to)
    }
    fn plan_allow_add(&mut self, n: &str, num: &str, k: iyakki_ui_sdk::phone::NumberKind) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_allow_add(n, num, k)
    }
    fn plan_allow_remove(&mut self, num: &str) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_allow_remove(num)
    }
    fn decide(&mut self, c: &str, y: bool) -> PhoneResult<String> {
        self.0.borrow_mut().decide(c, y)
    }
    fn answer(&mut self) -> Result<(), PhoneError> {
        self.0.borrow_mut().answer()
    }
    fn hangup(&mut self) -> Result<(), PhoneError> {
        self.0.borrow_mut().hangup()
    }
}

fn host(m: &Rc<RefCell<MemPhone>>) -> Host<SampleApp> {
    Host::new(SampleApp::new().with_phone(Box::new(Shared(m.clone()))), Look::default(), Arrangement::single(800, 600), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn centre(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<SampleApp>, name: &str) {
    let l = h.record();
    let (x, y) = centre(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_app_has_a_phone_tab_only_when_the_host_gave_it_a_port() {
    let mut plain = Host::new(SampleApp::new(), Look::default(), Arrangement::single(800, 600), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(!plain.record().a11y().iter().any(|n| n.name == "Phone"));
    let m = Rc::new(RefCell::new(MemPhone::demo()));
    let mut h = host(&m);
    assert!(h.record().a11y().iter().any(|n| n.name == "Phone" && n.role == iyakki_ui_sdk::canvas::Role::Tab));
}

#[test]
fn a_text_goes_out_only_after_the_card_is_answered_through_the_host() {
    let m = Rc::new(RefCell::new(MemPhone::demo()));
    let mut h = host(&m);
    h.record();
    tap(&mut h, "Phone");
    assert_eq!(h.app.pane, Pane::Phone);
    h.tick(10);
    tap(&mut h, "Messages");
    tap(&mut h, "New message");
    tap(&mut h, "To");
    h.event(&UiEvent::Text("+15550777".into()));
    tap(&mut h, "Message");
    h.event(&UiEvent::Text("Hello from SAMPLE".into()));
    tap(&mut h, "Send");
    assert!(h.app.phone().unwrap().card().is_some_and(|c| !c.on_list));
    assert!(m.borrow().sent.is_empty(), "the card is not answered yet");
    tap(&mut h, "Send once");
    assert_eq!(m.borrow().sent, vec![("+15550777".to_string(), "Hello from SAMPLE".to_string())]);
}

#[test]
fn escape_cancels_the_card_then_goes_up_the_screens_and_last_back_to_the_notes() {
    let m = Rc::new(RefCell::new(MemPhone::demo()));
    let mut h = host(&m);
    h.record();
    tap(&mut h, "Phone");
    tap(&mut h, "Allowed numbers");
    tap(&mut h, "Remove Mum");
    assert!(h.app.phone().unwrap().card().is_some());
    h.event(&UiEvent::Key(UiKey::Esc));
    assert!(h.app.phone().unwrap().card().is_none() && m.borrow().allowed.len() == 1);
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.app.phone().unwrap().screen(), PhoneScreen::Home);
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.app.pane, Pane::Notes);
}

#[test]
fn the_keyboard_is_the_views_while_a_field_is_focused() {
    let m = Rc::new(RefCell::new(MemPhone::demo()));
    let mut h = host(&m);
    h.record();
    tap(&mut h, "Phone");
    tap(&mut h, "Calls");
    tap(&mut h, "Call a number");
    assert!(!h.app.wants_keyboard());
    tap(&mut h, "To");
    assert!(h.app.wants_keyboard());
}
