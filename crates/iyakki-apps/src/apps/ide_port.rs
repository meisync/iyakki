//! What the IDE app asks of the rest of the system (the app standard, docs/development/APP-DEVELOPMENT-PROCEDURE.md section 12; alpha.10 step P4).
//!
//! The IDE files name no `AppCx` for the things below: they ask an [`IdePort`] who is signed in, what that person's policy and role allow, where
//! the data folder is, to write an audit line (or to be handed a sink that does), the core, and the stores and facets the IDE panes read (the
//! browser state, the Git kit, the CLI tools, the store, the task manager, the knowledge base). The real port ([`CxIde`]) is the one place that reads
//! these from the shell's context; the fake ([`FakeIdePort`]) keeps them in memory with a manual clock, so an IDE pane is tested without a shell.
//!
//! Growing it: a new need of an IDE file becomes a method here, never a new `cx.` in an IDE file. What is left to move is listed in
//! docs/development/CHAT-IDE-PORTS-PLAN.md.

use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;

use iyakki_agent_api::{BrowserJobsApi, BrowserStateApi, CliApi, DevDeployFacet, GitKit, InboxApi, PlatformApi, RunApi, SettingsRef, StoreFacets, TaskMgr, TasksFacet};
use iyakki_shared::agent::Tools;
use iyakki_shared::chat::ChatBackend;
use iyakki_shared::gitkeys::{GitKeys, Session};
use iyakki_shared::extagentcfg::AgentsCfg;
use iyakki_core_api::Core;
use iyakki_sec::policy::{Policy, Role};

use iyakki_shared::gitconn::GitHttp;
use iyakki_shared::idebrowser::OpenRequest;

use super::git_wizard::WizEnv;
use super::AppCx;

/// A line sink for the audit log: `(action, subject)`, already bound to the signed-in person.
pub type AuditSink = Arc<dyn Fn(&str, &str) + Send + Sync>;

