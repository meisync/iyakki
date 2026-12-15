//! The real ports of the `cluster` Settings area (Dev cluster, Fleet): the area crate's traits over the dev-cluster supervisor and the cluster
//! profiles the old page reads (`env.cluster`, the old dev-cluster port: the supervisor, the vault, the audit sink), the workspace registry and the
//! person's own choice files, and over the fleet manager of the old network port (`env.net`). The panel writes the audit line of what the person did;
//! the adapter writes none of its own (the supervisor writes its own lines to the audit sink the old port hands it). A look at the clusters, a test of
//! a connection and a start, stop, restart, reset or uninstall each run on one [`Worker`](super::jobs::Worker) with one call and are read with the
//! polled call.
//!
//! The three plans that need the download engine and the registry planner (set up a local cluster, upgrade k3s, choose a registry) are found on the
//! one worker, shown as a [`Plan`] for approval, and the engine's own plan is kept until the person approves it (or asks again): nothing is
//! installed, replaced or applied before the approval, and a plan nobody asked for is refused. The old page's three audit lines for them
//! (`devcluster.setup.lookup`, `devcluster.registry.plan`, `devcluster.registry.apply`) are written here, as it wrote them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iyakki_app_settings_cluster::ports::{self as p, ClusterRow, Inbox, JobDone, JoinOffer, JoinRequest, Machine, Member, Outbox, Pending, Plan, PlanKind, RegistryChoice, RowKind, Situation};
use iyakki_shared::devcluster::{self, Choice, ClusterProfile, Env as ClusterEnv, Resolution, Source};
use iyakki_shared::k3sdev::{self, Situation as KSituation, Svc};
use iyakki_shared::kubeprofiles;
use iyakki_shared::platform_installed as installed;
use iyakki_shared::regsetup;
use iyakki_shared::workspace::{K8sConfig, ProjectConfig, Registry as WsRegistry};
use iyakki_shared::wsexec::Runner;

use super::jobs::Worker;
use super::{Env, CLASSIC};

/// The two real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::DevClusterPort>, Box<dyn p::FleetPort>) {
    (Box::new(RealDevCluster::new(env)), Box::new(RealFleet { env: env.clone() }))
}

macro_rules! area_port {
    ($t:ty) => {
        impl p::AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
            fn copy(&self, text: &str) {
                crate::ui::clipboard::copy(text);
            }
        }
    };
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- Dev cluster ------------------------------------------------------------------------------------------------------------------------

type World = (Arc<dyn Runner>, ClusterEnv);

/// The engine's own plan behind a [`Plan`] the person is reading: what the approval runs.
enum Native {
    Setup(k3sdev::Plan),
    Upgrade(k3sdev::Plan),
    Registry(Box<regsetup::SetupPlan>, String),
}

const NO_NET: &str = "No network connection is set up for downloads.";
const STALE: &str = "That plan is not current any more; ask for the plan again.";

pub(crate) struct RealDevCluster {
    env: Env,
    res: Arc<Mutex<Option<Resolution>>>,
    nodes: Arc<Mutex<HashMap<String, String>>>,
    tests: Arc<Mutex<HashMap<String, String>>>,
    scan: Worker<()>,
    job: Worker<JobDone>,
    asked: RefCell<bool>,
    /// The plan the person is reading, kept for the approval.
    native: Arc<Mutex<Option<Native>>>,
}

area_port!(RealDevCluster);

impl RealDevCluster {
    pub(crate) fn new(env: &Env) -> RealDevCluster {
        RealDevCluster { env: env.clone(), res: Arc::default(), nodes: Arc::default(), tests: Arc::default(), scan: Worker::default(), job: Worker::default(), asked: RefCell::new(false), native: Arc::default() }
    }

    fn world(&self) -> Option<World> {
        if crate::TESTING {
            return None;
        }
        Some((crate::agent().exec().system(), ClusterEnv::real()))
    }

    fn ids(&self) -> (PathBuf, String) {
        (self.env.dir.clone(), self.env.user.clone())
    }

    fn workspace_list(&self) -> Vec<(String, PathBuf, ProjectConfig)> {
        let (dir, user) = self.ids();
        WsRegistry::load(&dir, &user).ordered().into_iter().map(|w| (w.name.clone(), w.root_path(), ProjectConfig::load(&w.root_path()).unwrap_or_default())).collect()
    }

    fn row_of(&self, id: &str) -> Option<ClusterRow> {
        p::DevClusterPort::clusters(self).into_iter().find(|r| r.id == id)
    }

    /// The cluster this workspace uses: its own choice, else the person's, else the first one that answers.
    fn effective(&self, cfg: &ProjectConfig) -> Option<ClusterProfile> {
        let (dir, user) = self.ids();
        let key = if !cfg.k8s.kubeconfig.is_empty() { cfg.k8s.kubeconfig.clone() } else { Choice::load(&dir, &user).map(|c| c.kubeconfig).unwrap_or_default() };
        let res = lock(&self.res).clone()?;
        if key.is_empty() { res.reachable().cloned() } else { res.profiles.iter().find(|p| p.kubeconfig == key).cloned() }
    }

    /// The kept engine plan, if it is of the kind asked for; taken, so an approval runs once.
    fn take_native(&self, kind: impl Fn(&Native) -> bool) -> Option<Native> {
        let mut g = lock(&self.native);
        if g.as_ref().is_some_and(kind) {
            g.take()
        } else {
            None
        }
    }

    fn cluster_job(&self, words: &str, f: impl FnOnce() -> Result<String, String> + Send + 'static) -> Result<String, String> {
        self.job.start(words, move || JobDone::Msg(f()))?;
        *self.asked.borrow_mut() = false;
        Ok(format!("{}…", words))
    }
}

