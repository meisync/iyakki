//! The composition root (alpha.6 split F, docs/development/SPLIT-GROUPS.md): the ONLY crate that names both the agent (`iyakki-agent`) and the UI
//! (`iyakki-apps`, `iyakki-shell`). A program calls [`wire`] once, before it makes a shell environment or a shell; after that the UI reaches the agent
//! only through the handles installed here:
//!
//! * the agent facade (`iyakki_apps::install_agent`, the real `AgentApiImpl`: KI-1010, the first read of the process-wide handle must not see the fake),
//! * the host facts and the file scope (`install_host`, `install_file_scope`),
//! * the sound players and recorders the agent found (`install_players`, `install_recorders`),
//! * the core factory the shell calls for each shell (`iyakki_shell::wiring::install_core_factory`): the `AgentCore` over the environment's services.
//!
//! `wire` is idempotent; the first call wins (the installers are one-shot cells).

pub mod frames;
pub mod cameras_served;
pub mod rpc;

use std::sync::Arc;

/// The people's policies as the core reads them (by user name): the same type as `iyakki_shell::wiring::PolicyOf`.
pub type PolicyOf = Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>;

/// The agent facade of this program (the real `AgentApiImpl`), one shared handle: the apps (when linked), the shell environment's start-up and the run starter all get
/// this one.
pub fn agent_arc() -> Arc<dyn iyakki_agent_api::AgentApi> {
    static AGENT: std::sync::OnceLock<Arc<dyn iyakki_agent_api::AgentApi>> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| Arc::new(iyakki_agent::AgentApiImpl)).clone()
}

/// The browser's page-cache budget on this machine right now (memory and disk free, the person's choice: Auto): what the shell's wiring passes too.
fn web_budget(data: &std::path::Path) -> iyakki_web::net::Budget {
    use iyakki_chatrun::apps::browser_speed::{budget_for, machine};
    budget_for(iyakki_web::net::CacheSize::Auto, &machine(data))
}

/// The start-up inputs of the shell environment (`iyakki_shellenv::install_start`: the agent handle, the services factory, the browser cache budget). The core
/// needs these with or without the apps and the shell.
fn install_env_start() {
    let _ = iyakki_shellenv::install_start(iyakki_shellenv::Start { agent: agent_arc, open_services, web_budget });
    // the tools of the SDK apps open on the screen reach the assistant of this program through the broker the UI socket fills (F-SDK-2480, D-APPTOOLS-01)
    let _ = iyakki_chatrun::apps::app_tools::install_broker_host();
    // what the built-in apps declare about their assistant tools and skills: one registry, read by the bridge, the tool groups and the skill selection (F-ASSIST-58)
    for why in iyakki_chatrun::apps::toolreg_builtin::register() {
        eprintln!("iyakki: a tool declaration was refused: {why}");
    }
}

/// Install what the apps are given from the agent (the feature `apps-wiring`, the dev and in-process paths): the real agent facade, the host facts, the file
/// scope, the sound players and recorders, and the start-up inputs of the shell environment.
#[cfg(feature = "apps-wiring")]
pub fn wire_apps() {
    let _ = iyakki_apps::install_agent(agent_arc());
    assert!(iyakki_agent_api::AgentFacets::is_real(iyakki_apps::agent()), "the agent handle is not the real implementation");
    let _ = iyakki_apps::install_host(Arc::new(iyakki_agent::corehandle::LocalHost));
    let _ = iyakki_apps::install_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope));
    let agent = iyakki_apps::agent_arc();
    if let Some(p) = agent.sound_probe().system_players() {
        let _ = iyakki_apps::install_players(p);
    }
    if let Some(r) = agent.sound_probe().system_recorders() {
        let _ = iyakki_apps::install_recorders(r);
    }
    install_env_start();
}

/// What a program that owns the screen in its own process calls once, before it makes a shell environment: [`wire_apps`] and, with the feature
/// `shell-wiring`, the core factory the shell calls for each shell.
#[cfg(feature = "shell-wiring")]
pub fn wire() {
    wire_apps();
    let _ = iyakki_shell::wiring::install_core_factory(core_for);
}

