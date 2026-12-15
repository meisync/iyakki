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
use iyakki_core_api::broker::CardAnswer;
use iyakki_core_api::client::{PortMsg, MAX_TEXT};

/// `call ID mobile.ask` (F-MOB-125): the device asks the computer to switch the Mobile view on for it. It carries nothing.
fn ask_call(line: &str) -> Option<u64> {
    let mut head = line.split(' ');
    match (head.next(), head.next(), head.next(), head.next()) {
        (Some("call"), Some(id), Some("mobile.ask"), None) => id.parse().ok(),
        _ => None,
    }
}

/// The least time between two asks of one session, in seconds (a card on the computer's screen is not to be spammed).
const ASK_EVERY_SECS: u64 = 30;

/// The calls of the live feed are the session's own (it keeps the subscription): `call ID mobile.watch` and its arguments.
fn watch_call(line: &str) -> Option<(u64, Vec<String>)> {
    let mut f = line.split('\t');
    let head: Vec<&str> = f.next()?.split(' ').collect();
    match head.as_slice() {
        ["call", id, "mobile.watch"] => Some((id.parse().ok()?, f.map(str::to_string).collect())),
        _ => None,
    }
}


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

    pub(super) fn port_call(&mut self, line: &str, now_ms: u64) {
        let (Some(person), Some(dev)) = (self.person.clone(), self.device.clone()) else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        if !self.agreed.iter().any(|c| c == proto::cap::PORT_CALLS) {
            return self.port_err("capability_missing", "this connection did not agree on port.calls: offer it in hello");
        }
        if line.is_empty() || line.len() > proto::MAX_PORT_CALL || line.contains('\n') {
            return self.port_err("bad_request", "a call is one line of at most 16 KB");
        }
        let scopes = self.port_scopes(&person, &dev);
        if let Some(id) = ask_call(line) {
            return self.mobile_ask(id, &person, &dev, &scopes);
        }
        if scopes.is_empty() {
            if !std::mem::replace(&mut self.port_off_said, true) {
                (self.ep.audit)(&person, "client.port.off", &dev.id);
            }
            return self.port_err("off", "The Mobile view is not switched on for this device. Switch it on in the computer's Settings, Remote access, or ask the assistant there (mobile_view). The Remote screen works without it.");
        }
        self.port_off_said = false;
        if let Some((id, args)) = watch_call(line) {
            return self.watch(id, &args, &person, &dev, &scopes, now_ms);
        }
        let Some(screen) = self.screen.as_mut() else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        match screen.port_call(&dev.id, &scopes, line) {
            // half the message bound: the answer's tabs and line breaks are written with two bytes each in the JSON text
            Ok(text) if text.len() > proto::MAX_PORT_ANSWER / 2 => self.port_err("too_big", "that answer is too big to send"),
            Ok(text) => say_port(&mut self.out, &PortMsg::PortAnswer { text }),
            Err(e) => self.port_err(&e.code, &e.message),
        }
    }
}

/// The shortest time between two looks at what a watching phone watches (the computer is asked at most this often for each phone).
const WATCH_EVERY_MS: u64 = 2000;