impl p::DevClusterPort for RealDevCluster {
    fn scan(&self) {
        *self.asked.borrow_mut() = true;
        let Some((run, env)) = self.world() else {
            *lock(&self.res) = Some(Resolution::default());
            return;
        };
        let (dir, user) = self.ids();
        let ns = self.workspace_list().first().map(|(name, _, cfg)| cfg.namespace(name)).unwrap_or_else(|| "default".into());
        let (res, nodes) = (self.res.clone(), self.nodes.clone());
        let _ = self.scan.start("Looking at the clusters", move || {
            let remembered = Choice::load(&dir, &user);
            let hidden = devcluster::hidden_load(&dir, &user);
            let r = devcluster::resolve_hiding(&run, &env, &K8sConfig::default(), remembered.as_ref(), &ns, true, &hidden);
            let mut n = HashMap::new();
            for p in r.profiles.iter().filter(|p| p.reachable) {
                let kc = devcluster::Kc::new(run.clone(), &p.kubeconfig, &p.context);
                let o = kc.read(&["get", "nodes", "-o", "jsonpath={.items[*].metadata.name}"]);
                if o.ok() && !o.stdout.trim().is_empty() {
                    n.insert(p.kubeconfig.clone(), o.stdout.trim().to_string());
                }
            }
            *lock(&nodes) = n;
            *lock(&res) = Some(r);
        });
    }
    fn scanning(&self) -> bool {
        if self.scan.busy().is_none() {
            let _ = self.scan.take();
            if !*self.asked.borrow() {
                self.scan();
            }
        }
        self.scan.busy().is_some()
    }
    fn clusters(&self) -> Vec<ClusterRow> {
        let (dir, user) = self.ids();
        let choice = Choice::load(&dir, &user);
        let ws = self.workspace_list();
        let managed = self.env.cluster.k3sdev().layout().kubeconfig().display().to_string();
        let res = lock(&self.res).clone().unwrap_or_default();
        let nodes = lock(&self.nodes).clone();
        let tests = lock(&self.tests).clone();
        let defaults_of = |id: &str| -> Vec<String> {
            let mut v = Vec::new();
            if choice.as_ref().is_some_and(|c| c.kubeconfig == id) {
                v.push("your default".to_string());
            }
            let named: Vec<&str> = ws.iter().filter(|(_, _, c)| c.k8s.kubeconfig == id).map(|w| w.0.as_str()).collect();
            if let Some(first) = named.first() {
                v.push(if named.len() == 1 { format!("default for {first}") } else { format!("default for {first} +{}", named.len() - 1) });
            }
            v
        };
        let mut rows: Vec<ClusterRow> = Vec::new();
        for pr in &res.profiles {
            let mut chips: Vec<String> = vec![pr.state().to_string()];
            if pr.kubeconfig == managed {
                chips.push("managed by IYAKKI".into());
            }
            if pr.k3s {
                chips.push("k3s".into());
            }
            if !pr.local {
                chips.push("remote".into());
            }
            if pr.source == Source::InCluster {
                chips.push("in-cluster".into());
            }
            chips.extend(defaults_of(&pr.kubeconfig));
            if pr.looks_like_production() {
                chips.push("production-looking".into());
            }
            let read_only = devcluster::read_only_reason(pr);
            if read_only.is_some() {
                chips.push("read-only".into());
            }
            let node = nodes.get(&pr.kubeconfig).map(|n| format!("node {n}")).unwrap_or_default();
            let sub = [if pr.server.is_empty() { "server unknown".to_string() } else { pr.server.clone() }, node, pr.version.clone(), format!("from {}", pr.source.label())].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let title = if pr.context.is_empty() || pr.context == pr.name { pr.name.clone() } else { format!("{} · {}", pr.name, pr.context) };
            let (detail, detail_warn) = if let Some(t) = tests.get(&pr.kubeconfig) {
                (t.clone(), false)
            } else {
                match read_only {
                    Some(why) => (format!("The assistant only reads here: {why}"), true),
                    None if !pr.can_i.is_empty() => (format!("You may: {} (test again to refresh)", pr.can_i), false),
                    None => (if pr.problem.is_empty() { "Test the connection to see what it answers.".to_string() } else { pr.problem.clone() }, !pr.problem.is_empty()),
                }
            };
            let unreadable = if pr.readable { String::new() } else if pr.fix.is_empty() { pr.problem.clone() } else { pr.fix.clone() };
            rows.push(ClusterRow { kind: RowKind::Cluster, id: pr.kubeconfig.clone(), context: pr.context.clone(), title, sub, chips, detail, detail_warn, unreadable });
        }
        for v in kubeprofiles::vault_load(&dir, &user) {
            let mut chips: Vec<String> = vec!["vault".into()];
            chips.insert(0, match tests.get(&v.reference) {
                Some(t) if t.contains("reachable") && !t.contains("unreachable") => "reachable".into(),
                Some(_) => "unreachable".into(),
                None => "not tested".into(),
            });
            chips.extend(defaults_of(&v.reference));
            let detail = tests.get(&v.reference).cloned().unwrap_or_else(|| "Test the connection to see what it answers.".to_string());
            rows.push(ClusterRow { kind: RowKind::Vault(v.name.clone()), id: v.reference.clone(), context: String::new(), title: v.name.clone(), sub: format!("{} · the kubeconfig stays in the vault; a 0600 temp file exists only while a command runs", v.reference), chips, detail, detail_warn: false, unreadable: String::new() });
        }
        for h in &res.hidden {
            rows.push(ClusterRow { kind: RowKind::Hidden, id: h.clone(), context: String::new(), title: h.clone(), sub: "hidden in IYAKKI: never probed, listed in tools or used; the file itself is untouched".into(), chips: vec!["hidden".into()], detail: "Show it again to probe it.".into(), detail_warn: false, unreadable: String::new() });
        }
        rows
    }
    fn workspaces(&self) -> Vec<String> {
        self.workspace_list().into_iter().map(|w| w.0).collect()
    }
    fn namespace(&self, workspace: usize) -> String {
        self.workspace_list().get(workspace).map(|(name, _, cfg)| cfg.namespace(name)).unwrap_or_else(|| "default".into())
    }
    fn registry(&self, workspace: usize) -> Option<String> {
        self.workspace_list().get(workspace).map(|(_, _, cfg)| regsetup::RegStatus::saved(&cfg.k8s).chip().replacen("registry: ", "", 1))
    }
    fn machine(&self) -> Machine {
        let d = self.env.cluster.k3sdev();
        let h = d.health();
        let situation = match d.situation() {
            KSituation::Managed => Situation::Managed,
            KSituation::Foreign(f) => Situation::Foreign(f.iter().map(|x| k3sdev::refusal_text(std::slice::from_ref(x))).collect()),
            KSituation::Window { found } => Situation::Window(if found.is_empty() { Vec::new() } else { vec![k3sdev::refusal_text(&found)] }),
            KSituation::Free { problems } => Situation::Free(problems),
        };
        let mut line = h.line();
        if let Some(b) = h.data_bytes {
            line.push_str(&format!(" · data {}", iyakki_core_api::sysinfo::human_bytes(b)));
        }
        if let Some(p) = h.disk_pct {
            line.push_str(&format!(" · disk {p}%"));
        }
        if !h.failed_reason.is_empty() {
            line = h.failed_reason.clone();
        } else if h.restarts > 0 {
            line.push_str(&format!(" · restarted {}x: {}", h.restarts, h.last_restart_reason));
        }
        Machine { situation, state: h.state.clone(), backend: h.backend.label().to_string(), autostart: h.autostart, fixed_ip: d.fixed_node_ip_enabled(), offline: d.offline_on_purpose(), line }
    }
    fn has_podman(&self) -> bool {
        self.env.cluster.on_path("podman")
    }
    fn has_engine(&self) -> bool {
        self.env.cluster.on_path("podman") || self.env.cluster.on_path("docker")
    }
    fn job(&self) -> Option<String> {
        self.job.busy()
    }
    fn poll(&self) -> Option<JobDone> {
        match self.job.take()? {
            Ok(d) => Some(d),
            Err(e) => Some(JobDone::Msg(Err(e))),
        }
    }
    fn test(&self, id: &str) -> Result<(), String> {
        let row = self.row_of(id).ok_or("No cluster is selected.")?;
        if row.kind == RowKind::Hidden {
            return Err("A hidden cluster is never probed. Show it first, then test it.".into());
        }
        let (run, _) = self.world().ok_or("No cluster tools are available here.")?;
        let ns = self.namespace(0);
        let tests = self.tests.clone();
        let (id, ctx) = (row.id.clone(), row.context.clone());
        let source = lock(&self.res).as_ref().and_then(|r| r.profiles.iter().find(|p| p.kubeconfig == id).map(|p| p.source)).unwrap_or(Source::UserKube);
        self.job.start("Testing the connection", move || {
            let p = devcluster::inspect(&run, std::path::Path::new(&id), source, &ctx, true);
            let mut parts = vec![p.chip()];
            if !p.server.is_empty() {
                parts.push(p.server.clone());
            }
            if p.reachable {
                if !p.version.is_empty() {
                    parts.push(p.version.clone());
                }
                let kc = devcluster::Kc::new(run.clone(), &p.kubeconfig, &p.context);
                let nodes = kc.read(&["get", "nodes", "-o", "jsonpath={.items[*].metadata.name}"]);
                if nodes.ok() && !nodes.stdout.trim().is_empty() {
                    parts.push(format!("node {}", nodes.stdout.trim()));
                }
                parts.push(devcluster::can_i_summary(&run, &p, &ns));
                if let Some(why) = devcluster::read_only_reason(&p) {
                    parts.push(format!("assistant: read-only ({why})"));
                }
            } else {
                parts.push(if p.problem.is_empty() { "did not answer".to_string() } else { p.problem.clone() });
                if !p.fix.is_empty() {
                    parts.push(p.fix.clone());
                }
            }
            let text = parts.join(" · ");
            lock(&tests).insert(id, text.clone());
            JobDone::Msg(if p.reachable { Ok(text) } else { Err(text) })
        })
    }
    fn set_default_me(&self, id: &str, context: &str) -> Result<String, String> {
        let row = self.row_of(id).ok_or("No cluster is selected.")?;
        if row.kind == RowKind::Hidden {
            return Err("That cluster is hidden. Show it first.".into());
        }
        if !row.unreadable.is_empty() {
            return Err(row.unreadable.clone());
        }
        let (dir, user) = self.ids();
        Choice { kubeconfig: id.to_string(), context: context.to_string() }.save(&dir, &user)?;
        *self.asked.borrow_mut() = false;
        Ok(format!("{} is now your default cluster (every workspace of yours without its own choice uses it).", row.title))
    }
    fn set_default_workspace(&self, workspace: usize, id: &str, context: &str) -> Result<String, String> {
        let row = self.row_of(id).ok_or("No cluster is selected.")?;
        if row.kind == RowKind::Hidden {
            return Err("That cluster is hidden. Show it first.".into());
        }
        let ws = self.workspace_list();
        let (name, root, _) = ws.get(workspace).cloned().ok_or("You have no workspace yet (the AI IDE makes them).")?;
        let (dir, user) = self.ids();
        // the workspace file is shared with other people of the project: a file this account may not read, or a vault entry, stays in the
        // person's own choice, as in the K8S panel
        let shareable = !kubeprofiles::is_vault_ref(id) && self.env.cluster.allows_read(id);
        let _ = Choice { kubeconfig: id.to_string(), context: context.to_string() }.save(&dir, &user);
        if !shareable {
            return Ok(format!("{} is kept as your own choice: it is a vault entry or a file outside your file scope, so it is not written into {name}'s project.json.", row.title));
        }
        ProjectConfig::load(&root).and_then(|mut c| {
            c.k8s.kubeconfig = id.to_string();
            c.k8s.profile = context.to_string();
            c.save(&root)
        })?;
        Ok(format!("{} is now the cluster of workspace {name} (saved in its .iyakki/project.json).", row.title))
    }
    fn hide(&self, id: &str) -> Result<String, String> {
        let row = self.row_of(id).ok_or("No cluster is selected.")?;
        if row.kind != RowKind::Cluster {
            return Err("A vault profile is removed, not hidden.".into());
        }
        let (dir, user) = self.ids();
        if Choice::load(&dir, &user).is_some_and(|c| c.kubeconfig == id) {
            return Err("That is your default cluster. Choose another default, or Disconnect, before hiding it.".into());
        }
        devcluster::hide(&dir, &user, id)?;
        *self.asked.borrow_mut() = false;
        Ok("Hidden in IYAKKI: it is not probed, listed or used by any tool. The kubeconfig file is untouched; show it again from the hidden row.".into())
    }
    fn show(&self, id: &str) -> Result<String, String> {
        let (dir, user) = self.ids();
        let l: Vec<String> = devcluster::hidden_load(&dir, &user).into_iter().filter(|h| h != id).collect();
        devcluster::hidden_save(&dir, &user, &l)?;
        *self.asked.borrow_mut() = false;
        Ok("Shown again (the next look probes it).".into())
    }
    fn disconnect_plan(&self, id: &str, title: &str) -> Result<Plan, String> {
        let (dir, user) = self.ids();
        let mine = Choice::load(&dir, &user).is_some_and(|c| c.kubeconfig == id);
        let ws: Vec<String> = self.workspace_list().iter().filter(|(_, _, c)| c.k8s.kubeconfig == id).map(|w| w.0.clone()).collect();
        if !mine && ws.is_empty() {
            return Err("Nothing of yours points at this cluster, so there is nothing to disconnect.".into());
        }
        let text = format!("Disconnect from {title}\n\nThis forgets the choices that point at this cluster:\n{}{}\nNothing in the cluster and no kubeconfig file is changed. Workspaces fall back to this machine's own k3s, or to the next default.", if mine { "  - your default cluster\n" } else { "" }, ws.iter().map(|w| format!("  - the cluster of workspace {w}\n")).collect::<String>());
        Ok(Plan { title: "Disconnect: review, then approve".into(), text, blocked: String::new(), kind: PlanKind::Disconnect(id.to_string()) })
    }
    fn vault_add(&self, name: &str, entry: &str, system_vault: bool) -> Result<String, String> {
        if system_vault {
            self.env.need_admin().map_err(|_| "Only administrators use the system vault.".to_string())?;
        }
        let (dir, user) = self.ids();
        let names = if system_vault { self.env.cluster.vault().system_names() } else { self.env.cluster.vault().user_names(&user) };
        match names {
            Ok(n) if !n.iter().any(|x| x == entry) => return Err(format!("There is no entry named `{entry}` in {}. Add the kubeconfig text there first (Settings \u{2192} Vault).", if system_vault { "the system vault" } else { "your vault" })),
            Err(_) => return Err("The vault is locked, so the entry cannot be checked.".into()),
            _ => {}
        }
        kubeprofiles::vault_add(&dir, &user, name, &format!("{}{entry}", if system_vault { "vault:" } else { "uvault:" }))?;
        Ok(format!("Added the profile {name}. The kubeconfig stays in the vault; select it and test it."))
    }
    fn vault_remove(&self, name: &str) -> Result<String, String> {
        let (dir, user) = self.ids();
        kubeprofiles::vault_remove(&dir, &user, name)?;
        Ok(format!("Removed the profile {name} (the vault entry itself is kept)."))
    }
    fn registry_plan(&self, workspace: usize, choice: &RegistryChoice) -> Result<(), String> {
        let (name, root, cfg) = self.workspace_list().get(workspace).cloned().ok_or("You have no workspace yet (the AI IDE makes them).")?;
        let option = regsetup::RegistryOption::parse(&choice.kind, if choice.kind == "in-cluster" { &choice.node_port } else { &choice.host_port }, if choice.https { "https" } else { "http" }, false)?;
        let profile = self.effective(&cfg).ok_or("No cluster is chosen for this workspace yet: make one the default first.")?;
        if !profile.reachable {
            return Err(format!("The cluster {} does not answer right now; test it first.", profile.chip()));
        }
        if option == regsetup::RegistryOption::Local && !profile.local {
            return Err("The system registry (B) only fits a cluster on this machine: its node pulls localhost:5000. Use A or C.".into());
        }
        if matches!(option, regsetup::RegistryOption::InCluster { .. }) {
            if let Some(why) = devcluster::read_only_reason(&profile) {
                return Err(why);
            }
        }
        let (run, _) = self.world().ok_or("No cluster tools are available here.")?;
        let engine = ["podman", "docker"].into_iter().find(|e| run.has(e));
        let mut env = regsetup::PlanEnv::real(engine, Some(&root));
        env.api_host = if profile.local { String::new() } else { profile.server.split("://").nth(1).unwrap_or("").split(['/', ':']).next().unwrap_or("").to_string() };
        let kube = regsetup::KubeCtx { kubeconfig: profile.kubeconfig.clone(), context: profile.context.clone() };
        self.env.audit("devcluster.registry.plan", &format!("{} {name}", option.kind()));
        let native = self.native.clone();
        self.job.start("planning the registry", move || {
            if matches!(option, regsetup::RegistryOption::InCluster { .. }) {
                env.facts = crate::agent().helpers_b6().deploy_kit().reg_probe(&*run, &kube);
            }
            env.kube = Some(kube);
            match regsetup::plan(&option, &env) {
                Ok(plan) => {
                    let text = format!("Workspace {name}\n\n{}", regsetup::preview(&plan));
                    *lock(&native) = Some(Native::Registry(Box::new(plan), name));
                    JobDone::Plan(Plan { title: "Set up the registry: review, then approve".into(), text, blocked: String::new(), kind: PlanKind::Registry })
                }
                Err(e) => JobDone::Msg(Err(e)),
            }
        })
    }
    fn setup_plan(&self, podman: bool, registry: &str) -> Result<(), String> {
        self.env.need_admin()?;
        if podman && !self.has_podman() {
            return Err("podman is not installed on this machine, so the Podman variant is not available. The image needs the podman packages (docs/K3S-DEV.md); use the native variant.".into());
        }
        if registry == "system" && !self.has_engine() {
            return Err("The system registry (B) needs podman or docker, and neither is installed. Choose A or None.".into());
        }
        let st = self.env.cluster.streamer().ok_or(NO_NET)?;
        let (svc, b5) = (self.env.cluster.k3sdev().clone(), self.env.cluster.b5());
        let backend = if podman { k3sdev::Backend::Podman } else { k3sdev::Backend::Native };
        let registry: &'static str = ["in-cluster", "system", "none"].into_iter().find(|r| *r == registry).unwrap_or("none");
        let no_podman_note = backend == k3sdev::Backend::Native && !self.has_podman();
        self.env.audit("devcluster.setup.lookup", backend.label());
        let native = self.native.clone();
        self.job.start("looking up the latest k3s release", move || match b5.k3s_lookup(&*st, svc.layout(), backend, registry, None) {
            Ok(plan) => {
                let mut text = svc.describe(&plan);
                if no_podman_note {
                    text.push_str("\n\nThe Podman variant is not offered here: podman is not installed. It would need the podman packages in the image (docs/K3S-DEV.md, \"The Podman variant\").");
                }
                let blocked = match svc.situation() {
                    KSituation::Free { problems } if problems.is_empty() => String::new(),
                    KSituation::Free { problems } => format!("Cannot set up here: {}.", problems.join("; ")),
                    KSituation::Managed => "IYAKKI already manages a cluster here.".into(),
                    KSituation::Foreign(f) | KSituation::Window { found: f } if !f.is_empty() => k3sdev::refusal_text(&f),
                    KSituation::Window { .. } => "In a desktop window IYAKKI never installs a cluster.".into(),
                    KSituation::Foreign(_) => "Another cluster exists here.".into(),
                };
                *lock(&native) = Some(Native::Setup(plan));
                JobDone::Plan(Plan { title: "Set up a local cluster: review, then approve".into(), text, blocked, kind: PlanKind::Setup })
            }
            Err(e) => JobDone::Msg(Err(e)),
        })
    }
    fn upgrade_plan(&self) -> Result<(), String> {
        self.env.need_admin()?;
        let svc = self.env.cluster.k3sdev().clone();
        let cur = svc.installed().ok_or("IYAKKI has not installed a cluster here.")?.version;
        let st = self.env.cluster.streamer().ok_or(NO_NET)?;
        let running = matches!(svc.state(), Svc::Starting | Svc::Running);
        self.env.audit("devcluster.upgrade.lookup", "");
        let native = self.native.clone();
        self.job.start("looking for a newer k3s release", move || match svc.upgrade_plan(&*st) {
            Err(e) => JobDone::Msg(Err(e)),
            Ok(None) => JobDone::Msg(Ok("The cluster already runs the latest k3s release.".into())),
            Ok(Some(plan)) => {
                let text = format!("Upgrade k3s {cur} -> {}\n\n{}\n\n{}", plan.version, k3sdev::plan_text(&plan, true, false).split("\nWHERE IT IS INSTALLED").next().unwrap_or_default().lines().skip(1).collect::<Vec<_>>().join("\n"), if running { "The cluster is stopped while the program is replaced and started again. The download is verified first; if it does not match, nothing changes. The old program is kept as k3s.prev." } else { "The cluster is not running; the program is replaced and stays stopped. The download is verified first. The old program is kept as k3s.prev." });
                *lock(&native) = Some(Native::Upgrade(plan));
                JobDone::Plan(Plan { title: "Upgrade the cluster: review, then approve".into(), text, blocked: String::new(), kind: PlanKind::Upgrade })
            }
        })
    }
    fn action_plan(&self, kind: &PlanKind) -> Result<Plan, String> {
        self.env.need_admin()?;
        let d = self.env.cluster.k3sdev();
        let st = d.installed().ok_or("IYAKKI has not installed a cluster here (Set up a local cluster first).")?;
        let state = d.state();
        let (title, text) = match kind {
            PlanKind::Start => {
                if matches!(state, Svc::Starting | Svc::Running | Svc::Stopping) {
                    return Err("The cluster is already running.".into());
                }
                let cmd = if st.backend == k3sdev::Backend::Native { format!("{} {}", d.layout().bin().display(), k3sdev::server_args(d.layout()).join(" ")) } else { format!("podman start {}", k3sdev::POD_NAME) };
                ("Start the dev cluster", format!("Start the dev cluster\n\nThis runs:\n  {cmd}\n\nIt is refused if another cluster exists on this machine. The first start takes a minute or two."))
            }
            PlanKind::Stop => {
                if !matches!(state, Svc::Starting | Svc::Running | Svc::Failed(_)) {
                    return Err("The cluster is not running.".into());
                }
                ("Stop the dev cluster", "Stop the dev cluster\n\nSIGTERM goes to the k3s process group (podman stop for the container); after 30 seconds a process that is still there is killed. Everything the cluster stores stays; Start brings it back.".to_string())
            }
            PlanKind::Restart => ("Restart the dev cluster", "Restart the dev cluster\n\nStops it as described under Stop, then starts it again. Workloads are interrupted for a minute or two.".to_string()),
            PlanKind::Setup | PlanKind::Upgrade | PlanKind::Registry | PlanKind::Disconnect(_) => return Err(CLASSIC.into()),
        };
        Ok(Plan { title: title.into(), text, blocked: String::new(), kind: kind.clone() })
    }
    fn approve(&self, plan: &Plan) -> Result<String, String> {
        let (svc, user) = (self.env.cluster.k3sdev().clone(), self.env.user.clone());
        match &plan.kind {
            PlanKind::Disconnect(id) => {
                let (dir, user) = self.ids();
                if Choice::load(&dir, &user).is_some_and(|c| c.kubeconfig == *id) {
                    let _ = Choice::default().save(&dir, &user);
                }
                let mut cleared = Vec::new();
                for (name, root, cfg) in self.workspace_list() {
                    if cfg.k8s.kubeconfig == *id && ProjectConfig::load(&root).and_then(|mut c| {
                        c.k8s.kubeconfig.clear();
                        c.k8s.profile.clear();
                        c.save(&root)
                    }).is_ok() {
                        cleared.push(name);
                    }
                }
                *self.asked.borrow_mut() = false;
                Ok(format!("Disconnected{}.", if cleared.is_empty() { String::new() } else { format!(" (also workspace {})", cleared.join(", ")) }))
            }
            PlanKind::Start => {
                self.env.need_admin()?;
                self.cluster_job("Starting the cluster", move || svc.start(&user).map(|_| "Starting. The first start takes a minute or two.".to_string()))
            }
            PlanKind::Stop => {
                self.env.need_admin()?;
                self.cluster_job("Stopping the cluster", move || svc.stop(&user).map(|_| "Stopped. It starts again with Start (or at the next start of IYAKKI when Autostart is on).".to_string()))
            }
            PlanKind::Restart => {
                self.env.need_admin()?;
                self.cluster_job("Restarting the cluster", move || svc.restart(&user).map(|_| "Restarting.".to_string()))
            }
            PlanKind::Setup => {
                self.env.need_admin()?;
                let Some(Native::Setup(plan)) = self.take_native(|n| matches!(n, Native::Setup(_))) else { return Err(STALE.into()) };
                let st = self.env.cluster.streamer().ok_or(NO_NET)?;
                self.cluster_job("Installing the cluster", move || {
                    svc.install(&plan, &*st, &user).and_then(|_| svc.clone().start(&user)).map(|_| format!("Installed {} {} in {} and started it. The first start takes a minute or two; SYSTEM and this page show when the node is Ready. The registry ({}) is the next step.", plan.backend.label(), plan.version, svc.layout().root.display(), plan.registry))
                })
            }
            PlanKind::Upgrade => {
                self.env.need_admin()?;
                let Some(Native::Upgrade(plan)) = self.take_native(|n| matches!(n, Native::Upgrade(_))) else { return Err(STALE.into()) };
                let st = self.env.cluster.streamer().ok_or(NO_NET)?;
                self.cluster_job("Upgrading the cluster", move || svc.upgrade(&plan, &*st, &user).map(|_| format!("Upgraded to {}. The old program is kept as k3s.prev next to it.", plan.version)))
            }
            PlanKind::Registry => {
                let Some(Native::Registry(plan, ws)) = self.take_native(|n| matches!(n, Native::Registry(..))) else { return Err(STALE.into()) };
                let (run, _) = self.world().ok_or("No cluster tools are available here.")?;
                self.env.audit("devcluster.registry.apply", &format!("{} {ws}", plan.option.kind()));
                self.cluster_job("Setting up the registry", move || {
                    crate::agent().helpers_b6().deploy_kit().reg_apply(&plan, &*run, true).map(|a| {
                        let mut t = format!("Registry option {} for {ws}: {}.", plan.option.kind(), if a.done.is_empty() { "nothing to do".to_string() } else { a.done.join("; ") });
                        if !a.to_run.is_empty() {
                            t.push_str(&format!(" IYAKKI does not use sudo: run as root on the node: {}", a.to_run.join(" ")));
                        }
                        t
                    })
                })
            }
        }
    }
    fn reset(&self, typed: &str) -> Result<String, String> {
        self.env.need_admin()?;
        if typed != k3sdev::NODE_NAME {
            return Err(format!("Type {} exactly to confirm; nothing was changed.", k3sdev::NODE_NAME));
        }
        let (svc, user, typed) = (self.env.cluster.k3sdev().clone(), self.env.user.clone(), typed.to_string());
        self.cluster_job("Resetting the cluster", move || svc.reset(&typed, &user).map(|_| "Reset: the cluster's data folder is empty again; Start brings up a fresh cluster.".to_string()))
    }
    fn uninstall(&self, typed: &str) -> Result<String, String> {
        self.env.need_admin()?;
        if typed != k3sdev::NODE_NAME {
            return Err(format!("Type {} exactly to confirm; nothing was changed.", k3sdev::NODE_NAME));
        }
        let (svc, user, typed) = (self.env.cluster.k3sdev().clone(), self.env.user.clone(), typed.to_string());
        self.cluster_job("Uninstalling the cluster", move || svc.uninstall(&typed, &user).map(|_| "Uninstalled: the cluster and its folder are gone.".to_string()))
    }
    fn node_name(&self) -> String {
        k3sdev::NODE_NAME.to_string()
    }
    fn copy_text(&self, text: &str) {
        crate::ui::clipboard::copy(text);
    }
    fn logs(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let d = self.env.cluster.k3sdev();
        if d.installed().is_none() {
            return Err("IYAKKI has not installed a cluster here, so there is no log of its own.".into());
        }
        let t = d.log_tail(400);
        Ok(if t.trim().is_empty() { "The log is empty.".to_string() } else { t })
    }
    fn toggle_autostart(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let d = self.env.cluster.k3sdev();
        let s = d.installed().ok_or("IYAKKI has not installed a cluster here.")?;
        d.set_autostart(!s.autostart, &self.env.user)?;
        Ok(if s.autostart { "Autostart is off: the cluster only starts when you press Start." } else { "Autostart is on: the cluster starts when IYAKKI starts." }.into())
    }
    fn toggle_fixed_ip(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let d = self.env.cluster.k3sdev();
        d.installed().ok_or("IYAKKI has not installed a cluster here.")?;
        let on = !d.fixed_node_ip_enabled();
        d.set_fixed_node_ip(on, &self.env.user)?;
        Ok(if on { "A fixed node address (experimental) is on: it is tried at the next start, and switched off again by itself if k3s refuses it." } else { "The fixed node address is off: k3s uses the network address from the next start." }.into())
    }
    fn toggle_offline(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let d = self.env.cluster.k3sdev();
        d.installed().ok_or("IYAKKI has not installed a cluster here.")?;
        let on = !d.offline_on_purpose();
        d.set_offline_on_purpose(on, &self.env.user)?;
        Ok(if on { "Offline is on: when this machine has no network at the next start, k3s gets a route that goes nowhere so that it can start. A real network is used whenever there is one." } else { "Offline is off: k3s waits for a real network." }.into())
    }
    fn busy(&self) -> Option<String> {
        None
    }
}

