//! F-NET-36 (D-BT-PHONE-2): the phone inside Settings -> Bluetooth. A row "Messages and calls" opens the SDK's phone screens over the panel's phone port; the
//! screens follow the same rules as everywhere (a card first, one tap for a listed number, "Send once" and "Add to my list" for another). Written before the
//! row (red first).

use super::kit_tests::*;
use crate::bluetooth::BluetoothPanel;
use iyakki_settings_devices::FakeBluetooth;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::phone::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

struct Shared(Rc<RefCell<MemPhone>>);
impl PhonePort for Shared {
    fn state(&mut self) -> PhoneResult<PhoneState> {
        self.0.borrow_mut().state()
    }
    fn messages(&mut self) -> PhoneResult<Vec<PhoneMsg>> {
        self.0.borrow_mut().messages()
    }
    fn calls(&mut self) -> PhoneResult<Vec<PhoneCall>> {
        self.0.borrow_mut().calls()
    }
    fn allowed(&mut self) -> PhoneResult<Vec<AllowedEntry>> {
        self.0.borrow_mut().allowed()
    }
    fn plan_send(&mut self, to: &str, text: &str) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_send(to, text)
    }
    fn plan_call(&mut self, to: &str) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_call(to)
    }
    fn plan_allow_add(&mut self, n: &str, num: &str, k: NumberKind) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_allow_add(n, num, k)
    }
    fn plan_allow_remove(&mut self, num: &str) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_allow_remove(num)
    }
    fn flows(&mut self) -> PhoneResult<Vec<FlowEntry>> {
        self.0.borrow_mut().flows()
    }
    fn plan_flow_revoke(&mut self, f: &str) -> PhoneResult<PhoneCard> {
        self.0.borrow_mut().plan_flow_revoke(f)
    }
    fn decide(&mut self, c: &str, y: bool) -> PhoneResult<String> {
        self.0.borrow_mut().decide(c, y)
    }
    fn answer(&mut self) -> PhoneResult<()> {
        self.0.borrow_mut().answer()
    }
    fn hangup(&mut self) -> PhoneResult<()> {
        self.0.borrow_mut().hangup()
    }
}

type H = iyakki_ui_sdk::host::Host<PanelApp<BluetoothPanel>>;

fn with_phone() -> (H, Rc<RefCell<MemPhone>>) {
    let m = Rc::new(RefCell::new(MemPhone::demo()));
    let mut h = host(BluetoothPanel::new(Arc::new(FakeBluetooth::working())).with_phone(Box::new(Shared(m.clone()))), TALL);
    h.tick(100);
    (h, m)
}

#[test]
fn the_page_has_the_phone_row_only_when_the_panel_was_given_a_phone_port() {
    let mut plain = host(BluetoothPanel::new(Arc::new(FakeBluetooth::working())), TALL);
    plain.tick(100);
    assert!(action_starting(&plain.record(), "Messages and calls").is_none());
    let (mut h, _m) = with_phone();
    assert!(action_starting(&h.record(), "Messages and calls").is_some(), "{:?}", names(&h.record()));
}

#[test]
fn the_row_opens_the_phone_screens_in_place_of_the_page_and_back_returns_to_the_page() {
    let (mut h, _m) = with_phone();
    tap_starting(&mut h, "Messages and calls");
    let l = h.record();
    assert!(action_of(&l, "Allowed numbers").is_some() && action_of(&l, "Messages").is_some(), "{:?}", names(&l));
    assert!(!has_text(&l, "Paired devices"), "the page's own list is not drawn under the phone");
    tap(&mut h, "Back");
    assert!(has_text(&h.record(), "Paired devices"));
}

#[test]
fn escape_goes_up_the_phone_screens_then_closes_the_phone_and_only_then_leaves_the_page() {
    let (mut h, _m) = with_phone();
    tap_starting(&mut h, "Messages and calls");
    tap(&mut h, "Calls");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(action_of(&h.record(), "Allowed numbers").is_some(), "back at the phone's home");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(has_text(&h.record(), "Paired devices"), "the phone is closed, the page is back");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "the next Esc leaves the page as before");
}

#[test]
fn a_text_to_a_number_not_in_the_list_asks_with_send_once_and_add_to_my_list_and_goes_out_only_on_the_answer() {
    let (mut h, m) = with_phone();
    tap_starting(&mut h, "Messages and calls");
    tap(&mut h, "Messages");
    tap(&mut h, "New message");
    tap(&mut h, "To");
    type_text(&mut h, "+15550777");
    tap(&mut h, "Message");
    type_text(&mut h, "Hello from Settings");
    tap(&mut h, "Send");
    let l = h.record();
    assert!(action_of(&l, "Send once").is_some() && action_of(&l, "Add to my list").is_some() && action_of(&l, "Cancel").is_some(), "{:?}", names(&l));
    assert!(m.borrow().sent.is_empty());
    tap(&mut h, "Send once");
    assert_eq!(m.borrow().sent, vec![("+15550777".to_string(), "Hello from Settings".to_string())]);
}

/// F-NET-40: the chat's "Add to my list" hands a number over; the page opens the Add number screen with it (red: no such entry on the panel).
#[test]
fn a_number_handed_over_opens_the_add_screen_filled_in_and_adds_nothing_until_the_card_is_allowed() {
    let (mut h, m) = with_phone();
    h.app.p.open_phone_add("+15550777");
    let l = h.record();
    assert!(has_text(&l, "Add number") && has_text(&l, "+15550777"), "{:?}", names(&l));
    assert!(!has_text(&l, "Paired devices"), "the phone screens take the page's place");
    assert!(m.borrow().allowed.iter().all(|a| a.number != "+15550777"));
    tap(&mut h, "Name");
    type_text(&mut h, "Neighbour");
    tap(&mut h, "Add");
    assert!(m.borrow().allowed.iter().all(|a| a.number != "+15550777"), "a card first");
    tap(&mut h, "Allow");
    assert!(m.borrow().allowed.iter().any(|a| a.number == "+15550777" && a.name == "Neighbour"));
}

/// F-NET-40: the flow approvals are on the page, and a revoke asks.
#[test]
fn the_page_lists_the_flow_approvals_and_revoking_one_asks() {
    let (mut h, m) = with_phone();
    m.borrow_mut().flows = vec![FlowEntry { flow: "alert".into(), numbers: vec!["+15550100".into()], send: true, call: false }];
    tap_starting(&mut h, "Messages and calls");
    tap(&mut h, "Flow approvals");
    assert!(has_text(&h.record(), "alert"));
    tap(&mut h, "Revoke alert");
    assert_eq!(m.borrow().flows.len(), 1, "a card first");
    tap(&mut h, "Take back");
    assert!(m.borrow().flows.is_empty());
}