pub trait IdePort {
    /// The signed-in person.
    fn user(&self) -> &str;
    /// What that person's policy allows.
    fn policy(&self) -> &Policy;
    /// The role the person signed in with.
    fn role(&self) -> Role;
    /// The person's data folder of this install.
    fn data_dir(&self) -> &Path;
    /// One line in the audit log, for the signed-in person.
    fn audit(&self, action: &str, subject: &str);
    /// A sink that writes audit lines for the signed-in person (for code that runs on another thread).
    fn audit_sink(&self) -> AuditSink;
    /// The newest audit lines (at most `n`).
    fn audit_recent(&self, n: usize) -> Vec<String>;
    /// The core (devices, files, browser), the way every tile reaches the machine.
    fn core(&self) -> Arc<dyn Core>;
    /// The settings of the install.
    fn settings(&self) -> SettingsRef;
    /// Seconds since the epoch, from the shell's clock (a manual clock in the fake).
    fn now_secs(&self) -> u64;
    // ---- the facets the IDE panes read ----
    /// The browser state the IDE's preview and browser pane share with the Browser app.
    fn browser(&self) -> Arc<dyn BrowserStateApi>;
    /// The browser's background jobs (downloads and the like).
    fn browser_jobs(&self) -> Arc<dyn BrowserJobsApi>;
    /// The Git kit (clone, status, commit, push over the person's keys).
    fn git_kit(&self) -> Arc<dyn GitKit>;
    /// The command-line tools the person's policy lets the IDE start.
    fn clis(&self) -> Arc<dyn CliApi>;
    /// The store facets (tiles, keys, publish).
    fn storeapi(&self) -> Arc<dyn StoreFacets>;
    /// The task manager of the workspaces.
    fn tasks_facet(&self) -> Arc<dyn TasksFacet>;
    /// The saved run logs of the person.
    fn runs(&self) -> Arc<dyn RunApi>;
    /// The knowledge base the workspace histories are kept in.
    fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource>;
    /// The upstream the quick web fetches of the Publish flow go through (the person's host policy applies).
    fn quick_upstream(&self) -> Arc<dyn iyakki_proxy::Upstream>;
    /// The external agents the person may choose, as configured.
    fn agents_cfg(&self) -> AgentsCfg;
    // ---- developer mode, the router, Git keys and the platform services ----
    /// Developer-mode deploy: the devices this account paired with, and pack-and-install on one.
    fn dev_deploy(&self) -> Arc<dyn DevDeployFacet>;
    /// The rows the router plans for the signed-in person: (id, title, after, status, model).
    fn router_plan_rows(&self) -> Vec<PlanRow>;
    /// The person's Git keys (SSH keys, tokens, known hosts); their audit lines go to the person's log. `session` carries the passphrases of this sitting.
    fn git_keys(&self, session: Arc<Session>) -> GitKeys;
    /// The platform services (Gitea, the private store) as the signed-in person sees them.
    fn platform_services(&self) -> Arc<dyn PlatformApi>;
    // ---- fleet (experimental) ----
    /// Let work another fleet member sends run as a task of the workspace at `root` (`test` is its test command).
    fn fleet_attach(&self, mgr: Arc<dyn TaskMgr>, root: &Path, test: &str);
    /// A reader of the fleet members as chips (name, online).
    fn fleet_members_src(&self) -> FleetMembers;
    /// A reader of the copies of the shared Context that disagree.
    fn fleet_conflicts_src(&self) -> FleetConflicts;
    /// Settles one conflicting copy: `(copy id, side to keep)`.
    fn fleet_settle_src(&self) -> FleetSettle;
    // ---- the task runner and its hooks ----
    /// The model the task runners talk to.
    fn chat_backend(&self) -> Arc<dyn ChatBackend>;
    /// Makes the signed-in person's tools for one task run: `(policy narrowed to the task, the request, the folder it works in)`.
    fn task_tools(&self) -> TaskTools;
    /// The person's inbox (a finished or stuck task leaves a notice there).
    fn inbox(&self) -> Arc<dyn InboxApi>;
    // ---- git wizard, host keys, the browser tab ----
    /// What the Git connection wizard needs (the person's keys, the network, the egress rule, kubectl); `http` replaces the network in tests.
    fn wiz_env(&self, keys: Arc<GitKeys>, http: Option<Arc<dyn GitHttp>>) -> WizEnv;
    /// Starts the Quick install item for Gitea (administrators only); the plain line to show either way.
    fn quick_install_gitea(&self) -> Result<String, String>;
    /// Is `host` a well-formed host name for a known-hosts line?
    fn gitkeys_valid_host_key(&self, host: &str) -> bool;
    /// Turns what the person typed into an address the Browser tab may open (adds the scheme, resolves the app names of the workspace).
    fn idebrowser_normalize(&self, user: &str, ws: &str, raw: &str) -> Result<String, String>;
    /// The addresses the workspace `ws` may reach as its own apps, told to the Browser part.
    fn idebrowser_set_trusted(&self, user: &str, ws: &str, hosts: Vec<String>);
    /// What the assistant asked the Browser tab to show since the last look.
    fn idebrowser_take_requests(&self, user: &str, ws: &str) -> Vec<OpenRequest>;
}

pub type TaskTools = Arc<dyn Fn(Policy, Option<String>, Option<PathBuf>) -> Arc<dyn Tools> + Send + Sync>;

pub type FleetMembers = Arc<dyn Fn() -> Vec<(String, bool)> + Send + Sync>;
pub type FleetConflicts = Arc<dyn Fn() -> Vec<String> + Send + Sync>;
pub type FleetSettle = Arc<dyn Fn(&str, &str) -> Result<String, String> + Send + Sync>;

/// One planned row of the router: (id, title, after, status, model).
pub type PlanRow = (String, String, Vec<String>, &'static str, Option<String>);

/// The real port, over the shell's context. A cheap view (copy it freely); the reads live as long as the context, not as long as the view.
#[derive(Clone, Copy)]
pub struct CxIde<'a>(pub &'a AppCx);