impl Session<'_> {
    /// `mobile.watch on [quiet]` or `off` (F-MOB-121). Needs the read scope of the device; `quiet` also stops the picture stream of THIS session
    /// (a session that only watches, as the phone's background service does, needs none). Audited by the device and on or off only.
    fn watch(&mut self, id: u64, args: &[String], person: &str, dev: &Device, scopes: &str, now_ms: u64) {
        let no = |code: &str, words: &str| format!("no {id} mobile.watch {code}\t{words}");
        let text = match args.first().map(String::as_str) {
            _ if !scopes.split(' ').any(|w| w == "work.read") => no("scope", "This phone may not read your work on this computer."),
            Some("on") if link::notify::muted(&self.ep.data, &dev.id) => no("muted", "Watching is switched off for this phone on the computer."),
            Some("on") => {
                if args.get(1).is_some_and(|a| a == "quiet") {
                    self.pump = None;
                    if let Some(screen) = self.screen.as_mut() {
                        screen.set_stream(false);
                        screen.viewing(false);
                    }
                }
                if !self.watching {
                    (self.ep.audit)(person, "client.port.watch", &format!("{} on", dev.id));
                }
                self.watching = true;
                self.watch_digest = None;
                self.watch_next = now_ms;
                format!("ok {id} mobile.watch\non")
            }
            Some("off") => {
                self.stop_watch(person, &dev.id);
                format!("ok {id} mobile.watch\noff")
            }
            _ => no("bad_request", "Say on or off."),
        };
        say_port(&mut self.out, &PortMsg::PortAnswer { text });
    }

    fn stop_watch(&mut self, person: &str, device: &str) {
        if std::mem::replace(&mut self.watching, false) {
            (self.ep.audit)(person, "client.port.watch", &format!("{device} off after {} pushed", self.watch_pushed));
        }
        self.watch_digest = None;
        self.watch_pushed = 0;
    }

    /// One look for a watching phone, at most every [`WATCH_EVERY_MS`]: the session asks the screen for the summary as the device and tells the
    /// phone only when its digest moved. The scopes are asked again at every look: a switch that was turned off ends the watch.
    pub(super) fn pump_watch(&mut self, now_ms: u64) {
        if !self.watching || now_ms < self.watch_next {
            return;
        }
        self.watch_next = now_ms + WATCH_EVERY_MS;
        let (Some(person), Some(dev)) = (self.person.clone(), self.device.clone()) else { return };
        let scopes = self.port_scopes(&person, &dev);
        if !scopes.split(' ').any(|w| w == "work.read") {
            self.stop_watch(&person, &dev.id);
            return self.port_err("off", "The Mobile view was switched off for this device on the computer.");
        }
        if link::notify::muted(&self.ep.data, &dev.id) {
            self.stop_watch(&person, &dev.id);
            return self.port_err("muted", "Watching was switched off for this phone on the computer.");
        }
        let Some(screen) = self.screen.as_mut() else { return };
        let Ok(text) = screen.port_call(&dev.id, &scopes, "call 0 mobile.waiting") else { return };
        let digest = text.lines().nth(1).and_then(|l| l.split('\t').next()).unwrap_or("").to_string();
        if digest.is_empty() || !text.starts_with("ok ") || self.watch_digest.as_deref() == Some(digest.as_str()) || text.len() > MAX_TEXT / 2 {
            return;
        }
        self.watch_digest = Some(digest);
        self.watch_pushed += 1;
        say_port(&mut self.out, &PortMsg::PortEvent { text });
    }
}

impl Session<'_> {
    /// The device asks to have the Mobile view switched on (the owner's report of 2026-12-07: pressing Mobile view changed nothing). A card appears on
    /// the computer, in the words "<device> asks to turn on the Mobile view", never auto-approved; only the person there can allow it. Allowed: the
    /// device gets the default scopes (read your work, write to agents; never control or approve) in the same way Settings gives them, and the audit
    /// says so by device and outcome only. A device that already holds them is told so; a ask while one is pending or just made is refused.
    fn mobile_ask(&mut self, id: u64, person: &str, dev: &Device, scopes: &str) {
        let say = |this: &mut Self, text: String| say_port(&mut this.out, &PortMsg::PortAnswer { text });
        let no = |code: &str, words: &str| format!("no {id} mobile.ask {code}\t{words}");
        if !scopes.is_empty() {
            return say(self, format!("ok {id} mobile.ask\nallowed"));
        }
        if !self.ep.calls.role_allows(person, "mobile.work.read") {
            (self.ep.audit)(person, "client.call.refused", &format!("mobile.ask role {}", dev.id));
            return say(self, no("role_denied", "Your sign-in is not allowed to do that on this computer."));
        }
        let now = std::time::Instant::now();
        if self.ask_at.is_some_and(|t| now.duration_since(t).as_secs() < ASK_EVERY_SECS) {
            return say(self, no("too_soon", "Asked a moment ago. Wait for the person at the computer, or try again in half a minute."));
        }
        self.ask_at = Some(now);
        let caller = Caller { app: "client".into(), kind: CallerKind::Client { device_id: dev.id.clone() }, person: person.to_string(), device: dev.name.clone() };
        let text = match self.ep.broker.ask_card(&caller, "mobile.work.read", "turn on the Mobile view for this phone") {
            CardAnswer::Allow => match iyakki_agent::clientmedia::set_mobile_scopes(&self.ep.data, &dev.id, iyakki_agent::clientmedia::MOBILE_DEFAULT, person, iyakki_agent::clock::now_unix()) {
                Ok(()) => {
                    (self.ep.audit)(person, "client.port.ask", &format!("{} allowed", dev.id));
                    format!("ok {id} mobile.ask\nallowed")
                }
                Err(_) => no("failed", "The computer could not switch it on. Try in Settings, Remote access."),
            },
            CardAnswer::Deny => {
                (self.ep.audit)(person, "client.port.ask", &format!("{} declined", dev.id));
                no("declined", "The person at the computer said no.")
            }
            CardAnswer::Unavailable => {
                (self.ep.audit)(person, "client.port.ask", &format!("{} no_card", dev.id));
                no("no_card", "Nobody at the computer can be asked right now. Switch it on in Settings, Remote access, Connect a client.")
            }
        };
        say(self, text);
    }
}
