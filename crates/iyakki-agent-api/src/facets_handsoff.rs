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

/// D-IDE-STRATEGY-1: what the Strategy picker of the AI IDE chat panel shows for one workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct StrategyInfo {
    /// The kept strategy's word (`manual`, `accept-edits`, `plan`, `auto`, `hands-off`).
    pub strategy: String,
    pub hands_off_on: bool,
    pub trusted: bool,
    pub admin: bool,
    /// The names of the paired computers an `ssh` box may name.
    pub machines: Vec<String>,
    /// The names of the workspace's git remotes a `git push` box may name.
    pub remotes: Vec<String>,
    pub vault_names: Vec<String>,
    /// The workspace's own namespace (what the teardown box covers).
    pub namespace: String,
}

/// D-IDE-STRATEGY-1: the boxes of the Hands-off checklist; everything off or empty means nothing is pre-approved.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct StrategyBoxes {
    pub secrets: Vec<String>,
    pub ssh_hosts: Vec<String>,
    pub git_remotes: Vec<String>,
    pub destructive: bool,
    pub package_mirrors: Vec<String>,
    pub teardown: bool,
}

pub trait HandsOffFacet: Send + Sync {
    /// D-IDE-STRATEGY-1: the workspace's strategy and what its Hands-off checklist may offer. The default refuses, so a core (or a split program) that has no
    /// strategies says so in words.
    fn strategy_state(&self, _policy: &Policy, _user: &str, _workspace: &str) -> Result<StrategyInfo, String> {
        Err(HANDSOFF_UNAVAILABLE.into())
    }
    /// Ask to choose `strategy` (with the boxes for Hands-off). Writes nothing; the question names exactly what is granted.
    fn strategy_propose(&self, _policy: &Policy, _user: &str, _workspace: &str, _strategy: &str, _boxes: &StrategyBoxes) -> Result<HandsOffQuestion, String> {
        Err(HANDSOFF_UNAVAILABLE.into())
    }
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