// ---- Fleet ------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealFleet {
    env: Env,
}

area_port!(RealFleet);

fn accept_word(a: iyakki_shared::fleetview::Accept) -> &'static str {
    match a {
        iyakki_shared::fleetview::Accept::Ask => "ask",
        iyakki_shared::fleetview::Accept::Never => "never",
        iyakki_shared::fleetview::Accept::Members => "members",
    }
}

fn act_to(a: p::FleetAct) -> iyakki_shared::fleetview::FleetAct {
    use iyakki_shared::fleetview::FleetAct as F;
    match a {
        p::FleetAct::Create(a, b) => F::Create(a, b),
        p::FleetAct::Offer(a) => F::Offer(a),
        p::FleetAct::Join(a, b, c) => F::Join(a, b, c),
        p::FleetAct::Approve(a) => F::Approve(a),
        p::FleetAct::Refuse(a) => F::Refuse(a),
        p::FleetAct::Accept(a) => F::Accept(a),
        p::FleetAct::Drop(a) => F::Drop(a),
        p::FleetAct::Remove(a, b) => F::Remove(a, b),
        p::FleetAct::Leave(a) => F::Leave(a),
        p::FleetAct::Admin(a, b, c) => F::Admin(a, b, c),
        p::FleetAct::Mode(a) => F::Mode(a),
        p::FleetAct::Trust(a, b, c) => F::Trust(a, b, c),
        p::FleetAct::Decide(a, b) => F::Decide(a, b),
        p::FleetAct::Tls(a) => F::Tls(a),
        p::FleetAct::Address(a, b, c) => F::Address(a, b, c),
        p::FleetAct::Relay(a) => F::Relay(a),
        p::FleetAct::Integrate(a, b) => F::Integrate(a, b),
        p::FleetAct::Finalize(a) => F::Finalize(a),
        p::FleetAct::Schedule(a, b, c) => F::Schedule(a, b, c),
        p::FleetAct::WorkCard(a, b) => F::WorkCard(a, b),
        p::FleetAct::Command(a, b) => F::Command(a, b),
        p::FleetAct::ShellLines(a) => F::ShellLines(a),
    }
}

