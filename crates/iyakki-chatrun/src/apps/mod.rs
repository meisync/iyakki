//! The assistant's run engine below the apps (F-SDK-1483): the context of an app ([`RunCx`]), the chat tool chain, the run starter the core serves over the UI socket
//! and everything they call. The apps re-export every name under its old path.

use std::sync::Arc;

use iyakki_shared::chat::ChatBackend;
use iyakki_shared::aiconfig::AiConfig;
use iyakki_shared::mcp::ServerSpec;
use iyakki_core_api::HostApi;

use crate::accounts::Session;

pub mod app_tools;
pub mod toolreg_builtin;
pub mod browser_data;
pub mod browser_forms;
pub mod download_open;
pub mod browser_downloads;
pub mod browser_speed;
pub mod browser_headers;
pub mod browser_media;
pub mod cameras;
pub mod chat;
pub mod platform_services;
pub mod remotefiles;
pub mod chat_port;
pub mod chat_browser_data;
pub mod chat_camvision;
pub mod chat_embedbrowser;
pub mod chat_appevents;
pub mod chat_embedcameras;
pub mod chat_features;
pub mod chat_work;
pub mod task_runs;
pub mod chat_soundvoice;
pub mod chat_embedmedia;
pub mod chat_hostname;
pub mod chat_tales_add;
pub mod chat_annotate;
pub mod chat_app_open;
pub mod chat_open_site;
pub mod chat_themes;
pub mod chat_monitor;
pub mod chat_devicetest;
pub mod chat_resume;
pub mod chat_runs;
pub mod chat_widgets;
pub mod chat_settings;
pub mod chat_settings_assistant;
pub mod chat_tools;
pub mod core_run;
pub mod mine_spawn;
pub mod tool_chain;
pub mod tool_list;
pub mod browser_config;
pub mod browser_clear;
pub mod browser_tuning;
pub mod browser_thumbs;
pub mod browser_report;
pub mod site_apps;
pub mod runs_port;
pub mod browser_plugins;
pub mod browser_badsites;
pub mod browser_block;

/// Everything an app may use. Cloning is cheap (shared handles).
#[derive(Clone)]
pub struct RunCx {
    pub session: Session,
    pub host: Arc<dyn HostApi>,
    pub cfg: AiConfig,
    pub chat: Arc<dyn ChatBackend>,
    pub audit: Arc<dyn iyakki_agent_api::AuditApi>,
    pub store: crate::accounts::UsersRef,
    pub mcp_servers: Vec<ServerSpec>,
    pub services: Arc<dyn iyakki_agent_api::ServicesHandle>,
    /// Web access for the browser (checked against the user's host policy by the browser itself).
    pub web: Arc<dyn iyakki_web::Fetch>,
    /// The machine, for what a tile used to read from `/proc` and `/sys` itself (UI/OS split, F-ARCH-05).
    pub os: Arc<dyn iyakki_core_api::Os>,
    /// The core, for what the UI used to take from the agent directly (the mixer first; docs/development/UI-BOUNDARY.md).
    pub core: Arc<dyn iyakki_core_api::Core>,
    /// The agent's functions the UI calls, as a generated facade (dist/split/gen_facade.py): a test gives `FakeAgentApi`.
    pub agent: Arc<dyn iyakki_agent_api::AgentApi>,
    /// A handle on the store facets that replaces the real one (a test gives `FakeStoreFacets`); `None`: the real one over `services` (see [`RunCx::storeapi`]).
    pub store_facets: Option<Arc<dyn iyakki_agent_api::StoreFacets>>,
}

impl RunCx {
    /// The data folder of this install (what the UI used to read as `services.dir()`).
    pub fn data_dir(&self) -> &std::path::Path {
        self.services.dir()
    }

    /// The agent's facets over the person's services, one accessor each (alpha.6 split F: the UI asks the context, not `services`, so the day the
    /// context holds the facets itself no app changes).
    pub fn b0(&self) -> Arc<dyn iyakki_agent_api::B0Services> {
        self.services.b0()
    }

    pub fn b3(&self) -> Arc<dyn iyakki_agent_api::ServicesFacetB3> {
        self.services.b3()
    }

    pub fn b4(&self) -> Arc<dyn iyakki_agent_api::ServicesFacetB4> {
        self.services.b4()
    }

    pub fn b5(&self) -> Arc<dyn iyakki_agent_api::ServicesFacetB5> {
        self.services.b5()
    }

    pub fn voicedesk_facet(&self) -> Arc<dyn iyakki_agent_api::VoiceDeskFacet> {
        self.services.voicedesk_facet()
    }

