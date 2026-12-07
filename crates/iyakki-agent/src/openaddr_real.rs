//! `OpenAddress` on this machine (F-SDK-3904): an app's link, asked through the core, answered on a card, opened only after a yes.
//! The checks and the waiting list are `iyakki_core_api::openaddr`; this adds the clock and the audit. A line of the audit names the app and the HOST
//! only (never the path, the query or the fragment: a link can carry a token), and the outcome (ask, refused, allowed, denied, gone).

use crate::services::Services;
use iyakki_core_api::openaddr::{AddressCard, OpenAddress, OpenBook};
use std::sync::{Arc, Mutex};

pub struct AgentOpenAddress {
    services: Arc<Services>,
    book: OpenBook,
    audit: Mutex<Vec<String>>,
}

impl AgentOpenAddress {
    pub fn new(services: Arc<Services>) -> AgentOpenAddress {
        AgentOpenAddress { services, book: OpenBook::new(), audit: Mutex::new(Vec::new()) }
    }

    fn log(&self, user: &str, line: String) {
        self.services.browser.audit(user, "open_address", &line);
        let mut a = self.audit.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        a.push(line);
        if a.len() > 200 {
            a.remove(0);
        }
    }

    /// The audit lines kept in memory (tests and the doctor): app, host and outcome only.
    pub fn audit(&self) -> Vec<String> {
        self.audit.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

fn now_ms() -> u64 {
    (crate::clock::now_unix().max(0) as u64) * 1000
}

impl OpenAddress for AgentOpenAddress {
    fn ask(&self, user: &str, app: &str, address: &str) -> Result<AddressCard, String> {
        match self.book.ask(user, app, address, now_ms()) {
            Ok(card) => {
                self.log(user, format!("ask {app}: {}", card.host));
                Ok(card)
            }
            Err(e) => {
                // a refused address is logged by its scheme-less kind of refusal, never by its text
                self.log(user, format!("refuse {app}"));
                Err(e)
            }
        }
    }

    fn answer(&self, user: &str, id: &str, allow: bool) -> Result<Option<String>, String> {
        match self.book.answer(user, id, allow, now_ms()) {
            Ok(Some(address)) => {
                let host = iyakki_core_api::openaddr::check_address(&address).map(|c| c.host).unwrap_or_default();
                self.log(user, format!("allow {host}"));
                Ok(Some(address))
            }
            Ok(None) => {
                self.log(user, "deny".into());
                Ok(None)
            }
            Err(e) => {
                self.log(user, "answer gone".into());
                Err(e)
            }
        }
    }
}

#[cfg(test)]
#[path = "openaddr_real_tests.rs"]
mod tests;
