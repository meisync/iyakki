//! What the IDE files ask of the shell beyond [`IdePort`]: a supertrait in its own file ([`IdePortMore`], alpha.11 IDE split, docs/development/IDE-PORT-PLAN.md).
//!
//! Two kinds of method. Facets the IDE reads (the agent's function facade, the deploy facet, the external-agent task executor) come back as trait objects or
//! closures, as in [`IdePort`]. Forwarders carry out one call into an embedded view that still takes the shell context in its own signature (the chat pane, the
//! docked preview, the tile opener): the real port makes the call with its context, so an IDE function that needs only the port never names the context.
//! The editor needs no forwarder: [`IdePortMore::edit_port`] hands out its own [`EditPort`], and the editor's `*_with` functions take that.
//!
//! The real answers are the shell's ([`CxIde`] implements the trait); the fake ([`FakeIdeMore`], tests only) keeps what it is given in memory and records what
//! the forwarders were asked, and a facet it was not given stops the test with a sentence saying which.

use std::path::PathBuf;
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;

use iyakki_agent_api::{AgentApi, ServicesFacetB5, StoreApi};
use iyakki_shared::agent::Tools;
use iyakki_shared::autopilot::Executor;
use iyakki_shared::store_tilehub::TileEntry;

use super::browser::BrowserApp;
use super::chat::ChatApp;
use super::platform_services::PlatformPanel;
use iyakki_tile_git::GitPort;
use iyakki_tile_k8s::cluster_host::ClusterHost;
use super::edit_port::{CxPort, EditPort};
use super::embed::{Embedded, Out};
use super::ide_port::{CxIde, IdePort};
use super::{App, AppCx, Flow};
use iyakki_agent_api::{BrowserJobsApi, BrowserStateApi, CliApi, DevDeployFacet, GitKit, InboxApi, PlatformApi, RunApi, SettingsRef, StoreFacets, TaskMgr, TasksFacet};
use iyakki_core_api::Core;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::chat::ChatBackend;
use iyakki_shared::extagentcfg::AgentsCfg;
use iyakki_shared::gitkeys::{GitKeys, Session};
use iyakki_shared::gitconn::GitHttp;
use iyakki_shared::idebrowser::OpenRequest;
use super::git_wizard::WizEnv;
use super::ide_port::{AuditSink, FleetConflicts, FleetMembers, FleetSettle, PlanRow, TaskTools};
use std::path::Path;
use crate::gfx::Gfx;
use crate::ui::{Event, R};

/// Makes the executor of one task step carried out by an external agent: `(agent id, the task's tools, the task's tree, the agent session, the model)`.
pub type ExternalExecutor = Arc<dyn Fn(&str, Arc<dyn Tools>, PathBuf, String, String) -> Executor + Send + Sync>;

