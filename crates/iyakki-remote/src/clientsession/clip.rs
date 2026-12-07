//! The clipboard of a client session (`clipboard.sync`, F-MOB-10; docs/development/MOBILE-CLIENT-PLAN.md section 7). EXPERIMENTAL, additive: the
//! capability `clipboard.sync` and the messages `clip_list`, `clip_offer`, `clip_get` and `clip_set` (answers: `clip_items`, `clip_item`, `clip_ok`,
//! `clip_err`). Text only, the computer's five most recent copies, nothing automatic.
//!
//! Rules: the device must have been given `clipboard.sync` (the per-device switch of Settings and the chat tool; off by default); the first use by a
//! device after the machine started puts a card on the machine's screen and nothing is served until a person there says yes (turning the switch off
//! makes the next use ask again); the broker writes the access line for every request. The text rules and the loop prevention are
//! `iyakki_agent::clientmedia::clipbook`'s. Everything reaches the computer's screen through the screen's own input (the shell's clipboard history), never
//! a device of the machine. The audit lines name the device and the size, never the text.

use super::media::Ctx;
use super::*;
use iyakki_agent::clientmedia::clipbook;
use iyakki_agent::clientmedia::MediaHost;
use iyakki_core_api::broker::{CardAnswer, Denial};
use iyakki_core_api::client::{ClipMsg, ClipRow};

/// Copies the person made on the computer before the first approval of this session, kept for the moment it is given (the card is asked at the first
/// request, and the copy just made is what the person wants to see); never listed before.
const UNSEEN: usize = clipbook::KEEP;

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn say_clip(out: &mut Vec<u8>, m: &ClipMsg) {
    out.extend(ws::text_frame(&proto::encode_clip(m)));
}

