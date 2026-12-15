//! F-NET-40: the chat takes the number of "Add to my list" (`ChatView::take_phone_add`) and opens the phone screens on Add number with it filled in
//! (written before `ChatApp::with_phone`; red). HOW TO REMOVE: delete this file, `mod phone;`, `ChatApp::with_phone`, the `phone` fields and their arms in `event` and `view`.

use super::*;
use iyakki_ui_sdk::assistant::ChatEvent;
use iyakki_ui_sdk::phone::MemPhone;

const CARD: &str = "Send this text message to +15550777? This number is not in your list.\n\"Hello\"";

fn with_phone(m: Rc<RefCell<MemPhone>>) -> (Host<ChatApp>, MemChatDesk) {
    struct Shared(Rc<RefCell<MemPhone>>);
    use iyakki_ui_sdk::phone::*;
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
        fn plan_send(&mut self, to: &str, t: &str) -> PhoneResult<PhoneCard> {
            self.0.borrow_mut().plan_send(to, t)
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
    let d = MemChatDesk::new();
    (Host::new(ChatApp::new(Box::new(d.clone())).with_phone(Box::new(Shared(m))), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), d)
}

fn ask(h: &mut Host<ChatApp>, d: &MemChatDesk) {
    // a turn that waits on a card keeps the conversation busy; the card of the phone tool then replaces it (one card is shown at a time)
    d.script(vec![Turn::call("", "chat_attach_clear", "{}")]);
    type_in(h, "text the neighbour");
    enter(h);
    d.assistant_handle().borrow_mut().push_event(ChatEvent::Approval { call: "c1".into(), tool: "phone_send".into(), summary: CARD.into(), detail: CARD.into() });
    settle(h);
}

#[test]
fn add_to_my_list_in_the_chat_opens_the_phone_screens_on_add_number_with_the_number_and_adds_nothing() {
    let m = Rc::new(RefCell::new(MemPhone::demo()));
    let (mut h, d) = with_phone(m.clone());
    ask(&mut h, &d);
    tap(&mut h, "Add to my list");
    settle(&mut h);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("Add number")) && l.texts().iter().any(|t| t.contains("+15550777")), "{:?}", l.texts());
    assert!(m.borrow().allowed.iter().all(|a| a.number != "+15550777"));
    assert!(m.borrow().sent.is_empty());
    tap(&mut h, "Back");
    tap(&mut h, "Back");
    tap(&mut h, "Back");
    assert!(!h.app.phone_open(), "closed: the chat is back: {:?}", h.record().texts());
}

#[test]
fn without_a_phone_port_the_chat_only_says_where_to_add_the_number() {
    let (mut h, d) = host();
    ask(&mut h, &d);
    tap(&mut h, "Add to my list");
    settle(&mut h);
    assert!(said(&h, "Settings, Bluetooth, Phone"), "{:?}", h.app.transcript());
    assert!(!h.record().texts().iter().any(|t| t.contains("Add number")));
}