pub trait IdePortMore: IdePort {
    // ---- the Features tab (F-IDE-90) ----
    /// Does this port offer the Features tab (the person's ledger and the workspace's Hands-off written on the UI SDK)? The default is no: a port that
    /// does not say so draws the tab strip as before.
    fn features_tab(&self) -> bool {
        false
    }
    /// The Features app for the workspace folder `workspace`, or `None`.
    fn features_tile(&self, _workspace: &std::path::Path) -> Option<Box<dyn App>> {
        None
    }
    // ---- facets ----
    /// The agent's functions the IDE calls (locks, coverage plans, the context intent, the target of a workspace).
    fn agent(&self) -> Arc<dyn AgentApi>;
    /// The facet that builds the deploy tools of a workspace's cluster.
    fn b5(&self) -> Arc<dyn ServicesFacetB5>;
    /// The BOARD app written on the UI SDK when the person chose it for the IDE's Board tab (`board_host::CHOICE_KEY`), else `None` (the usual Board tab).
    fn board_sdk_tile(&self, _workspace: &std::path::Path) -> Option<Box<dyn App>> {
        None
    }
    /// The core's work ledger for the signed-in person, read only here: the Board tab lists the runs of the person's other workspaces (F-IDE-108).
    /// `None`: this port has no ledger (the tab shows nothing extra).
    fn work_port(&self) -> Option<Box<dyn iyakki_ui_sdk::work::WorkPort>> {
        None
    }
    /// The port of the embedded editor (the editor's `with_port`, `handle_with`, `render_with`, `open_path_with` take it).
    fn edit_port(&self) -> Box<dyn EditPort + '_>;
    /// The app store of this install (the publish and keys flows).
    fn store_handle(&self) -> Arc<dyn StoreApi>;
    /// Makes the executors for tasks carried out by an external agent (the maker may be used on another thread).
    fn external_executor(&self) -> ExternalExecutor;
    // ---- forwarders into embedded views ----
    /// The app of a tile entry (the Run button's preview).
    fn open_tile_entry(&self, entry: TileEntry) -> Box<dyn App>;
    /// A chat pane that goes on with the saved chat of its project.
    fn chat_resumed(&self, chat: ChatApp) -> ChatApp;
    /// The chat pane asks the assistant `text`.
    fn chat_ask(&self, chat: &mut ChatApp, text: &str);
    /// The chat pane shows an exchange that was answered locally.
    fn chat_local_exchange(&self, chat: &mut ChatApp, shown: &str, reply: &str);
    /// The chat pane's link menu took the choice (true when it was one of its ids).
    fn chat_link_menu_pick(&self, chat: &mut ChatApp, id: &str) -> bool;
    /// Draws the chat pane.
    fn chat_render(&self, chat: &mut ChatApp, g: &mut Gfx, area: R, scale: f32, tick: u64);
    /// Draws the docked preview.
    fn preview_render(&self, p: &mut Embedded, g: &mut Gfx, area: R, s: f32, tick: u64);
    /// Gives an event to the docked preview.
    fn preview_handle(&self, p: &mut Embedded, ev: &Event) -> Option<Out>;
    /// Hands the embedded app a message of the host's own (not one of its hit regions): the Hands-off entry of the workspace menu asks the Features
    /// app to show its Hands-off pane (F-IDE-96). A port that has no embedded apps does nothing.
    fn preview_send(&self, _p: &mut Embedded, _ev: &Event) -> Option<Out> {
        None
    }
    /// The platform panel (Gitea, the private store) over a runner and a cluster environment, with the services it needs.
    fn platform_panel(&self, run: Arc<dyn iyakki_shared::wsexec::Runner>, env: iyakki_shared::devcluster::Env) -> PlatformPanel;
    /// The cluster switcher of this person on this screen (`base`: its event codes; `workspace`: the IDE workspace).
    fn cluster_host(&self, base: usize, workspace: &str) -> ClusterHost;
    /// The port of the Git pane (the Git tab view takes it).
    fn git_port(&self) -> &dyn GitPort;
    /// Gives an event to the chat pane.
    fn chat_handle(&self, chat: &mut ChatApp, ev: &Event) -> Flow;
    /// A reader (the Browser app's embedded page view) for the IDE's Browser tab.
    fn reader_new(&self) -> BrowserApp;
    /// The reader opens `url`.
    fn reader_open_url(&self, r: &mut BrowserApp, url: &str);
    /// The reader loads its page again.
    fn reader_reload(&self, r: &mut BrowserApp);
    /// Gives an event to the reader.
    fn reader_handle(&self, r: &mut BrowserApp, ev: &Event) -> Flow;
    /// One tick of the reader.
    fn reader_tick(&self, r: &mut BrowserApp);
}

