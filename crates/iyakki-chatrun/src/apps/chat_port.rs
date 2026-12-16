//! What the CHAT app asks of the rest of the system (the app standard, docs/development/APP-DEVELOPMENT-PROCEDURE.md section 12; alpha.10 step P4).
//!
//! The chat files name no `RunCx`, no session and no audit log for the things below: they ask a [`ChatPort`] who is signed in, what that person's
//! policy allows, where the person's data folder is, to write an audit line, the core, and the settings. The real port ([`CxChat`]) is the one
//! place that reads these from the shell's context; the fake ([`FakeChatPort`]) holds them in memory with a manual clock, so a chat tool is tested
//! without a shell and without sleeping.
//!
//! Growing it: a new need of a chat file becomes a method here (the real port answers from the context, the fake from memory), never a new
//! `cx.` in a chat file. What is left to move is listed in docs/development/CHAT-IDE-PORTS-PLAN.md.

use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "testing"))]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
#[cfg(any(test, feature = "testing"))]
use std::sync::Mutex;

use iyakki_agent_api::{ExtStatusApi, SecretRequestsApi, SessionApi, SettingsRef, VaultRead};
use iyakki_shared::extagentcfg::AgentsCfg;
use iyakki_shared::voice::{SpeakOpts, VoiceSettings};
use iyakki_shared::chat::{ChatBackend, Message};
use iyakki_shared::context::{ContextInfo, ContextOptions};
use iyakki_shared::dictfix::{Context as DictContext, Fixed as DictFixed};
use iyakki_shared::services::SessionDeleted;
use iyakki_shared::story::Synth;
use iyakki_core_api::Core;
use iyakki_sec::policy::Policy;

use super::RunCx;

/// A line sink for the audit log: `(action, subject)`, already bound to the signed-in person.
pub type AuditSink = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// A port that may be moved into a spawned run or a tool handler (the 40 places that used to clone the shell's context).
pub type ChatPortRef = Arc<dyn ChatPort>;

/// The agent's pure helper functions (the generated facade), kept apart from the port: a file that needs only helpers asks this trait, and a fake
/// of it is the facade's own fake. (CHAT-IDE-PORTS-PLAN.md step 2.)
pub trait AgentHelpers {
    fn agent(&self) -> Arc<dyn iyakki_agent_api::AgentApi>;
}

impl AgentHelpers for RunCx {
    fn agent(&self) -> Arc<dyn iyakki_agent_api::AgentApi> {
        self.agent.clone()
    }
}

/// The person and the data folder, the two things the browser's small stores read from a context. The shell's context and every port answer it, so a
/// store function that asks `&dyn UserData` is called with either one.
pub trait UserData: AgentHelpers {
    fn acting_user(&self) -> &str;
    fn data_root(&self) -> &Path;
    fn acting_policy(&self) -> &Policy;
    /// One audit line for the signed-in person.
    fn record_audit(&self, action: &str, subject: &str);
    fn core_handle(&self) -> Arc<dyn Core>;
    fn vault_handle(&self) -> Arc<dyn VaultRead>;
    /// The web access of this person (their own proxy/policy when they have one).
    fn web_for_user(&self) -> Arc<dyn iyakki_web::Fetch>;
}

impl UserData for RunCx {
    fn acting_user(&self) -> &str {
        &self.session.user
    }
    fn data_root(&self) -> &Path {
        self.data_dir()
    }
    fn acting_policy(&self) -> &Policy {
        &self.session.policy
    }
    fn record_audit(&self, action: &str, subject: &str) {
        self.audit.record(&self.session.user, action, subject);
    }
    fn core_handle(&self) -> Arc<dyn Core> {
        self.core.clone()
    }
    fn vault_handle(&self) -> Arc<dyn VaultRead> {
        self.vault()
    }
    fn web_for_user(&self) -> Arc<dyn iyakki_web::Fetch> {
        self.web.for_user(&self.session.user).unwrap_or_else(|| self.web.clone())
    }
}