impl<'a> CxIde<'a> {
    pub fn user(&self) -> &'a str {
        &self.0.session.user
    }
    pub fn policy(&self) -> &'a Policy {
        &self.0.session.policy
    }
    pub fn role(&self) -> Role {
        self.0.session.role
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
    pub fn browser(&self) -> Arc<dyn BrowserStateApi> {
        self.0.browser()
    }
    pub fn browser_jobs(&self) -> Arc<dyn BrowserJobsApi> {
        self.0.browser_jobs()
    }
    pub fn git_kit(&self) -> Arc<dyn GitKit> {
        self.0.git_kit()
    }
    pub fn clis(&self) -> Arc<dyn CliApi> {
        self.0.clis()
    }
    pub fn storeapi(&self) -> Arc<dyn StoreFacets> {
        self.0.storeapi()
    }
    pub fn tasks_facet(&self) -> Arc<dyn TasksFacet> {
        self.0.tasks_facet()
    }
    pub fn runs(&self) -> Arc<dyn RunApi> {
        self.0.runs()
    }
    pub fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        self.0.kb_source()
    }
    pub fn quick_upstream(&self) -> Arc<dyn iyakki_proxy::Upstream> {
        self.0.quick_upstream()
    }
    pub fn agents_cfg(&self) -> AgentsCfg {
        self.0.agents_cfg()
    }
    pub fn dev_deploy(&self) -> Arc<dyn DevDeployFacet> {
        self.0.dev_deploy()
    }
    pub fn router_plan_rows(&self) -> Vec<PlanRow> {
        self.0.router_plan_rows(&self.0.session.user)
    }
    pub fn git_keys(&self, session: Arc<Session>) -> GitKeys {
        self.0.git_keys_for(&self.0.session.user, self.audit_sink(), session)
    }
    pub fn platform_services(&self) -> Arc<dyn PlatformApi> {
        self.0.platform_for(&self.0.session.user, self.audit_sink())
    }
    pub fn fleet_attach(&self, mgr: Arc<dyn TaskMgr>, root: &Path, test: &str) {
        self.0.fleet_attach(self.audit_sink(), mgr, root, test)
    }
    pub fn fleet_members_src(&self) -> FleetMembers {
        self.0.fleet_members_src()
    }
    pub fn fleet_conflicts_src(&self) -> FleetConflicts {
        self.0.fleet_conflicts_src()
    }
    pub fn fleet_settle_src(&self) -> FleetSettle {
        self.0.fleet_settle_src()
    }
    pub fn chat_backend(&self) -> Arc<dyn ChatBackend> {
        self.0.chat_backend()
    }
    pub fn task_tools(&self) -> TaskTools {
        self.0.task_tools_maker()
    }
    pub fn inbox(&self) -> Arc<dyn InboxApi> {
        self.0.inbox()
    }
    pub fn wiz_env(&self, keys: Arc<GitKeys>, http: Option<Arc<dyn GitHttp>>) -> WizEnv {
        WizEnv::real(self.0, keys, http)
    }
    pub fn quick_install_gitea(&self) -> Result<String, String> {
        super::git_wizard::start_quick_install_gitea(self.0)
    }
    pub fn gitkeys_valid_host_key(&self, host: &str) -> bool {
        self.0.agent.gitkeys_valid_host_key(host)
    }
    pub fn idebrowser_normalize(&self, user: &str, ws: &str, raw: &str) -> Result<String, String> {
        self.0.agent.idebrowser_normalize(user, ws, raw)
    }
    pub fn idebrowser_set_trusted(&self, user: &str, ws: &str, hosts: Vec<String>) {
        self.0.agent.idebrowser_set_trusted(user, ws, hosts)
    }
    pub fn idebrowser_take_requests(&self, user: &str, ws: &str) -> Vec<OpenRequest> {
        self.0.agent.b0().idebrowser().take_requests(user, ws)
    }
}