impl IdePortMore for CxIde<'_> {
    /// The real port offers the tab to every signed-in person, except in the apps' own test builds: the older frames and tab-count checks of the IDE were made
    /// with seven tabs. A test that wants the real strip takes [`RealStrip::on`] (`ide_strip_tests.rs` does, with a golden of the eight-tab strip).
    fn features_tab(&self) -> bool {
        !strip_hidden_by_testing() && !self.0.session.user.is_empty()
    }
    fn features_tile(&self, workspace: &std::path::Path) -> Option<Box<dyn App>> {
        (!strip_hidden_by_testing() && !self.0.session.user.is_empty()).then(|| Box::new(super::sdk_apps::IdeFeaturesTile::for_workspace(&workspace.to_string_lossy())) as Box<dyn App>)
    }
    fn board_sdk_tile(&self, workspace: &std::path::Path) -> Option<Box<dyn App>> {
        super::board_host::chosen(&*self.0.core, &self.0.session.user).then(|| Box::new(super::sdk_apps::BoardSdkTile::for_workspace(workspace)) as Box<dyn App>)
    }
    fn work_port(&self) -> Option<Box<dyn iyakki_ui_sdk::work::WorkPort>> {
        (!self.0.session.user.is_empty()).then(|| Box::new(super::work_port::CoreWorkPort::new(self.0.agent.host_probe().work(self.0.data_dir()), &self.0.session.user)) as Box<dyn iyakki_ui_sdk::work::WorkPort>)
    }
    fn agent(&self) -> Arc<dyn AgentApi> {
        self.0.agent.clone()
    }
    fn b5(&self) -> Arc<dyn ServicesFacetB5> {
        self.0.b5()
    }
    fn store_handle(&self) -> Arc<dyn StoreApi> {
        super::store::store_of(self.0)
    }
    fn edit_port(&self) -> Box<dyn EditPort + '_> {
        Box::new(CxPort(self.0))
    }
    fn external_executor(&self) -> ExternalExecutor {
        let cx = self.0.clone();
        Arc::new(move |agent, tools, tree, sid, model| super::chat::ext::task_executor(&cx, agent, tools, tree, sid, model))
    }
    fn open_tile_entry(&self, entry: TileEntry) -> Box<dyn App> {
        super::tile::open_entry(entry, self.0)
    }
    fn chat_resumed(&self, chat: ChatApp) -> ChatApp {
        chat.resumed(self.0)
    }
    fn chat_ask(&self, chat: &mut ChatApp, text: &str) {
        chat.ask(self.0, text)
    }
    fn chat_local_exchange(&self, chat: &mut ChatApp, shown: &str, reply: &str) {
        chat.local_exchange(self.0, shown, reply)
    }
    fn chat_link_menu_pick(&self, chat: &mut ChatApp, id: &str) -> bool {
        chat.link_menu_pick(id, self.0)
    }
    fn chat_render(&self, chat: &mut ChatApp, g: &mut Gfx, area: R, scale: f32, tick: u64) {
        App::render(chat, g, area, scale, self.0, tick)
    }
    fn preview_render(&self, p: &mut Embedded, g: &mut Gfx, area: R, s: f32, tick: u64) {
        p.render(g, area, s, self.0, tick)
    }
    fn preview_handle(&self, p: &mut Embedded, ev: &Event) -> Option<Out> {
        p.handle(ev, self.0)
    }
    fn preview_send(&self, p: &mut Embedded, ev: &Event) -> Option<Out> {
        Some(p.send(ev, self.0))
    }
    fn platform_panel(&self, run: Arc<dyn iyakki_shared::wsexec::Runner>, env: iyakki_shared::devcluster::Env) -> PlatformPanel {
        PlatformPanel::new(super::platform_services::platform_for(self.0, run, env)).with_services(self.0.platform_handles())
    }
    fn cluster_host(&self, base: usize, workspace: &str) -> ClusterHost {
        super::cluster_host::new(base, self.0, workspace)
    }
    fn git_port(&self) -> &dyn GitPort {
        self.0
    }
    fn chat_handle(&self, chat: &mut ChatApp, ev: &Event) -> Flow {
        App::handle(chat, ev, self.0)
    }
    fn reader_new(&self) -> BrowserApp {
        BrowserApp::new_embedded(self.0)
    }
    fn reader_open_url(&self, r: &mut BrowserApp, url: &str) {
        r.open_url(url, self.0)
    }
    fn reader_reload(&self, r: &mut BrowserApp) {
        r.embed_reload(self.0)
    }
    fn reader_handle(&self, r: &mut BrowserApp, ev: &Event) -> Flow {
        App::handle(r, ev, self.0)
    }
    fn reader_tick(&self, r: &mut BrowserApp) {
        r.tick_embedded(self.0)
    }
}


// The shell's context is itself a port: a function that takes `&dyn IdePortMore` is called with the context unchanged, so the entry points of the App trait
// need no wrapper and a caller outside the IDE (the voice session, a test) passes what it has.
impl IdePort for AppCx {
    fn user(&self) -> &str {
        CxIde(self).user()
    }
    fn policy(&self) -> &Policy {
        CxIde(self).policy()
    }
    fn role(&self) -> Role {
        CxIde(self).role()
    }
    fn data_dir(&self) -> &Path {
        CxIde(self).data_dir()
    }
    fn audit(&self, action: &str, subject: &str) {
        CxIde(self).audit(action, subject)
    }
    fn audit_sink(&self) -> AuditSink {
        CxIde(self).audit_sink()
    }
    fn audit_recent(&self, n: usize) -> Vec<String> {
        CxIde(self).audit_recent(n)
    }
    fn core(&self) -> Arc<dyn Core> {
        CxIde(self).core()
    }
    fn settings(&self) -> SettingsRef {
        CxIde(self).settings()
    }
    fn now_secs(&self) -> u64 {
        CxIde(self).now_secs()
    }
    fn browser(&self) -> Arc<dyn BrowserStateApi> {
        CxIde(self).browser()
    }
    fn browser_jobs(&self) -> Arc<dyn BrowserJobsApi> {
        CxIde(self).browser_jobs()
    }
    fn git_kit(&self) -> Arc<dyn GitKit> {
        CxIde(self).git_kit()
    }
    fn clis(&self) -> Arc<dyn CliApi> {
        CxIde(self).clis()
    }
    fn storeapi(&self) -> Arc<dyn StoreFacets> {
        CxIde(self).storeapi()
    }
    fn tasks_facet(&self) -> Arc<dyn TasksFacet> {
        CxIde(self).tasks_facet()
    }
    fn runs(&self) -> Arc<dyn RunApi> {
        CxIde(self).runs()
    }
    fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        CxIde(self).kb_source()
    }
    fn quick_upstream(&self) -> Arc<dyn iyakki_proxy::Upstream> {
        CxIde(self).quick_upstream()
    }
    fn agents_cfg(&self) -> AgentsCfg {
        CxIde(self).agents_cfg()
    }
    fn dev_deploy(&self) -> Arc<dyn DevDeployFacet> {
        CxIde(self).dev_deploy()
    }
    fn router_plan_rows(&self) -> Vec<PlanRow> {
        CxIde(self).router_plan_rows()
    }
    fn git_keys(&self, session: Arc<Session>) -> GitKeys {
        CxIde(self).git_keys(session)
    }
    fn platform_services(&self) -> Arc<dyn PlatformApi> {
        CxIde(self).platform_services()
    }
    fn fleet_attach(&self, mgr: Arc<dyn TaskMgr>, root: &Path, test: &str) {
        CxIde(self).fleet_attach(mgr, root, test)
    }
    fn fleet_members_src(&self) -> FleetMembers {
        CxIde(self).fleet_members_src()
    }
    fn fleet_conflicts_src(&self) -> FleetConflicts {
        CxIde(self).fleet_conflicts_src()
    }
    fn fleet_settle_src(&self) -> FleetSettle {
        CxIde(self).fleet_settle_src()
    }
    fn chat_backend(&self) -> Arc<dyn ChatBackend> {
        CxIde(self).chat_backend()
    }
    fn task_tools(&self) -> TaskTools {
        CxIde(self).task_tools()
    }
    fn inbox(&self) -> Arc<dyn InboxApi> {
        CxIde(self).inbox()
    }
    fn wiz_env(&self, keys: Arc<GitKeys>, http: Option<Arc<dyn GitHttp>>) -> WizEnv {
        CxIde(self).wiz_env(keys, http)
    }
    fn quick_install_gitea(&self) -> Result<String, String> {
        CxIde(self).quick_install_gitea()
    }
    fn gitkeys_valid_host_key(&self, host: &str) -> bool {
        CxIde(self).gitkeys_valid_host_key(host)
    }
    fn idebrowser_normalize(&self, user: &str, ws: &str, raw: &str) -> Result<String, String> {
        CxIde(self).idebrowser_normalize(user, ws, raw)
    }
    fn idebrowser_set_trusted(&self, user: &str, ws: &str, hosts: Vec<String>) {
        CxIde(self).idebrowser_set_trusted(user, ws, hosts)
    }
    fn idebrowser_take_requests(&self, user: &str, ws: &str) -> Vec<OpenRequest> {
        CxIde(self).idebrowser_take_requests(user, ws)
    }
}