pub trait ChatPort: AgentHelpers + UserData + Send + Sync {
    /// A copy of this port that can be moved to another thread (the real one owns a cheap clone of the context; the fake shares its audit list).
    fn shared(&self) -> ChatPortRef;
    /// The signed-in person.
    fn user(&self) -> &str;
    /// What that person's policy allows.
    fn policy(&self) -> &Policy;
    /// The person's data folder of this install.
    fn data_dir(&self) -> &Path;
    /// One line in the audit log, for the signed-in person.
    fn audit(&self, action: &str, subject: &str);
    /// A sink that writes audit lines for the signed-in person (for code that runs on another thread).
    fn audit_sink(&self) -> AuditSink;
    /// The newest audit lines (at most `n`).
    fn audit_recent(&self, n: usize) -> Vec<String>;
    /// The core (devices, files, browser, flows, app events), the way every tile reaches the machine.
    fn core(&self) -> Arc<dyn Core>;
    /// The machine's sound cards, links and screens as the hardware pages of Settings read them (None where this port has none).
    fn hardware(&self) -> Option<Arc<dyn iyakki_core_api::hardware::Hardware>> {
        None
    }
    /// The settings of the install.
    fn settings(&self) -> SettingsRef;
    /// Seconds since the epoch, from the shell's clock (a manual clock in the fake).
    fn now_secs(&self) -> u64;
    // ---- the person's chats and what the chat reads about the install (slice 2) ----
    /// The store of the person's saved chats.
    fn sessions(&self) -> Arc<dyn SessionApi>;
    /// The store of the person's recorded agent runs (the chat tools for the Runs screen list, read, stop and delete through it).
    fn runs(&self) -> Arc<dyn iyakki_agent_api::RunApi>;
    /// The working folder of one chat (its files), created when missing.
    fn session_workdir(&self, session_id: &str) -> Result<PathBuf, String>;
    /// How many files one chat has in its working folder.
    fn session_files(&self, session_id: &str) -> usize;
    /// The person's vault (names and values are read and written only through it).
    fn vault(&self) -> Arc<dyn VaultRead>;
    /// The voice settings of the install.
    fn voice_settings(&self) -> VoiceSettings;
    /// The external agents the person may choose, as configured.
    fn agents_cfg(&self) -> AgentsCfg;
    /// What the install knows about each external agent (installed, ready, models).
    fn ext_status(&self) -> Arc<dyn ExtStatusApi>;
    /// The requests for a secret the assistant has made and the person has not answered.
    fn secret_requests(&self) -> Arc<dyn SecretRequestsApi>;
    /// The knowledge base as the source of the workspace history.
    fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource>;
    // ---- what a chat run asks of the services (moved off `cx.services`, `cx.host`, `cx.chat`) ----
    /// The recalled memory and skills and the condensed history for one question (may call an embedding service: call it off the UI thread).
    fn chat_context(&self, user: &str, session_id: Option<&str>, base_system: &str, history: &[Message], user_msg: &str, opts: &ContextOptions) -> (Vec<Message>, ContextInfo);
    /// The tools one person's run may call: the built-ins the policy allows plus the person's MCP servers.
    fn user_tools(&self, policy: Policy, request: Option<&str>, cwd: Option<&Path>) -> Arc<dyn iyakki_shared::agent::Tools>;
    /// The model the chat talks to.
    fn chat_backend(&self) -> Arc<dyn ChatBackend>;
    /// A tool the person approved was pressed (the fleet counts it).
    fn note_fleet_press(&self, tool: &str);
    /// A speech engine for reading replies is set up or found on this computer.
    fn speech_engine_ready(&self) -> bool;
    /// The maker of sound that reads a reply at the given speed.
    fn reading_synth(&self, opts: SpeakOpts) -> Arc<dyn Synth>;
    /// Delete one saved chat with its files and runs.
    fn delete_session(&self, user: &str, id: &str) -> Result<SessionDeleted, String>;
    /// The speech engines found on this computer.
    fn host_tts(&self) -> Arc<dyn iyakki_agent_api::HostTtsApi>;
    /// Speech to text for one recording.
    fn transcribe_samples(&self, pcm: &[i16]) -> Result<String, String>;
    /// Tidy a transcript (the "correct my wording" step).
    fn fix_wording(&self, raw: &str, ctx: &DictContext) -> DictFixed;
    /// Switch the person's browser data protection on or off (F-VAULT-21; the same work as Settings -> Browser key P). A fake without the real vault says so.
    fn profile_set(&self, _on: bool) -> Result<String, String> {
        Err("browser data protection is not available here".into())
    }
}

