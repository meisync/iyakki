//! The environment the core and the shell are built over, and its construction (F-SDK-1360, rest of F-SDK-721).
//!
//! `ShellEnv` is plain data: the accounts, the audit log, the machine facts, the person's services, the chat backend and the browser's network.
//! It lived in `iyakki-shell`, so a program that only wanted to *build* it (the core: it serves the UI socket and starts the machine) linked the
//! shell and the apps. Here it sits below both, with its start-up from the files on disk ([`ShellEnv::from_paths`]) and from a UI socket
//! ([`ShellEnv::from_remote`]). What the start-up needs from above (the process-wide agent handle, the services factory, the browser cache
//! budget) comes in through one [`Start`], installed once by the composition root (`iyakki_shell::wiring::install_services_factory`), so no
//! caller changed and this crate names neither the shell nor the apps nor the agent.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use iyakki_accounts::{AccountError, AuditLog, UserStore, UsersRef};
use iyakki_core_api::HostApi;
use iyakki_core_local::shellpaths::ShellPaths;
use iyakki_shared::aiconfig::AiConfig;
use iyakki_shared::chat::ChatBackend;
use iyakki_shared::mcp::{self, ServerSpec};

/// Opens the person's services in a data folder (`quick` for tests and model lists, `slow` for generation).
pub type ServicesFactory = fn(&Path, Arc<dyn iyakki_proxy::Upstream>, Arc<dyn iyakki_proxy::Upstream>) -> Result<Arc<dyn iyakki_agent_api::ServicesHandle>, String>;

/// What the start-up asks of the program above it.
#[derive(Clone, Copy)]
pub struct Start {
    /// The process-wide agent handle (read when the environment is built, never before: a first read of the default would fix it to the fake).
    pub agent: fn() -> Arc<dyn iyakki_agent_api::AgentApi>,
    /// Opens the real services.
    pub open_services: ServicesFactory,
    /// The browser's page-cache budget on this machine right now (memory and disk free, the person's choice).
    pub web_budget: fn(&Path) -> iyakki_web::net::Budget,
}

static START: OnceLock<Start> = OnceLock::new();

/// Put the start-up inputs in place; only the first call takes effect.
pub fn install_start(s: Start) -> bool {
    START.set(s).is_ok()
}

/// Whether a composition root has installed the start-up inputs.
pub fn is_started() -> bool {
    START.get().is_some()
}

/// The start-up inputs, or the reason there are none (a program that builds an environment before the composition root ran).
fn started() -> Result<&'static Start, AccountError> {
    START.get().ok_or_else(|| AccountError::Storage("no composition root: call iyakki_compose::wire() before the first shell environment".into()))
}

fn agent_now() -> Arc<dyn iyakki_agent_api::AgentApi> {
    // only called after `started()` succeeded
    START.get().map(|s| (s.agent)()).expect("the start-up inputs are installed before the agent is read")
}

fn real_agent(s: &Start) -> Result<Arc<dyn iyakki_agent_api::AgentApi>, AccountError> {
    let agent = (s.agent)();
    if iyakki_agent_api::AgentFacets::is_real(&*agent) {
        Ok(agent)
    } else {
        Err(AccountError::Storage("the agent handle is not the real implementation".into()))
    }
}

pub struct ShellEnv {
    pub store: UsersRef,
    pub audit: Arc<dyn iyakki_agent_api::AuditApi>,
    pub host: Arc<dyn HostApi>,
    pub cfg: AiConfig,
    pub chat: Arc<dyn ChatBackend>,
    pub mcp_servers: Vec<ServerSpec>,
    pub services: Arc<dyn iyakki_agent_api::ServicesHandle>,
    /// Web access for the browser.
    pub web: Arc<dyn iyakki_web::Fetch>,
    pub hostname: String,
    /// The data directory is in RAM (live session): nothing survives power-off.
    pub data_volatile: bool,
    /// Start in the hardware check (boot option `iyakki.hwcheck=1`) instead of the login screen.
    pub hwcheck: bool,
}

impl ShellEnv {
    /// The data folder of this install.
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

