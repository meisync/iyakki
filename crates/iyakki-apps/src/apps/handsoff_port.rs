//! The SDK's `HandsOffPort` over the core's Hands-off facet (F-IDE-84): what the Hands-off screen of the AI IDE is handed.
//!
//! WHAT: [`CoreHandsOffPort`] maps the agent API's `HandsOffFacet` (the facade getter `host_probe().handsoff(..)`) to the SDK's plain types for ONE
//! signed-in person and ONE workspace. The port only maps; the core decides everything (who may change it, whether the computer is trusted, which
//! secret names exist, the question and the audit line). The vault is offered by name only, so no value passes here.
//!
//! HOW TO REMOVE: delete this file, its `pub mod` line in mod.rs and the mount in the AI IDE.

use std::sync::Arc;

use iyakki_agent_api::{HandsOffFacet, HANDSOFF_UNAVAILABLE};
use iyakki_sec::policy::Policy;
use iyakki_ui_sdk::handsoff::{HandsOffAsk, HandsOffError, HandsOffPort, HandsOffState};

pub struct CoreHandsOffPort {
    facet: Arc<dyn HandsOffFacet>,
    policy: Policy,
    user: String,
    workspace: String,
}

impl CoreHandsOffPort {
    /// Over a facet the core gave (`crate::agent().host_probe().handsoff(data_dir)`), for `user` and the workspace folder `workspace`.
    pub fn new(facet: Arc<dyn HandsOffFacet>, policy: Policy, user: &str, workspace: &str) -> CoreHandsOffPort {
        CoreHandsOffPort { facet, policy, user: user.to_string(), workspace: workspace.to_string() }
    }
}

fn err(e: String) -> HandsOffError {
    if e == HANDSOFF_UNAVAILABLE {
        HandsOffError::Unavailable
    } else {
        HandsOffError::Refused(e)
    }
}

impl HandsOffPort for CoreHandsOffPort {
    fn state(&mut self) -> Result<HandsOffState, HandsOffError> {
        let s = self.facet.state(&self.policy, &self.user, &self.workspace).map_err(err)?;
        Ok(HandsOffState { on: s.on, secrets: s.secrets, namespace: s.namespace, default_namespace: s.default_namespace, trusted: s.trusted, admin: s.admin, vault_names: s.vault_names })
    }

    fn propose(&mut self, on: bool, secrets: &[String], namespace: Option<&str>) -> Result<HandsOffAsk, HandsOffError> {
        let q = self.facet.propose(&self.policy, &self.user, &self.workspace, on, secrets, namespace).map_err(err)?;
        Ok(HandsOffAsk { call: q.call, summary: q.summary })
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, HandsOffError> {
        self.facet.decide(&self.policy, &self.user, &self.workspace, call, approve).map_err(err)
    }
}

#[cfg(test)]
#[path = "handsoff_port_tests.rs"]
mod tests;