    pub fn extagent_facet(&self) -> Arc<dyn iyakki_agent_api::ExtAgentFacet> {
        self.services.extagent_facet()
    }

    pub fn tasks_facet(&self) -> Arc<dyn iyakki_agent_api::TasksFacet> {
        self.services.tasks_facet()
    }

    pub fn flows_facet(&self) -> Arc<dyn iyakki_agent_api::FlowsFacet> {
        self.services.flows_facet()
    }

    /// The device watch (the things plugged in and the ones the person trusts).
    pub fn devwatch(&self) -> Arc<dyn iyakki_agent_api::DevWatchApi> {
        self.services.devwatch()
    }

    /// The browser state (the person's consent, the jobs the shell serves) and the screen and camera hubs.
    pub fn browser(&self) -> Arc<dyn iyakki_agent_api::BrowserStateApi> {
        self.services.browser()
    }

    /// The questions the assistant asks about the person's browser and their answers.
    pub fn browser_consent(&self) -> Arc<dyn iyakki_agent_api::ConsentApi> {
        self.services.browser_consent()
    }

    /// The queue between the assistant's browser tools and the page engine the shell services.
    pub fn browser_jobs(&self) -> Arc<dyn iyakki_agent_api::BrowserJobsApi> {
        self.services.browser_jobs()
    }

    pub fn screen(&self) -> Arc<dyn iyakki_agent_api::ScreenCaptureApi> {
        self.services.screen()
    }

    pub fn camera(&self) -> Arc<dyn iyakki_agent_api::CameraHubApi> {
        self.services.camera()
    }

    /// The chat sessions, skills, runs, MCP servers, skill packages and background jobs of the person (stores that stay in the agent).
    pub fn sessions(&self) -> Arc<dyn iyakki_agent_api::SessionApi> {
        self.services.sessions()
    }

    pub fn skills(&self) -> Arc<dyn iyakki_agent_api::SkillApi> {
        self.services.skills()
    }

    pub fn runs(&self) -> Arc<dyn iyakki_agent_api::RunApi> {
        self.services.runs()
    }

    pub fn mcp(&self) -> &dyn iyakki_agent_api::McpApi {
        self.services.mcp()
    }

    pub fn packages(&self) -> Arc<dyn iyakki_agent_api::PackageApi> {
        self.services.packages()
    }

    pub fn jobs(&self) -> Arc<dyn iyakki_agent_api::JobApi> {
        self.services.jobs()
    }

    /// The radio player.
    pub fn radio(&self) -> Arc<dyn iyakki_agent_api::RadioApi> {
        self.services.radio()
    }

    /// The developer tools (the browser's console and network log).
    pub fn devtools(&self) -> Arc<dyn iyakki_agent_api::DevToolsApi> {
        self.services.devtools()
    }

    // --- the small reads of the person's services that no store owns (piece 10): one accessor each, so the day `services` goes only these bodies change.
    pub fn quick_upstream(&self) -> Arc<dyn iyakki_proxy::Upstream> {
        self.services.quick_upstream()
    }

    pub fn page_snapshot_of(&self, user: &str) -> Option<iyakki_shared::webtools::PageSnapshot> {
        self.services.page_snapshot_of(user)
    }

    pub fn set_page_snapshot(&self, user: &str, snap: Option<iyakki_shared::webtools::PageSnapshot>) {
        self.services.set_page_snapshot(user, snap)
    }

    pub fn set_streamer(&self, s: Arc<dyn iyakki_proxy::Streamer>) {
        self.services.set_streamer(s)
    }

    pub fn streamer(&self) -> Option<Arc<dyn iyakki_proxy::Streamer>> {
        self.services.streamer()
    }

    pub fn session_workdir(&self, user: &str, session_id: &str) -> Result<std::path::PathBuf, String> {
        self.services.session_workdir(user, session_id)
    }

    pub fn session_files(&self, user: &str, id: &str) -> usize {
        self.services.session_files(user, id)
    }

    pub fn set_voice_mic(&self, id: &str) -> Result<(), String> {
        self.services.set_voice_mic(id)
    }

    pub fn chat_backend_for(&self, choice: iyakki_shared::settings::ModelChoice) -> Arc<dyn iyakki_shared::chat::ChatBackend> {
        self.services.chat_backend_for(choice)
    }

    /// What the platform panels need from the services, as handles (so the panels name no `Services`).
    pub fn platform_handles(&self) -> iyakki_agent_api::PlatformHandles {
        let svc = self.services.clone();
        iyakki_agent_api::PlatformHandles {
            dir: self.services.dir().to_path_buf(),
            k3s: self.services.k3sdev(),
            jobs: self.services.jobs(),
            any: self.services.clone().as_any_arc(),
            start_registry: Arc::new(move |owner, a, k3s_present, launch| svc.qi_start_registry(owner, a, k3s_present, launch)),
        }
    }