impl IdePortMore for AppCx {
    fn features_tab(&self) -> bool {
        CxIde(self).features_tab()
    }
    fn features_tile(&self, workspace: &std::path::Path) -> Option<Box<dyn App>> {
        CxIde(self).features_tile(workspace)
    }
    fn board_sdk_tile(&self, workspace: &std::path::Path) -> Option<Box<dyn App>> {
        CxIde(self).board_sdk_tile(workspace)
    }
    fn work_port(&self) -> Option<Box<dyn iyakki_ui_sdk::work::WorkPort>> {
        CxIde(self).work_port()
    }
    fn agent(&self) -> Arc<dyn AgentApi> {
        CxIde(self).agent()
    }
    fn b5(&self) -> Arc<dyn ServicesFacetB5> {
        CxIde(self).b5()
    }
    fn store_handle(&self) -> Arc<dyn StoreApi> {
        CxIde(self).store_handle()
    }
    fn edit_port(&self) -> Box<dyn EditPort + '_> {
        Box::new(CxPort(self))
    }
    fn external_executor(&self) -> ExternalExecutor {
        CxIde(self).external_executor()
    }
    fn open_tile_entry(&self, entry: TileEntry) -> Box<dyn App> {
        CxIde(self).open_tile_entry(entry)
    }
    fn chat_resumed(&self, chat: ChatApp) -> ChatApp {
        CxIde(self).chat_resumed(chat)
    }
    fn chat_ask(&self, chat: &mut ChatApp, text: &str) {
        CxIde(self).chat_ask(chat, text)
    }
    fn chat_local_exchange(&self, chat: &mut ChatApp, shown: &str, reply: &str) {
        CxIde(self).chat_local_exchange(chat, shown, reply)
    }
    fn chat_link_menu_pick(&self, chat: &mut ChatApp, id: &str) -> bool {
        CxIde(self).chat_link_menu_pick(chat, id)
    }
    fn chat_render(&self, chat: &mut ChatApp, g: &mut Gfx, area: R, scale: f32, tick: u64) {
        CxIde(self).chat_render(chat, g, area, scale, tick)
    }
    fn preview_render(&self, p: &mut Embedded, g: &mut Gfx, area: R, s: f32, tick: u64) {
        CxIde(self).preview_render(p, g, area, s, tick)
    }
    fn preview_handle(&self, p: &mut Embedded, ev: &Event) -> Option<Out> {
        CxIde(self).preview_handle(p, ev)
    }
    fn preview_send(&self, p: &mut Embedded, ev: &Event) -> Option<Out> {
        CxIde(self).preview_send(p, ev)
    }
    fn platform_panel(&self, run: Arc<dyn iyakki_shared::wsexec::Runner>, env: iyakki_shared::devcluster::Env) -> PlatformPanel {
        CxIde(self).platform_panel(run, env)
    }
    fn cluster_host(&self, base: usize, workspace: &str) -> ClusterHost {
        CxIde(self).cluster_host(base, workspace)
    }
    fn git_port(&self) -> &dyn GitPort {
        self
    }
    fn chat_handle(&self, chat: &mut ChatApp, ev: &Event) -> Flow {
        CxIde(self).chat_handle(chat, ev)
    }
    fn reader_new(&self) -> BrowserApp {
        CxIde(self).reader_new()
    }
    fn reader_open_url(&self, r: &mut BrowserApp, url: &str) {
        CxIde(self).reader_open_url(r, url)
    }
    fn reader_reload(&self, r: &mut BrowserApp) {
        CxIde(self).reader_reload(r)
    }
    fn reader_handle(&self, r: &mut BrowserApp, ev: &Event) -> Flow {
        CxIde(self).reader_handle(r, ev)
    }
    fn reader_tick(&self, r: &mut BrowserApp) {
        CxIde(self).reader_tick(r)
    }
}

