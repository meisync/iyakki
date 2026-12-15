//! Staying signed in on a device (D-CONN-1, docs/development/ALPHA-8-DECISIONS.md; EXPERIMENTAL, ADDITIVE): `keep`, `keep_off` and `ticket_sign_in`.
//!
//! The order is the rule, and each step has a test (`tests/client_resume.rs`):
//! * `keep` is taken only on a connection whose device key was proven AND whose person signed in with the PASSWORD in this very session (a session
//!   that was itself resumed cannot renew itself past the hard maximum, and cannot make a second ticket). It makes a ticket for (person, device).
//! * `ticket_sign_in` is taken only on a proven device that has not signed in yet. The ticket row is looked up by the proven device id, so a
//!   ticket carried to another device finds nothing. Failures are counted against the address like wrong passwords, and the ticket's secret is
//!   never logged, audited or put in a URL (only the device id and the result are).
//! * The session it opens is `login_key`'s: the person's screen with NO password, so the vault stays locked until the person signs in on the
//!   computer with the password. It answers the same calls under the same role and per-device permissions; it never holds `work.approve` of the
//!   Mobile view (hard asks are answered by a person who typed the password). Changing the password, adding a device and the other things a
//!   device key alone never does stay as they are.

use super::*;
use iyakki_core_api::client::TicketMsg;

fn say_ticket(out: &mut Vec<u8>, m: &TicketMsg) {
    out.extend(ws::text_frame(&proto::encode_ticket(m)));
}

/// A reason from the core as one short printable sentence for the phone (the core's own sentences hold no secret; anything long is cut).
pub(super) fn plain(why: &str) -> String {
    let t: String = why.chars().filter(|c| !c.is_control()).take(160).collect();
    t.trim().to_string()
}

/// What the phone is told when a kept sign-in meets a locked vault.
pub const VAULT_LOCKED_WORDS: &str = "The vault on this computer is locked. Sign in with your password to open it.";