/// The real port, over the shell's context. It is a cheap view (copy it freely); the reads below live as long as the context, not as long as the view,
/// so `let user = CxChat(cx).user();` is fine.
#[derive(Clone, Copy)]
pub struct CxChat<'a>(pub &'a RunCx);

/// The real port that owns its context (cheap: every handle in it is shared). `CxChat::shared` makes one; it is what a spawned run holds.
#[derive(Clone)]
pub struct OwnedChat(pub RunCx);

macro_rules! delegate_chat {
    ($t:ty, $s:ident => $v:expr) => {
        impl AgentHelpers for $t {
            fn agent(&$s) -> Arc<dyn iyakki_agent_api::AgentApi> {
                $v.0.agent.clone()
            }
        }
        impl UserData for $t {
            fn acting_user(&$s) -> &str {
                &$v.0.session.user
            }
            fn data_root(&$s) -> &Path {
                $v.0.data_dir()
            }
            fn acting_policy(&$s) -> &Policy {
                &$v.0.session.policy
            }
            fn record_audit(&$s, action: &str, subject: &str) {
                $v.0.audit.record(&$v.0.session.user, action, subject);
            }
            fn core_handle(&$s) -> Arc<dyn Core> {
                $v.0.core.clone()
            }
            fn vault_handle(&$s) -> Arc<dyn VaultRead> {
                $v.0.vault()
            }
            fn web_for_user(&$s) -> Arc<dyn iyakki_web::Fetch> {
                <RunCx as UserData>::web_for_user(&$v.0)
            }
        }
    };
}
delegate_chat!(CxChat<'_>, self => self);
delegate_chat!(OwnedChat, self => self);

impl ChatPort for OwnedChat {
    fn shared(&self) -> ChatPortRef {
        Arc::new(self.clone())
    }
    fn user(&self) -> &str {
        CxChat(&self.0).user()
    }
    fn policy(&self) -> &Policy {
        CxChat(&self.0).policy()
    }
    fn data_dir(&self) -> &Path {
        CxChat(&self.0).data_dir()
    }
    fn audit(&self, action: &str, subject: &str) {
        CxChat(&self.0).audit(action, subject)
    }
    fn audit_sink(&self) -> AuditSink {
        CxChat(&self.0).audit_sink()
    }
    fn audit_recent(&self, n: usize) -> Vec<String> {
        CxChat(&self.0).audit_recent(n)
    }
    fn core(&self) -> Arc<dyn Core> {
        CxChat(&self.0).core()
    }
    fn settings(&self) -> SettingsRef {
        CxChat(&self.0).settings()
    }
    fn now_secs(&self) -> u64 {
        CxChat(&self.0).now_secs()
    }
    fn sessions(&self) -> Arc<dyn SessionApi> {
        CxChat(&self.0).sessions()
    }
    fn runs(&self) -> Arc<dyn iyakki_agent_api::RunApi> {
        self.0.runs()
    }
    fn session_workdir(&self, session_id: &str) -> Result<PathBuf, String> {
        CxChat(&self.0).session_workdir(session_id)
    }
    fn session_files(&self, session_id: &str) -> usize {
        CxChat(&self.0).session_files(session_id)
    }
    fn vault(&self) -> Arc<dyn VaultRead> {
        CxChat(&self.0).vault()
    }
    fn voice_settings(&self) -> VoiceSettings {
        CxChat(&self.0).voice_settings()
    }
    fn agents_cfg(&self) -> AgentsCfg {
        CxChat(&self.0).agents_cfg()
    }
    fn ext_status(&self) -> Arc<dyn ExtStatusApi> {
        CxChat(&self.0).ext_status()
    }
    fn secret_requests(&self) -> Arc<dyn SecretRequestsApi> {
        CxChat(&self.0).secret_requests()
    }
    fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        self.0.kb_source()
    }
    fn chat_context(&self, user: &str, session_id: Option<&str>, base_system: &str, history: &[Message], user_msg: &str, opts: &ContextOptions) -> (Vec<Message>, ContextInfo) {
        CxChat(&self.0).chat_context(user, session_id, base_system, history, user_msg, opts)
    }
    fn user_tools(&self, policy: Policy, request: Option<&str>, cwd: Option<&Path>) -> Arc<dyn iyakki_shared::agent::Tools> {
        CxChat(&self.0).user_tools(policy, request, cwd)
    }
    fn chat_backend(&self) -> Arc<dyn ChatBackend> {
        CxChat(&self.0).chat_backend()
    }
    fn note_fleet_press(&self, tool: &str) {
        CxChat(&self.0).note_fleet_press(tool)
    }
    fn speech_engine_ready(&self) -> bool {
        CxChat(&self.0).speech_engine_ready()
    }
    fn reading_synth(&self, opts: SpeakOpts) -> Arc<dyn Synth> {
        CxChat(&self.0).reading_synth(opts)
    }
    fn delete_session(&self, user: &str, id: &str) -> Result<SessionDeleted, String> {
        CxChat(&self.0).delete_session(user, id)
    }
    fn host_tts(&self) -> Arc<dyn iyakki_agent_api::HostTtsApi> {
        CxChat(&self.0).host_tts()
    }
    fn transcribe_samples(&self, pcm: &[i16]) -> Result<String, String> {
        CxChat(&self.0).transcribe_samples(pcm)
    }
    fn fix_wording(&self, raw: &str, ctx: &DictContext) -> DictFixed {
        CxChat(&self.0).fix_wording(raw, ctx)
    }
    fn profile_set(&self, on: bool) -> Result<String, String> {
        CxChat(&self.0).profile_set(on)
    }
}

