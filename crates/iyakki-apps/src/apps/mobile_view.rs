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
use iyakki_mobile_apps::browse::serve_browse;
use iyakki_mobile_apps::core_side::{FilesBrowse, FilesMatrix};
use iyakki_mobile_apps::features::serve_features;
use iyakki_mobile_apps::serve::serve_agents;
use std::sync::Arc;

/// The name the core's files port knows the phone's browsers by: the person's permission for a folder of the home is given to this app name
/// (Settings, Apps access) and nothing else of the phone reaches a file.
pub const BROWSE_APP: &str = "mobile-view";

/// Answer one call line for `user` from a device that holds the scope words `scopes`; `audit(action, detail)` gets `mobile.call` and
/// `mobile.call.refused` lines with the call's name and the run only (a file opened: its workspace and path, never the content).
pub fn port_call(cx: &AppCx, user: &str, scopes: &str, line: &str, audit: &mut dyn FnMut(&str, &str)) -> String {
    let work = crate::agent().host_probe().work(cx.data_dir());
    let mut files = super::app_files_port::CoreScopedFiles::new(cx.core.clone(), user, BROWSE_APP);
    port_call_with(work, &mut files, "", user, scopes, line, audit)
}

/// The same over a work facet that is handed in (the tests' real facet in a temporary folder, or a core that serves none), without a files port:
/// the browsers answer that the files are not available here.
pub fn port_call_over(work: Arc<dyn iyakki_agent_api::WorkApi>, user: &str, scopes: &str, line: &str, audit: &mut dyn FnMut(&str, &str)) -> String {
    port_call_with(work, &mut iyakki_ui_sdk::files::MemFiles::unavailable(), "", user, scopes, line, audit)
}

/// The same over a work facet AND a files port that are handed in; `home` is the person's home as the workspace list writes folders (F-MOB-182).
/// The call's name picks the port: `browse.*` and `features.*` go to the two browsers, everything else to the agent inbox.
pub fn port_call_with(work: Arc<dyn iyakki_agent_api::WorkApi>, files: &mut dyn iyakki_ui_sdk::files::FilesPort, home: &str, user: &str, scopes: &str, line: &str, audit: &mut dyn FnMut(&str, &str)) -> String {
    let mut port = super::work_port::CoreAgentsPort::new(work, user);
    let name = line.split(['\t', ' ']).nth(2).unwrap_or("");
    if name.starts_with("browse.") {
        return serve_browse(&mut FilesBrowse::new(&mut port, files, home), ScopeSet::parse(scopes), line, audit);
    }
    if name.starts_with("features.") {
        return serve_features(&mut FilesMatrix::new(&mut port, files, home), ScopeSet::parse(scopes), line, audit);
    }
    serve_agents(&mut port, ScopeSet::parse(scopes), line, audit)
}

#[cfg(test)]
#[path = "mobile_view_tests.rs"]
mod tests;