/// What the core program calls: the start-up inputs of the shell environment and, when it links the shell (a dev build, the browser front end in the process), the full
/// wiring, else when it links the apps only their part. The image's core links neither (F-SDK-1483).
pub fn wire_core() {
    install_env_start();
    #[cfg(feature = "shell-wiring")]
    wire();
    #[cfg(all(feature = "apps-wiring", not(feature = "shell-wiring")))]
    wire_apps();
}

/// The real services of a data folder (what `Shell` environments are built over): the one place the UI's programs get a `Services` from.
pub fn open_services(dir: &std::path::Path, quick: Arc<dyn iyakki_proxy::Upstream>, slow: Arc<dyn iyakki_proxy::Upstream>) -> Result<Arc<dyn iyakki_agent_api::ServicesHandle>, String> {
    let svc: Arc<dyn iyakki_agent_api::ServicesHandle> = iyakki_agent::services::Services::open(dir, quick, slow)?;
    Ok(svc)
}

/// The agent's `Services` behind the handle (the composition root is the one place that may name it).
pub fn real_services(h: &Arc<dyn iyakki_agent_api::ServicesHandle>) -> Arc<iyakki_agent::services::Services> {
    h.clone().as_any_arc().downcast::<iyakki_agent::services::Services>().expect("the services handle is the agent's Services")
}

/// Builds the context of an account for a user name, over this environment: the account's own session, the machine's services, the model and the
/// metered chat. `core` is filled once the core that answers the run's own calls exists (a run reads it only when it starts, long after).
fn run_cx_maker(env: &iyakki_shellenv::ShellEnv, core: Arc<std::sync::OnceLock<std::sync::Weak<dyn iyakki_core_api::Core>>>) -> iyakki_chatrun::apps::core_run::CxFor {
    let (store, audit, host, cfg, chat, services, web) = (env.store.clone(), env.audit.clone(), env.host.clone(), env.cfg.clone(), env.chat.clone(), env.services.clone(), env.web.clone());
    let mcp_servers = env.mcp_servers.clone();
    let osguard = Arc::new(iyakki_core_local::osguard::OsGuard::new(env.data_dir()));
    let agent: Arc<dyn iyakki_agent_api::AgentApi> = agent_arc();
    Arc::new(move |user: &str| {
        let session = {
            let s = store.lock().ok()?;
            let r = s.get(user)?;
            iyakki_accounts::Session { user: r.name.clone(), role: r.role, policy: r.policy() }
        };
        let stored = services.mcp().list();
        let mut servers: Vec<_> = mcp_servers.iter().filter(|s| !stored.iter().any(|x| x.name == s.name)).cloned().collect();
        servers.extend(stored.iter().map(iyakki_shared::mcp::StoredServer::spec));
        Some(iyakki_chatrun::apps::RunCx {
            session: session.clone(),
            host: host.clone(),
            cfg: cfg.clone(),
            chat: services.b4().metered_chat(chat.clone(), &session.user),
            audit: audit.clone(),
            store: store.clone(),
            mcp_servers: servers,
            services: services.clone(),
            web: web.clone(),
            os: osguard.os_for("chat", &session.user),
            core: core.get()?.upgrade()?,
            agent: agent.clone(),
            store_facets: None,
        })
    })
}

/// The real `RunStarter` of the core (F-SPLIT-03): a chat run asked for over the UI socket is built here, from the account's own session, with the
/// machine's services, the model and the metered chat, exactly as the CHAT tile builds it (moved here from the shell with F-SDK-1360: the core builds it without naming the shell). The accounts are read at each start, so a role or
/// policy change applies to the next run.
pub fn core_run_starter(env: &iyakki_shellenv::ShellEnv) -> Arc<dyn iyakki_agent_api::RunStarter> {
    let cx_for = core_cx_for(env);
    // F-IDE-94: the AI IDE's task managers are the core's, and so is their runner (it cannot cross the UI socket): built over the same account context
    iyakki_agent::work_hub::for_data(env.data_dir()).set_core_runs(Arc::new(CoreTaskRuns(cx_for.clone())));
    Arc::new(iyakki_chatrun::apps::core_run::CoreRunStarter::new(cx_for))
}