impl<'a> CxChat<'a> {
    pub fn user(&self) -> &'a str {
        &self.0.session.user
    }
    pub fn policy(&self) -> &'a Policy {
        &self.0.session.policy
    }
    pub fn data_dir(&self) -> &'a Path {
        self.0.data_dir()
    }
    pub fn audit(&self, action: &str, subject: &str) {
        self.0.audit.record(&self.0.session.user, action, subject);
    }
    pub fn audit_sink(&self) -> AuditSink {
        let (audit, user) = (self.0.audit.clone(), self.0.session.user.clone());
        Arc::new(move |a, d| audit.record(&user, a, d))
    }
    pub fn audit_recent(&self, n: usize) -> Vec<String> {
        self.0.audit.recent(n)
    }
    pub fn core(&self) -> Arc<dyn Core> {
        self.0.core.clone()
    }
    pub fn settings(&self) -> SettingsRef {
        self.0.settings()
    }
    pub fn now_secs(&self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }
    pub fn sessions(&self) -> Arc<dyn SessionApi> {
        self.0.sessions()
    }
    pub fn session_workdir(&self, session_id: &str) -> Result<PathBuf, String> {
        self.0.session_workdir(&self.0.session.user, session_id)
    }
    pub fn session_files(&self, session_id: &str) -> usize {
        self.0.session_files(&self.0.session.user, session_id)
    }
    pub fn vault(&self) -> Arc<dyn VaultRead> {
        self.0.vault()
    }
    pub fn voice_settings(&self) -> VoiceSettings {
        self.0.voice_settings()
    }
    pub fn agents_cfg(&self) -> AgentsCfg {
        self.0.agents_cfg()
    }
    pub fn ext_status(&self) -> Arc<dyn ExtStatusApi> {
        self.0.ext_status()
    }
    pub fn secret_requests(&self) -> Arc<dyn SecretRequestsApi> {
        self.0.secret_requests()
    }
}