impl p::FleetPort for RealFleet {
    fn view(&self) -> Result<p::FleetView, String> {
        let st = self.env.net.fleet_view()?;
        let word = accept_word(st.accept);
        Ok(p::FleetView {
            my_fingerprint: st.my_fingerprint,
            listening: st.listening,
            accept: word.to_string(),
            accept_label: self.env.net.fleet_accept_label(word),
            tls: st.tls,
            relay: st.relay,
            quiet: st.quiet,
            work: p::WorkPanel {
                items: st.work.items.into_iter().map(|i| p::WorkLine { id: i.id, title: i.title, kind: i.kind, state: i.state, words: i.words }).collect(),
                hosts: st.work.hosts.into_iter().map(|h| p::HostLine { name: h.name, state: h.state, words: h.words }).collect(),
                cards: st.work.cards.into_iter().map(|c| p::WorkCardLine { id: c.id, summary: c.summary }).collect(),
                commands: st.work.commands.into_iter().map(|c| p::CommandLine { name: c.name, on: c.on }).collect(),
                shell_lines: st.work.shell_lines,
                advice: st.work.advice.into_iter().map(|a| p::AdviceLine { work: a.work, text: a.text }).collect(),
            },
            offers: st.offers.into_iter().map(|o| JoinOffer { code: o.code, short: o.short, expires_in: o.expires_in }).collect(),
            fleets: st
                .fleets
                .into_iter()
                .map(|f| p::FleetGroup {
                    id: f.id,
                    name: f.name,
                    members: f.members.into_iter().map(|m| Member { id: m.id, name: m.name, fingerprint: m.fingerprint, me: m.me, admin: m.admin, trusted: m.trusted, transport: m.transport, state: m.state, heartbeat: m.heartbeat.map(|h| h.line()) }).collect(),
                })
                .collect(),
            requests: st.requests.into_iter().map(|r| JoinRequest { id: r.id, fleet: r.fleet, name: r.name, short: r.short, fingerprint: r.fingerprint }).collect(),
            pending: st.pending.into_iter().map(|x| Pending { ticket: x.ticket, addr: x.addr, offer: x.offer, state: x.state }).collect(),
            inbox: st.inbox.into_iter().map(|i| Inbox { id: i.id, fleet: i.fleet, from_name: i.from_name, title: i.body.title, state: i.state }).collect(),
            outbox: st.outbox.into_iter().map(|o| Outbox { id: o.id, fleet: o.fleet, to_name: o.to_name, title: o.title, state: o.state }).collect(),
            // KI-5997: who asks to see this computer's screen, from the same core read as the Machines screen (a core that cannot say shows none)
            screen_asks: self.env.svc.machines_data(self.env.os.clone(), self.env.os.fleet(), self.audit_fn()).map(|d| d.requests.into_iter().map(|r| p::ScreenAsk { id: r.id, name: r.name, fingerprint: r.fingerprint }).collect()).unwrap_or_default(),
        })
    }
    fn accept_label(&self, mode: &str) -> String {
        self.env.net.fleet_accept_label(mode)
    }
    fn act(&self, a: p::FleetAct) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.net.fleet_act(act_to(a))
    }
    /// The role "display host" of this computer, read from the core (the same read the Machines screen makes).
    fn sharing(&self) -> Option<bool> {
        self.env.svc.machines_data(self.env.os.clone(), self.env.os.fleet(), self.audit_fn()).ok().map(|d| d.host_on)
    }
    /// The very call of the chat tool `machine_host` and the Machines screen (`machines_act`): the core asks with its hard card, every time.
    fn share_screen(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.svc.machines_act(self.env.os.clone(), self.env.os.fleet(), self.audit_fn(), iyakki_shared::fleetdisplay::MachineAct::HostOn(on))
    }
}