    pub fn git_kit(&self) -> Arc<dyn iyakki_agent_api::GitKit> {
        self.services.git_kit()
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

    /// The secrets the assistant asked the person for and that wait for an answer (shared data type).
    pub fn secret_requests(&self) -> Arc<dyn iyakki_agent_api::SecretRequestsApi> {
        self.services.secret_requests()
    }

    /// The token usage log (shared data type, a file in the data folder).
    pub fn usage(&self) -> Arc<dyn iyakki_agent_api::UsageLogApi> {
        self.services.usage()
    }

    /// Put a note into the person's inbox (the INBOX tile and the badge show it).
    pub fn notify(&self, user: &str, kind: iyakki_shared::inbox::Kind, title: &str, body: &str, link: Option<iyakki_shared::inbox::Link>) -> Result<(), String> {
        let source = link.as_ref().map(|l| l.app.clone()).unwrap_or_else(|| "system".into());
        self.inbox().add(user, kind, title, body, &source, link, iyakki_clock::now_unix()).map(|_| ())
    }

    /// Like [`ShellEnv::notify`], but not again while an unread note with the same title is still there.
    pub fn notify_once(&self, user: &str, kind: iyakki_shared::inbox::Kind, title: &str, body: &str, link: Option<iyakki_shared::inbox::Link>) -> Result<(), String> {
        if self.inbox().list(user).iter().any(|n| !n.read && n.title == title) {
            return Ok(());
        }
        self.notify(user, kind, title, body, link)
    }

    /// The store, the update check and the system components as narrow facets.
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
        self.services.sessions().clone()
    }

    pub fn skills(&self) -> Arc<dyn iyakki_agent_api::SkillApi> {
        self.services.skills().clone()
    }

    pub fn runs(&self) -> Arc<dyn iyakki_agent_api::RunApi> {
        self.services.runs().clone()
    }

    pub fn mcp(&self) -> &dyn iyakki_agent_api::McpApi {
        self.services.mcp()
    }

