//! The SDK's `PhonePort` over the core's phone facet (F-NET-36, D-BT-PHONE-1 and 2): what the Phone screens of SAMPLE and Settings are handed.
//!
//! WHAT: [`CorePhonePort`] maps `Core::phone()` (`iyakki_core_api::phone::Phone`) to the SDK's plain types. The port only maps; the core decides
//! everything: number rules, the allowed list, the hourly caps, the audit line (who, what, to whom, the text LENGTH only), and whether a send needs
//! the stronger "once". A card is made by the core's `plan_*` call; the person's yes is turned into the core's `Approval` HERE and only from the
//! card that was answered (the number and the exact text of the card, never what the screen holds now), so another text or number can never go out.
//! The answer "once" is what a number not in the list needs. A core with no phone link answers one sentence, which the port reports as unavailable.
//!
//! No text of a message is kept by the port. Everything is asked of the core on each call; nothing is cached.
//!
//! HOW TO REMOVE: delete this file, its tests and its `pub mod` line in mod.rs; the SAMPLE pane and the Settings entry then have no phone.

use std::sync::Arc;

use iyakki_core_api::phone::{self as api, Action, Approval};
use iyakki_core_api::Core;
use iyakki_ui_sdk::phone::{AllowedEntry, CardKind, FlowEntry, NumberKind, PhoneCall, PhoneCard, PhoneError, PhoneMsg, PhonePort, PhoneResult, PhoneState};

/// What the core without a phone link says (see `NoPhone`).
const NO_LINK: &str = "this core has no phone link";

#[derive(Clone)]
enum Waiting {
    Send { to: String, text: String, on_list: bool },
    Call { to: String, on_list: bool },
    Add { name: String, number: String, kind: api::NumberKind },
    Remove { number: String },
    Revoke { flow: String },
}

pub struct CorePhonePort {
    core: Arc<dyn Core>,
    waiting: Option<(String, Waiting)>,
    n: u32,
}

fn err(e: String) -> PhoneError {
    if e == NO_LINK {
        PhoneError::Unavailable
    } else {
        PhoneError::Refused(e)
    }
}

fn kind_of(k: NumberKind) -> api::NumberKind {
    match k {
        NumberKind::Family => api::NumberKind::Family,
        NumberKind::Known => api::NumberKind::Known,
        NumberKind::Own => api::NumberKind::Own,
    }
}

fn kind_from(k: api::NumberKind) -> NumberKind {
    match k {
        api::NumberKind::Family => NumberKind::Family,
        api::NumberKind::Known => NumberKind::Known,
        api::NumberKind::Own => NumberKind::Own,
    }
}

/// The core's card text says how to answer in the chat ("Answer Send once ..."); the screen has buttons for that, so the line is left out.
fn screen_card(card: &str) -> String {
    card.lines().filter(|l| !l.starts_with("Answer Send once")).collect::<Vec<_>>().join("\n")
}

impl CorePhonePort {
    pub fn new(core: Arc<dyn Core>) -> CorePhonePort {
        CorePhonePort { core, waiting: None, n: 0 }
    }

    fn put(&mut self, w: Waiting, text: String, on_list: bool, number: String, what: CardKind) -> PhoneCard {
        self.n += 1;
        let id = format!("p{}", self.n);
        self.waiting = Some((id.clone(), w));
        PhoneCard { id, text, on_list, number, what }
    }
}

impl PhonePort for CorePhonePort {
    fn state(&mut self) -> PhoneResult<PhoneState> {
        let s = self.core.phone().status();
        Ok(PhoneState { phone: s.phone, connected: s.connected, messages_supported: s.messages_supported, call: s.call.map(|c| PhoneCall { number: c.number, name: c.name, incoming: c.incoming, state: c.state }), unread: s.unread })
    }

    fn messages(&mut self) -> PhoneResult<Vec<PhoneMsg>> {
        let v = self.core.phone().messages(100).map_err(err)?;
        Ok(v.into_iter().map(|m| PhoneMsg { id: m.id, number: m.number, name: m.name, text: m.text, when: m.when, incoming: m.incoming, mms: m.mms, read: m.read }).collect())
    }

    fn calls(&mut self) -> PhoneResult<Vec<PhoneCall>> {
        let v = self.core.phone().calls().map_err(err)?;
        Ok(v.into_iter().map(|c| PhoneCall { number: c.number, name: c.name, incoming: c.incoming, state: c.state }).collect())
    }

    fn allowed(&mut self) -> PhoneResult<Vec<AllowedEntry>> {
        Ok(self.core.phone().allowed().into_iter().map(|a| AllowedEntry { name: a.name, number: a.number, kind: kind_from(a.kind) }).collect())
    }