impl IdePort for CxIde<'_> {
    fn user(&self) -> &str {
        CxIde::user(self)
    }
    fn policy(&self) -> &Policy {
        CxIde::policy(self)
    }
    fn role(&self) -> Role {
        CxIde::role(self)
    }
    fn data_dir(&self) -> &Path {
        CxIde::data_dir(self)
    }
    fn audit(&self, action: &str, subject: &str) {
        CxIde::audit(self, action, subject)
    }
    fn audit_sink(&self) -> AuditSink {
        CxIde::audit_sink(self)
    }
    fn audit_recent(&self, n: usize) -> Vec<String> {
        CxIde::audit_recent(self, n)
    }
    fn core(&self) -> Arc<dyn Core> {
        CxIde::core(self)
    }
    fn settings(&self) -> SettingsRef {
        CxIde::settings(self)
    }
    fn now_secs(&self) -> u64 {
        CxIde::now_secs(self)
    }
    fn browser(&self) -> Arc<dyn BrowserStateApi> {
        CxIde::browser(self)
    }
    fn browser_jobs(&self) -> Arc<dyn BrowserJobsApi> {
        CxIde::browser_jobs(self)
    }
    fn git_kit(&self) -> Arc<dyn GitKit> {
        CxIde::git_kit(self)
    }
    fn clis(&self) -> Arc<dyn CliApi> {
        CxIde::clis(self)
    }
    fn storeapi(&self) -> Arc<dyn StoreFacets> {
        CxIde::storeapi(self)
    }
    fn tasks_facet(&self) -> Arc<dyn TasksFacet> {
        CxIde::tasks_facet(self)
    }
    fn runs(&self) -> Arc<dyn RunApi> {
        CxIde::runs(self)
    }
    fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        CxIde::kb_source(self)
    }
    fn quick_upstream(&self) -> Arc<dyn iyakki_proxy::Upstream> {
        CxIde::quick_upstream(self)
    }
    fn agents_cfg(&self) -> AgentsCfg {
        CxIde::agents_cfg(self)
    }
    fn dev_deploy(&self) -> Arc<dyn DevDeployFacet> {
        CxIde::dev_deploy(self)
    }
    fn router_plan_rows(&self) -> Vec<PlanRow> {
        CxIde::router_plan_rows(self)
    }
    fn git_keys(&self, session: Arc<Session>) -> GitKeys {
        CxIde::git_keys(self, session)
    }
    fn platform_services(&self) -> Arc<dyn PlatformApi> {
        CxIde::platform_services(self)
    }
    fn fleet_attach(&self, mgr: Arc<dyn TaskMgr>, root: &Path, test: &str) {
        CxIde::fleet_attach(self, mgr, root, test)
    }
    fn fleet_members_src(&self) -> FleetMembers {
        CxIde::fleet_members_src(self)
    }
    fn fleet_conflicts_src(&self) -> FleetConflicts {
        CxIde::fleet_conflicts_src(self)
    }
    fn fleet_settle_src(&self) -> FleetSettle {
        CxIde::fleet_settle_src(self)
    }
    fn chat_backend(&self) -> Arc<dyn ChatBackend> {
        CxIde::chat_backend(self)
    }
    fn task_tools(&self) -> TaskTools {
        CxIde::task_tools(self)
    }
    fn inbox(&self) -> Arc<dyn InboxApi> {
        CxIde::inbox(self)
    }
    fn wiz_env(&self, keys: Arc<GitKeys>, http: Option<Arc<dyn GitHttp>>) -> WizEnv {
        CxIde::wiz_env(self, keys, http)
    }
    fn quick_install_gitea(&self) -> Result<String, String> {
        CxIde::quick_install_gitea(self)
    }
    fn gitkeys_valid_host_key(&self, host: &str) -> bool {
        CxIde::gitkeys_valid_host_key(self, host)
    }
    fn idebrowser_normalize(&self, user: &str, ws: &str, raw: &str) -> Result<String, String> {
        CxIde::idebrowser_normalize(self, user, ws, raw)
    }
    fn idebrowser_set_trusted(&self, user: &str, ws: &str, hosts: Vec<String>) {
        CxIde::idebrowser_set_trusted(self, user, ws, hosts)
    }
    fn idebrowser_take_requests(&self, user: &str, ws: &str) -> Vec<OpenRequest> {
        CxIde::idebrowser_take_requests(self, user, ws)
    }
}

