//! What the run engine takes from a chat besides the account: the open workspace, dashboard and flow, and the limits of a run (moved from the CHAT tile with F-SDK-1483).

use std::sync::Arc;

use iyakki_shared::agent::RunLimits;

/// A chat that belongs to one AI IDE workspace: its tools reach only that folder, its chats are kept apart from every
/// other workspace's, and its system prompt names the workspace.
#[derive(Clone)]
pub struct ProjectScope {
    pub name: String,
    pub root: std::path::PathBuf,
    /// The key under which this workspace's chats are stored.
    pub key: String,
    pub features: std::path::PathBuf,
    /// The workspace's cluster, when the IDE looks for one (docs/K3S-DEV.md): the k8s_* and deploy_* tools appear in the chat
    /// when it answers.
    pub cluster: Option<ClusterLink>,
}

impl std::fmt::Debug for ProjectScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectScope").field("name", &self.name).field("root", &self.root).finish()
    }
}

/// How a workspace chat reaches its cluster.
#[derive(Clone)]
pub struct ClusterLink {
    pub slot: iyakki_shared::devcluster::Slot,
    pub namespace: String,
    pub runner: Arc<dyn iyakki_shared::wsexec::Runner>,
}

/// The DASH tile's chat: the open dashboard (what the assistant sees and edits) and how to reach the data sources.
#[derive(Clone)]
pub struct DashLink {
    pub env: Arc<iyakki_dash::tools::Env>,
    pub state: iyakki_dash::session::Shared,
}

/// The FLOWS tile's chat: the flow, run and node open on the screen, and the engine the assistant's flow tools work on.
#[derive(Clone)]
pub struct FlowsLink {
    pub env: Arc<dyn iyakki_agent_api::FlowChatEnv>,
    pub open: iyakki_flowsx::spec::SharedOpen,
}

pub fn browser_limits(p: &iyakki_sec::policy::Policy, mut l: RunLimits) -> RunLimits {
    if p.browser_agent != iyakki_sec::policy::BrowserAgent::Off {
        l.max_steps = l.max_steps.max(p.browser_max_actions as usize + 20);
        l.max_tool_calls = l.max_tool_calls.max(p.browser_max_actions as usize * 2 + 20);
    }
    l
}