impl ChatPort for CxChat<'_> {
    fn shared(&self) -> ChatPortRef {
        Arc::new(OwnedChat(self.0.clone()))
    }
    fn user(&self) -> &str {
        CxChat::user(self)
    }
    fn policy(&self) -> &Policy {
        CxChat::policy(self)
    }
    fn data_dir(&self) -> &Path {
        CxChat::data_dir(self)
    }
    fn audit(&self, action: &str, subject: &str) {
        CxChat::audit(self, action, subject)
    }
    fn audit_sink(&self) -> AuditSink {
        CxChat::audit_sink(self)
    }
    fn audit_recent(&self, n: usize) -> Vec<String> {
        CxChat::audit_recent(self, n)
    }
    fn core(&self) -> Arc<dyn Core> {
        CxChat::core(self)
    }
    fn hardware(&self) -> Option<Arc<dyn iyakki_core_api::hardware::Hardware>> {
        Some(self.0.os.hardware())
    }
    fn settings(&self) -> SettingsRef {
        CxChat::settings(self)
    }
    fn now_secs(&self) -> u64 {
        CxChat::now_secs(self)
    }
    fn sessions(&self) -> Arc<dyn SessionApi> {
        CxChat::sessions(self)
    }
    fn runs(&self) -> Arc<dyn iyakki_agent_api::RunApi> {
        self.0.runs()
    }
    fn session_workdir(&self, session_id: &str) -> Result<PathBuf, String> {
        CxChat::session_workdir(self, session_id)
    }
    fn session_files(&self, session_id: &str) -> usize {
        CxChat::session_files(self, session_id)
    }
    fn vault(&self) -> Arc<dyn VaultRead> {
        CxChat::vault(self)
    }
    fn voice_settings(&self) -> VoiceSettings {
        CxChat::voice_settings(self)
    }
    fn agents_cfg(&self) -> AgentsCfg {
        CxChat::agents_cfg(self)
    }
    fn ext_status(&self) -> Arc<dyn ExtStatusApi> {
        CxChat::ext_status(self)
    }
    fn secret_requests(&self) -> Arc<dyn SecretRequestsApi> {
        CxChat::secret_requests(self)
    }
    fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        self.0.kb_source()
    }
    fn chat_context(&self, user: &str, session_id: Option<&str>, base_system: &str, history: &[Message], user_msg: &str, opts: &ContextOptions) -> (Vec<Message>, ContextInfo) {
        self.0.services.chat_context(user, session_id, base_system, history, user_msg, opts)
    }
    fn user_tools(&self, policy: Policy, request: Option<&str>, cwd: Option<&Path>) -> Arc<dyn iyakki_shared::agent::Tools> {
        self.0.services.user_tools(&self.0.session.user, policy, self.0.host.clone(), self.0.mcp_servers.clone(), request, cwd)
    }
    fn chat_backend(&self) -> Arc<dyn ChatBackend> {
        self.0.chat.clone()
    }
    fn note_fleet_press(&self, tool: &str) {
        self.0.services.note_fleet_press(tool)
    }
    fn speech_engine_ready(&self) -> bool {
        self.0.services.effective_tts(None).is_some()
    }
    fn reading_synth(&self, opts: SpeakOpts) -> Arc<dyn Synth> {
        self.0.services.reading_synth(opts)
    }
    fn delete_session(&self, user: &str, id: &str) -> Result<SessionDeleted, String> {
        self.0.services.delete_session(user, id)
    }
    fn host_tts(&self) -> Arc<dyn iyakki_agent_api::HostTtsApi> {
        self.0.host_tts()
    }
    fn transcribe_samples(&self, pcm: &[i16]) -> Result<String, String> {
        self.0.services.transcribe_samples(pcm)
    }
    fn fix_wording(&self, raw: &str, ctx: &DictContext) -> DictFixed {
        let svc = self.0.services.clone();
        self.0.agent.dict_fix().fix_wording(&svc, raw, ctx)
    }
    fn profile_set(&self, on: bool) -> Result<String, String> {
        let (svc, user) = (self.0.services.clone(), self.0.session.user.clone());
        let store = self.0.agent.profile_store();
        if on { store.protect_for(&svc, &user) } else { store.unprotect_for(&svc, &user) }
    }
}