    /// The downloaded command line tools.
    pub fn clis(&self) -> Arc<dyn iyakki_agent_api::CliApi> {
        self.services.clis()
    }

    /// The Ollama server of the CLI page.
    pub fn ollama(&self) -> Arc<dyn iyakki_agent_api::OllamaApi> {
        self.services.ollama()
    }

    /// The sandbox cluster of the CLI page.
    pub fn sandbox_cluster(&self) -> Arc<dyn iyakki_agent_api::SandboxCluster> {
        self.services.cluster()
    }

    /// The managed local clusters (the primary and the extra ones).
    pub fn fleet(&self) -> Arc<dyn iyakki_agent_api::FleetApi> {
        self.services.fleet()
    }

    /// The managed dev cluster (k3s) of this computer.
    pub fn k3sdev(&self) -> Arc<dyn iyakki_agent_api::DevCluster> {
        self.services.k3sdev()
    }

    pub fn git_kit(&self) -> Arc<dyn iyakki_agent_api::GitKit> {
        self.services.git_kit()
    }

    /// The model the chat and the task runners talk to.
    pub fn chat_backend(&self) -> Arc<dyn iyakki_shared::chat::ChatBackend> {
        self.chat.clone()
    }

    /// Makes the person's tools for one task run: their policy narrowed by the caller, the request that started it and the folder it works in.
    pub fn task_tools_maker(&self) -> Arc<dyn Fn(iyakki_sec::policy::Policy, Option<String>, Option<std::path::PathBuf>) -> Arc<dyn iyakki_shared::agent::Tools> + Send + Sync> {
        let (svc, host, mcp, user) = (self.services.clone(), self.host.clone(), self.mcp_servers.clone(), self.session.user.clone());
        Arc::new(move |policy, request, cwd| svc.user_tools(&user, policy, host.clone(), mcp.clone(), request.as_deref(), cwd.as_deref()))
    }

    /// Fleet (experimental): work another member sends runs as a task of this workspace.
    pub fn fleet_attach(&self, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, mgr: Arc<dyn iyakki_agent_api::TaskMgr>, root: &std::path::Path, test: &str) {
        self.services.fleet_attach_workspace(self.os.clone(), self.os.fleet(), audit, mgr, root, test)
    }

    /// The fleet members as chips: a reader to call each time the board draws.
    pub fn fleet_members_src(&self) -> Arc<dyn Fn() -> Vec<(String, bool)> + Send + Sync> {
        let svc = self.services.clone();
        Arc::new(move || svc.fleet_member_chips())
    }

    /// The copies of the shared Context that disagree: a reader to call each time the Context pane draws.
    pub fn fleet_conflicts_src(&self) -> Arc<dyn Fn() -> Vec<String> + Send + Sync> {
        let svc = self.services.clone();
        Arc::new(move || svc.fleet_context_conflicts())
    }

    /// Settle one conflicting copy of the shared Context: `(copy id, which side to keep)`.
    pub fn fleet_settle_src(&self) -> Arc<dyn Fn(&str, &str) -> Result<String, String> + Send + Sync> {
        let svc = self.services.clone();
        Arc::new(move |id, keep| svc.fleet_context_settle(id, keep))
    }

    /// Developer-mode deploy and the devices paired with this account (the IDE's deploy targets).
    pub fn dev_deploy(&self) -> Arc<dyn iyakki_agent_api::DevDeployFacet> {
        self.services.dev_deploy()
    }

    /// The task board rows the router plans for `user`: (id, title, after, status, model).
    pub fn router_plan_rows(&self, user: &str) -> Vec<(String, String, Vec<String>, &'static str, Option<String>)> {
        self.services.router_plan_rows(user)
    }

    /// The person's Git keys (SSH keys, tokens, known hosts), writing audit lines through `audit`.
    pub fn git_keys_for(&self, user: &str, audit: iyakki_shared::gitkeys::AuditFn, session: Arc<iyakki_shared::gitkeys::Session>) -> iyakki_shared::gitkeys::GitKeys {
        self.services.git_keys(user, audit, session)
    }