/// A port in memory for tests: fixed person, policy and role, an audit list, a manual clock, the core and settings it is given. The facets are given
/// with the `with_` builders; asking for one that was not given stops the test with a sentence saying which (a fake never falls back to the real thing).
#[cfg(test)]
pub struct FakeIdePort {
    pub user: String,
    pub policy: Policy,
    pub role: Role,
    pub dir: PathBuf,
    pub core: Arc<dyn Core>,
    pub settings: SettingsRef,
    browser: Option<Arc<dyn BrowserStateApi>>,
    jobs: Option<Arc<dyn BrowserJobsApi>>,
    git: Option<Arc<dyn GitKit>>,
    clis: Option<Arc<dyn CliApi>>,
    store: Option<Arc<dyn StoreFacets>>,
    tasks: Option<Arc<dyn TasksFacet>>,
    runs: Option<Arc<dyn RunApi>>,
    kb: Option<Arc<dyn iyakki_memx::kb::KbSource>>,
    upstream: Option<Arc<dyn iyakki_proxy::Upstream>>,
    pub agents: AgentsCfg,
    dev: Option<Arc<dyn DevDeployFacet>>,
    platform: Option<Arc<dyn PlatformApi>>,
    pub plan: Vec<PlanRow>,
    /// The fleet members the fake shows, and the conflicting copies it reports.
    backend: Option<Arc<dyn ChatBackend>>,
    inbox: Option<Arc<dyn InboxApi>>,
    /// What the fake's tool maker hands out, and the calls it saw: `(policy, request, folder)`.
    pub tools: Option<Arc<dyn Tools>>,
    tool_calls: Arc<Mutex<Vec<(Policy, Option<String>, Option<PathBuf>)>>>,
    pub fleet_members: Vec<(String, bool)>,
    pub fleet_conflicts: Vec<String>,
    attached: Mutex<Vec<(PathBuf, String)>>,
    settled: Arc<Mutex<Vec<(String, String)>>>,
    audit: Arc<Mutex<Vec<(String, String, String)>>>,
    clock: AtomicU64,
    http: Option<Arc<dyn GitHttp>>,
    /// The addresses the assistant asked the Browser tab to show (taken once).
    pub open_requests: Mutex<Vec<OpenRequest>>,
    trusted: Mutex<Vec<(String, String, Vec<String>)>>,
    quick_installs: Mutex<u32>,
}