/// The context maker of the core: the account's own session over this environment, kept alive with the core it runs against.
pub fn core_cx_for(env: &iyakki_shellenv::ShellEnv) -> iyakki_chatrun::apps::core_run::CxFor {
    let accounts = env.store.clone();
    let policy_of: PolicyOf = Arc::new(move |user: &str| accounts.lock().ok().and_then(|s| s.get(user).map(|r| r.policy())));
    let core: Arc<dyn iyakki_core_api::Core> = core_over(env, Arc::new(iyakki_chatrun::apps::StorePolicies(env.store.clone())), Arc::new(iyakki_chatrun::apps::AuditLogSink(env.audit.clone())), policy_of);
    let cell = Arc::new(std::sync::OnceLock::new());
    let _ = cell.set(Arc::downgrade(&core));
    // the maker keeps the core it runs against alive for as long as it lives
    let cx_for = run_cx_maker(env, cell);
    let keep = core;
    Arc::new(move |u: &str| {
        let _ = &keep;
        cx_for(u)
    })
}

/// My IYAKKI served by the core (KI-24700): for a person's name, the words that name the model (or the reason it cannot run) and the worker, both built in the core
/// from the account's own context (`iyakki_chatrun::apps::mine_spawn`).
pub fn mine_hook(env: &iyakki_shellenv::ShellEnv) -> iyakki_ui_rpc::MineHook {
    mine_hook_over(core_cx_for(env))
}

/// [`mine_hook`] over a context maker (a test gives its own).
pub fn mine_hook_over(cx_for: iyakki_chatrun::apps::core_run::CxFor) -> iyakki_ui_rpc::MineHook {
    let (c1, c2) = (cx_for.clone(), cx_for);
    iyakki_ui_rpc::MineHook {
        model: Arc::new(move |user: &str| iyakki_chatrun::apps::mine_spawn::mine_model(&c1(user).ok_or_else(|| format!("there is no account {user}"))?)),
        start: Arc::new(move |user: &str| iyakki_chatrun::apps::mine_spawn::mine_spawn(&c2(user).ok_or_else(|| format!("there is no account {user}"))?).map(|(w, _)| w)),
    }
}

/// The runner and hooks the core gives the task managers it owns (F-IDE-94): made from the account's own session each time, so a role, policy or
/// model change applies to the next task that starts. An account that is gone gets none.
struct CoreTaskRuns(iyakki_chatrun::apps::core_run::CxFor);

impl iyakki_agent::work_hub::CoreRuns for CoreTaskRuns {
    fn runner(&self, user: &str, root: &std::path::Path) -> Option<iyakki_shared::tasks::Runner> {
        iyakki_chatrun::apps::task_runs::runner(&(self.0)(user)?, root)
    }
    /// F-IDE-160: a background run gets the long card wait and its commands through the toolbox.
    fn background_runner(&self, user: &str, root: &std::path::Path, plan: iyakki_shared::tasks::BackgroundPlan) -> Option<iyakki_shared::tasks::Runner> {
        iyakki_chatrun::apps::task_runs::background_runner(&(self.0)(user)?, root, plan)
    }
    fn hooks(&self, user: &str, session: &str) -> Option<iyakki_agent_api::TaskHooksIn> {
        Some(iyakki_chatrun::apps::task_runs::hooks(&(self.0)(user)?, session))
    }
}

/// The assistant an app embeds, with the account's own tools for the Chat app (F-SDK-2440): the host of the device (model choice, limits, the account's
/// agent switch) and, for the app that is the person's assistant window, the same tool chain the CHAT tile offers ([`iyakki_chatrun::apps::chat_tools`]).
struct ChatWindowHost {
    base: iyakki_agent::embedassist::ServicesHost,
    cx_for: iyakki_chatrun::apps::core_run::CxFor,
}