impl RealFleet {
    fn audit_fn(&self) -> Arc<dyn Fn(&str, &str) + Send + Sync> {
        let (audit, user) = (self.env.audit_log.clone(), self.env.user.clone());
        Arc::new(move |a, d| audit.record(&user, a, d))
    }
}


// ---- Registry (F-SDK-9200) ---------------------------------------------------------------------------------------------------------------

/// The real port of the cluster registry page: the account's registry file (`Registry::load` and `save`), the fleet API for the status of a local cluster
/// and the core's switch, the very calls the old `clusters_panel.rs` made, with its rules: a guest sees nothing, a user switches among the clusters shown to
/// users, and only operators and administrators add, remove and change. Every refusal is a sentence and changes nothing. To remove: this port, its line in
/// `real_registry` (mod.rs) and `tests_registry.rs`.
pub(crate) fn registry_port(env: &Env) -> Box<dyn p::RegistryPort> {
    Box::new(RealRegistry { env: env.clone(), tests: Default::default() })
}

pub(crate) struct RealRegistry {
    env: Env,
    /// F-SDK-9201: the answers of the connection tests that ran on a worker, by cluster id, until the page reads them.
    tests: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, iyakki_shared::clusters::Status>>>,
}

area_port!(RealRegistry);

impl RealRegistry {
    fn role(&self) -> iyakki_sec::policy::Role {
        self.env.session.role
    }

    fn load(&self) -> iyakki_shared::clusters::Registry {
        iyakki_shared::clusters::Registry::load(&self.env.dir, &self.env.user)
    }