impl Session<'_> {
    fn clip_err(&mut self, code: &str, message: &str) {
        say_clip(&mut self.out, &ClipMsg::ClipErr { code: code.into(), message: message.into() });
    }

    /// What every clipboard request needs, or the refusal said as a clip message.
    fn clip_gate(&mut self, label: &str) -> Option<Ctx> {
        let Some(host) = self.ep.media.clone() else {
            self.clip_err("unsupported", "this machine does not serve the clipboard to clients");
            return None;
        };
        let (Some(person), Some(dev), Some((session, _))) = (self.person.clone(), self.device.clone(), self.open.as_ref()) else {
            self.complain(ErrorCode::NotSignedIn, "sign in first");
            return None;
        };
        if !self.agreed.iter().any(|c| c == proto::cap::CLIPBOARD_SYNC) {
            self.clip_err("capability_missing", "this connection did not agree on clipboard.sync: offer it in hello");
            return None;
        }
        let c = Ctx { host, session: *session, person: person.clone(), dev: dev.clone() };
        if !self.ep.calls.role_allows(&person, "clipboard.sync") {
            (self.ep.audit)(&person, "client.call.refused", &format!("clipboard.sync role {}", dev.id));
            self.clip_err(ErrorCode::RoleDenied.as_str(), "your role does not allow that");
            return None;
        }
        if let Err(d) = self.decide_cap(&c, "clipboard.sync", None, label) {
            if matches!(d, Denial::NotGranted | Denial::Revoked) {
                // the switch is off: when it is turned on again the machine asks again
                c.host.set_clip_approved(&c.dev.id, false);
            }
            self.clip_err(d.code(), &d.to_string());
            return None;
        }
        if !c.host.clip_approved(&c.dev.id) {
            let caller = Caller { app: "client".into(), kind: CallerKind::Client { device_id: c.dev.id.clone() }, person: c.person.clone(), device: c.dev.name.clone() };
            match c.host.card().ask(&caller, "clipboard.sync", "the clipboard") {
                CardAnswer::Allow => {
                    c.host.set_clip_approved(&c.dev.id, true);
                    (self.ep.audit)(&c.person, "client.clipboard.sync.approved", &c.dev.id);
                    // what the person copied while this session waited for the card
                    for t in std::mem::take(&mut self.media.unseen) {
                        c.host.clips.computer_copied(&c.person, &t, now_ms());
                    }
                }
                CardAnswer::Deny => {
                    self.clip_err(Denial::CardDeclined.code(), "the person at the computer said no");
                    return None;
                }
                CardAnswer::Unavailable => {
                    self.clip_err(Denial::NoCard.code(), "nobody at the computer can be asked");
                    return None;
                }
            }
        }
        Some(c)
    }

    /// Put `text` into the computer's own clipboard history through the screen.
    fn clip_to_screen(&mut self, text: &str) {
        if let Some(screen) = self.screen.as_mut() {
            screen.input(Input::Rich { kind: iyakki_agent::browsermedia::ClipKind::Html, bytes: clipbook::html_for_screen(text).into_bytes() });
        }
    }

    pub(super) fn clip_list(&mut self) {
        let Some(c) = self.clip_gate("list the recent copies") else { return };
        let items: Vec<ClipRow> = c.host.clips.list(&c.person).into_iter().map(|i| ClipRow { id: i.id, bytes: i.text.len() as u32, preview: clipbook::preview(&i.text), from: i.from.word().into() }).collect();
        (self.ep.audit)(&c.person, "client.clipboard.sync.list", &format!("{} items {}", items.len(), c.dev.id));
        say_clip(&mut self.out, &ClipMsg::ClipItems { items });
    }

    pub(super) fn clip_offer(&mut self, text: &str, set: bool) {
        let Some(c) = self.clip_gate("receive a text") else { return };
        let id = match c.host.clips.offer(&c.person, &c.dev.id, text, now_ms()) {
            Ok(id) => id,
            Err(r) => return self.clip_err(r.code(), &r.sentence()),
        };
        (self.ep.audit)(&c.person, "client.clipboard.sync.offer", &format!("{} bytes {}{}", text.len(), c.dev.id, if set { " set" } else { "" }));
        iyakki_agent::appevent_extra::clipboard_used();
        if set {
            if let Some(t) = c.host.clips.apply(&c.person, id, now_ms()) {
                self.clip_to_screen(&t);
            }
        }
        say_clip(&mut self.out, &ClipMsg::ClipOk { what: if set { "offered_set" } else { "offered" }.into(), id });
    }

    pub(super) fn clip_get(&mut self, id: u32) {
        let Some(c) = self.clip_gate("send a copied text to the device") else { return };
        match c.host.clips.get(&c.person, id) {
            None => self.clip_err("not_found", "that item is not in the list any more"),
            Some(text) => {
                (self.ep.audit)(&c.person, "client.clipboard.sync.get", &format!("{} bytes {}", text.len(), c.dev.id));
                iyakki_agent::appevent_extra::clipboard_used();
                say_clip(&mut self.out, &ClipMsg::ClipItem { id, text });
            }
        }
    }

    pub(super) fn clip_set(&mut self, id: u32) {
        let Some(c) = self.clip_gate("make a listed text the clipboard") else { return };
        match c.host.clips.apply(&c.person, id, now_ms()) {
            None => self.clip_err("not_found", "that item is not in the list any more"),
            Some(text) => {
                (self.ep.audit)(&c.person, "client.clipboard.sync.set", &format!("{} bytes {}", text.len(), c.dev.id));
                iyakki_agent::appevent_extra::clipboard_used();
                self.clip_to_screen(&text);
                say_clip(&mut self.out, &ClipMsg::ClipOk { what: "set".into(), id });
            }
        }
    }

    /// Called from the media pump with what the person just copied on the computer: listed once this device is approved, else kept for the approval.
    pub(super) fn clip_copied(&mut self, host: &MediaHost, person: &str, device_id: &str, text: &str) {
        if host.clip_approved(device_id) {
            host.clips.computer_copied(person, text, now_ms());
        } else if text.len() <= iyakki_core_api::client::media::MAX_CLIPBOARD {
            self.media.unseen.push(text.to_string());
            if self.media.unseen.len() > UNSEEN {
                self.media.unseen.remove(0);
            }
        }
    }
}