/// What the fake's forwarders were asked.
#[cfg(test)]
#[derive(Default)]
pub struct Forwarded {
    /// `chat_ask` texts.
    pub asked: Vec<String>,
    /// `chat_local_exchange`: (shown, reply).
    pub local: Vec<(String, String)>,
    /// `chat_link_menu_pick` ids.
    pub picked: Vec<String>,
    /// `preview_render` calls.
    pub preview_renders: usize,
    /// `preview_render` heights of the area given to the embedded app.
    pub preview_heights: Vec<f32>,
    /// `preview_handle` events (their debug text).
    pub preview_events: Vec<String>,
    /// `chat_handle` events (their debug text).
    pub chat_events: Vec<String>,
    /// `platform_panel` calls.
    pub platform_panels: usize,
    /// `cluster_host` calls: (base, workspace).
    pub cluster_hosts: Vec<(usize, String)>,
    /// `reader_open_url` addresses.
    pub reader_urls: Vec<String>,
    /// `reader_reload` calls.
    pub reader_reloads: usize,
    /// `reader_handle` events (their debug text).
    pub reader_events: Vec<String>,
    /// `reader_tick` calls.
    pub reader_ticks: usize,
}

/// The fake: a [`FakeIdePort`](super::ide_port::FakeIdePort) with the extra facets given by the `with_` builders and the forwarders recorded.
#[cfg(test)]
pub struct FakeIdeMore {
    pub base: super::ide_port::FakeIdePort,
    agent: Option<Arc<dyn AgentApi>>,
    b5: Option<Arc<dyn ServicesFacetB5>>,
    store: Option<Arc<dyn StoreApi>>,
    pub forwarded: Arc<Mutex<Forwarded>>,
    /// What `chat_link_menu_pick` answers.
    pub link_answer: bool,
    /// The person chose the SDK Board app for the Board tab: `board_sdk_tile` gives a tile (its events are recorded by `preview_handle`).
    pub board_sdk: bool,
    /// The port offers the Features tab (F-IDE-90): `features_tile` gives a tile (its events are recorded by `preview_handle`).
    pub features: bool,
    /// The runs the fake's work ledger lists (F-IDE-108): `work_port` gives an in-memory ledger with them.
    pub runs: Vec<iyakki_ui_sdk::work::WorkRun>,
}

