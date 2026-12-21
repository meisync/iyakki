//! An external agent (Claude Code and the like) used as a plain text model for a picture: one request in, one text out,
//! no tools, an empty working folder. TALES uses it so the pictures are drawn by the same writer the person chose for the
//! story, not by a smaller model somewhere else.

use std::path::PathBuf;
use std::sync::Arc;

use zeroize::Zeroizing;

use crate::chat::{ChatBackend, Message, Role};
use crate::extagent::bridge::Audit;
use crate::extagent::run::{start, RunRequest};
use crate::extagent::{ExternalAgent, NoTools};

pub struct AgentChat {
    pub agent: Arc<dyn ExternalAgent>,
    pub workspace: PathBuf,
    pub model: String,
    pub key: Option<Zeroizing<String>>,
    /// The vault reference of the agent's key: the core (this process) reads it when the run starts; the UI program only names it (D-SPLIT-03-SECRETS).
    pub key_ref: String,
    pub audit: Audit,
    pub on_usage: Arc<dyn Fn(&str, &str, u64, u64) + Send + Sync>,
    pub exe: PathBuf,
    /// KI-3938: the core's services, to give a Claude Code run its private config folder when the login lives in the person's vault.
    pub svc: Option<Arc<crate::services::Services>>,
}

impl ChatBackend for AgentChat {
    fn complete(&self, history: &[Message]) -> Result<String, String> {
        let system = history.iter().filter(|m| m.role == Role::System).map(|m| m.content.clone()).collect::<Vec<_>>().join("\n\n");
        let prompt = history.iter().filter(|m| m.role != Role::System).map(|m| m.content.clone()).collect::<Vec<_>>().join("\n\n");
        // a Claude Code login kept in the vault (no plain file): the run gets its private folder, or is refused in words (no half login)
        let claude_folder = match &self.svc {
            Some(svc) if self.agent.id() == crate::extagent::CLAUDE_CODE && self.key.is_none() && self.agent.cfg_key_ref().is_empty() => crate::extagent::vaultcred::claude_run_folder(svc, &svc.agent_user_now())?,
            _ => None,
        };
        let key = match (&self.key, &self.svc) {
            (Some(k), _) => Some(k.clone()),
            (None, Some(svc)) if !self.key_ref.is_empty() => Some(iyakki_shared::keyref::resolve_key(&svc.secrets, &self.key_ref, "API key of this agent", "Settings -> Agents")?),
            _ => None,
        };
        let req = RunRequest {
            agent: self.agent.clone(),
            workspace: self.workspace.clone(),
            prompt,
            system: Arc::new(move || system.clone()),
            model: self.model.clone(),
            resume: None,
            tools: Arc::new(NoTools),
            limits: crate::agent::RunLimits { max_seconds: 600, max_steps: 1, ..Default::default() },
            allow_auto: false,
            key,
            audit: self.audit.clone(),
            exe: self.exe.clone(),
            on_session: Arc::new(|_| {}),
            on_usage: self.on_usage.clone(),
            no_tools: true,
            hands_off: None,
            boxes: Default::default(),
            claude_folder,
            fresh_prompt: None,
        };
        let h = start(req);
        let text = iyakki_shared::story::follow_agent_run(&h, &|| false, &mut |_| {}, &mut |_| {})?;
        if text.trim().is_empty() {
            Err("the agent sent no answer".into())
        } else {
            Ok(text)
        }
    }
}
