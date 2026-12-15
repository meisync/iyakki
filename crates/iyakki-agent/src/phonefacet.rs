//! `Core::phone()` of the real core (F-NET-40, D-BT-PHONE-1): the phone of the PERSON ON THE SCREEN, not one facet for the computer.
//!
//! WHAT: [`PersonPhone`] is a [`Phone`] that on every call asks who is signed in (the live record, `Resume::live_screen`) and hands the call to
//! `phonetools::phone_for(person, data dir)`, the same per-person phone the chat tools and the flow steps use, so the chosen phone, the allowed list, the
//! flow approvals and the hourly caps are one per person whichever door asks. Nobody signed in: every action says so in a sentence and reads show nothing.
//! The link under it is `ProfilePhone`; until the Bluetooth channel exists (F-NET-37) it answers "the Bluetooth channel to the phone is not built yet".
//!
//! HOW TO REMOVE: delete this file, its tests, the `phone` field and `Core::phone` override of `AgentCore`, and the `pub mod` line.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_core_api::phone::*;

type Who = Arc<dyn Fn() -> Option<String> + Send + Sync>;

const NOBODY: &str = "nobody is signed in, so there is no phone to use";

pub struct PersonPhone {
    dir: PathBuf,
    who: Who,
}

impl PersonPhone {
    /// The person on the screen of the machine whose data folder is `dir`.
    pub fn on_screen(dir: &Path) -> PersonPhone {
        let d = dir.to_path_buf();
        PersonPhone { dir: dir.to_path_buf(), who: Arc::new(move || iyakki_core_local::resume::Resume::new(&d).live_screen()) }
    }

    /// With the person named by `who` (tests).
    pub fn with_who(dir: &Path, who: Who) -> PersonPhone {
        PersonPhone { dir: dir.to_path_buf(), who }
    }

    fn mine(&self) -> Option<Arc<dyn Phone>> {
        (self.who)().map(|u| crate::phonetools::phone_for(&u, &self.dir))
    }

    fn with<T>(&self, f: impl FnOnce(&dyn Phone) -> Result<T, String>) -> Result<T, String> {
        match self.mine() {
            Some(p) => f(&*p),
            None => Err(NOBODY.into()),
        }
    }
}

impl Phone for PersonPhone {
    fn status(&self) -> PhoneStatus {
        match self.mine() {
            Some(p) => p.status(),
            None => PhoneStatus { phone: None, connected: false, messages_supported: false, call: None, unread: 0 },
        }
    }
    fn phones(&self) -> Vec<String> {
        self.mine().map(|p| p.phones()).unwrap_or_default()
    }
    fn choose_phone(&self, name: &str) -> Result<String, String> {
        self.with(|p| p.choose_phone(name))
    }
    fn messages(&self, max: usize) -> Result<Vec<Message>, String> {
        self.with(|p| p.messages(max))
    }
    fn calls(&self) -> Result<Vec<CallInfo>, String> {
        self.with(|p| p.calls())
    }
    fn contacts(&self) -> Result<Vec<PhoneContact>, String> {
        self.with(|p| p.contacts())
    }
    fn plan_send(&self, to: &str, text: &str) -> Result<Plan, String> {
        self.with(|p| p.plan_send(to, text))
    }
    fn plan_call(&self, to: &str) -> Result<Plan, String> {
        self.with(|p| p.plan_call(to))
    }
    fn send(&self, to: &str, text: &str, approval: &Approval) -> Result<(), String> {
        self.with(|p| p.send(to, text, approval))
    }
    fn call(&self, to: &str, approval: &Approval) -> Result<(), String> {
        self.with(|p| p.call(to, approval))
    }
    fn answer(&self) -> Result<(), String> {
        self.with(|p| p.answer())
    }
    fn hangup(&self) -> Result<(), String> {
        self.with(|p| p.hangup())
    }
    fn allowed(&self) -> Vec<AllowedNumber> {
        self.mine().map(|p| p.allowed()).unwrap_or_default()
    }
    fn allow_add(&self, name: &str, number: &str, kind: NumberKind, approval: &Approval) -> Result<(), String> {
        self.with(|p| p.allow_add(name, number, kind, approval))
    }
    fn allow_edit(&self, old_number: &str, name: &str, number: &str, kind: NumberKind, approval: &Approval) -> Result<(), String> {
        self.with(|p| p.allow_edit(old_number, name, number, kind, approval))
    }
    fn allow_remove(&self, number: &str, approval: &Approval) -> Result<(), String> {
        self.with(|p| p.allow_remove(number, approval))
    }
    fn approve_flow(&self, flow: &str, numbers: &[String], send: bool, call: bool, digest: &str, approval: &Approval) -> Result<(), String> {
        self.with(|p| p.approve_flow(flow, numbers, send, call, digest, approval))
    }
    fn flow_approvals(&self) -> Vec<FlowPhoneApproval> {
        self.mine().map(|p| p.flow_approvals()).unwrap_or_default()
    }
    fn revoke_flow(&self, flow: &str) -> Result<(), String> {
        self.with(|p| p.revoke_flow(flow))
    }
    fn flow_send(&self, flow: &str, run: &str, to: &str, text: &str, digest: &str) -> Result<(), String> {
        self.with(|p| p.flow_send(flow, run, to, text, digest))
    }
    fn flow_call(&self, flow: &str, run: &str, to: &str, digest: &str) -> Result<(), String> {
        self.with(|p| p.flow_call(flow, run, to, digest))
    }
}

#[cfg(test)]
#[path = "phonefacet_tests.rs"]
mod tests;