#[cfg(test)]
impl FakeIdeMore {
    pub fn new(base: super::ide_port::FakeIdePort) -> FakeIdeMore {
        FakeIdeMore { base, agent: None, b5: None, store: None, forwarded: Arc::new(Mutex::new(Forwarded::default())), link_answer: false, board_sdk: false, features: false, runs: vec![] }
    }
    pub fn with_features_tab(mut self) -> FakeIdeMore {
        self.features = true;
        self
    }
    pub fn with_runs(mut self, r: Vec<iyakki_ui_sdk::work::WorkRun>) -> FakeIdeMore {
        self.runs = r;
        self
    }
    pub fn with_board_sdk(mut self) -> FakeIdeMore {
        self.board_sdk = true;
        self
    }
    pub fn with_agent(mut self, a: Arc<dyn AgentApi>) -> FakeIdeMore {
        self.agent = Some(a);
        self
    }
    pub fn with_b5(mut self, b: Arc<dyn ServicesFacetB5>) -> FakeIdeMore {
        self.b5 = Some(b);
        self
    }
    pub fn with_store(mut self, s: Arc<dyn StoreApi>) -> FakeIdeMore {
        self.store = Some(s);
        self
    }
    pub fn seen(&self) -> std::sync::MutexGuard<'_, Forwarded> {
        self.forwarded.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// The editor's port over the fake: the person's folder is the fake's data folder, the policy is the fake's.
#[cfg(test)]
struct FakeEditPort {
    user: String,
    policy: iyakki_sec::policy::Policy,
    dir: PathBuf,
}

#[cfg(test)]
impl EditPort for FakeEditPort {
    fn file_roots(&self) -> iyakki_filescope::FileRoots {
        iyakki_filescope::FileRoots { home: self.dir.clone(), roots: vec![self.dir.clone()], mounts: vec![] }
    }
    fn check_read(&self, real: &std::path::Path) -> Result<(), String> {
        if self.allows_read(&real.to_string_lossy()) { Ok(()) } else { Err("you may not read here".into()) }
    }
    fn check_write(&self, real: &std::path::Path) -> Result<(), String> {
        if self.allows_write(&real.to_string_lossy()) { Ok(()) } else { Err("you may not write here".into()) }
    }
    fn allows_read(&self, path: &str) -> bool {
        self.policy.allows_read(&self.user, path)
    }
    fn allows_write(&self, path: &str) -> bool {
        self.policy.allows_write(&self.user, path)
    }
    fn full_terminal(&self) -> bool {
        self.policy.cli == iyakki_sec::policy::CliLevel::Full
    }
    fn audit(&self, _action: &str, _subject: &str) {}
    fn cluster_running(&self) -> bool {
        false
    }
    fn spawn_run(&self, _job: super::edit_port::RunJob, _cancel: Arc<std::sync::atomic::AtomicBool>, tx: std::sync::mpsc::Sender<(bool, String)>) {
        let _ = tx.send((false, "the fake port runs nothing".into()));
    }
    fn take_run_stop(&self) -> bool {
        false
    }
    fn take_run_input(&self) -> Option<String> {
        None
    }
    fn assistant_destination(&self) -> Result<String, String> {
        Err("the fake port has no assistant".into())
    }
    fn start_completion(&self, _history: Vec<iyakki_shared::chat::Message>) -> std::sync::mpsc::Receiver<Result<String, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(Err("the fake port has no assistant".into()));
        rx
    }
    fn ask_share_folder(&self, _dir: &str) {}
}

#[cfg(test)]
mod fake_impls {
    use std::path::Path;
    use std::sync::Arc;

    use iyakki_agent_api::{BrowserJobsApi, BrowserStateApi, CliApi, DevDeployFacet, GitKit, InboxApi, PlatformApi, RunApi, SettingsRef, StoreFacets, TaskMgr, TasksFacet};
    use iyakki_core_api::Core;
    use iyakki_sec::policy::{Policy, Role};
    use iyakki_shared::chat::ChatBackend;
    use iyakki_shared::extagentcfg::AgentsCfg;
    use iyakki_shared::gitconn::GitHttp;
    use iyakki_shared::gitkeys::{GitKeys, Session};
    use iyakki_shared::idebrowser::OpenRequest;

    use super::super::git_wizard::WizEnv;
    use super::super::ide_port::{AuditSink, FleetConflicts, FleetMembers, FleetSettle, IdePort, PlanRow, TaskTools};
    use super::{AgentApi, ChatApp, Event, ExternalExecutor, FakeEditPort, FakeIdeMore, Gfx, IdePortMore, R, ServicesFacetB5, StoreApi, TileEntry};
    use super::{App, BrowserApp, ClusterHost, EditPort, Embedded, Flow, GitPort, Out, PlatformPanel};
    use iyakki_cluster_model::clusters::{ClusterEntry, Status};
    use iyakki_tile_k8s::cluster_host::ClusterHostPort;

    /// The switcher's port over the fake: nothing is running, no cluster can be switched to.
    struct FakeHostPort {
        user: String,
        role: Role,
        dir: std::path::PathBuf,
    }

    impl ClusterHostPort for FakeHostPort {
        fn data_dir(&self) -> std::path::PathBuf {
            self.dir.clone()
        }
        fn user(&self) -> String {
            self.user.clone()
        }
        fn role(&self) -> Role {
            self.role
        }
        fn local_status(&self, _e: &ClusterEntry) -> Status {
            Status::unknown()
        }
        fn remote_status(&self, _e: &ClusterEntry) -> Status {
            Status::unknown()
        }
        fn refresh_gpus(&self, _visible: &[ClusterEntry]) {}
        fn gpu_summary(&self, _id: &str) -> Option<String> {
            None
        }
        fn switch_account(&self, _id: &str) -> Result<ClusterEntry, String> {
            Err("the fake has no clusters to switch to".into())
        }
        fn audit(&self, _action: &str, _detail: &str) {}
    }