impl iyakki_agent::embedassist::AssistantHost for ChatWindowHost {
    fn allowed(&self, user: &str) -> Result<(), String> {
        self.base.allowed(user)
    }
    fn backend(&self, user: &str, model: Option<&str>) -> Result<Arc<dyn iyakki_agent::chat::ChatBackend>, String> {
        self.base.backend(user, model)
    }
    fn models(&self, user: &str) -> Vec<iyakki_core_api::assistant::Choice> {
        self.base.models(user)
    }
    fn limits(&self, user: &str) -> iyakki_agent::agent::RunLimits {
        self.base.limits(user)
    }
    /// Lane K2: the keyless pick and the yes on its card are the services host's; without these two the trait defaults offered no keyless model on a real device.
    fn keyless_pick(&self, user: &str, model: &str) -> iyakki_agent::embedassist::KeylessPick {
        self.base.keyless_pick(user, model)
    }
    fn keyless_agree(&self, user: &str, service: &str, model: &str) -> Result<String, String> {
        self.base.keyless_agree(user, service, model)
    }
    fn hands_off_trusted(&self) -> bool {
        self.base.hands_off_trusted()
    }
    /// F-SDK-7501: the card's line in the inbox is the services host's; without these two the trait defaults did nothing on a real device.
    fn card_waiting(&self, user: &str, app: &str, session: &str, call: &str, words: &str) {
        self.base.card_waiting(user, app, session, call, words)
    }
    fn card_cleared(&self, user: &str, session: &str, call: &str) {
        self.base.card_cleared(user, session, call)
    }
    /// KI-49824: the list of the runs that go on is the services host's; without these two the trait defaults listed no turn of the assistant window.
    fn run_going(&self, user: &str, app: &str, conversation: &str, text: &str, stop: Arc<std::sync::atomic::AtomicBool>, decide: std::sync::mpsc::Sender<(String, iyakki_agent::agent::Verdict)>) {
        self.base.run_going(user, app, conversation, text, stop, decide)
    }
    fn run_over(&self, user: &str, app: &str, conversation: &str) {
        self.base.run_over(user, app, conversation)
    }
    /// F-SDK-8600, F-SDK-7410: the kept chat and the external agent runs are the services host's; without these three the trait defaults kept nothing and
    /// ran no external agent on a real device (the same hole KI-3936 was).
    fn keep_chat(&self, user: &str, app: &str, conversation: &str, chat: &iyakki_agent::embedassist::KeptChat) -> Result<(), String> {
        self.base.keep_chat(user, app, conversation, chat)
    }
    fn kept_chat(&self, user: &str, app: &str, conversation: &str) -> Option<iyakki_agent::embedassist::KeptChat> {
        self.base.kept_chat(user, app, conversation)
    }
    fn external_run(&self, run: iyakki_agent::embedassist::ExtRun) -> Option<Result<iyakki_agent::agent::RunHandle, String>> {
        self.base.external_run(run)
    }
    /// KI-3936: the kept approval mode lives in the services host; without these two the trait defaults answered no and kept nothing on a real device.
    fn approvals_kept(&self, user: &str) -> bool {
        self.base.approvals_kept(user)
    }
    fn keep_approvals(&self, user: &str, on: bool) -> Result<(), String> {
        self.base.keep_approvals(user, on)
    }
    /// Lane picfwd (KI-34900, KI-35000): the picture reads are the services host's; without these three the trait defaults (no, none, none) answered on a real device
    /// and the log said `local not offered`.
    fn pictures_offered(&self, user: &str) -> bool {
        self.base.pictures_offered(user)
    }
    fn fetch_picture(&self, user: &str, url: &str) -> Option<Result<iyakki_agent::chatpicture::PictureBytes, String>> {
        self.base.fetch_picture(user, url)
    }
    fn read_local_picture(&self, user: &str, path: &str) -> Option<Result<iyakki_agent::chatpicture::PictureBytes, String>> {
        self.base.read_local_picture(user, path)
    }
    fn account_tools(&self, user: &str, app: &str, conversation: &str, text: &str) -> Option<iyakki_agent::embedassist::AccountTools> {
        let cx = (self.cx_for)(user)?;
        if !cx.session.policy.agent {
            return None;
        }
        let p = iyakki_chatrun::apps::chat_tools::assistant_parts(&cx, app, conversation, text);
        Some(iyakki_agent::embedassist::AccountTools { tools: p.tools, system: p.system, assist: p.assist })
    }
}