/// A port in memory for tests: fixed person and policy, an audit list, a manual clock, the core and settings it is given. The facets of slice 2 are
/// given with the `with_` builders; asking for one that was not given stops the test with a sentence saying which (a fake never falls back to the
/// real thing).
#[cfg(any(test, feature = "testing"))]
pub struct FakeChatPort {
    pub user: String,
    pub policy: Policy,
    pub dir: PathBuf,
    pub core: Arc<dyn Core>,
    pub settings: SettingsRef,
    pub voice: VoiceSettings,
    pub agents: AgentsCfg,
    sessions: Option<Arc<dyn SessionApi>>,
    runs: Option<Arc<dyn iyakki_agent_api::RunApi>>,
    vault: Option<Arc<dyn VaultRead>>,
    ext: Option<Arc<dyn ExtStatusApi>>,
    secrets: Option<Arc<dyn SecretRequestsApi>>,
    audit: Arc<Mutex<Vec<(String, String, String)>>>,
    clock: Arc<AtomicU64>,
    agent: Option<Arc<dyn iyakki_agent_api::AgentApi>>,
    web: Option<Arc<dyn iyakki_web::Fetch>>,
    kb: Option<Arc<dyn iyakki_memx::kb::KbSource>>,
    tools: Option<Arc<dyn iyakki_shared::agent::Tools>>,
    backend: Option<Arc<dyn ChatBackend>>,
    synth: Option<Arc<dyn Synth>>,
    host_tts: Option<Arc<dyn iyakki_agent_api::HostTtsApi>>,
    transcript: Result<String, String>,
    tts_ready: bool,
    presses: Arc<Mutex<Vec<String>>>,
    deleted: Arc<Mutex<Vec<(String, String)>>>,
}

#[cfg(any(test, feature = "testing"))]
impl Clone for FakeChatPort {
    /// A copy shares the audit list and the manual clock, so what a spawned run audits shows in the test's own handle.
    fn clone(&self) -> FakeChatPort {
        FakeChatPort { user: self.user.clone(), policy: self.policy.clone(), dir: self.dir.clone(), core: self.core.clone(), settings: self.settings.clone(), voice: self.voice.clone(), agents: self.agents.clone(), sessions: self.sessions.clone(), runs: self.runs.clone(), vault: self.vault.clone(), ext: self.ext.clone(), secrets: self.secrets.clone(), audit: self.audit.clone(), clock: self.clock.clone(), agent: self.agent.clone(), web: self.web.clone(), kb: self.kb.clone(), tools: self.tools.clone(), backend: self.backend.clone(), synth: self.synth.clone(), host_tts: self.host_tts.clone(), transcript: self.transcript.clone(), tts_ready: self.tts_ready, presses: self.presses.clone(), deleted: self.deleted.clone() }
    }
}

#[cfg(any(test, feature = "testing"))]
impl AgentHelpers for FakeChatPort {
    fn agent(&self) -> Arc<dyn iyakki_agent_api::AgentApi> {
        self.agent.clone().expect("FakeChatPort: give it the agent facade with with_agent")
    }
}

#[cfg(any(test, feature = "testing"))]
impl UserData for FakeChatPort {
    fn acting_user(&self) -> &str {
        &self.user
    }
    fn data_root(&self) -> &Path {
        &self.dir
    }
    fn acting_policy(&self) -> &Policy {
        &self.policy
    }
    fn record_audit(&self, action: &str, subject: &str) {
        ChatPort::audit(self, action, subject)
    }
    fn core_handle(&self) -> Arc<dyn Core> {
        self.core.clone()
    }
    fn vault_handle(&self) -> Arc<dyn VaultRead> {
        ChatPort::vault(self)
    }
    fn web_for_user(&self) -> Arc<dyn iyakki_web::Fetch> {
        self.web.clone().expect("FakeChatPort: give it web access with with_web")
    }
}

