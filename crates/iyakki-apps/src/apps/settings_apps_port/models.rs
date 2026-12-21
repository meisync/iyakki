//! The part of `settings_apps_port.rs` that belongs to the `models` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

/// Settings -> Skills: the person's and the shared skills, and reading a skill file only from where the person may read.
pub(crate) trait SkillsPort: UserPort {
    /// The person may add and delete the shared skills.
    fn may_manage_skills(&self) -> bool;
    /// The person's skills and the shared ones.
    fn skills_list(&self) -> Vec<Skill>;
    /// Add a skill from Markdown. The caller has checked who may add shared skills.
    fn skills_add(&self, scope: Scope, markdown: &str) -> Result<Skill, String>;
    /// The text of a skill file, read only from where this person may read.
    fn skill_file_read(&self, path: &str) -> Result<String, String>;
}

impl SkillsPort for AppCx {
    fn may_manage_skills(&self) -> bool {
        self.session.policy.manage_skills
    }
    fn skills_list(&self) -> Vec<Skill> {
        self.skills().list(&self.session.user)
    }
    fn skills_add(&self, scope: Scope, markdown: &str) -> Result<Skill, String> {
        let pol = &self.session.policy;
        self.skills().add(scope, markdown, pol.manage_skills, pol.skills).map_err(|e| e.to_string())
    }
    fn skill_file_read(&self, path: &str) -> Result<String, String> {
        let real = crate::file_scope().resolve(std::path::Path::new("/"), path.trim())?;
        self.core.file_scope().check_read(&self.session.policy, &self.session.user, &real)?;
        let len = std::fs::metadata(&real).map_err(|e| format!("{}: {e}", real.display()))?.len();
        if len > 2 * iyakki_shared::skills::MAX_BODY_BYTES as u64 {
            return Err(format!("{} is too large for a skill", real.display()));
        }
        std::fs::read_to_string(&real).map_err(|e| format!("{}: {e}", real.display()))
    }
}

/// One tiny request to Google Gemini, run on a worker thread (the page keeps this, never the port itself).
pub(crate) trait GeminiPing: Send + Sync {
    fn ping(&self, model: &str, key_ref: &str, tier: iyakki_shared::gemini::Tier) -> Result<String, String>;
}

/// Settings -> Models, Google Gemini card.
pub(crate) trait GeminiPort: BasePort + SecretsPort {
    /// The sender of the test request.
    fn gemini_pinger(&self) -> std::sync::Arc<dyn GeminiPing>;
}

struct RealGeminiPing(std::sync::Arc<dyn iyakki_agent_api::ServicesHandle>, String);

impl GeminiPing for RealGeminiPing {
    fn ping(&self, model: &str, key_ref: &str, tier: iyakki_shared::gemini::Tier) -> Result<String, String> {
        // the core makes the request: it holds the unlocked vault, this program never does (D-SPLIT-03-SECRETS)
        self.0.gemini_ping(&self.1, model, key_ref, tier)
    }
}

impl GeminiPort for AppCx {
    fn gemini_pinger(&self) -> std::sync::Arc<dyn GeminiPing> {
        std::sync::Arc::new(RealGeminiPing(self.services.clone(), self.session.user.clone()))
    }
}

/// Ask a provider for its model list (a network call, so it runs on a worker thread).
pub(crate) trait ModelFetcher: Send + Sync {
    fn fetch(&self, provider: &str) -> Result<Vec<String>, String>;
}

struct RealModelFetcher(std::sync::Arc<dyn iyakki_agent_api::ServicesHandle>);

impl ModelFetcher for RealModelFetcher {
    fn fetch(&self, provider: &str) -> Result<Vec<String>, String> {
        self.0.fetch_provider_models(provider)
    }
}

/// Settings -> Models, the options of one model: the settings file, the person, and the provider's model list.
pub(crate) trait ModelOptsPort: BasePort {
    /// The fetcher of a provider's model list.
    fn model_fetcher(&self) -> std::sync::Arc<dyn ModelFetcher>;
}

impl ModelOptsPort for AppCx {
    fn model_fetcher(&self) -> std::sync::Arc<dyn ModelFetcher> {
        std::sync::Arc::new(RealModelFetcher(self.services.clone()))
    }
}

/// Settings -> Model router: the router's panel (profiles, strategies, the run), the name rule of a strategy script, and where the person writes.
pub(crate) trait RouterPort: UserPort {
    /// The router panel of this person (every change is audited by the panel itself, as the chat tool's is).
    fn router_panel(&self) -> std::sync::Arc<dyn iyakki_agent_api::RouterPanel>;
    /// A strategy script's name is allowed.
    fn router_js_valid_name(&self, name: &str) -> bool;
    /// The folder the person's own files live in (a script is read only from inside it).
    fn home_root_for_writes(&self) -> std::path::PathBuf;
}

