//! The Hands-off screen's facet over the core's [`HandsOffStore`] (F-IDE-84): [`iyakki_agent_api::HandsOffFacet`], served to the UI program as
//! `CoreHandsOff`. It holds one [`RealHandsOff`] per (account, workspace), so a question asked in one call is answered in the next by the same person
//! only, builds the port from the account's own policy (read by the core, never sent by the screen) and the vault's list of NAMES, and checks that a
//! workspace is a whole path of a folder that exists. The hard rules (administrator, trusted computer, namespaces, caps) stay in the store; the audit
//! line is the port's (`devmode.handsoff.set` / `.off`, by the folder's name and the secret names).
//!
//! HOW TO REMOVE: delete this file, `handsoff_facet_tests.rs` and the `mod` lines; the store, the port and the chat tools do not depend on it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use iyakki_agent_api::{HandsOffFacet, HandsOffInfo, HandsOffQuestion, StrategyBoxes, StrategyInfo};
use iyakki_shared::strategy::Strategy;
use iyakki_sec::policy::Policy;
use iyakki_ui_sdk::handsoff::{HandsOffError, HandsOffPort};

use super::handsoff::RealHandsOff;
use super::DevMode;

/// The names in a person's vault (never values); an error is the sentence of why they cannot be listed.
pub type VaultNames = Arc<dyn Fn(&str) -> Result<Vec<String>, String> + Send + Sync>;
/// The audit log of the core: (account, event, detail).
pub type Audit = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

pub struct RealHandsOffFacet {
    data: PathBuf,
    names: VaultNames,
    audit: Audit,
    open: Mutex<BTreeMap<(String, String), RealHandsOff>>,
    /// D-IDE-STRATEGY-1: the strategy question that waits for the person's yes, per (account, workspace): its id, the strategy and the boxes.
    asked: Mutex<BTreeMap<(String, String), (String, Strategy, StrategyBoxes)>>,
    seq: std::sync::atomic::AtomicU32,
}

impl RealHandsOffFacet {
    pub fn new(data: &Path, names: VaultNames, audit: Audit) -> RealHandsOffFacet {
        RealHandsOffFacet { data: data.to_path_buf(), names, audit, open: Mutex::new(BTreeMap::new()), asked: Mutex::new(BTreeMap::new()), seq: std::sync::atomic::AtomicU32::new(0) }
    }

    fn folder(workspace: &str) -> Result<PathBuf, String> {
        let p = PathBuf::from(workspace.trim());
        if !p.is_absolute() || !p.is_dir() {
            return Err("a workspace is the whole path of a folder that exists; this is not one".into());
        }
        Ok(p)
    }

    /// A fresh port for this call (state of the person and of the computer is read again every time); the held question moves in and out of it.
    fn port(&self, policy: &Policy, user: &str, workspace: &Path) -> Result<RealHandsOff, String> {
        let names = (self.names)(user)?;
        let (audit, who) = (self.audit.clone(), user.to_string());
        Ok(RealHandsOff::new(Arc::new(DevMode::open(&self.data)), policy.clone(), user.to_string(), workspace.to_path_buf(), names, Arc::new(move |e, d| audit(&who, e, d))))
    }
}

fn words(e: HandsOffError) -> String {
    e.sentence()
}

impl HandsOffFacet for RealHandsOffFacet {
    fn state(&self, policy: &Policy, user: &str, workspace: &str) -> Result<HandsOffInfo, String> {
        let w = Self::folder(workspace)?;
        let s = self.port(policy, user, &w)?.state().map_err(words)?;
        Ok(HandsOffInfo { on: s.on, secrets: s.secrets, namespace: s.namespace, default_namespace: s.default_namespace, trusted: s.trusted, admin: s.admin, vault_names: s.vault_names })
    }

    fn propose(&self, policy: &Policy, user: &str, workspace: &str, on: bool, secrets: &[String], namespace: Option<&str>) -> Result<HandsOffQuestion, String> {
        let w = Self::folder(workspace)?;
        let mut p = self.port(policy, user, &w)?;
        let ask = p.propose(on, secrets, namespace).map_err(words)?;
        // the question is held under this person and workspace; a new question replaces an older one
        self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((user.to_string(), workspace.trim().to_string()), p);
        Ok(HandsOffQuestion { call: ask.call, summary: ask.summary })
    }

    fn strategy_state(&self, policy: &Policy, user: &str, workspace: &str) -> Result<StrategyInfo, String> {
        let w = Self::folder(workspace)?;
        Ok(super::strategytools::info(&DevMode::open(&self.data), policy, &w, (self.names)(user).unwrap_or_default()))
    }

    fn strategy_propose(&self, policy: &Policy, user: &str, workspace: &str, strategy: &str, boxes: &StrategyBoxes) -> Result<HandsOffQuestion, String> {
        let w = Self::folder(workspace)?;
        let s = Strategy::from_saved(strategy).ok_or_else(|| format!("{strategy:?} is not a strategy"))?;
        let names = (self.names)(user).unwrap_or_default();
        let summary = super::strategytools::question(&DevMode::open(&self.data), policy, &w, s, boxes, &names)?;
        let call = format!("s{}", self.seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1);
        self.asked.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert((user.to_string(), workspace.trim().to_string()), (call.clone(), s, boxes.clone()));
        Ok(HandsOffQuestion { call, summary })
    }

    fn decide(&self, policy: &Policy, user: &str, workspace: &str, call: &str, approve: bool) -> Result<String, String> {
        let key = (user.to_string(), workspace.trim().to_string());
        // a strategy question (id `sN`) is answered here; a wrong id leaves it waiting
        {
            let mut asked = self.asked.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if asked.get(&key).is_some_and(|(id, _, _)| id == call) {
                let (_, s, boxes) = asked.remove(&key).unwrap_or((String::new(), Strategy::Manual, StrategyBoxes::default()));
                drop(asked);
                if !approve {
                    return Ok("Not changed: you said no.".into());
                }
                let w = Self::folder(workspace)?;
                let (audit, who) = (self.audit.clone(), user.to_string());
                let names = (self.names)(user).unwrap_or_default();
                return super::strategytools::apply(&DevMode::open(&self.data), policy, user, &move |e, d| audit(&who, e, d), &w, s, &boxes, &names);
            }
        }
        let mut held = self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(p) = held.get_mut(&key) else { return Err("there is no such question waiting".into()) };
        // the answer is checked against the person's policy as it is NOW (a role changed after the question is not honoured)
        p.set_policy(policy.clone());
        let r = p.decide(call, approve).map_err(words);
        // a question that was answered (or refused by the core at the yes) is gone; a wrong id leaves it waiting
        if r.is_ok() || !r.as_ref().err().is_some_and(|e| e.contains("no such question")) {
            held.remove(&key);
        }
        r
    }
}

#[cfg(test)]
#[path = "handsoff_facet_tests.rs"]
mod tests;
