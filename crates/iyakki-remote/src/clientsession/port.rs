//! The Mobile view's port calls on a client session (F-MOB-48, D-MOBILE-60, EXPERIMENTAL, ADDITIVE): SDK apps that run ON the client ask this
//! computer's core through small text calls. The capability `port.calls` and the message `port_call`; the answers are `port_answer` and
//! `port_err` (`iyakki_core_api::client::PortMsg`).
//!
//! The order is the rule, and each step has a test: the connection must be a signed-in person's on an enrolled device (the device key, the
//! challenge and the person's own password came before); `port.calls` must have been agreed in hello; the DEVICE must hold a scope of the
//! Mobile view (the broker is asked with the caller kind `Client`, so the access log names the device and the person; a device nobody
//! switched the Mobile view on for holds none and is told `off`); only then is the call handed to the person's screen, which checks the
//! call's own scope and asks the core as that person (`iyakki_mobile_apps::serve`). Nothing of a call is audited here: the screen writes the
//! line by the call's name and the run only, never a message's words.

use super::*;
use iyakki_agent::clientmedia::MOBILE_SCOPES;
use iyakki_core_api::client::PortMsg;

fn say_port(out: &mut Vec<u8>, m: &PortMsg) {
    out.extend(ws::text_frame(&proto::encode_port(m)));
}

impl Session<'_> {
    fn port_err(&mut self, code: &str, message: &str) {
        say_port(&mut self.out, &PortMsg::PortErr { code: code.into(), message: message.into() });
    }

    /// The scope words of the Mobile view this device holds now (`work.read work.answer`), by the broker's own decision for each, asked
    /// for every call: a switch that is turned off counts from the device's next call.
    fn port_scopes(&self, person: &str, dev: &Device) -> String {
        let caller = Caller { app: "client".into(), kind: CallerKind::Client { device_id: dev.id.clone() }, person: person.to_string(), device: dev.name.clone() };
        MOBILE_SCOPES.iter().filter(|(w, _, _)| !(self.resumed && *w == "work.approve")).filter(|(_, cap, _)| self.ep.broker.decide(&Call { caller: &caller, capability: cap, unit: None, label: "the Mobile view" }).is_ok()).map(|(w, _, _)| *w).collect::<Vec<_>>().join(" ")
    }

    pub(super) fn port_call(&mut self, line: &str) {
        let (Some(person), Some(dev)) = (self.person.clone(), self.device.clone()) else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        if !self.agreed.iter().any(|c| c == proto::cap::PORT_CALLS) {
            return self.port_err("capability_missing", "this connection did not agree on port.calls: offer it in hello");
        }
        if line.is_empty() || line.len() > proto::MAX_PORT_CALL || line.contains('\n') {
            return self.port_err("bad_request", "a call is one line of at most 16 KB");
        }
        let scopes = self.port_scopes(&person, &dev);
        if scopes.is_empty() {
            if !std::mem::replace(&mut self.port_off_said, true) {
                (self.ep.audit)(&person, "client.port.off", &dev.id);
            }
            return self.port_err("off", "The Mobile view is not switched on for this device. Switch it on in the computer's Settings, Remote access, or ask the assistant there (mobile_view). The Remote screen works without it.");
        }
        self.port_off_said = false;
        let Some(screen) = self.screen.as_mut() else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        match screen.port_call(&dev.id, &scopes, line) {
            // half the message bound: the answer's tabs and line breaks are written with two bytes each in the JSON text
            Ok(text) if text.len() > proto::MAX_PORT_ANSWER / 2 => self.port_err("too_big", "that answer is too big to send"),
            Ok(text) => say_port(&mut self.out, &PortMsg::PortAnswer { text }),
            Err(e) => self.port_err(&e.code, &e.message),
        }
    }
}