    /// The platform services (Gitea, the private store) as the person sees them, writing audit lines through `audit`.
    pub fn platform_for(&self, user: &str, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn iyakki_agent_api::PlatformApi> {
        self.services.platform_real(user, audit)
    }

    /// The stores whose type is already shared data (no agent type): the settings, the inbox, the calendar, the study plans, the secrets, the knowledge base.
    pub fn settings(&self) -> iyakki_agent_api::SettingsRef {
        self.services.settings()
    }

    pub fn inbox(&self) -> Arc<dyn iyakki_agent_api::InboxApi> {
        self.services.inbox()
    }

    pub fn calendar(&self) -> Arc<dyn iyakki_agent_api::CalendarApi> {
        self.services.calendar()
    }

    pub fn study(&self) -> Arc<dyn iyakki_agent_api::StudyApi> {
        self.services.study()
    }

    pub fn study_calendar(&self) -> Arc<dyn iyakki_agent_api::StudyCalendarApi> {
        self.services.study_calendar()
    }

    pub fn secrets(&self) -> &iyakki_shared::vault::Secrets {
        &self.services.secrets()
    }

    /// The secrets without their values: presence, provider list and provider test (the part that can cross the core socket).
    pub fn secrets_api(&self) -> Arc<dyn iyakki_agent_api::member_stores::SecretsApi> {
        self.services.secrets_api()
    }

    pub fn kb(&self) -> Arc<dyn iyakki_agent_api::KnowledgeBaseApi> {
        self.services.kb()
    }

    /// The knowledge base as the source of the workspace history.
    pub fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        self.services.kb_source()
    }

    /// The voice and sound settings, a copy of what the settings hold.
    pub fn voice_settings(&self) -> iyakki_shared::voice::VoiceSettings {
        self.services.voice_settings()
    }

    pub fn sound_settings(&self) -> iyakki_core_api::soundtypes::SoundSettings {
        self.services.sound_settings()
    }

    pub fn agents_cfg(&self) -> iyakki_shared::extagentcfg::AgentsCfg {
        self.services.agents_cfg()
    }

    /// What the last look at each external coding agent found (shared data type).
    pub fn ext_status(&self) -> Arc<dyn iyakki_agent_api::ExtStatusApi> {
        self.services.ext_status()
    }

    // ---- split G: the model and speech side
    /// The speech engines of this computer (detection, the browser voice helper).
    pub fn host_tts(&self) -> Arc<dyn iyakki_agent_api::HostTtsApi> {
        self.ai().host_tts()
    }

    /// The model side: providers, picture models, vendor sessions.
    pub fn ai(&self) -> Arc<dyn iyakki_agent_api::AiRead> {
        self.services.ai()
    }

    /// The vaults: the system vault, each person's vault, the answers to secret requests.
    pub fn vault(&self) -> Arc<dyn iyakki_agent_api::VaultRead> {
        self.services.vault_facet()
    }

    /// Put a note into the person's inbox.
    pub fn notify(&self, user: &str, kind: iyakki_shared::inbox::Kind, title: &str, body: &str, link: Option<iyakki_shared::inbox::Link>) -> Result<(), String> {
        let source = link.as_ref().map(|l| l.app.clone()).unwrap_or_else(|| "system".into());
        self.inbox().add(user, kind, title, body, &source, link, iyakki_clock::now_unix()).map(|_| ())
    }

    /// The secrets the assistant asked the person for and that wait for an answer (shared data type).
    pub fn secret_requests(&self) -> Arc<dyn iyakki_agent_api::SecretRequestsApi> {
        self.services.secret_requests()
    }

    /// The token usage log (shared data type, a file in the data folder).
    pub fn usage(&self) -> Arc<dyn iyakki_agent_api::UsageLogApi> {
        self.services.usage()
    }

    /// The store, the update check and the system components as narrow facets (iyakki-agent-api `store`): the handle a test gave, or the real one over
    /// this context's services (so a test that swaps `services` still reads the same data folder).
    pub fn pendingapi(&self) -> Arc<dyn iyakki_agent_api::pending::AgentPending> {
        self.services.pending_facet()
    }

    pub fn storeapi(&self) -> Arc<dyn iyakki_agent_api::StoreFacets> {
        self.store_facets.clone().unwrap_or_else(|| self.services.store_facets())
    }
}

/// The accounts as the core's source of a person's policy (for the embedded terminal, which checks every line against it).
pub struct StorePolicies(pub iyakki_accounts::UsersRef);

impl iyakki_core_api::PolicySource for StorePolicies {
    fn policy_of(&self, user: &str) -> Option<iyakki_sec::policy::Policy> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(user).map(|r| r.policy())
    }
}

/// The machine's audit log as the core's audit sink.
pub struct AuditLogSink(pub Arc<dyn iyakki_agent_api::AuditApi>);

impl iyakki_core_api::AuditSink for AuditLogSink {
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.record(user, event, detail);
    }
}
