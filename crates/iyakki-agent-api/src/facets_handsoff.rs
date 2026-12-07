//! The core's Hands-off settings as a workspace's screen reads and changes them (F-IDE-84, decision of F-IDE-73).
//!
//! WHAT: plain data ([`HandsOffInfo`], [`HandsOffQuestion`]) and the trait [`HandsOffFacet`] with a refusing default for every call. The real one
//! (`iyakki_agent::devmode::handsoff_facet::RealHandsOffFacet`) works over the core's `HandsOffStore`; the wire is
//! `iyakki_ui_rpc::served_handsoff` (the object `CoreHandsOff`).
//!
//! RULES: every call names the account and the account's policy (the core reads both from its own accounts, the screen sends neither); a
//! change is a QUESTION first ([`HandsOffFacet::propose`] writes nothing) and only [`HandsOffFacet::decide`] with the yes writes it, the same hard
//! ask as the chat tool `handsoff_set`; the vault is offered by NAME only, no value ever crosses.
//!
//! HOW TO REMOVE: delete this file, its lines in lib.rs, `served_handsoff.rs` in iyakki-ui-rpc and its lines, `handsoff_facet.rs` in iyakki-agent.

use iyakki_sec::policy::Policy;

/// The text a screen shows when the core has no Hands-off settings to give.
pub const HANDSOFF_UNAVAILABLE: &str = "unavailable: this core does not serve the Hands-off settings";

/// What the core knows about one workspace's Hands-off.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct HandsOffInfo {
    pub on: bool,
    /// The secret NAMES set aside (never values).
    pub secrets: Vec<String>,
    pub namespace: String,
    pub default_namespace: String,
    /// This computer is a trusted dev computer in the whole sense.
    pub trusted: bool,
    /// The person is an administrator.
    pub admin: bool,
    /// The names of the vault's secrets the person may pick from.
    pub vault_names: Vec<String>,
}

/// The question the person must answer before anything changes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HandsOffQuestion {
    pub call: String,
    pub summary: String,
}

pub trait HandsOffFacet: Send + Sync {
    fn state(&self, _policy: &Policy, _user: &str, _workspace: &str) -> Result<HandsOffInfo, String> {
        Err(HANDSOFF_UNAVAILABLE.into())
    }
    /// Ask to switch on (with secret names and a namespace, `None` for the default) or off. Writes nothing.
    fn propose(&self, _policy: &Policy, _user: &str, _workspace: &str, _on: bool, _secrets: &[String], _namespace: Option<&str>) -> Result<HandsOffQuestion, String> {
        Err(HANDSOFF_UNAVAILABLE.into())
    }
    /// Answer the question `call`: a yes writes it (the core checks everything again), a no changes nothing.
    fn decide(&self, _policy: &Policy, _user: &str, _workspace: &str, _call: &str, _approve: bool) -> Result<String, String> {
        Err(HANDSOFF_UNAVAILABLE.into())
    }
}

/// A core with no Hands-off settings: every call refuses in words.
pub struct NoHandsOff;
impl HandsOffFacet for NoHandsOff {}