    /// Only operators and administrators change the list (everyone else may switch).
    fn manage(&self) -> Result<(), String> {
        match iyakki_shared::clusters::manage_refusal(self.role()) {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }

    /// The entry, when this account may see it (a hidden cluster and a missing one are the same sentence).
    fn entry(&self, reg: &iyakki_shared::clusters::Registry, id: &str) -> Result<iyakki_shared::clusters::ClusterEntry, String> {
        reg.visible_to(self.role()).into_iter().find(|e| e.id == id).cloned().ok_or_else(|| "There is no such cluster.".to_string())
    }
}

impl p::RegistryPort for RealRegistry {
    fn rows(&self) -> Result<Vec<p::RegistryRow>, String> {
        let reg = self.load();
        let fleet = self.env.cluster.fleet();
        let now = iyakki_clock::now_unix();
        Ok(reg
            .visible_to(self.role())
            .into_iter()
            .map(|e| {
                let status = match (&fleet, e.kind.is_local()) {
                    (Some(f), true) => f.status(e, false).aged(now).line(),
                    _ => iyakki_shared::clusters::Status::unknown().aged(now).line(),
                };
                p::RegistryRow { id: e.id.clone(), name: e.name.clone(), kind: if e.is_primary() { "this machine".into() } else { e.kind.word().into() }, status, active: reg.active == e.id, local: e.kind.is_local() && !e.is_primary(), autostart: e.autostart, gpu: crate::agent().clusters_gpu_summary(&e.id), visible: e.visible_to_users }
            })
            .collect())
    }

    fn set_active(&self, id: &str) -> Result<(), String> {
        let role = self.role();
        if !iyakki_shared::clusters::can_switch(role) {
            return Err("guests cannot switch clusters".into());
        }
        self.entry(&self.load(), id)?;
        let data = self.env.cluster.fleet().map(|f| f.data_dir()).unwrap_or_else(|| self.env.dir.clone());
        crate::agent().cluster_registry().switch(&self.env.dir, &data, &self.env.user, role, id).map(|_| ())
    }

    fn set_autostart(&self, id: &str, on: bool) -> Result<(), String> {
        self.manage()?;
        let mut reg = self.load();
        let e = self.entry(&reg, id)?;
        if e.is_primary() {
            return Err("The machine's own cluster has its own switch on its card (Settings -> Clusters -> This machine).".into());
        }
        if !e.kind.is_local() {
            return Err(format!("{} is not a local cluster: it does not start with the computer.", e.phrase()));
        }
        reg.set_autostart(id, on)?;
        reg.save(&self.env.dir, &self.env.user)
    }

    fn remove_local(&self, id: &str, delete_data: bool) -> Result<(), String> {
        self.manage()?;
        let mut reg = self.load();
        let e = self.entry(&reg, id)?;
        if e.is_primary() {
            return Err("The built-in local cluster cannot be removed from the list; use Uninstall on its own page to remove the cluster itself.".into());
        }
        if !e.kind.is_local() {
            return Err(format!("{} is a remote profile: forget it instead of removing it.", e.phrase()));
        }
        reg.remove(id)?;
        reg.save(&self.env.dir, &self.env.user)?;
        // the stop, and the deletion of the data when asked, take a while: one detached worker, like the old page's job; the list is already right
        if let Some(fleet) = self.env.cluster.fleet() {
            let (user, id) = (self.env.user.clone(), id.to_string());
            let _ = crate::tab::spawn_named("iyakki-registry-remove", None, move || {
                if let Some(d) = fleet.get(&e) {
                    if !matches!(d.state(), Svc::NotInstalled | Svc::Stopped) {
                        let _ = d.stop(&user);
                    }
                    if delete_data && d.installed().is_some() {
                        let _ = d.uninstall(&iyakki_shared::clusters::ClusterEntryExt::instance(&e).map(|i| i.node_name).unwrap_or_default(), &user);
                    }
                }
                fleet.drop_instance(&id);
            });
        }
        Ok(())
    }

    fn forget_remote(&self, id: &str) -> Result<(), String> {
        self.manage()?;
        let mut reg = self.load();
        let e = self.entry(&reg, id)?;
        if e.kind.is_local() {
            return Err("this is a local cluster: remove it with the local removal (it asks about its data)".into());
        }
        // the vault entry stays: only the registry line goes (the port's contract)
        iyakki_shared::clusters::forget_remote(&self.env.dir, &self.env.user, &mut reg, id, false, &mut |_| Ok(()))?;
        reg.save(&self.env.dir, &self.env.user)
    }

    // ---- F-SDK-9201: the other actions of the old page, with the old page's rules (operators and administrators change the list; every refusal is a sentence)
    fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        self.manage()?;
        let mut reg = self.load();
        self.entry(&reg, id)?;
        reg.rename(id, name)?;
        reg.save(&self.env.dir, &self.env.user)
    }

