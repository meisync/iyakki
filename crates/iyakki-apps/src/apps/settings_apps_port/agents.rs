//! The part of `settings_apps_port.rs` that belongs to the `agents` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

/// Settings -> App events: the core's event registrations of the person's apps.
pub(crate) trait AppEventsPort: UserPort {
    /// The core's app events (registrations, switches, permissions).
    fn app_events(&self) -> &dyn AppEvents;
}

impl AppEventsPort for AppCx {
    fn app_events(&self) -> &dyn AppEvents {
        self.core.app_events()
    }
}

/// Settings -> Apps access: what installed apps were allowed, taking it away, limiting it, and telling the app.
pub(crate) trait AppAccessPort: AppEventsPort {
    /// Take one capability from one installation (the broker applies it at its next call). `Ok(false)`: it did not hold it.
    fn access_revoke(&self, installation: &str, capability: &str) -> Result<bool, String>;
    /// Limit one capability to `hours` (or none). `Ok(false)`: no such grant.
    fn access_limit(&self, installation: &str, capability: &str, hours: Option<u32>) -> Result<bool, String>;
}

impl AppAccessPort for AppCx {
    fn access_revoke(&self, installation: &str, capability: &str) -> Result<bool, String> {
        self.agent.helpers_b6().access_revoke(AppCx::data_dir(self), installation, capability)
    }
    fn access_limit(&self, installation: &str, capability: &str, hours: Option<u32>) -> Result<bool, String> {
        self.agent.helpers_b6().access_limit(AppCx::data_dir(self), installation, capability, hours)
    }
}

/// Settings -> Host access: the environment the host-folder dialogs work in.
pub(crate) trait HostAccessPort: UserPort {
    /// What the host-folder dialogs need (the data folder, the person, where imports go, the audit sink).
    fn host_env(&self) -> HostEnv;
}

impl HostAccessPort for AppCx {
    fn host_env(&self) -> HostEnv {
        super::super::super::hostfiles::env_for_cx(self)
    }
}

/// Settings -> Assistant: the work history of the workspaces (the knowledge base), the Waiting ledger and its rules.
pub(crate) trait AssistantPort: BasePort {
    /// Where the history of the person's workspaces is kept.
    fn kb_source(&self) -> std::sync::Arc<dyn iyakki_memx::kb::KbSource>;
    /// The pending-work ledger (the person's Waiting settings and wakes left).
    fn pending_ledger(&self) -> std::sync::Arc<dyn iyakki_agent_api::pending::AgentPending>;
    /// The rows of the Waiting settings for these settings.
    fn pendingplus_settings_rows(&self, s: &iyakki_shared::pending::Settings, wakes_left: u32) -> Vec<iyakki_shared::pendingplus::Row>;
    /// Change one Waiting setting by its key (checked); the words of a refusal.
    fn pendingplus_apply_setting(&self, s: &mut iyakki_shared::pending::Settings, key: &str, value: &str) -> Result<(), String>;
}

impl AssistantPort for AppCx {
    fn kb_source(&self) -> std::sync::Arc<dyn iyakki_memx::kb::KbSource> {
        iyakki_chatrun::apps::RunCx::kb_source(&self.0)
    }
    fn pending_ledger(&self) -> std::sync::Arc<dyn iyakki_agent_api::pending::AgentPending> {
        self.pendingapi()
    }
    fn pendingplus_settings_rows(&self, s: &iyakki_shared::pending::Settings, wakes_left: u32) -> Vec<iyakki_shared::pendingplus::Row> {
        self.agent.pendingplus_settings_rows(s, wakes_left)
    }
    fn pendingplus_apply_setting(&self, s: &mut iyakki_shared::pending::Settings, key: &str, value: &str) -> Result<(), String> {
        self.agent.pendingplus_apply_setting(s, key, value)
    }
}

/// The two slow requests of the Agents page (a test of an agent, a check of a key's models): they run on a worker thread.
pub(crate) trait AgentTester: Send + Sync {
    /// The version, the sign-in check, then one tiny request through the same machinery a chat uses. The agent's key (named in its settings) is read by the core, never here; `key_ref` is kept for callers.
    fn test(&self, agent: std::sync::Arc<dyn iyakki_shared::extagent::ExternalAgent>, key_ref: Option<String>) -> Result<String, String>;
    /// Which models a provider's key can use, in words.
    fn check_models(&self, provider: &str) -> Result<String, String>;
}

struct RealAgentTester(std::sync::Arc<dyn iyakki_agent_api::ServicesHandle>);