impl RouterPort for AppCx {
    fn router_panel(&self) -> std::sync::Arc<dyn iyakki_agent_api::RouterPanel> {
        let (audit, user) = (self.audit.clone(), self.session.user.clone());
        self.services.router_panel(&self.session.user, std::sync::Arc::new(move |a, d| audit.record(&user, a, d)), self.os.router())
    }
    fn router_js_valid_name(&self, name: &str) -> bool {
        self.agent.router_js_valid_name(name)
    }
    fn home_root_for_writes(&self) -> std::path::PathBuf {
        self.core.file_scope().home_root_for_writes(&self.session.user, AppCx::data_dir(self))
    }
}

/// Keep a tested model host in Models, or take it out (a job: the vault and the settings are written).
pub(crate) trait ModelHostOps: Send + Sync {
    fn add(&self, n: &iyakki_shared::modelhost::NewHost, report: &iyakki_shared::modelhost::TestReport) -> Result<iyakki_shared::modelhost::Host, String>;
    fn remove(&self, id: &str) -> Result<(), String>;
    /// Test the saved host `host_id`: the core reads the host's key from its own unlocked vault (this program has none, D-SPLIT-03-SECRETS) and makes the requests.
    fn test(&self, host_id: &str) -> Result<iyakki_shared::modelhost::TestReport, String>;
}

struct RealModelHostOps(std::sync::Arc<dyn iyakki_agent_api::ServicesHandle>);

impl ModelHostOps for RealModelHostOps {
    fn add(&self, n: &iyakki_shared::modelhost::NewHost, report: &iyakki_shared::modelhost::TestReport) -> Result<iyakki_shared::modelhost::Host, String> {
        self.0.modelhost_add(n, report)
    }
    fn remove(&self, id: &str) -> Result<(), String> {
        self.0.modelhost_remove(id)
    }
    fn test(&self, host_id: &str) -> Result<iyakki_shared::modelhost::TestReport, String> {
        self.0.modelhost_test(host_id)
    }
}

/// Settings -> Models -> Model host on your network.
pub(crate) trait ModelHostPort: BasePort {
    /// What keeps or removes a host in Models.
    fn modelhost_ops(&self) -> std::sync::Arc<dyn ModelHostOps>;
    /// The cluster the host's Service is published in.
    fn modelhost_kube(&self) -> std::sync::Arc<dyn iyakki_shared::modelhost::Kube + Send + Sync>;
}

impl ModelHostPort for AppCx {
    fn modelhost_ops(&self) -> std::sync::Arc<dyn ModelHostOps> {
        std::sync::Arc::new(RealModelHostOps(self.services.clone()))
    }
    fn modelhost_kube(&self) -> std::sync::Arc<dyn iyakki_shared::modelhost::Kube + Send + Sync> {
        self.k3sdev().modelhost_kube()
    }
}

/// Test an external RAG backend (a network call, so it runs on a worker thread).
pub(crate) trait RagBackendTester: Send + Sync {
    fn test(&self, backend: iyakki_shared::rag_ext::ExternalRag) -> Result<String, String>;
}

struct RealRagBackendTester(std::sync::Arc<dyn iyakki_agent_api::ServicesHandle>);

impl RagBackendTester for RealRagBackendTester {
    fn test(&self, backend: iyakki_shared::rag_ext::ExternalRag) -> Result<String, String> {
        // the core reads the backend's credential from its unlocked vault and makes the request
        self.0.rag_backend_test(backend)
    }
}

/// Settings -> Documents (RAG): the knowledge base, where the person's documents are, and the backend test.
pub(crate) trait RagPort: BasePort {
    /// The knowledge base (namespaces, statistics, re-embedding, indexing a folder).
    fn kb(&self) -> std::sync::Arc<dyn iyakki_agent_api::member_stores::KnowledgeBaseApi>;
    /// The folder the documents to index are kept in (one sub-folder per person, and `shared`).
    fn rag_docs_dir(&self) -> std::path::PathBuf;
    /// Documents are being re-embedded in the background right now.
    fn kb_is_reindexing(&self) -> bool;
    /// The tester of an external backend.
    fn rag_backend_tester(&self) -> std::sync::Arc<dyn RagBackendTester>;
}