impl Session<'_> {
    /// A resumed session uses the person's vault for as long as ANY session of that person holds it open; when it locks again the phone is told once
    /// in words and asked for the password (D-KEPT-SIGNIN-VAULT-1). Nothing is closed: the session goes on without the vault.
    pub(super) fn watch_vault(&mut self, gate: &dyn Gate) {
        let Some(person) = self.person.clone() else { return };
        let Some(now_open) = gate.vault_unlocked(&person) else { return };
        if self.vault_was == Some(now_open) {
            return;
        }
        let first = self.vault_was.is_none();
        self.vault_was = Some(now_open);
        if now_open {
            if !first {
                say_ticket(&mut self.out, &TicketMsg::VaultUnlocked);
            }
        } else {
            (self.ep.audit)(&person, "client.vault.locked", &self.device.as_ref().map(|d| d.id.clone()).unwrap_or_default());
            say_ticket(&mut self.out, &TicketMsg::VaultRefused { code: "vault_locked".into(), message: VAULT_LOCKED_WORDS.into() });
        }
    }

    fn ticket_refused(&mut self, code: &str, message: &str) {
        say_ticket(&mut self.out, &TicketMsg::TicketRefused { code: code.into(), message: message.into() });
    }

    /// The credential stamp of an account, or none when the gate cannot tell or the account is gone (then no ticket is made and none is accepted).
    fn stamp_of(gate: &dyn Gate, person: &str) -> Option<String> {
        match gate.credential_stamp(person) {
            crate::session::Stamp::Is(s) => Some(s),
            _ => None,
        }
    }

    pub(super) fn keep(&mut self, gate: &dyn Gate) {
        let (Some(person), Some(dev)) = (self.person.clone(), self.device.clone()) else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        if !self.by_password || self.resumed {
            return self.ticket_refused("not_by_password", "To keep this phone signed in, sign in with your password this time.");
        }
        let Some(stamp) = Self::stamp_of(gate, &person) else {
            return self.ticket_refused("failed", "This computer cannot tell when your password changes, so it will not keep this phone signed in.");
        };
        match link::resume::issue(&self.ep.data, &person, &dev.id, &stamp, now_secs()) {
            Ok(t) => {
                (self.ep.audit)(&person, "client.resume.issue", &dev.id);
                say_ticket(&mut self.out, &TicketMsg::TicketKept { ticket: Some(t.ticket), until: t.until, resumed: false });
            }
            Err(e) => {
                (self.ep.audit)(&person, "client.resume.issue.refused", &dev.id);
                self.ticket_refused(if link::resume::days(&self.ep.data) == 0 { "ticket_off" } else { "failed" }, &e);
            }
        }
    }

    /// Open the person's vault with the typed password on a session that holds none. The password is never logged, audited or echoed: the audit
    /// lines carry the device id and the result only.
    pub(super) fn unlock_vault(&mut self, gate: &dyn Gate, password: &str) {
        let (Some(person), Some(dev)) = (self.person.clone(), self.device.clone()) else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        let refused = |out: &mut Vec<u8>, code: &str, message: &str| say_ticket(out, &TicketMsg::VaultRefused { code: code.into(), message: message.into() });
        if self.by_password && !self.resumed {
            return say_ticket(&mut self.out, &TicketMsg::VaultUnlocked); // the password sign-in already opened it
        }
        if self.ep.fails.blocked(self.peer) {
            return refused(&mut self.out, "throttled", "Too many tries. Wait a minute.");
        }
        if password.is_empty() || password.len() > 1024 {
            return refused(&mut self.out, "wrong_password", "Wrong password");
        }
        match gate.unlock_vault(&person, password) {
            Ok(()) => {
                (self.ep.audit)(&person, "client.vault.unlock", &dev.id);
                say_ticket(&mut self.out, &TicketMsg::VaultUnlocked);
            }
            Err(LoginError::Invalid) => {
                self.ep.fails.fail(self.peer);
                (self.ep.audit)(&person, "client.vault.unlock.refused", &dev.id);
                refused(&mut self.out, "wrong_password", "Wrong password");
            }
            Err(LoginError::Throttled(_)) => refused(&mut self.out, "throttled", "Too many tries. Wait a minute."),
            // the core's own reason is a sentence about the vault (never the password); an old computer says `unsupported`
            Err(LoginError::Other(e)) if e == "unsupported" => refused(&mut self.out, "unsupported", "This computer is too old to unlock from here."),
            Err(LoginError::Other(e)) => {
                // a wrong vault password with a right account password: the vault has its own sentence, passed on as is
                (self.ep.audit)(&person, "client.vault.unlock.refused", &dev.id);
                refused(&mut self.out, "failed", &e);
            }
        }
    }

    pub(super) fn keep_off(&mut self) {
        let (Some(person), Some(dev)) = (self.person.clone(), self.device.clone()) else { return self.complain(ErrorCode::NotSignedIn, "sign in first") };
        if link::resume::forget_device(&self.ep.data, &dev.id) {
            (self.ep.audit)(&person, "client.resume.off", &dev.id);
        }
        say_ticket(&mut self.out, &TicketMsg::TicketOff);
    }

    pub(super) fn ticket_sign_in(&mut self, gate: &dyn Gate, ticket: &str) {
        let Some(dev) = self.device.clone() else { return self.refuse(ErrorCode::NotAuthenticated, "prove the device first") };
        if self.person.is_some() {
            return self.complain(ErrorCode::BadSequence, "already signed in");
        }
        if self.ep.fails.blocked(self.peer) {
            return self.refuse(ErrorCode::RateLimited, "too many failed tries, wait a minute");
        }
        // a ticket is 64 hex digits; anything else is refused before the store is touched
        if ticket.len() != 64 || !ticket.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.ep.fails.fail(self.peer);
            return self.ticket_refused("ticket_unknown", link::resume::ResumeError::Unknown.words());
        }
        // the person's vault is closed on this computer (by nobody): a kept sign-in cannot open it, so it says so and the password form comes back.
        // The ticket is NOT spent: it works again when some session of the person has opened the vault.
        if let Some(info) = link::resume::info(&self.ep.data, &dev.id, now_secs()) {
            if gate.vault_unlocked(&info.person) == Some(false) {
                (self.ep.audit)(&info.person, "client.resume.refused", &format!("{} ({}): the vault is locked, the password is needed", dev.name, dev.id));
                return self.ticket_refused("vault_locked", VAULT_LOCKED_WORDS);
            }
        }
        let stamp = |p: &str| Self::stamp_of(gate, p);
        let got = match link::resume::redeem(&self.ep.data, &dev.id, ticket, &stamp, now_secs()) {
            Ok(r) => r,
            Err(e) => {
                if !matches!(e, link::resume::ResumeError::Expired | link::resume::ResumeError::Off) {
                    self.ep.fails.fail(self.peer);
                }
                (self.ep.audit)("", "client.resume.refused", &format!("{} {}", dev.id, e.code()));
                return self.ticket_refused(e.code(), e.words());
            }
        };
        if self.ep.tenant.is_some() && dev.by != got.person {
            (self.ep.audit)("", "client.resume.refused", &format!("other_person {}", dev.id));
            link::resume::forget_device(&self.ep.data, &dev.id);
            return self.ticket_refused("ticket_unknown", link::resume::ResumeError::Unknown.words());
        }
        match gate.login_key(&got.person) {
            Ok(mut screen) => {
                // D-CONN-2: this session never answers an approval card or a hard ask, not even by keys or clicks on the picture
                screen.limit_approvals();
                (self.ep.audit)(&got.person, "client.resume", &format!("{} {}", dev.name, dev.id));
                self.sent_seq = self.ep.ring.lock().unwrap_or_else(|e| e.into_inner()).latest();
                self.screen = Some(screen);
                iyakki_agent::appevent_extra::screen_client_opened();
                self.counted_screen = true;
                self.resumed = true;
                self.vault_was = gate.vault_unlocked(&got.person);
                say(&mut self.out, &ServerMsg::SignedIn { person: got.person.clone() });
                self.answer_mode(gate, &got.person);
                say_ticket(&mut self.out, &TicketMsg::TicketKept { ticket: Some(got.ticket), until: got.until, resumed: true });
                self.person = Some(got.person);
            }
            Err(_) => {
                // the ticket was spent and the next one is lost with this answer: the person signs in with the password and gets a new one
                link::resume::forget_device(&self.ep.data, &dev.id);
                self.ticket_refused("failed", "This computer could not open your screen without your password. Sign in with your password.");
            }
        }
    }
}