#[cfg(any(test, feature = "testing"))]
impl FakeChatPort {
    pub fn new(user: &str, policy: Policy, dir: &Path, core: Arc<dyn Core>, settings: SettingsRef) -> FakeChatPort {
        FakeChatPort { user: user.into(), policy, dir: dir.into(), core, settings, voice: VoiceSettings::default(), agents: AgentsCfg::default(), sessions: None, runs: None, vault: None, ext: None, secrets: None, audit: Arc::new(Mutex::new(Vec::new())), clock: Arc::new(AtomicU64::new(1_700_000_000)), agent: None, web: None, kb: None, tools: None, backend: None, synth: None, host_tts: None, transcript: Err("no speech engine in the fake".into()), tts_ready: false, presses: Arc::new(Mutex::new(Vec::new())), deleted: Arc::new(Mutex::new(Vec::new())) }
    }
    pub fn with_runs(mut self, r: Arc<dyn iyakki_agent_api::RunApi>) -> FakeChatPort {
        self.runs = Some(r);
        self
    }
    pub fn with_sessions(mut self, s: Arc<dyn SessionApi>) -> FakeChatPort {
        self.sessions = Some(s);
        self
    }
    pub fn with_vault(mut self, v: Arc<dyn VaultRead>) -> FakeChatPort {
        self.vault = Some(v);
        self
    }
    pub fn with_ext_status(mut self, e: Arc<dyn ExtStatusApi>) -> FakeChatPort {
        self.ext = Some(e);
        self
    }
    pub fn with_secret_requests(mut self, r: Arc<dyn SecretRequestsApi>) -> FakeChatPort {
        self.secrets = Some(r);
        self
    }
    pub fn with_web(mut self, w: Arc<dyn iyakki_web::Fetch>) -> FakeChatPort {
        self.web = Some(w);
        self
    }
    pub fn with_kb(mut self, k: Arc<dyn iyakki_memx::kb::KbSource>) -> FakeChatPort {
        self.kb = Some(k);
        self
    }
    pub fn with_agent(mut self, a: Arc<dyn iyakki_agent_api::AgentApi>) -> FakeChatPort {
        self.agent = Some(a);
        self
    }
    pub fn with_tools(mut self, t: Arc<dyn iyakki_shared::agent::Tools>) -> FakeChatPort {
        self.tools = Some(t);
        self
    }
    pub fn with_chat_backend(mut self, b: Arc<dyn ChatBackend>) -> FakeChatPort {
        self.backend = Some(b);
        self
    }
    pub fn with_host_tts(mut self, h: Arc<dyn iyakki_agent_api::HostTtsApi>) -> FakeChatPort {
        self.host_tts = Some(h);
        self
    }
    pub fn with_synth(mut self, s: Arc<dyn Synth>) -> FakeChatPort {
        self.synth = Some(s);
        self
    }
    /// What the speech engine hears for any recording, and whether a reading engine is set up.
    pub fn with_speech(mut self, transcript: Result<String, String>, tts_ready: bool) -> FakeChatPort {
        self.transcript = transcript;
        self.tts_ready = tts_ready;
        self
    }
    /// The tools the person approved, in order (what `note_fleet_press` was told).
    pub fn fleet_presses(&self) -> Vec<String> {
        self.presses.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// The chats deleted, as `(person, id)`.
    pub fn deleted_sessions(&self) -> Vec<(String, String)> {
        self.deleted.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Move the manual clock forward.
    pub fn advance(&self, secs: u64) {
        self.clock.fetch_add(secs, Ordering::SeqCst);
    }
    /// The audit lines as `(person, action, subject)`.
    pub fn audited(&self) -> Vec<(String, String, String)> {
        self.audit.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[cfg(any(test, feature = "testing"))]
impl ChatPort for FakeChatPort {
    fn shared(&self) -> ChatPortRef {
        Arc::new(self.clone())
    }
    fn user(&self) -> &str {
        &self.user
    }
    fn policy(&self) -> &Policy {
        &self.policy
    }
    fn data_dir(&self) -> &Path {
        &self.dir
    }
    fn audit(&self, action: &str, subject: &str) {
        self.audit.lock().unwrap_or_else(|e| e.into_inner()).push((self.user.clone(), action.into(), subject.into()));
    }
    fn audit_sink(&self) -> AuditSink {
        let (log, user) = (self.audit.clone(), self.user.clone());
        Arc::new(move |a, d| log.lock().unwrap_or_else(|e| e.into_inner()).push((user.clone(), a.into(), d.into())))
    }
    fn audit_recent(&self, n: usize) -> Vec<String> {
        let a = self.audit.lock().unwrap_or_else(|e| e.into_inner());
        let from = a.len().saturating_sub(n);
        a[from..].iter().map(|(u, act, s)| format!("{u} {act} {s}")).collect()
    }
    fn core(&self) -> Arc<dyn Core> {
        self.core.clone()
    }
    fn settings(&self) -> SettingsRef {
        self.settings.clone()
    }
    fn now_secs(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }
    fn sessions(&self) -> Arc<dyn SessionApi> {
        self.sessions.clone().expect("FakeChatPort: give it sessions with with_sessions")
    }
    fn runs(&self) -> Arc<dyn iyakki_agent_api::RunApi> {
        self.runs.clone().expect("FakeChatPort: give it the run store with with_runs")
    }
    fn session_workdir(&self, session_id: &str) -> Result<PathBuf, String> {
        let d = self.dir.join("sessions").join(session_id);
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        Ok(d)
    }
    fn session_files(&self, session_id: &str) -> usize {
        std::fs::read_dir(self.dir.join("sessions").join(session_id)).map(|d| d.flatten().count()).unwrap_or(0)
    }
    fn vault(&self) -> Arc<dyn VaultRead> {
        self.vault.clone().expect("FakeChatPort: give it a vault with with_vault")
    }
    fn voice_settings(&self) -> VoiceSettings {
        self.voice.clone()
    }
    fn agents_cfg(&self) -> AgentsCfg {
        self.agents.clone()
    }
    fn ext_status(&self) -> Arc<dyn ExtStatusApi> {
        self.ext.clone().expect("FakeChatPort: give it an external-agent status with with_ext_status")
    }
    fn secret_requests(&self) -> Arc<dyn SecretRequestsApi> {
        self.secrets.clone().expect("FakeChatPort: give it secret requests with with_secret_requests")
    }
    fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        self.kb.clone().expect("FakeChatPort: give it a knowledge base with with_kb")
    }
    fn chat_context(&self, _user: &str, _session_id: Option<&str>, _base_system: &str, history: &[Message], user_msg: &str, _opts: &ContextOptions) -> (Vec<Message>, ContextInfo) {
        let mut h = history.to_vec();
        h.push(Message::user(user_msg));
        (h, ContextInfo::default())
    }
    fn user_tools(&self, _policy: Policy, _request: Option<&str>, _cwd: Option<&Path>) -> Arc<dyn iyakki_shared::agent::Tools> {
        self.tools.clone().expect("FakeChatPort: give it tools with with_tools")
    }
    fn chat_backend(&self) -> Arc<dyn ChatBackend> {
        self.backend.clone().expect("FakeChatPort: give it a chat model with with_chat_backend")
    }
    fn note_fleet_press(&self, tool: &str) {
        self.presses.lock().unwrap_or_else(|e| e.into_inner()).push(tool.to_string());
    }
    fn speech_engine_ready(&self) -> bool {
        self.tts_ready
    }
    fn reading_synth(&self, _opts: SpeakOpts) -> Arc<dyn Synth> {
        self.synth.clone().expect("FakeChatPort: give it a reading voice with with_synth")
    }
    fn delete_session(&self, user: &str, id: &str) -> Result<SessionDeleted, String> {
        self.deleted.lock().unwrap_or_else(|e| e.into_inner()).push((user.to_string(), id.to_string()));
        Ok(SessionDeleted { runs: 0, files: ChatPort::session_files(self, id) })
    }
    fn host_tts(&self) -> Arc<dyn iyakki_agent_api::HostTtsApi> {
        self.host_tts.clone().expect("FakeChatPort: give it the host speech engines with with_host_tts")
    }
    fn transcribe_samples(&self, _pcm: &[i16]) -> Result<String, String> {
        self.transcript.clone()
    }
    fn fix_wording(&self, raw: &str, _ctx: &DictContext) -> DictFixed {
        DictFixed::kept(raw, iyakki_shared::dictfix::Reason::Unchanged, "the fake leaves the words as heard")
    }
}