impl AgentTester for RealAgentTester {
    fn test(&self, agent: std::sync::Arc<dyn iyakki_shared::extagent::ExternalAgent>, _key_ref: Option<String>) -> Result<String, String> {
        let svc = &self.0;
        // the key named by the agent's settings is read by the CORE when it starts the run (this program has no unlocked vault, D-SPLIT-03-SECRETS)
        test_agent(&*svc.ext_status(), svc.extagent_facet(), agent, &std::env::temp_dir())
    }
    fn check_models(&self, provider: &str) -> Result<String, String> {
        self.0.check_models(provider, None).map(|r| r.words())
    }
}

/// Settings -> Agents: the agents' configuration and status, the CLI tile's install, the vault names, and the slow requests.
pub(crate) trait AgentsPort: BasePort + SecretsPort {
    /// The agents' configuration as the chat reads it (the settings with the paths filled in).
    fn agents_cfg(&self) -> iyakki_shared::extagentcfg::AgentsCfg;
    /// What was found about each agent (installed, version, signed in) and the models its program lists.
    fn ext_status(&self) -> std::sync::Arc<dyn iyakki_agent_api::ExtStatusApi>;
    /// What installing this program from the CLI tile would run, in words; none when it cannot be installed from here.
    fn cli_install_plan(&self, cli: &str) -> Option<String>;
    /// Start the install in the CLI tile (progress is there).
    fn cli_install(&self, cli: &str) -> Result<(), String>;
    /// F-SDK-9956: where the install of this program stands in the core's installer (none: no install ran).
    fn cli_job(&self, _cli: &str) -> Option<iyakki_shared::clis::Job> {
        None
    }
    /// F-SDK-9956: stop the install that is downloading.
    fn cli_cancel(&self, _cli: &str) -> Result<(), String> {
        Err("This install cannot be stopped from here.".into())
    }
    /// The sender of the slow requests.
    fn agent_tester(&self) -> std::sync::Arc<dyn AgentTester>;
    /// Whether the person is signed in to the vendor program (the vendor's own status; never a password).
    fn agent_login_state(&self, agent: &str, installed: bool) -> crate::agent_login::State;
    /// KI-3938: where the Claude Code and Copilot logins are kept now (agent id, one sentence; never a token or a path).
    fn login_storage_rows(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// KI-3938: move one agent's plain-file login into the person's vault (the person said yes); the words and whether it went well.
    fn login_move_plain(&self, _agent: &str) -> (String, bool) {
        ("Keeping logins in the vault is not available here.".into(), false)
    }
}

impl AgentsPort for AppCx {
    fn agents_cfg(&self) -> iyakki_shared::extagentcfg::AgentsCfg {
        iyakki_chatrun::apps::RunCx::agents_cfg(&self.0)
    }
    fn ext_status(&self) -> std::sync::Arc<dyn iyakki_agent_api::ExtStatusApi> {
        iyakki_chatrun::apps::RunCx::ext_status(&self.0)
    }
    fn cli_install_plan(&self, cli: &str) -> Option<String> {
        self.services.clis().install_plan(cli)
    }
    fn cli_install(&self, cli: &str) -> Result<(), String> {
        let r = self.services.clis().install(cli, &self.session.user);
        iyakki_shared::extagent::signlog::emit(format!("agent {cli}: install asked kind=install person={} result={}", self.session.user, match &r { Ok(()) => "started".to_string(), Err(e) => format!("refused reason={e:?}") }));
        r
    }
    fn cli_job(&self, cli: &str) -> Option<iyakki_shared::clis::Job> {
        self.services.clis().job(cli)
    }
    fn cli_cancel(&self, cli: &str) -> Result<(), String> {
        let r = self.services.clis().cancel_install(cli);
        iyakki_shared::extagent::signlog::emit(format!("agent {cli}: install cancel asked person={} result={}", self.session.user, if r.is_ok() { "ok" } else { "refused" }));
        r
    }
    fn agent_tester(&self) -> std::sync::Arc<dyn AgentTester> {
        std::sync::Arc::new(RealAgentTester(self.services.clone()))
    }
    fn agent_login_state(&self, agent: &str, installed: bool) -> crate::agent_login::State {
        crate::agent_login::state(self, agent, installed)
    }
    fn login_storage_rows(&self) -> Vec<(String, String)> {
        crate::agent_login::login_storage(self, &crate::agent().ext_login().login_home(&self.session.user, AppCx::data_dir(self)))
    }
    fn login_move_plain(&self, agent: &str) -> (String, bool) {
        crate::agent_login::move_login_to_vault(self, agent, &crate::agent().ext_login().login_home(&self.session.user, AppCx::data_dir(self)))
    }
}

/// The test button: the version, the sign-in status, then one tiny request through the same machinery a chat uses.
fn test_agent(status: &dyn iyakki_agent_api::ExtStatusApi, runner: std::sync::Arc<dyn iyakki_agent_api::ExtAgentFacet>, agent: std::sync::Arc<dyn iyakki_shared::extagent::ExternalAgent>, ws: &std::path::Path) -> Result<String, String> {
    let st = iyakki_shared::extagent::detect(agent.as_ref(), crate::agent().exec().system().as_ref(), ws);
    status.set(&agent.id(), st.clone());
    if !st.ready() {
        return Err(st.fix);
    }
    let req = iyakki_agent_api::ExtRunSpec {
        agent: agent.id(),
        workspace: ws.to_path_buf(),
        prompt: "Reply with the single word OK.".into(),
        system: std::sync::Arc::new(String::new),
        model: agent.cfg_model(),
        resume: None,
        tools: std::sync::Arc::new(iyakki_shared::agent::NoTools),
        limits: iyakki_shared::agent::RunLimits { max_steps: 1, max_seconds: 90, ..Default::default() },
        allow_auto: false,
        key: None,
        audit: std::sync::Arc::new(|_, _| {}),
        exe: crate::apps::linuxwin_port::core_program().unwrap_or_default(),
        on_session: std::sync::Arc::new(|_| {}),
        on_usage: std::sync::Arc::new(|_, _, _, _| {}),
        // one tiny question with no tools: the only kind of run the program may start from its side (the core builds the rest, with the key)
        no_tools: true,
        fresh_prompt: None,
    };
    // as plain data: the core builds the run itself, the key named in the agent's settings is read from the person's vault THERE
    let h = runner.start_plain(iyakki_agent_api::PlainRunReq::from_spec(&req)?);
    while let Ok(e) = h.events.recv_timeout(std::time::Duration::from_secs(120)) {
        match e {
            iyakki_shared::agent::RunEvent::Final { text } => return Ok(format!("{} {}: answered “{}”.", agent.label(), st.version, text.trim().chars().take(40).collect::<String>())),
            iyakki_shared::agent::RunEvent::Failed { error } => return Err(error),
            iyakki_shared::agent::RunEvent::Stopped { reason } => return Err(reason),
            _ => {}
        }
    }
    Err("No answer within two minutes.".into())
}

/// The part of the Lemonade pages that is not one services call: the speech and the provider that a detection saves, run on a worker.
pub(crate) trait DetectOps: Send + Sync {
    /// The quick HTTP client for a short GET (the server type is asked with it).
    fn quick_upstream(&self) -> std::sync::Arc<dyn iyakki_proxy::Upstream>;
    /// Put a secret into the system vault.
    fn secret_system_set(&self, name: &str, value: &str) -> Result<(), iyakki_shared::vault::VaultError>;
    /// Save a provider into the settings (checked like every change).
    fn provider_upsert(&self, cfg: iyakki_shared::providers::ProviderCfg) -> Result<(), String>;
}

pub(crate) struct RealDetectOps(pub(crate) std::sync::Arc<dyn iyakki_agent_api::ServicesHandle>);

impl DetectOps for RealDetectOps {
    fn quick_upstream(&self) -> std::sync::Arc<dyn iyakki_proxy::Upstream> {
        self.0.quick_upstream()
    }
    fn secret_system_set(&self, name: &str, value: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        self.0.vault_facet().system_set(name, value)
    }
    fn provider_upsert(&self, cfg: iyakki_shared::providers::ProviderCfg) -> Result<(), String> {
        self.0.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).upsert_provider(cfg).map_err(|e| e.to_string())
    }
}