    pub fn packages(&self) -> Arc<dyn iyakki_agent_api::PackageApi> {
        self.services.packages().clone()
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

    /// The downloaded command line tools.
    pub fn clis(&self) -> Arc<dyn iyakki_agent_api::CliApi> {
        self.services.clis().clone()
    }

    /// The Ollama server of the CLI page.
    pub fn ollama(&self) -> Arc<dyn iyakki_agent_api::OllamaApi> {
        self.services.ollama().clone()
    }

    /// The sandbox cluster of the CLI page.
    pub fn sandbox_cluster(&self) -> Arc<dyn iyakki_agent_api::SandboxCluster> {
        self.services.cluster().clone()
    }

    /// The managed dev cluster (k3s) of this computer.
    pub fn k3sdev(&self) -> Arc<dyn iyakki_agent_api::DevCluster> {
        self.services.k3sdev().clone()
    }

    pub fn storeapi(&self) -> Arc<dyn iyakki_agent_api::StoreFacets> {
        self.services.store_facets()
    }

    /// Another environment over the same accounts, audit log and services (one more shell for one more person, as the
    /// browser front end needs).
    pub fn share(&self) -> ShellEnv {
        ShellEnv {
            store: self.store.clone(),
            audit: self.audit.clone(),
            host: self.host.clone(),
            cfg: self.cfg.clone(),
            chat: self.chat.clone(),
            mcp_servers: self.mcp_servers.clone(),
            services: self.services.clone(),
            web: self.web.clone(),
            hostname: self.hostname.clone(),
            data_volatile: self.data_volatile,
            hwcheck: false,
        }
    }

    /// Build the real environment from files on disk.
    pub fn from_paths(p: &ShellPaths, host: Arc<dyn HostApi>) -> Result<ShellEnv, AccountError> {
        use iyakki_proxy::https::UreqUpstream;
        let start = started()?;
        // before anything below reads the process-wide handle: the first read would fix it to the fake (KI-devmode-off-2026-11-17)
        let agent = real_agent(start)?;
        let t0 = std::time::Instant::now();
        let cfg = AiConfig::load(&p.ai_conf);
        let quick: Arc<dyn iyakki_proxy::Upstream> = Arc::new(UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
        let slow: Arc<dyn iyakki_proxy::Upstream> = Arc::new(UreqUpstream::with_timeout(std::time::Duration::from_secs(300)));
        let services = (start.open_services)(Path::new(&p.data), quick, slow).map_err(AccountError::Storage)?;
        if !services.is_real() {
            return Err(AccountError::Storage("the services handle is not the real implementation".into()));
        }
        // which computer is this? Its sound, display, keyboard... settings are laid over the loaded ones before anything reads them
        // (`hwprofile`); the display size of an account follows the computer too
        let computer = services.b3().computer_attach();
        set_display_hooks();
        // the web engine's own messages are kept next to the crash log (`enginelog.rs`)
        agent.enginelog_set_dir(&Path::new(&p.data).join("log"));
        let t_services = t0.elapsed();
        services.radio().set_streamer(Arc::new(iyakki_proxy::https::UreqStreamer::default()));
        // what is installed from the CLI list is found everywhere (jobs, the terminal, agents) without links in /usr/bin, and a program
        // that is on the machine already counts as installed
        services.clis().export_path();
        services.clis().set_detect_present(true);
        // sound goes to the output that is connected (HDMI/DP, USB, ...), not to ALSA's card 0 device 0
        let t1 = std::time::Instant::now();
        // cloud mode without sound hardware: no audio probes, no soft volume, no device watcher
        // (the sound card may appear after the shell started: the MacBookPro14,1's does, about 11 s after boot; then the
        // output is set up as soon as it is there, whoever is signed in)
        match sound_boot_plan(p.headless, services.cloud_setting(), &iyakki_shared::cloudmode::detect(services.cloud_setting())) {
            SoundBoot::Now => services.start_sound_output(),
            SoundBoot::WhenReady => services.start_sound_output_when_ready(),
            SoundBoot::Never => {}
        }
        let t_sound = t1.elapsed();
        // model downloads report their progress over time, like the radio
        services.set_streamer(Arc::new(iyakki_proxy::https::UreqStreamer::default()));
        // model answers are read as they are written; a local model may need minutes to load before its first word
        services.set_chat_streamer(iyakki_proxy::https::chat_streamer(std::time::Duration::from_secs(600)));
        migrate_legacy_chat(&*services, &cfg);
        // the time zone the person chose in Settings -> Time applies to every front end from the start
        if let Ok(st) = services.settings().lock() {
            iyakki_clock::set_chosen_zone(&st.get().time.zone);
        }
        let chat = services.chat_backend();
        let mcp_servers = mcp::load_config(&cfg.mcp_config);
        let t2 = std::time::Instant::now();
        let store = UserStore::open(Path::new(&p.users))?;
        // an unknown computer: every administrator gets one card (Settings -> This computer)
        if computer {
            let admins: Vec<String> = store.list().iter().filter(|u| u.policy().manage_settings).map(|u| u.name.clone()).collect();
            services.b3().computer_announce(&admins);
        }
        log::info!("boot: shell environment took {} ms (services {}, sound {}, accounts {})", t0.elapsed().as_millis(), t_services.as_millis(), t_sound.as_millis(), t2.elapsed().as_millis());
        let audit = Arc::new(AuditLog::new(Path::new(&p.audit)));
        audit.flush_notes();
        // temp files a crash or a power cut left behind (a save that never reached its rename)
        sweep_leftover_temp(Path::new(&p.data), &audit, &iyakki_schema::pid_alive);
        Ok(ShellEnv {
            store: UsersRef::of_store(&Arc::new(Mutex::new(store))),
            audit,
            host,
            cfg,
            chat,
            mcp_servers,
            services,
            web: browser_web(Path::new(&p.data), start.web_budget),
            hostname: iyakki_core_local::machinefacts::hostname("iyakki"),
            hwcheck: p.hwcheck,
            data_volatile: iyakki_core_local::storage::data_location(&iyakki_core_local::storage::Roots::real(), Path::new(&p.data)) == iyakki_core_local::storage::DataLocation::Memory,
        })
    }

    /// The environment of a UI program over the core's socket. The services must be the core's (`is_real`), the process-wide agent handle
    /// must be the real one too (a fake never wins, KI-1010): both are asked, and a core that does not answer is an error naming why.
    pub fn from_remote(p: RemoteParts) -> Result<ShellEnv, AccountError> {
        let start = started()?;
        real_agent(start)?;
        if !p.services.is_real() {
            return Err(AccountError::Storage("the core does not answer over the UI socket".into()));
        }
        let cfg = AiConfig::load(&p.ai_conf);
        set_display_hooks();
        // the time zone the person chose in Settings -> Time applies to every front end from the start
        if let Ok(st) = p.services.settings().lock() {
            iyakki_clock::set_chosen_zone(&st.get().time.zone);
        }
        let chat = p.services.chat_backend();
        let mcp_servers = mcp::load_config(&cfg.mcp_config);
        let data = p.services.dir().to_path_buf();
        Ok(ShellEnv {
            store: p.users,
            audit: p.audit,
            host: p.host,
            cfg,
            chat,
            mcp_servers,
            web: browser_web(&data, start.web_budget),
            hostname: p.hostname,
            hwcheck: p.hwcheck,
            data_volatile: iyakki_core_local::storage::data_location(&iyakki_core_local::storage::Roots::real(), &data) == iyakki_core_local::storage::DataLocation::Memory,
            services: p.services,
        })
    }
}

/// The display size of an account follows the computer it is on.
fn set_display_hooks() {
    iyakki_uikit::uisize::set_computer_hooks(|d, u| agent_now().computer_hooks().display_size_get(d, u), |d, u, l| agent_now().computer_hooks().display_size_set(d, u, l));
}

/// What a UI program that reaches the core over its socket (`iyakki-ui --socket`, F-SPLIT-03) gives the shell instead of letting it open the
/// machine itself: the services, the audit log and the accounts are the core's, seen through remote objects; the host is the program's own
/// quiet one. The machine-level start-up (sound output, streamers, the CLI path, the computer announcement, the legacy chat migration) is the
/// core's and is never repeated here.
pub struct RemoteParts {
    pub services: Arc<dyn iyakki_agent_api::ServicesHandle>,
    pub audit: Arc<dyn iyakki_agent_api::AuditApi>,
    pub users: UsersRef,
    pub host: Arc<dyn HostApi>,
    /// The ai.conf path (read-only text the UI may read: the MCP servers file and the chat defaults).
    pub ai_conf: String,
    pub hostname: String,
    pub hwcheck: bool,
}

/// What the boot does about the sound output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundBoot {
    /// Probe the outputs and set up the soft volume now.
    Now,
    /// No sound card yet: wait for one to appear (some laptops register theirs ten seconds after boot).
    WhenReady,
    /// Cloud mode forced on: no probes, no soft volume, no device watcher.
    Never,
}

/// Cloud mode without sound hardware skips the sound-output probe and the soft-volume setup at boot; a forced setting never
/// starts the watcher either. A headless web service (`--profile`) never touches sound whatever the machine has: the first run of
/// the cloud profile on a PC set a real card's volume and asked its devices for their formats.
pub fn sound_boot_plan(headless: bool, setting: iyakki_cloudmode::Setting, mode: &iyakki_cloudmode::CloudMode) -> SoundBoot {
    if headless {
        SoundBoot::Never
    } else if mode.audio_services {
        SoundBoot::Now
    } else if setting == iyakki_cloudmode::Setting::On {
        SoundBoot::Never
    } else {
        SoundBoot::WhenReady
    }
}

/// The browser's network: the HTTP client behind connection limits (6 per host, 32 overall, urgent requests first), with one page
/// cache per person under `cache/web/<user>` (memory tier plus disk tier, sized from the machine by `budget`).
/// Requests that do not say who they are (the assistant's web tools) are never cached.
fn browser_web(data: &Path, budget: fn(&Path) -> iyakki_web::net::Budget) -> Arc<dyn iyakki_web::Fetch> {
    use iyakki_web::net::{LimitedFetch, Limiter, GLOBAL, PER_HOST};
    // the person's proxy (chat tool `browser_proxy_set`): HTTP/2 and HTTP/1.1 both go through its CONNECT tunnel; a saved text that no longer parses is ignored (the file is written only after it parsed)
    let fetch = match iyakki_proxy::proxyset::load(data) {
        Some(px) => iyakki_proxy::https::BrowserFetch::default().with_proxy(px).expect("a proxy setting that was accepted builds a client"),
        None => iyakki_proxy::https::BrowserFetch::default(),
    };
    let limited: Arc<dyn iyakki_web::Fetch> = Arc::new(LimitedFetch::new(fetch, Arc::new(Limiter::new(PER_HOST, GLOBAL))));
    let base = data.join("cache").join("web");
    let budget = budget(data);
    // the person's custom request headers (Settings -> Browser -> Custom headers) are added here, on the way to the network, for the requests
    // whose address matches a rule; a redirect is judged again at every hop
    // in the UI program the values are the core's: `provider` is empty there and a request a rule matches is handed to the core (`send_headed`), which sends it with the headers (KI-1097)
    let sender: iyakki_web::headerfetch::Sender = Arc::new(|req: &iyakki_web::Request| agent_now().browser_headers().send_headed(req));
    let limited: Arc<dyn iyakki_web::Fetch> = Arc::new(iyakki_web::headerfetch::HeaderFetch::new(limited, agent_now().browser_headers().provider()).with_sender(sender));
    let caches = Arc::new(iyakki_web::cache::UserCaches::new(limited, base, budget));
    // files an older version left directly in the folder belonged to nobody: remove them off the boot path
    let old = caches.clone();
    let _ = std::thread::Builder::new().name("iyakki-cache-tidy".into()).spawn(move || old.remove_legacy_files());
    // the person's ad and tracker filter sits outside the cache: a blocked request is never sent and never cached
    // the known-bad site list sits outside everything: a listed site is never asked, never cached
    Arc::new(iyakki_web::badsites::BadSiteFetch::new(Arc::new(iyakki_web::blocker_state::FilteredFetch::new(caches, iyakki_web::blocker_state::Filter::global())), iyakki_web::badsites::Guard::global()))
}

/// Older installs configured chat in ai.conf (`chat.url`, `chat.model`, `chat.key_*`). Carry that over
/// once, as a normal provider, so nothing stops working — Settings is the source of truth after.
fn migrate_legacy_chat(svc: &dyn iyakki_agent_api::ServicesHandle, cfg: &AiConfig) {
    use iyakki_shared::providers::{Kind, ProviderCfg};
    let Some(url) = &cfg.chat_url else { return };
    let mut st = svc.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if st.get().chat.is_some() || st.get().provider("legacy").is_some() {
        return;
    }
    let base = url.trim_end_matches("/chat/completions").trim_end_matches('/').to_string();
    let mut p = ProviderCfg::new("legacy", Kind::Compat);
    p.base_url = Some(base);
    p.key_ref = cfg.chat_key_file.as_ref().map(|f| format!("file:{f}")).or_else(|| cfg.chat_key_env.as_ref().map(|e| format!("env:{e}")));
    p.default_model = Some(cfg.chat_model.clone());
    if st.upsert_provider(p).is_ok() {
        let _ = st.set_chat(Some(iyakki_shared::settings::ModelChoice { provider: "legacy".into(), model: cfg.chat_model.clone() }));
    }
}

/// Temp files a crash or a power cut left beside saved data (a save that never reached its rename): removed at start-up, one audit line with the count.
pub fn sweep_leftover_temp(data: &Path, audit: &AuditLog, alive: &dyn Fn(u32) -> bool) -> usize {
    let swept = iyakki_schema::sweep_stale_tmp(data, 3, alive);
    if !swept.is_empty() {
        audit.record("system", "data.tmp.swept", &format!("{} leftover temp file(s) removed", swept.len()));
    }
    swept.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_cloudmode::{CloudMode, Setting};

    fn mode(audio: bool) -> CloudMode {
        CloudMode { audio_services: audio, ..CloudMode::desktop() }
    }

    /// A host that does nothing (the environment is never built in these tests).
    struct QuietHost;
    impl HostApi for QuietHost {
        fn detect_env(&self) -> String {
            String::new()
        }
        fn net_status(&self) -> String {
            String::new()
        }
        fn run_wasm(&self, _user: &str, _policy: &iyakki_sec::policy::Policy, _wasm: &[u8], _entry: &str) -> Result<String, String> {
            Err("quiet".into())
        }
        fn power_off(&self) {}
        fn reboot(&self) {}
    }

    #[test]
    fn the_sound_plan_follows_the_machine_the_setting_and_the_headless_flag() {
        assert_eq!(sound_boot_plan(true, Setting::Auto, &mode(true)), SoundBoot::Never, "a headless service never touches sound");
        assert_eq!(sound_boot_plan(false, Setting::Auto, &mode(true)), SoundBoot::Now);
        assert_eq!(sound_boot_plan(false, Setting::Auto, &mode(false)), SoundBoot::WhenReady, "a card that shows up late is still set up");
        assert_eq!(sound_boot_plan(false, Setting::On, &mode(false)), SoundBoot::Never, "forced cloud mode never probes or watches");
    }

    #[test]
    fn building_before_the_composition_root_ran_is_a_named_error_not_a_panic() {
        // nothing in this crate's tests installs the start-up inputs
        let host: Arc<dyn HostApi> = Arc::new(QuietHost);
        match ShellEnv::from_paths(&ShellPaths::default(), host) {
            Err(AccountError::Storage(why)) => assert!(why.contains("composition root"), "{why}"),
            Err(_) => panic!("a different error"),
            Ok(_) => panic!("an environment was built with no composition root"),
        }
        assert!(!is_started());
    }

    #[test]
    fn the_sweep_removes_dead_processes_files_and_says_so_in_the_audit_log() {
        let d = std::env::temp_dir().join(format!("iyakki-shellenv-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("data")).unwrap();
        for f in ["settings.json", "settings.json.tmp4242-0", "settings.json.tmp77-3"] {
            std::fs::write(d.join("data").join(f), "x").unwrap();
        }
        let audit = AuditLog::new(&d.join("audit.log"));
        assert_eq!(sweep_leftover_temp(&d.join("data"), &audit, &|pid| pid == 77), 1);
        assert!(d.join("data/settings.json").exists() && d.join("data/settings.json.tmp77-3").exists());
        assert!(!d.join("data/settings.json.tmp4242-0").exists());
        assert_eq!(sweep_leftover_temp(&d.join("not-there"), &audit, &|_| false), 0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