#[cfg(test)]
impl FakeIdePort {
    pub fn new(user: &str, role: Role, dir: &Path, core: Arc<dyn Core>, settings: SettingsRef) -> FakeIdePort {
        FakeIdePort { user: user.into(), policy: role.template(), role, dir: dir.into(), core, settings, browser: None, jobs: None, git: None, clis: None, store: None, tasks: None, runs: None, kb: None, upstream: None, agents: AgentsCfg::default(), dev: None, platform: None, plan: Vec::new(), backend: None, inbox: None, tools: None, tool_calls: Arc::new(Mutex::new(Vec::new())), fleet_members: Vec::new(), fleet_conflicts: Vec::new(), attached: Mutex::new(Vec::new()), settled: Arc::new(Mutex::new(Vec::new())), audit: Arc::new(Mutex::new(Vec::new())), clock: AtomicU64::new(1_700_000_000), http: None, open_requests: Mutex::new(Vec::new()), trusted: Mutex::new(Vec::new()), quick_installs: Mutex::new(0) }
    }
    pub fn with_browser(mut self, b: Arc<dyn BrowserStateApi>) -> FakeIdePort {
        self.browser = Some(b);
        self
    }
    pub fn with_browser_jobs(mut self, b: Arc<dyn BrowserJobsApi>) -> FakeIdePort {
        self.jobs = Some(b);
        self
    }
    pub fn with_git_kit(mut self, g: Arc<dyn GitKit>) -> FakeIdePort {
        self.git = Some(g);
        self
    }
    pub fn with_clis(mut self, c: Arc<dyn CliApi>) -> FakeIdePort {
        self.clis = Some(c);
        self
    }
    pub fn with_storeapi(mut self, s: Arc<dyn StoreFacets>) -> FakeIdePort {
        self.store = Some(s);
        self
    }
    pub fn with_tasks_facet(mut self, t: Arc<dyn TasksFacet>) -> FakeIdePort {
        self.tasks = Some(t);
        self
    }
    pub fn with_runs(mut self, r: Arc<dyn RunApi>) -> FakeIdePort {
        self.runs = Some(r);
        self
    }
    pub fn with_kb_source(mut self, k: Arc<dyn iyakki_memx::kb::KbSource>) -> FakeIdePort {
        self.kb = Some(k);
        self
    }
    pub fn with_quick_upstream(mut self, u: Arc<dyn iyakki_proxy::Upstream>) -> FakeIdePort {
        self.upstream = Some(u);
        self
    }
    pub fn with_dev_deploy(mut self, d: Arc<dyn DevDeployFacet>) -> FakeIdePort {
        self.dev = Some(d);
        self
    }
    pub fn with_platform(mut self, p: Arc<dyn PlatformApi>) -> FakeIdePort {
        self.platform = Some(p);
        self
    }
    pub fn with_chat_backend(mut self, b: Arc<dyn ChatBackend>) -> FakeIdePort {
        self.backend = Some(b);
        self
    }
    pub fn with_git_http(mut self, h: Arc<dyn GitHttp>) -> FakeIdePort {
        self.http = Some(h);
        self
    }
    /// The trusted hosts told through the port, as `(person, workspace, hosts)`.
    pub fn trusted_told(&self) -> Vec<(String, String, Vec<String>)> {
        self.trusted.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// How many times the Quick install for Gitea was started through the port.
    pub fn quick_install_starts(&self) -> u32 {
        *self.quick_installs.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn with_inbox(mut self, i: Arc<dyn InboxApi>) -> FakeIdePort {
        self.inbox = Some(i);
        self
    }
    /// The tool requests seen, as `(policy, request, folder)`.
    pub fn tool_calls(&self) -> Vec<(Policy, Option<String>, Option<PathBuf>)> {
        self.tool_calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// The workspaces attached to the fleet, as `(root, test command)`.
    pub fn fleet_attached(&self) -> Vec<(PathBuf, String)> {
        self.attached.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// The conflicts settled through the port, as `(copy id, side kept)`.
    pub fn fleet_settled(&self) -> Vec<(String, String)> {
        self.settled.lock().unwrap_or_else(|e| e.into_inner()).clone()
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

#[cfg(test)]
impl IdePort for FakeIdePort {
    fn user(&self) -> &str {
        &self.user
    }
    fn policy(&self) -> &Policy {
        &self.policy
    }
    fn role(&self) -> Role {
        self.role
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
    fn browser(&self) -> Arc<dyn BrowserStateApi> {
        self.browser.clone().expect("FakeIdePort: give it a browser state with with_browser")
    }
    fn browser_jobs(&self) -> Arc<dyn BrowserJobsApi> {
        self.jobs.clone().expect("FakeIdePort: give it browser jobs with with_browser_jobs")
    }
    fn git_kit(&self) -> Arc<dyn GitKit> {
        self.git.clone().expect("FakeIdePort: give it a Git kit with with_git_kit")
    }
    fn clis(&self) -> Arc<dyn CliApi> {
        self.clis.clone().expect("FakeIdePort: give it CLI tools with with_clis")
    }
    fn storeapi(&self) -> Arc<dyn StoreFacets> {
        self.store.clone().expect("FakeIdePort: give it store facets with with_storeapi")
    }
    fn tasks_facet(&self) -> Arc<dyn TasksFacet> {
        self.tasks.clone().expect("FakeIdePort: give it a task manager with with_tasks_facet")
    }
    fn runs(&self) -> Arc<dyn RunApi> {
        self.runs.clone().expect("FakeIdePort: give it run logs with with_runs")
    }
    fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        self.kb.clone().expect("FakeIdePort: give it a knowledge base with with_kb_source")
    }
    fn quick_upstream(&self) -> Arc<dyn iyakki_proxy::Upstream> {
        self.upstream.clone().expect("FakeIdePort: give it an upstream with with_quick_upstream")
    }
    fn agents_cfg(&self) -> AgentsCfg {
        self.agents.clone()
    }
    fn dev_deploy(&self) -> Arc<dyn DevDeployFacet> {
        self.dev.clone().unwrap_or_else(|| Arc::new(iyakki_agent_api::NoDev))
    }
    fn router_plan_rows(&self) -> Vec<PlanRow> {
        self.plan.clone()
    }
    fn git_keys(&self, session: Arc<Session>) -> GitKeys {
        GitKeys::new(&self.dir.join("ssh").join(&self.user), Arc::new(iyakki_shared::gitkeys::MemStore::default()), self.audit_sink(), session)
    }
    fn platform_services(&self) -> Arc<dyn PlatformApi> {
        self.platform.clone().expect("FakeIdePort: give it platform services with with_platform")
    }
    fn fleet_attach(&self, _mgr: Arc<dyn TaskMgr>, root: &Path, test: &str) {
        self.attached.lock().unwrap_or_else(|e| e.into_inner()).push((root.into(), test.into()));
    }
    fn fleet_members_src(&self) -> FleetMembers {
        let m = self.fleet_members.clone();
        Arc::new(move || m.clone())
    }
    fn fleet_conflicts_src(&self) -> FleetConflicts {
        let c = self.fleet_conflicts.clone();
        Arc::new(move || c.clone())
    }
    fn chat_backend(&self) -> Arc<dyn ChatBackend> {
        self.backend.clone().expect("FakeIdePort: give it a chat backend with with_chat_backend")
    }
    fn task_tools(&self) -> TaskTools {
        let (log, tools) = (self.tool_calls.clone(), self.tools.clone().expect("FakeIdePort: give it tools with the `tools` field"));
        Arc::new(move |p, r, c| {
            log.lock().unwrap_or_else(|e| e.into_inner()).push((p, r, c));
            tools.clone()
        })
    }
    fn inbox(&self) -> Arc<dyn InboxApi> {
        self.inbox.clone().expect("FakeIdePort: give it an inbox with with_inbox")
    }
    fn wiz_env(&self, keys: Arc<GitKeys>, http: Option<Arc<dyn GitHttp>>) -> WizEnv {
        let policy = self.policy.clone();
        WizEnv {
            keys,
            http: http.or_else(|| self.http.clone()).expect("FakeIdePort: give it a Git network with with_git_http (or pass one)"),
            dir: self.dir.clone(),
            user: self.user.clone(),
            egress: Arc::new(move |h| if policy.allows_host(h) { Ok(()) } else { Err(format!("Your account may not reach {h} (the network policy of this account).")) }),
            kube: Arc::new(|_| iyakki_shared::pvcguard::KOut::default()),
        }
    }
    fn quick_install_gitea(&self) -> Result<String, String> {
        if !self.policy.manage_settings {
            return Err(format!("Only an administrator can install software for the whole machine (your role is {}).", self.role.name()));
        }
        *self.quick_installs.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.audit("quickinstall.start", "gitea (from the Git wizard)");
        Ok("Started the Quick install for Gitea.".into())
    }
    fn gitkeys_valid_host_key(&self, host: &str) -> bool {
        !host.is_empty() && !host.contains(char::is_whitespace) && !host.contains('/')
    }
    fn idebrowser_normalize(&self, _user: &str, _ws: &str, raw: &str) -> Result<String, String> {
        let t = raw.trim();
        if t.is_empty() {
            return Err("Type an address.".into());
        }
        Ok(if t.contains("://") { t.to_string() } else { format!("http://{t}") })
    }
    fn idebrowser_set_trusted(&self, user: &str, ws: &str, hosts: Vec<String>) {
        self.trusted.lock().unwrap_or_else(|e| e.into_inner()).push((user.into(), ws.into(), hosts));
    }
    fn idebrowser_take_requests(&self, _user: &str, _ws: &str) -> Vec<OpenRequest> {
        std::mem::take(&mut *self.open_requests.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn fleet_settle_src(&self) -> FleetSettle {
        let log = self.settled.clone();
        Arc::new(move |id, keep| {
            log.lock().unwrap_or_else(|e| e.into_inner()).push((id.into(), keep.into()));
            Ok(format!("kept {keep}"))
        })
    }
}

#[cfg(test)]
#[path = "ide_port_tests.rs"]
mod tests;