/// KI-3936 test door: the window host over a services host with no account tools (the run context is never made), so a real-socket test can check
/// the calls the window host hands on (the kept approval mode) without a shell. Not for production; to remove: delete this and the test that uses it.
#[doc(hidden)]
pub fn chat_window_host_for_tests(base: iyakki_agent::embedassist::ServicesHost) -> Arc<dyn iyakki_agent::embedassist::AssistantHost> {
    Arc::new(ChatWindowHost { base, cx_for: Arc::new(|_: &str| None) })
}

/// The core of the UI socket's assistant: the device's assistant host (model choice, limits, the agent switch) with the account's own tools for the
/// assistant of every app (KI-8024), and the camera views. The host is returned too; the core is kept alive for the life of the process (the run
/// context reaches it through a weak handle). 
pub fn embedded_assistant_core(env: &iyakki_shellenv::ShellEnv, policy_of: PolicyOf, audit: Arc<dyn iyakki_core_api::AuditSink>) -> (Arc<iyakki_agent::corehandle::AgentCore>, Arc<dyn iyakki_agent::embedassist::AssistantHost>) {
    let services = real_services(&env.services);
    let cell: Arc<std::sync::OnceLock<std::sync::Weak<dyn iyakki_core_api::Core>>> = Arc::new(std::sync::OnceLock::new());
    let host = Arc::new(ChatWindowHost { base: iyakki_agent::embedassist::ServicesHost { services: services.clone(), chat: env.chat.clone(), policy_of: policy_of.clone() }, cx_for: run_cx_maker(env, cell.clone()) });
    let core = Arc::new(iyakki_agent::corehandle::AgentCore::new(services).with_assistant(host.clone(), audit.clone()).with_shared_media(audit.clone(), policy_of.clone()).with_browser_guards(audit, policy_of.clone()).with_embedded_cameras(policy_of));
    let as_core: Arc<dyn iyakki_core_api::Core> = core.clone();
    let _ = cell.set(Arc::downgrade(&as_core));
    static KEEP: std::sync::Mutex<Vec<Arc<iyakki_agent::corehandle::AgentCore>>> = std::sync::Mutex::new(Vec::new());
    KEEP.lock().unwrap_or_else(|e| e.into_inner()).push(core.clone());
    (core, host)
}

/// The core over one shell environment's services (what each `Shell::new` asks for).
#[cfg(feature = "shell-wiring")]
fn core_for(env: &iyakki_shellenv::ShellEnv, inputs: iyakki_shell::wiring::CoreInputs) -> Arc<dyn iyakki_core_api::Core> {
    let iyakki_shell::wiring::CoreInputs { policies, audit, policy_of } = inputs;
    core_over(env, policies, audit, policy_of)
}

/// The core over the environment's services with the person's policies, the audit sink and the policy lookup.
fn core_over(env: &iyakki_shellenv::ShellEnv, policies: Arc<dyn iyakki_core_api::PolicySource>, audit: Arc<dyn iyakki_core_api::AuditSink>, policy_of: PolicyOf) -> Arc<dyn iyakki_core_api::Core> {
    let services = real_services(&env.services);
    let cell: Arc<std::sync::OnceLock<std::sync::Weak<dyn iyakki_core_api::Core>>> = Arc::new(std::sync::OnceLock::new());
    let host = Arc::new(ChatWindowHost {
        base: iyakki_agent::embedassist::ServicesHost { services: services.clone(), chat: env.chat.clone(), policy_of: policy_of.clone() },
        cx_for: run_cx_maker(env, cell.clone()),
    });
    let core: Arc<dyn iyakki_core_api::Core> = Arc::new(
        iyakki_agent::corehandle::AgentCore::new(services)
            .with_policies(policies)
            .with_assistant(host, audit.clone())
            .with_shared_media(audit.clone(), policy_of.clone())
            .with_browser_guards(audit, policy_of.clone())
            .with_embedded_cameras(policy_of),
    );
    let _ = cell.set(Arc::downgrade(&core));
    core
}

#[cfg(all(test, feature = "shell-wiring"))]
mod tests {
    /// `wire` installs the real agent handle and the core factory (a fake default must not be what production gets).
    #[test]
    fn wire_installs_the_real_agent_and_the_core_factory() {
        super::wire();
        super::wire();
        assert!(iyakki_agent_api::AgentFacets::is_real(iyakki_apps::agent()));
        assert!(iyakki_shell::wiring::is_wired());
    }
}