    impl IdePort for FakeIdeMore {
        fn user(&self) -> &str {
            self.base.user()
        }
        fn policy(&self) -> &Policy {
            self.base.policy()
        }
        fn role(&self) -> Role {
            self.base.role()
        }
        fn data_dir(&self) -> &Path {
            self.base.data_dir()
        }
        fn audit(&self, action: &str, subject: &str) {
            self.base.audit(action, subject)
        }
        fn audit_sink(&self) -> AuditSink {
            self.base.audit_sink()
        }
        fn audit_recent(&self, n: usize) -> Vec<String> {
            self.base.audit_recent(n)
        }
        fn core(&self) -> Arc<dyn Core> {
            self.base.core()
        }
        fn settings(&self) -> SettingsRef {
            self.base.settings()
        }
        fn now_secs(&self) -> u64 {
            self.base.now_secs()
        }
        fn browser(&self) -> Arc<dyn BrowserStateApi> {
            self.base.browser()
        }
        fn browser_jobs(&self) -> Arc<dyn BrowserJobsApi> {
            self.base.browser_jobs()
        }
        fn git_kit(&self) -> Arc<dyn GitKit> {
            self.base.git_kit()
        }
        fn clis(&self) -> Arc<dyn CliApi> {
            self.base.clis()
        }
        fn storeapi(&self) -> Arc<dyn StoreFacets> {
            self.base.storeapi()
        }
        fn tasks_facet(&self) -> Arc<dyn TasksFacet> {
            self.base.tasks_facet()
        }
        fn runs(&self) -> Arc<dyn RunApi> {
            self.base.runs()
        }
        fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
            self.base.kb_source()
        }
        fn quick_upstream(&self) -> Arc<dyn iyakki_proxy::Upstream> {
            self.base.quick_upstream()
        }
        fn agents_cfg(&self) -> AgentsCfg {
            self.base.agents_cfg()
        }
        fn dev_deploy(&self) -> Arc<dyn DevDeployFacet> {
            self.base.dev_deploy()
        }
        fn router_plan_rows(&self) -> Vec<PlanRow> {
            self.base.router_plan_rows()
        }
        fn git_keys(&self, session: Arc<Session>) -> GitKeys {
            self.base.git_keys(session)
        }
        fn platform_services(&self) -> Arc<dyn PlatformApi> {
            self.base.platform_services()
        }
        fn fleet_attach(&self, mgr: Arc<dyn TaskMgr>, root: &Path, test: &str) {
            self.base.fleet_attach(mgr, root, test)
        }
        fn fleet_members_src(&self) -> FleetMembers {
            self.base.fleet_members_src()
        }
        fn fleet_conflicts_src(&self) -> FleetConflicts {
            self.base.fleet_conflicts_src()
        }
        fn fleet_settle_src(&self) -> FleetSettle {
            self.base.fleet_settle_src()
        }
        fn chat_backend(&self) -> Arc<dyn ChatBackend> {
            self.base.chat_backend()
        }
        fn task_tools(&self) -> TaskTools {
            self.base.task_tools()
        }
        fn inbox(&self) -> Arc<dyn InboxApi> {
            self.base.inbox()
        }
        fn wiz_env(&self, keys: Arc<GitKeys>, http: Option<Arc<dyn GitHttp>>) -> WizEnv {
            self.base.wiz_env(keys, http)
        }
        fn quick_install_gitea(&self) -> Result<String, String> {
            self.base.quick_install_gitea()
        }
        fn gitkeys_valid_host_key(&self, host: &str) -> bool {
            self.base.gitkeys_valid_host_key(host)
        }
        fn idebrowser_normalize(&self, user: &str, ws: &str, raw: &str) -> Result<String, String> {
            self.base.idebrowser_normalize(user, ws, raw)
        }
        fn idebrowser_set_trusted(&self, user: &str, ws: &str, hosts: Vec<String>) {
            self.base.idebrowser_set_trusted(user, ws, hosts)
        }
        fn idebrowser_take_requests(&self, user: &str, ws: &str) -> Vec<OpenRequest> {
            self.base.idebrowser_take_requests(user, ws)
        }
    }

    impl IdePortMore for FakeIdeMore {
        fn features_tab(&self) -> bool {
            self.features
        }
        fn features_tile(&self, workspace: &std::path::Path) -> Option<Box<dyn crate::apps::App>> {
            self.features.then(|| Box::new(crate::apps::sdk_apps::IdeFeaturesTile::for_workspace(&workspace.to_string_lossy())) as Box<dyn crate::apps::App>)
        }
        fn work_port(&self) -> Option<Box<dyn iyakki_ui_sdk::work::WorkPort>> {
            (!self.runs.is_empty()).then(|| {
                let mut m = iyakki_ui_sdk::work::MemWork::new();
                m.set_runs(self.runs.clone());
                Box::new(m) as Box<dyn iyakki_ui_sdk::work::WorkPort>
            })
        }
        fn board_sdk_tile(&self, workspace: &std::path::Path) -> Option<Box<dyn crate::apps::App>> {
            self.board_sdk.then(|| Box::new(crate::apps::sdk_apps::BoardSdkTile::for_workspace(workspace)) as Box<dyn crate::apps::App>)
        }
        fn agent(&self) -> Arc<dyn AgentApi> {
            self.agent.clone().expect("this test did not give the fake an agent (FakeIdeMore::with_agent)")
        }
        fn b5(&self) -> Arc<dyn ServicesFacetB5> {
            self.b5.clone().expect("this test did not give the fake the deploy facet (FakeIdeMore::with_b5)")
        }
        fn store_handle(&self) -> Arc<dyn StoreApi> {
            self.store.clone().expect("this test did not give the fake the app store (FakeIdeMore::with_store)")
        }
        fn edit_port(&self) -> Box<dyn EditPort + '_> {
            Box::new(FakeEditPort { user: self.base.user.clone(), policy: self.base.policy.clone(), dir: self.base.dir.clone() })
        }
        fn external_executor(&self) -> ExternalExecutor {
            Arc::new(|agent, _tools, _tree, _sid, _model| panic!("the fake has no external agent ({agent})"))
        }
        fn open_tile_entry(&self, entry: TileEntry) -> Box<dyn App> {
            panic!("the fake does not open tiles ({})", entry.name)
        }
        fn chat_resumed(&self, chat: ChatApp) -> ChatApp {
            chat
        }
        fn chat_ask(&self, _chat: &mut ChatApp, text: &str) {
            self.seen().asked.push(text.to_string());
        }
        fn chat_local_exchange(&self, _chat: &mut ChatApp, shown: &str, reply: &str) {
            self.seen().local.push((shown.to_string(), reply.to_string()));
        }
        fn chat_link_menu_pick(&self, _chat: &mut ChatApp, id: &str) -> bool {
            self.seen().picked.push(id.to_string());
            self.link_answer
        }
        fn chat_render(&self, _chat: &mut ChatApp, _g: &mut Gfx, _area: R, _scale: f32, _tick: u64) {}
        fn preview_render(&self, _p: &mut Embedded, _g: &mut Gfx, area: R, _s: f32, _tick: u64) {
            self.seen().preview_renders += 1;
            self.seen().preview_heights.push(area.h);
        }
        fn preview_handle(&self, _p: &mut Embedded, ev: &Event) -> Option<Out> {
            self.seen().preview_events.push(format!("{ev:?}"));
            None
        }
        fn preview_send(&self, _p: &mut Embedded, ev: &Event) -> Option<Out> {
            self.seen().preview_events.push(format!("send {ev:?}"));
            None
        }
        fn platform_panel(&self, _run: Arc<dyn iyakki_shared::wsexec::Runner>, _env: iyakki_shared::devcluster::Env) -> PlatformPanel {
            self.seen().platform_panels += 1;
            PlatformPanel::new(self.base.platform_services())
        }
        fn cluster_host(&self, base: usize, workspace: &str) -> ClusterHost {
            self.seen().cluster_hosts.push((base, workspace.to_string()));
            ClusterHost::new(base, Arc::new(FakeHostPort { user: self.base.user().to_string(), role: self.base.role(), dir: self.base.data_dir().to_path_buf() }), workspace)
        }
        fn git_port(&self) -> &dyn GitPort {
            panic!("the fake has no Git port (the Git tile's own fake is private to its crate); a test of the Git tab uses the shell's context")
        }
        fn chat_handle(&self, _chat: &mut ChatApp, ev: &Event) -> Flow {
            self.seen().chat_events.push(format!("{ev:?}"));
            Flow::Stay
        }
        fn reader_new(&self) -> BrowserApp {
            panic!("the fake has no browser reader to build")
        }
        fn reader_open_url(&self, _r: &mut BrowserApp, url: &str) {
            self.seen().reader_urls.push(url.to_string());
        }
        fn reader_reload(&self, _r: &mut BrowserApp) {
            self.seen().reader_reloads += 1;
        }
        fn reader_handle(&self, _r: &mut BrowserApp, ev: &Event) -> Flow {
            self.seen().reader_events.push(format!("{ev:?}"));
            Flow::Stay
        }
        fn reader_tick(&self, _r: &mut BrowserApp) {
            self.seen().reader_ticks += 1;
        }
    }
}

/// True while the apps' own test builds hide the Features tab (the default there); `RealStrip::on()` lifts it for one test thread.
fn strip_hidden_by_testing() -> bool {
    #[cfg(test)]
    if REAL_STRIP.with(|c| c.get()) {
        return false;
    }
    crate::TESTING
}

#[cfg(test)]
thread_local! {
    static REAL_STRIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; // flaky-ok: thread-local, one value per test thread, never shared
}

/// Test-only: while this guard lives, the real port of this thread offers the Features tab (the strip of eight tabs a person sees).
#[cfg(test)]
pub(crate) struct RealStrip;

#[cfg(test)]
impl RealStrip {
    pub(crate) fn on() -> RealStrip {
        REAL_STRIP.with(|c| c.set(true));
        RealStrip
    }
}

#[cfg(test)]
impl Drop for RealStrip {
    fn drop(&mut self) {
        REAL_STRIP.with(|c| c.set(false));
    }
}