    /// Start or stop a local cluster on one detached worker (it takes a while); the list's status line shows how it went.
    fn set_running(&self, id: &str, on: bool) -> Result<(), String> {
        self.manage()?;
        let reg = self.load();
        let e = self.entry(&reg, id)?;
        if e.is_primary() || !e.kind.is_local() {
            return Err("Only an extra local cluster is started and stopped here; the machine's own cluster has its own switch.".into());
        }
        let Some(fleet) = self.env.cluster.fleet() else { return Err("The cluster engine is not available on this computer.".into()) };
        let (user, role, id) = (self.env.user.clone(), self.role(), id.to_string());
        crate::tab::spawn_named("iyakki-registry-run", None, move || {
                let _ = if on { fleet.start(&reg, &id, &user, role).map(|_| ()) } else { fleet.stop(&reg, &id, &user, role).map(|_| ()) };
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The connection test of a remote cluster runs on a worker; the page reads the answer by polling `test_result`.
    fn test_start(&self, id: &str) -> Result<(), String> {
        let reg = self.load();
        let e = self.entry(&reg, id)?;
        let Some(fleet) = self.env.cluster.fleet() else { return Err("The cluster engine is not available on this computer.".into()) };
        let map = self.tests.clone();
        crate::tab::spawn_named("iyakki-registry-test", None, move || {
                let st = fleet.status(&e, true);
                map.lock().unwrap_or_else(|x| x.into_inner()).insert(e.id.clone(), st);
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn test_result(&self, id: &str) -> Option<Result<String, String>> {
        let st = self.tests.lock().unwrap_or_else(|x| x.into_inner()).remove(id)?;
        Some(if st.dot == iyakki_shared::clusters::Dot::Running { Ok(st.line()) } else { Err(st.line()) })
    }

    fn add_remote(&self, name: &str, kubeconfig: &str) -> Result<(), String> {
        self.manage()?;
        let mut reg = self.load();
        reg.add_remote(name, iyakki_shared::clusters::Kind::Remote, kubeconfig, "", "")?;
        reg.save(&self.env.dir, &self.env.user)
    }

    fn add_local(&self, name: &str) -> Result<(), String> {
        self.manage()?;
        let mut reg = self.load();
        reg.add_local_avoiding(name, &iyakki_shared::clusters::taken_by_others(&self.env.dir, &self.env.user))?;
        reg.save(&self.env.dir, &self.env.user)
    }

    fn set_visible(&self, id: &str, on: bool) -> Result<(), String> {
        self.manage()?;
        let mut reg = self.load();
        self.entry(&reg, id)?;
        reg.set_visible_to_users(id, on)?;
        reg.save(&self.env.dir, &self.env.user)
    }

    fn set_advanced(&self, on: bool) -> Result<(), String> {
        self.manage()?;
        let mut reg = self.load();
        reg.advanced = on;
        reg.save(&self.env.dir, &self.env.user)
    }

    fn detail(&self, id: &str) -> Result<String, String> {
        let reg = self.load();
        let e = self.entry(&reg, id)?;
        let st = match (self.env.cluster.fleet(), e.kind.is_local()) {
            (Some(f), true) => f.status(&e, false),
            _ => iyakki_shared::clusters::Status::unknown(),
        };
        Ok(st.aged(iyakki_clock::now_unix()).line())
    }
}

/// What the cluster runs by name that no installed record covers: `(service id, title, kind, instance)`. A record covers a found workload when it is of the
/// same service in the same namespace. The name of a found instance is `<workload> in <namespace>`; its state starts with [`p::FOUND_UNMANAGED`].
fn found_instances(list: Vec<iyakki_shared::platform_types::FoundService>, have: &[iyakki_shared::platform_types::Installed]) -> Vec<(String, String, String, p::PlatformInstance)> {
    list.into_iter()
        .filter(|f| !have.iter().any(|i| i.service == f.service && i.namespace == f.namespace))
        .map(|f| {
            let state = format!("{} ({} of {} ready)", p::FOUND_UNMANAGED, f.ready, f.desired);
            (f.service, f.title, f.kind, p::PlatformInstance { name: format!("{} in {}", f.workload, f.namespace), cluster: f.cluster, state, url: None })
        })
        .collect()
}

// ---- Platform services (F-SDK-3701) ------------------------------------------------------------------------------------------------------

/// The real port of the Platform services page: the services the core's `PlatformApi` knows, the instances in the installed-services file the old
/// `platform_services.rs` read, and start and stop through the core's `power` (the card the panel showed is the approval, as the old page's confirm was).
/// The live state of each instance is asked of the core on a worker and kept; the thread that draws never waits for a cluster. Start and stop themselves
/// run on the calling thread: they are one short call of the core. To remove: this port, `platform_port`, its line in `real_registry` and `tests_platform.rs`.
pub(crate) fn platform_port(env: &Env) -> Box<dyn p::PlatformPort> {
    Box::new(RealPlatform { env: env.clone(), api: None, states: Arc::default(), probe: Worker::default(), seen: Arc::default(), found_probe: Worker::default(), job: Worker::default(), progress: Arc::default() })
}

pub(crate) struct RealPlatform {
    env: Env,
    /// A test seam: a made-up core. `None` is the real thing, made when the first call needs it.
    api: Option<Arc<dyn iyakki_agent_api::PlatformApi>>,
    /// The last state word of each instance by its name, written by the worker.
    states: Arc<Mutex<HashMap<String, String>>>,
    probe: Worker<()>,
    /// What the clusters run by name (KI-4026): read on a worker, at most every few seconds, because a kubectl call is never made on the thread that draws.
    seen: Arc<Mutex<(Option<std::time::Instant>, Vec<iyakki_shared::platform_types::FoundService>)>>,
    found_probe: Worker<()>,
    /// The deploy or the connect that runs now (one at a time): its end is read once with `take_finished`.
    job: Worker<Result<p::PlatformFinished, String>>,
    /// What the core said while the deploy ran (the worker writes, the page reads once each line).
    progress: Arc<Mutex<Vec<String>>>,
}

/// How many progress lines of one deploy are kept for the page to read.
const PROGRESS_KEPT: usize = 200;

/// How long a reading of what the clusters run is kept before the next one starts.
const FOUND_KEEP: std::time::Duration = std::time::Duration::from_secs(10);

area_port!(RealPlatform);

impl RealPlatform {
    /// A port over this core (tests).
    #[cfg(test)]
    pub(crate) fn with(env: &Env, api: Arc<dyn iyakki_agent_api::PlatformApi>) -> RealPlatform {
        RealPlatform { env: env.clone(), api: Some(api), states: Arc::default(), probe: Worker::default(), seen: Arc::default(), found_probe: Worker::default(), job: Worker::default(), progress: Arc::default() }
    }

    /// Start a new reading of what the clusters run when the last one is old and none is running.
    fn look_for_found(&self, api: &Arc<dyn iyakki_agent_api::PlatformApi>) {
        let old = self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).0.is_none_or(|t| t.elapsed() >= FOUND_KEEP);
        if old && self.found_probe.busy().is_none() {
            let (a, seen) = (api.clone(), self.seen.clone());
            let _ = self.found_probe.start("Looking at what the clusters run", move || {
                let list = a.found();
                *seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = (Some(std::time::Instant::now()), list);
            });
        }
    }

    fn api(&self) -> Option<Arc<dyn iyakki_agent_api::PlatformApi>> {
        if let Some(a) = &self.api {
            return Some(a.clone());
        }
        let (run, cenv) = RealDevCluster::new(&self.env).world()?;
        self.env.cluster.platform(run, cenv).map(|(a, _)| a)
    }
}

impl p::PlatformPort for RealPlatform {
    fn services(&self) -> Result<Vec<p::PlatformService>, String> {
        let api = self.api().ok_or("The core did not answer: the platform services are not available on this machine.")?;
        let known = iyakki_agent_api::PlatformApi::services(&*api);
        if known.is_empty() {
            // a core that serves the platform always knows its services: an empty list is a core that did not serve this, not "no services" (F-SDK-7498)
            return Err("The core did not answer: it does not serve the platform services.".into());
        }
        let have = installed::load(&api.dir(), &api.user());
        // ask the live state of every instance on the worker (one at a time; a new round starts when the last one ended)
        if self.probe.busy().is_none() {
            let (a, states, list) = (api.clone(), self.states.clone(), have.clone());
            let _ = self.probe.start("Reading the state of the platform services", move || {
                for i in list {
                    let word = a.status(&i, false).state.word().to_string();
                    states.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(i.id.clone(), word);
                }
            });
        }
        let states = self.states.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        // KI-4026: what the cluster runs by name, whether or not a record of ours says so (the record is only the record)
        self.look_for_found(&api);
        let seen = found_instances(self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).1.clone(), &have);
        let mut rows: Vec<p::PlatformService> = known
            .into_iter()
            .map(|s| p::PlatformService {
                instances: have
                    .iter()
                    .filter(|i| i.service == s.id)
                    .map(|i| p::PlatformInstance { name: i.id.clone(), cluster: i.cluster.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| "outside the cluster".into()), state: states.get(&i.id).cloned().unwrap_or_else(|| "checking\u{2026}".into()), url: i.web_url().map(str::to_string) })
                    .collect(),
                id: s.id,
                title: s.title,
                kind: s.kind,
                description: s.description,
            })
            .collect();
        for (svc, title, kind, inst) in seen {
            match rows.iter_mut().find(|r| r.id == svc) {
                Some(r) => r.instances.push(inst),
                None => rows.push(p::PlatformService { id: svc, title, kind, description: "Found running in the cluster. IYAKKI has no record of installing it and does not manage it.".into(), instances: vec![inst] }),
            }
        }
        Ok(rows)
    }

    fn set_running(&self, name: &str, on: bool) -> Result<(), String> {
        self.env.need_admin()?;
        let api = self.api().ok_or("The core did not answer: the platform services are not available on this machine.")?;
        let kept = self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).1.clone();
        if installed::find(&api.dir(), &api.user(), name).is_none() && found_instances(kept, &[]).iter().any(|f| f.3.name == name) {
            return Err(format!("{name} is {}: IYAKKI cannot start or stop it.", p::FOUND_UNMANAGED));
        }
        let Some(inst) = installed::find(&api.dir(), &api.user(), name) else { return Err(format!("No installed service is named {name}.")) };
        if inst.connected {
            return Err(format!("{name} is an existing service you connected: IYAKKI started nothing and cannot start or stop it."));
        }
        api.power(&inst, on, true).map(|_| ())?;
        self.states.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(name);
        Ok(())
    }

    fn backup_preview(&self, name: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let (api, inst) = self.backup_target(name)?;
        Ok(api.preview_backup(&inst, true))
    }

    fn backup(&self, name: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let (api, inst) = self.backup_target(name)?;
        let done = api.backup(&inst, true, true)?;
        Ok(match done.local {
            Some(l) => format!("Backed up {name}: {} in the cluster, and a copy at {}.", done.remote, l.display()),
            None => format!("Backed up {name}: {} in the cluster.", done.remote),
        })
    }

    fn upgrade_preview(&self, name: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let (api, plan) = self.upgrade_plan(name)?;
        Ok(api.preview_upgrade(&plan))
    }

    fn upgrade(&self, name: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let (api, plan) = self.upgrade_plan(name)?;
        api.upgrade(&plan, true, &mut |_| {})?;
        self.states.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(name);
        Ok(format!("Upgraded {name} from {} to {}.", plan.from, plan.to))
    }

    fn remove_preview(&self, name: &str, delete_data: bool) -> Result<String, String> {
        self.env.need_admin()?;
        let (api, inst) = self.backup_target(name).map_err(|e| e.replace("does not back it up", "does not remove it"))?;
        Ok(api.preview_remove(&api.plan_remove(&inst, delete_data)))
    }

    fn clusters(&self) -> Result<Vec<p::PlatformCluster>, String> {
        self.env.need_admin()?;
        let api = self.api().ok_or("The core did not answer: the platform services are not available on this machine.")?;
        Ok(api.list_profiles().into_iter().map(|l| p::PlatformCluster { id: l.id, name: l.profile.name, refusal: l.refusal }).collect())
    }

    fn workspace_names(&self) -> Result<Vec<String>, String> {
        self.env.need_admin()?;
        let api = self.api().ok_or("The core did not answer: the platform services are not available on this machine.")?;
        Ok(WsRegistry::load(&api.dir(), &api.user()).ordered().into_iter().map(|w| w.name).collect())
    }

    fn connect_workspace_preview(&self, instance: &str, workspace: &str, repo: &str) -> Result<String, String> {
        let (api, plan) = self.connect_plan(instance, workspace, repo)?;
        Ok(api.preview_connect(&plan))
    }

    fn connect_workspace(&self, instance: &str, workspace: &str, repo: &str) -> Result<String, String> {
        let (api, plan) = self.connect_plan(instance, workspace, repo)?;
        let done = api.connect(&plan, true)?;
        Ok(format!("The workspace {workspace} is connected to {instance}: its repository is at {}.", done.repo_url))
    }

    fn deploy_preview(&self, service: &str, cluster: &str) -> Result<String, String> {
        self.deploy_preview_with(service, cluster, &[])
    }

    fn deploy(&self, service: &str, cluster: &str) -> Result<String, String> {
        self.deploy_with(service, cluster, &[])
    }

    fn deploy_options(&self, service: &str) -> Result<Vec<p::PlatformOption>, String> {
        use iyakki_shared::platform_types::OptKind;
        self.env.need_admin()?;
        let api = self.api().ok_or("The core did not answer: the platform services are not available on this machine.")?;
        let defs = api.common_options(service);
        if defs.is_empty() {
            return Err(format!("{service} has no options to choose: the core did not name any."));
        }
        Ok(defs
            .into_iter()
            .map(|d| p::PlatformOption {
                kind: match d.kind {
                    OptKind::Choice(c) => p::PlatformOptionKind::Choice(c),
                    OptKind::Bool => p::PlatformOptionKind::Bool,
                    OptKind::Size => p::PlatformOptionKind::Size,
                    OptKind::Port => p::PlatformOptionKind::Port,
                    _ => p::PlatformOptionKind::Text,
                },
                key: d.key,
                label: d.label,
                help: d.help,
                default: d.default,
            })
            .collect())
    }

    fn deploy_preview_with(&self, service: &str, cluster: &str, options: &[(String, String)]) -> Result<String, String> {
        let (api, plan) = self.deploy_plan(service, cluster, options)?;
        Ok(api.preview(&plan))
    }

    fn deploy_with(&self, service: &str, cluster: &str, options: &[(String, String)]) -> Result<String, String> {
        let (api, plan) = self.deploy_plan(service, cluster, options)?;
        let (what, on) = (plan.title.clone(), plan.cluster.name.clone());
        let (svc, detail) = (service.to_string(), format!("{service} on {on}"));
        let words = format!("Deploying {what} on {on}");
        let (lines, mut kept) = (self.progress.clone(), self.progress.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        kept.clear();
        drop(kept);
        self.job.start(&words, move || {
            // the card the panel showed is the approval; what the core says it is doing goes to the page's progress view
            let mut say = |l: &str| {
                let mut v = lines.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if v.len() < PROGRESS_KEPT {
                    v.push(l.to_string());
                }
            };
            api.apply(&plan, true, &mut say).map(|a| p::PlatformFinished { action: "platform.deploy".into(), words: if a.ready { format!("Deployed {svc} on {on}; it is ready.") } else { format!("Deployed {svc} on {on}; it is not ready yet: read again in a minute.") }, detail }).map_err(|e| format!("Deploying {svc} on {on} failed: {e}"))
        }).map_err(|e| e.to_string())?;
        Ok(format!("{words}: it takes a few minutes and the page says when it is done."))
    }

    fn take_progress(&self) -> Vec<String> {
        std::mem::take(&mut *self.progress.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn connect_existing(&self, address: &str, token: &str, cluster: Option<&str>, namespace: &str) -> Result<String, String> {
        self.env.need_admin()?;
        if token.trim().is_empty() {
            return Err("Type the access token the service made for you.".into());
        }
        let api = self.api().ok_or("The core did not answer: the platform services are not available on this machine.")?;
        let cref = match cluster {
            Some(id) => Some(iyakki_shared::platform_types::ClusterRef::of(&api.profile_by_id(id)?)),
            None => None,
        };
        let (addr, tok, ns) = (address.to_string(), token.to_string(), namespace.trim().to_string());
        self.job.start(&format!("Connecting {address}"), move || {
            let r = api.connect_existing(&addr, &tok, cref.as_ref(), &ns, true);
            drop(tok);
            r.map(|_| p::PlatformFinished { action: "platform.connect".into(), words: format!("Connected {addr}. IYAKKI installed nothing and removes nothing of it."), detail: addr.clone() })
        }).map_err(|e| e.to_string())?;
        Ok(format!("Connecting {address}: checking the address and the token."))
    }

    fn take_finished(&self) -> Option<Result<p::PlatformFinished, String>> {
        self.job.take().map(|r| r.and_then(|x| x))
    }

    fn remove(&self, name: &str, delete_data: bool) -> Result<String, String> {
        self.env.need_admin()?;
        let (api, inst) = self.backup_target(name).map_err(|e| e.replace("does not back it up", "does not remove it"))?;
        // the old page asked the person to type the instance id; the card the panel showed is the approval now and the id is the confirmation the core wants
        api.remove(&api.plan_remove(&inst, delete_data), name, true)?;
        self.states.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(name);
        Ok(if delete_data { format!("Removed {name}; its data was deleted.") } else { format!("Removed {name}; its data is kept.") })
    }
}

impl RealPlatform {
    /// The core's plan to deploy a service on a cluster of its list with the usual options, and the core; a refused cluster, a blocker and a cluster that
    /// still needs its registry are the refusal in words.
    fn deploy_plan(&self, service: &str, cluster: &str, options: &[(String, String)]) -> Result<(Arc<dyn iyakki_agent_api::PlatformApi>, iyakki_shared::platform_types::Plan), String> {
        self.env.need_admin()?;
        let api = self.api().ok_or("The core did not answer: the platform services are not available on this machine.")?;
        let listed = api.list_profiles();
        let Some(l) = listed.iter().find(|l| l.id == cluster) else { return Err(format!("There is no cluster {cluster}.")) };
        if let Some(r) = &l.refusal {
            return Err(r.clone());
        }
        let mut given = iyakki_shared::platform_types::Options::default();
        for (k, v) in options {
            given.set(k, v);
        }
        if !options.is_empty() {
            api.validate_options(service, &given)?;
        }
        let plan = api.plan(service, &l.profile, &given)?;
        if !plan.blockers.is_empty() {
            return Err(plan.blockers.join(" "));
        }
        if plan.needs_registry {
            return Err(format!("{} needs the in-cluster registry on {} first: set it up under Clusters, or use the usual Platform services screen.", plan.title, l.profile.name));
        }
        Ok((api, plan))
    }

    /// The core's plan to bring an instance IYAKKI installed to the newest version, backup first; a blocker of the plan is the refusal.
    fn upgrade_plan(&self, name: &str) -> Result<(Arc<dyn iyakki_agent_api::PlatformApi>, iyakki_shared::platform_types::UpgradePlan), String> {
        let (api, inst) = self.backup_target(name).map_err(|e| e.replace("does not back it up", "does not upgrade it"))?;
        let plan = api.plan_upgrade(&inst, None, true)?;
        if !plan.blockers.is_empty() {
            return Err(plan.blockers.join(" "));
        }
        Ok((api, plan))
    }

    /// The core's plan to connect one of the person's workspaces to a git service IYAKKI installed (the repository named after the workspace unless `repo` says
    /// otherwise, private, over HTTPS); a service the person connected, an unknown workspace and a blocker of the plan are the refusal in words.
    fn connect_plan(&self, instance: &str, workspace: &str, repo: &str) -> Result<(Arc<dyn iyakki_agent_api::PlatformApi>, iyakki_shared::platform_types::ConnectPlan), String> {
        self.env.need_admin()?;
        let (api, inst) = self.backup_target(instance).map_err(|e| e.replace("does not back it up", "has no repository of ours to connect to"))?;
        let Some(w) = WsRegistry::load(&api.dir(), &api.user()).ordered().into_iter().find(|w| w.name == workspace) else { return Err(format!("You have no workspace named {workspace}.")) };
        let ws = iyakki_shared::platform_types::WsInfo { name: w.name.clone(), root: w.root_path() };
        let opts = iyakki_shared::platform_types::ConnectOpts { repo: repo.to_string(), ..Default::default() };
        let plan = api.plan_connect(&inst, &ws, &opts)?;
        if !plan.blockers.is_empty() {
            return Err(plan.blockers.join(" "));
        }
        Ok((api, plan))
    }

    /// The core and the record of an instance IYAKKI installed; a service the cluster runs without a record, or one the person connected, is not ours to back up.
    fn backup_target(&self, name: &str) -> Result<(Arc<dyn iyakki_agent_api::PlatformApi>, iyakki_shared::platform_types::Installed), String> {
        let api = self.api().ok_or("The core did not answer: the platform services are not available on this machine.")?;
        let kept = self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).1.clone();
        let Some(inst) = installed::find(&api.dir(), &api.user(), name) else {
            if found_instances(kept, &[]).iter().any(|f| f.3.name == name) {
                return Err(format!("{name} is {}: IYAKKI does not back it up.", p::FOUND_UNMANAGED));
            }
            return Err(format!("No installed service is named {name}."));
        };
        if inst.connected {
            return Err(format!("{name} is an existing service you connected: IYAKKI installed nothing and does not back it up."));
        }
        Ok((api, inst))
    }
}