/// Settings -> Models, the Lemonade pages and the provider forms: the services behind them, the agent's facets, the story store and the AI client.
/// The agent's facets and the AI client, for the pages that ask for the words of a place, the machine's profile, the voice desk and so on.
pub(crate) trait AgentPort: BasePort {
    /// The agent's facets (a fake answers with the default and records the call).
    fn agent(&self) -> &dyn iyakki_agent_api::AgentApi;
    /// The same, as a handle a worker thread can hold.
    fn agent_arc(&self) -> std::sync::Arc<dyn iyakki_agent_api::AgentApi>;
    /// The AI client (provider checks, tests and one chat turn, the speech engines); cloned into a worker.
    fn ai(&self) -> std::sync::Arc<dyn iyakki_agent_api::AiRead>;
    /// The speech engines of this computer.
    fn host_tts(&self) -> std::sync::Arc<dyn iyakki_agent_api::HostTtsApi> {
        self.ai().host_tts()
    }
}

impl AgentPort for AppCx {
    fn agent(&self) -> &dyn iyakki_agent_api::AgentApi {
        &*self.agent
    }
    fn agent_arc(&self) -> std::sync::Arc<dyn iyakki_agent_api::AgentApi> {
        self.agent.clone()
    }
    fn ai(&self) -> std::sync::Arc<dyn iyakki_agent_api::AiRead> {
        iyakki_chatrun::apps::RunCx::ai(&self.0)
    }
}
