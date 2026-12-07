//! The computer's side of the Mobile view (F-MOB-48, D-MOBILE-60, EXPERIMENTAL): SDK apps that run ON a phone ask this computer's core through
//! small call lines. A call reaches this file only after the client session authenticated the device, signed the person in and read the
//! device's scopes from the broker; here the call's own scope is checked (`iyakki_mobile_apps::serve`) and only then is the core's work
//! facet asked, through the same adapter the AI IDE's agent inbox uses on the computer's own screen (`CoreAgentsPort`), as that person.
//!
//! Every change goes to the core with the person's press as the answer (the adapter's rule): the press was made on the phone, on a labelled
//! control of the SDK's agent inbox, and the DEVICE holds the scope the person gave it for exactly that. A phone without `work.approve`
//! never reaches `answer_card`, whatever it sends.
//! HOW TO REMOVE: delete this file and its `pub mod` line, `Shell::client_port_call` and the `port_call` of the two screens.

use super::*;
use iyakki_mobile_apps::scope::ScopeSet;
use iyakki_mobile_apps::serve::serve_agents;
use std::sync::Arc;

/// Answer one call line for `user` from a device that holds the scope words `scopes`; `audit(action, detail)` gets `mobile.call` and
/// `mobile.call.refused` lines with the call's name and the run only.
pub fn port_call(cx: &AppCx, user: &str, scopes: &str, line: &str, audit: &mut dyn FnMut(&str, &str)) -> String {
    port_call_over(crate::agent().host_probe().work(cx.data_dir()), user, scopes, line, audit)
}

/// The same over a work facet that is handed in (the tests' real facet in a temporary folder, or a core that serves none).
pub fn port_call_over(work: Arc<dyn iyakki_agent_api::WorkApi>, user: &str, scopes: &str, line: &str, audit: &mut dyn FnMut(&str, &str)) -> String {
    let mut port = super::work_port::CoreAgentsPort::new(work, user);
    serve_agents(&mut port, ScopeSet::parse(scopes), line, audit)
}

#[cfg(test)]
#[path = "mobile_view_tests.rs"]
mod tests;