    fn plan_send(&mut self, to: &str, text: &str) -> PhoneResult<PhoneCard> {
        let p = self.core.phone().plan_send(to, text).map_err(err)?;
        let card = screen_card(&p.card);
        Ok(self.put(Waiting::Send { to: p.number.clone(), text: text.to_string(), on_list: p.on_list }, card, p.on_list, p.number, CardKind::Send))
    }

    fn plan_call(&mut self, to: &str) -> PhoneResult<PhoneCard> {
        let p = self.core.phone().plan_call(to).map_err(err)?;
        let card = format!("{}\nThe call goes through your phone; its sound is not on this computer yet.", screen_card(&p.card));
        Ok(self.put(Waiting::Call { to: p.number.clone(), on_list: p.on_list }, card, p.on_list, p.number, CardKind::Call))
    }

    fn plan_allow_add(&mut self, name: &str, number: &str, kind: NumberKind) -> PhoneResult<PhoneCard> {
        let n = api::normalize_number(number).map_err(PhoneError::Refused)?;
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(PhoneError::Refused("Give the number a name.".into()));
        }
        let card = format!("Add {name} ({n}) to your allowed numbers as {}? A message or call to a listed number then needs one tap, and a flow you approve may use it.", kind_of(kind).word());
        Ok(self.put(Waiting::Add { name, number: n.clone(), kind: kind_of(kind) }, card, true, n, CardKind::Add))
    }

    fn plan_allow_remove(&mut self, number: &str) -> PhoneResult<PhoneCard> {
        let n = api::normalize_number(number).map_err(PhoneError::Refused)?;
        let card = format!("Remove {n} from your allowed numbers? Flows that were approved for it stop for that number.");
        Ok(self.put(Waiting::Remove { number: n.clone() }, card, true, n, CardKind::Remove))
    }

    fn flows(&mut self) -> PhoneResult<Vec<FlowEntry>> {
        Ok(self.core.phone().flow_approvals().into_iter().map(|f| FlowEntry { flow: f.flow, numbers: f.numbers, send: f.send, call: f.call }).collect())
    }

    fn plan_flow_revoke(&mut self, flow: &str) -> PhoneResult<PhoneCard> {
        if !self.core.phone().flow_approvals().iter().any(|f| f.flow == flow) {
            return Err(PhoneError::Refused("That flow has no phone approval.".into()));
        }
        let card = format!("Take back the phone approval of the flow {flow}? It stops sending and calling.");
        Ok(self.put(Waiting::Revoke { flow: flow.to_string() }, card, true, String::new(), CardKind::Revoke))
    }

    fn decide(&mut self, card: &str, yes: bool) -> PhoneResult<String> {
        let Some((id, w)) = self.waiting.take() else { return Err(PhoneError::Refused("There is no such question waiting.".into())) };
        if id != card {
            self.waiting = Some((id, w));
            return Err(PhoneError::Refused("There is no such question waiting.".into()));
        }
        if !yes {
            return Ok("Nothing was done: you said no.".into());
        }
        let phone = self.core.phone();
        // the approval is made from the card that was answered; `once` is the stronger answer a number not in the list needs
        match w {
            Waiting::Send { to, text, on_list } => phone.send(&to, &text, &Approval::answered_yes(Action::Send { to: to.clone(), text: text.clone() }, !on_list)).map(|_| "Sent.".to_string()),
            Waiting::Call { to, on_list } => phone.call(&to, &Approval::answered_yes(Action::Call { to: to.clone() }, !on_list)).map(|_| "Calling.".to_string()),
            Waiting::Add { name, number, kind } => phone.allow_add(&name, &number, kind, &Approval::answered_yes(Action::AllowAdd { name: name.clone(), number: number.clone(), kind }, false)).map(|_| "The number is in your list.".to_string()),
            Waiting::Revoke { flow } => phone.revoke_flow(&flow).map(|_| "The approval is taken back.".to_string()),
            Waiting::Remove { number } => phone.allow_remove(&number, &Approval::answered_yes(Action::AllowRemove { number: number.clone() }, false)).map(|_| "Removed.".to_string()),
        }
        .map_err(err)
    }

    fn answer(&mut self) -> PhoneResult<()> {
        self.core.phone().answer().map_err(err)
    }

    fn hangup(&mut self) -> PhoneResult<()> {
        self.core.phone().hangup().map_err(err)
    }
}

#[cfg(test)]
#[path = "phone_port_tests.rs"]
mod tests;