impl RagPort for AppCx {
    fn kb(&self) -> std::sync::Arc<dyn iyakki_agent_api::member_stores::KnowledgeBaseApi> {
        iyakki_chatrun::apps::RunCx::kb(&self.0)
    }
    fn rag_docs_dir(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(&self.cfg.rag_docs)
    }
    fn kb_is_reindexing(&self) -> bool {
        self.services.is_reindexing()
    }
    fn rag_backend_tester(&self) -> std::sync::Arc<dyn RagBackendTester> {
        std::sync::Arc::new(RealRagBackendTester(self.services.clone()))
    }
}

service_ops! {
    /// What the Models pages ask of the services: the Lemonade servers (models, load, pull, collections), the voice and speech choices they
    /// lead to, the vision candidates and the local servers. A page clones the handle into a worker thread when a call is slow.
    LemonadeOps, RealLemonadeOps {
        fn lemonade_cached(&self, provider: &str) -> Vec<LemModel>;
        fn refresh_lemonade(&self, provider: &str) -> Result<Vec<LemModel>, String>;
        fn detect_local_servers(&self) -> Vec<String>;
        fn collection_review(&self, provider: &str, collection: &str) -> Result<iyakki_shared::omni::Review, String>;
        fn parts_undo_available(&self) -> Option<(String, String)>;
        fn undo_all_parts(&self, store: &StoryStore) -> Result<String, String>;
        fn use_lemonade_voice(&self, provider: &str, model: &str, voice: Option<&str>) -> Result<String, String>;
        fn use_lemonade_stt(&self, provider: &str, model: &str) -> Result<String, String>;
        fn speech_server_allowed(&self, url: &str) -> bool;
        fn allow_speech_server(&self, url: &str) -> Result<(), String>;
        fn reindex_stale_in_background(&self) -> bool;
        fn lemonade_load(&self, provider: &str, model: &str, load: bool) -> Result<String, String>;
        fn pull_model_for(&self, user: &str, provider: &str, model: &str) -> Result<(), String>;
        fn install_missing_parts(&self, provider: &str, collection: &str) -> Result<Vec<String>, String>;
        fn use_all_parts(&self, provider: &str, collection: &str, store: &StoryStore) -> Result<String, String>;
        fn pull_status(&self) -> Vec<iyakki_shared::services::PullStatus>;
        fn lemonade_compute_backend(&self, user: &str) -> std::sync::Arc<dyn iyakki_agent_api::ComputeBackend>;
        fn vision_candidates(&self) -> Vec<iyakki_shared::visionmodel::Cand>;
        fn vision_model(&self, own: Option<&iyakki_shared::settings::ModelChoice>) -> Result<iyakki_shared::visionmodel::Pick, iyakki_shared::visionmodel::VisionError>;
    }
}

pub(crate) trait LemonadePort: AgentPort + SecretsPort {
    /// The services calls of the Models pages.
    fn lemonade(&self) -> std::sync::Arc<dyn LemonadeOps>;
    /// The detection and saving of a server found on the network (worker side).
    fn detect_ops(&self) -> std::sync::Arc<dyn DetectOps>;
    /// The person's story store (TALES), when this core serves it.
    fn story_store(&self) -> Option<iyakki_shared::story::StoryStore>;
    /// A provider's raw error put into plain words (a function a worker can hold).
    fn plain_error(&self) -> std::sync::Arc<dyn Fn(&str, &str) -> String + Send + Sync>;
}

impl LemonadePort for AppCx {
    fn lemonade(&self) -> std::sync::Arc<dyn LemonadeOps> {
        std::sync::Arc::new(RealLemonadeOps(self.services.clone()))
    }
    fn detect_ops(&self) -> std::sync::Arc<dyn DetectOps> {
        std::sync::Arc::new(RealDetectOps(self.services.clone()))
    }
    fn story_store(&self) -> Option<iyakki_shared::story::StoryStore> {
        self.b5().story_store(&self.session.policy, &self.session.user, AppCx::data_dir(self))
    }
    fn plain_error(&self) -> std::sync::Arc<dyn Fn(&str, &str) -> String + Send + Sync> {
        let agent = self.agent.clone();
        std::sync::Arc::new(move |provider, raw| agent.helpers_b4().provider_plain_error(provider, raw))
    }
}

/// Settings -> Models as a whole: every group the page opens (the Lemonade pages, the Gemini card, the model options, the model host).
pub(crate) trait ModelsPort: LemonadePort + GeminiPort + ModelOptsPort + ModelHostPort {}

impl<T: LemonadePort + GeminiPort + ModelOptsPort + ModelHostPort + ?Sized> ModelsPort for T {}
