//! The ports of the `cluster` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Clusters (dev cluster) and Fleet
//! pages ask of the machine, and an in-memory fake of each. The crate never touches the machine: the real implementation of each trait is the shell
//! adapter's (over the k3s dev service, the kubeconfig profiles, the workspace files, the vault and the fleet service), written by the merge owner.
//!
//! The ports carry plain values: the rows of the cluster list (title, line, chips) and of the fleet list are composed by the real port from the engine's types
//! and arrive here as text. The old pages' threads (the look at the cluster, a connection test, a download) are the port's workers: a panel starts a job with a
//! call and reads its answer on every heartbeat with [`DevClusterPort::poll`]; it never waits.

use std::sync::{Arc, Mutex};

/// What every page of the area asks: who the person is, the audit log, the clipboard.
pub trait AreaPort {
    /// The person is an administrator (the machine's own cluster and the fleet are changed by administrators only).
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
    /// Put text on the clipboard.
    fn copy(&self, text: &str);
}

/// The bits every fake shares: the role, the audit lines, the clipboard, a refusal that makes the next change fail and a busy line.
#[derive(Default)]
struct Base {
    not_admin: bool,
    audit: Vec<(String, String)>,
    clip: Vec<String>,
    refuse: Option<String>,
    busy: Option<String>,
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Base>>);

impl Shared {
    fn with<R>(&self, f: impl FnOnce(&mut Base) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    /// An audit line the engine behind the real port writes by itself (the fakes write it so a test can see a change was recorded).
    fn log(&self, action: &str, detail: &str) {
        self.with(|b| b.audit.push((action.to_string(), detail.to_string())));
    }
    /// `Err(why)` when a refusal was set (it is used up) or the engine is busy.
    fn gate(&self) -> Result<(), String> {
        self.with(|b| match (b.refuse.take(), &b.busy) {
            (Some(r), _) => Err(r),
            (None, Some(t)) => Err(t.clone()),
            _ => Ok(()),
        })
    }
}

macro_rules! fake_area {
    ($t:ident) => {
        impl AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.base.with(|b| !b.not_admin)
            }
            fn audit(&self, action: &str, detail: &str) {
                self.base.with(|b| b.audit.push((action.to_string(), detail.to_string())));
            }
            fn copy(&self, text: &str) {
                self.base.with(|b| b.clip.push(text.to_string()));
            }
        }
        impl $t {
            /// The person is not an administrator.
            pub fn set_admin(&self, admin: bool) {
                self.base.with(|b| b.not_admin = !admin);
            }
            /// The next change is refused with this reason.
            pub fn refuse_next(&self, why: &str) {
                self.base.with(|b| b.refuse = Some(why.to_string()));
            }
            /// The engine is busy: every change is refused with these words until `None`.
            pub fn set_busy(&self, text: Option<&str>) {
                self.base.with(|b| b.busy = text.map(str::to_string));
            }
            /// The audit lines `(action, detail)`.
            pub fn audit_log(&self) -> Vec<(String, String)> {
                self.base.with(|b| b.audit.clone())
            }
            /// What was put on the clipboard.
            pub fn clipboard(&self) -> Vec<String> {
                self.base.with(|b| b.clip.clone())
            }
        }
    };
}

// ---- Clusters (the dev cluster page) ---------------------------------------------------------------------------------------------------

/// What a row of the list is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A kubeconfig found on this machine (a file, this pod's service account).
    Cluster,
    /// A profile that holds a kubeconfig in a vault (its name).
    Vault(String),
    /// A cluster hidden in IYAKKI (never probed).
    Hidden,
}

/// One row: a cluster IYAKKI can find, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClusterRow {
    pub kind: RowKind,
    /// The kubeconfig path, or the vault reference.
    pub id: String,
    pub context: String,
    pub title: String,
    /// "server . node . version . from ...".
    pub sub: String,
    /// "reachable", "k3s", "remote", "in-cluster", "your default", "production-looking", "read-only", ...
    pub chips: Vec<String>,
    /// The line under the list for the chosen row: the last test, why the assistant only reads, or what to press.
    pub detail: String,
    /// The detail is a warning.
    pub detail_warn: bool,
    /// The file cannot be read by this person, with what to do (empty: it can).
    pub unreadable: String,
}

/// How this machine stands towards a cluster of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Situation {
    /// IYAKKI installed one and manages it.
    Managed,
    /// Another program manages a cluster here (what was found).
    Foreign(Vec<String>),
    /// A desktop window: IYAKKI never installs a cluster (what was found, if anything).
    Window(Vec<String>),
    /// None here; what stops one from being set up (empty: nothing).
    Free(Vec<String>),
}

/// The card about this machine's own cluster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub situation: Situation,
    /// `stopped`, `starting`, `running`, `stopping`, `failed`.
    pub state: String,
    pub backend: String,
    pub autostart: bool,
    pub fixed_ip: bool,
    pub offline: bool,
    /// The one line: version, node, pods, data, disk, restarts, the last exit.
    pub line: String,
}

/// What an approved plan does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanKind {
    Setup,
    Upgrade,
    Registry,
    Disconnect(String),
    Start,
    Stop,
    Restart,
}

/// A plan to read, then approve or cancel (nothing happens before).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub title: String,
    pub text: String,
    /// Why Approve is not offered (empty: it is).
    pub blocked: String,
    pub kind: PlanKind,
}

/// The answer of a job the port ran on its worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobDone {
    /// It finished: the sentence to show, or why it failed.
    Msg(Result<String, String>),
    /// It found a plan to show for approval.
    Plan(Plan),
}

/// The registry choice of a workspace (A in-cluster, B system, C existing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryChoice {
    /// `in-cluster`, `system` or `remote`.
    pub kind: String,
    pub host_port: String,
    pub https: bool,
    pub node_port: String,
}

pub trait DevClusterPort: AreaPort {
    /// Look through the places clusters can be, on the port's worker.
    fn scan(&self);
    fn scanning(&self) -> bool;
    fn clusters(&self) -> Vec<ClusterRow>;
    /// The names of the person's workspaces, in order.
    fn workspaces(&self) -> Vec<String>;
    /// The namespace writes go to for this workspace.
    fn namespace(&self, workspace: usize) -> String;
    /// The registry chosen for this workspace: "in the cluster (port 30500)".
    fn registry(&self, workspace: usize) -> Option<String>;
    /// The kubeconfig of the workspace's cluster, or the person's default (the id), if any.
    fn machine(&self) -> Machine;
    fn has_podman(&self) -> bool;
    fn has_engine(&self) -> bool;
    // jobs
    /// The title of the job that is running ("testing the connection"), if any.
    fn job(&self) -> Option<String>;
    fn poll(&self) -> Option<JobDone>;
    // the person's own choices
    fn test(&self, id: &str) -> Result<(), String>;
    fn set_default_me(&self, id: &str, context: &str) -> Result<String, String>;
    fn set_default_workspace(&self, workspace: usize, id: &str, context: &str) -> Result<String, String>;
    fn hide(&self, id: &str) -> Result<String, String>;
    fn show(&self, id: &str) -> Result<String, String>;
    /// The plan to disconnect from a cluster; `Err` when nothing of the person's points at it.
    fn disconnect_plan(&self, id: &str, title: &str) -> Result<Plan, String>;
    fn vault_add(&self, name: &str, entry: &str, system_vault: bool) -> Result<String, String>;
    fn vault_remove(&self, name: &str) -> Result<String, String>;
    // the registry of a workspace
    fn registry_plan(&self, workspace: usize, choice: &RegistryChoice) -> Result<(), String>;
    // the machine's own cluster (administrators)
    fn setup_plan(&self, podman: bool, registry: &str) -> Result<(), String>;
    fn upgrade_plan(&self) -> Result<(), String>;
    /// A plan for Start, Stop or Restart, or why it does not apply now.
    fn action_plan(&self, kind: &PlanKind) -> Result<Plan, String>;
    /// Run what an approved plan says (the work is the port's); the sentence says it began.
    fn approve(&self, plan: &Plan) -> Result<String, String>;
    /// Type the node's name to confirm.
    fn reset(&self, typed: &str) -> Result<String, String>;
    fn uninstall(&self, typed: &str) -> Result<String, String>;
    /// The name the person types to confirm a reset or an uninstall, and where the data lives.
    fn node_name(&self) -> String;
    fn logs(&self) -> Result<String, String>;
    /// Put the selected lines of the log in the person's copy slot (F-SDK-3702).
    fn copy_text(&self, _text: &str) {}
    fn toggle_autostart(&self) -> Result<String, String>;
    fn toggle_fixed_ip(&self) -> Result<String, String>;
    fn toggle_offline(&self) -> Result<String, String>;
    fn busy(&self) -> Option<String>;
}

struct DcState {
    rows: Vec<ClusterRow>,
    workspaces: Vec<String>,
    machine: Machine,
    scans: u32,
    scanning: bool,
    job: Option<String>,
    done: Option<JobDone>,
    podman: bool,
    default_me: Option<String>,
    default_ws: Vec<(String, String)>,
    hidden: Vec<String>,
    registry_plans: Vec<(usize, RegistryChoice)>,
    tests: Vec<String>,
    lookups: Vec<String>,
    approved: Vec<PlanKind>,
    logs: String,
    typed: Vec<(String, String)>,
    copied: Vec<String>,
}

impl Default for DcState {
    fn default() -> DcState {
        DcState {
            rows: Vec::new(),
            workspaces: vec!["shop".into(), "blog".into()],
            machine: Machine { situation: Situation::Free(Vec::new()), state: "stopped".into(), backend: "native k3s".into(), autostart: false, fixed_ip: false, offline: false, line: "not installed".into() },
            scans: 0,
            scanning: false,
            job: None,
            done: None,
            podman: false,
            default_me: None,
            default_ws: Vec::new(),
            hidden: Vec::new(),
            registry_plans: Vec::new(),
            tests: Vec::new(),
            lookups: Vec::new(),
            approved: Vec::new(),
            logs: "level=info msg=\"k3s is up\"\nlevel=error msg=\"etcd is slow\"".into(),
            typed: Vec::new(),
            copied: Vec::new(),
        }
    }
}

/// The in-memory clusters of the dev cluster page.
#[derive(Clone, Default)]
pub struct MemDevCluster {
    base: Shared,
    st: Arc<Mutex<DcState>>,
}
fake_area!(MemDevCluster);

impl MemDevCluster {
    pub fn new() -> MemDevCluster {
        MemDevCluster::default()
    }
    fn st(&self) -> std::sync::MutexGuard<'_, DcState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// What was put in the copy slot.
    pub fn copied(&self) -> Vec<String> {
        self.st().copied.clone()
    }
    pub fn put(&self, r: ClusterRow) {
        self.st().rows.push(r);
    }
    pub fn set_machine(&self, m: Machine) {
        self.st().machine = m;
    }
    pub fn set_podman(&self, p: bool) {
        self.st().podman = p;
    }
    /// The running job ends with this answer.
    pub fn finish_job(&self, done: JobDone) {
        let mut s = self.st();
        s.job = None;
        s.done = Some(done);
    }
    pub fn scans(&self) -> u32 {
        self.st().scans
    }
    pub fn finish_scan(&self) {
        self.st().scanning = false;
    }
    pub fn default_me(&self) -> Option<String> {
        self.st().default_me.clone()
    }
    pub fn default_workspaces(&self) -> Vec<(String, String)> {
        self.st().default_ws.clone()
    }
    pub fn hidden(&self) -> Vec<String> {
        self.st().hidden.clone()
    }
    pub fn tests(&self) -> Vec<String> {
        self.st().tests.clone()
    }
    pub fn lookups(&self) -> Vec<String> {
        self.st().lookups.clone()
    }
    pub fn approved(&self) -> Vec<PlanKind> {
        self.st().approved.clone()
    }
    pub fn registry_plans(&self) -> Vec<(usize, RegistryChoice)> {
        self.st().registry_plans.clone()
    }
    pub fn typed(&self) -> Vec<(String, String)> {
        self.st().typed.clone()
    }
    pub fn clusters_now(&self) -> Vec<ClusterRow> {
        self.st().rows.clone()
    }
    /// A typical file cluster for a test.
    pub fn local() -> ClusterRow {
        ClusterRow {
            kind: RowKind::Cluster,
            id: "/etc/rancher/k3s/k3s.yaml".into(),
            context: "default".into(),
            title: "k3s".into(),
            sub: "https://127.0.0.1:6443 \u{b7} node iyakki \u{b7} v1.31 \u{b7} from this machine's k3s".into(),
            chips: vec!["reachable".into(), "k3s".into()],
            detail: "Test the connection to check it.".into(),
            detail_warn: false,
            unreadable: String::new(),
        }
    }
    pub fn remote() -> ClusterRow {
        ClusterRow {
            kind: RowKind::Cluster,
            id: "/srv/kube/staging.yaml".into(),
            context: "staging".into(),
            title: "staging".into(),
            sub: "https://10.0.0.8:6443 \u{b7} v1.30 \u{b7} from KUBECONFIG".into(),
            chips: vec!["reachable".into(), "remote".into(), "production-looking".into(), "read-only".into()],
            detail: "The assistant only reads here: the name says \u{201c}prod\u{201d}.".into(),
            detail_warn: true,
            unreadable: String::new(),
        }
    }
    fn start_job(&self, title: &str) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        if let Some(j) = &s.job {
            return Err(format!("A job is still running: {j}."));
        }
        s.job = Some(title.to_string());
        Ok(())
    }
}

impl DevClusterPort for MemDevCluster {
    fn scan(&self) {
        let mut s = self.st();
        s.scans += 1;
        s.scanning = true;
    }
    fn scanning(&self) -> bool {
        self.st().scanning
    }
    fn clusters(&self) -> Vec<ClusterRow> {
        let s = self.st();
        s.rows
            .iter()
            .map(|r| {
                let mut r = r.clone();
                if s.default_me.as_deref() == Some(r.id.as_str()) {
                    r.chips.push("your default".into());
                }
                if let Some((ws, _)) = s.default_ws.iter().find(|(_, id)| *id == r.id) {
                    r.chips.push(format!("default for {ws}"));
                }
                if s.hidden.contains(&r.id) {
                    r.kind = RowKind::Hidden;
                    r.chips = vec!["hidden".into()];
                    r.sub = "hidden in IYAKKI: never probed, listed or used; the file itself is untouched".into();
                }
                r
            })
            .collect()
    }
    fn workspaces(&self) -> Vec<String> {
        self.st().workspaces.clone()
    }
    fn namespace(&self, workspace: usize) -> String {
        self.st().workspaces.get(workspace).cloned().unwrap_or_else(|| "default".into())
    }
    fn registry(&self, workspace: usize) -> Option<String> {
        let s = self.st();
        s.workspaces.get(workspace)?;
        Some(match s.registry_plans.iter().rev().find(|(w, _)| *w == workspace) {
            Some((_, c)) => format!("{} (planned)", c.kind),
            None => "none chosen".into(),
        })
    }
    fn machine(&self) -> Machine {
        self.st().machine.clone()
    }
    fn has_podman(&self) -> bool {
        self.st().podman
    }
    fn has_engine(&self) -> bool {
        self.st().podman
    }
    fn job(&self) -> Option<String> {
        self.st().job.clone()
    }
    fn poll(&self) -> Option<JobDone> {
        self.st().done.take()
    }
    fn test(&self, id: &str) -> Result<(), String> {
        self.start_job("testing the connection")?;
        self.base.log("devcluster.test", id);
        self.st().tests.push(id.to_string());
        Ok(())
    }
    fn set_default_me(&self, id: &str, _context: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let r = s.rows.iter().find(|r| r.id == id).ok_or("That cluster is gone.")?;
        if !r.unreadable.is_empty() {
            return Err(r.unreadable.clone());
        }
        let title = r.title.clone();
        s.default_me = Some(id.to_string());
        self.base.log("devcluster.default.user", id);
        Ok(format!("{title} is now your default cluster (every workspace of yours without its own choice uses it)."))
    }
    fn set_default_workspace(&self, workspace: usize, id: &str, _context: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        let ws = s.workspaces.get(workspace).cloned().ok_or("You have no workspace yet (the AI IDE makes them).")?;
        let title = s.rows.iter().find(|r| r.id == id).map(|r| r.title.clone()).ok_or("That cluster is gone.")?;
        s.default_ws.retain(|(w, _)| *w != ws);
        s.default_ws.push((ws.clone(), id.to_string()));
        self.base.log("devcluster.default.workspace", &format!("{ws} {id}"));
        Ok(format!("{title} is now the cluster of workspace {ws} (saved in its .iyakki/project.json)."))
    }
    fn hide(&self, id: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        if s.default_me.as_deref() == Some(id) {
            return Err("That is your default cluster. Choose another default, or Disconnect, before hiding it.".into());
        }
        s.hidden.push(id.to_string());
        self.base.log("devcluster.hide", id);
        Ok("Hidden in IYAKKI: it is not probed, listed or used by any tool. The kubeconfig file is untouched; show it again from its card.".into())
    }
    fn show(&self, id: &str) -> Result<String, String> {
        self.base.gate()?;
        self.st().hidden.retain(|h| h != id);
        self.base.log("devcluster.show", id);
        Ok("Shown again (the next look probes it).".into())
    }
    fn disconnect_plan(&self, id: &str, title: &str) -> Result<Plan, String> {
        let s = self.st();
        let mine = s.default_me.as_deref() == Some(id);
        let ws: Vec<&str> = s.default_ws.iter().filter(|(_, i)| i == id).map(|(w, _)| w.as_str()).collect();
        if !mine && ws.is_empty() {
            return Err("Nothing of yours points at this cluster, so there is nothing to disconnect.".into());
        }
        let text = format!("Disconnect from {title}\n\nThis forgets the choices that point at this cluster:\n{}{}\nNothing in the cluster and no kubeconfig file is changed.", if mine { "  - your default cluster\n" } else { "" }, ws.iter().map(|w| format!("  - the cluster of workspace {w}\n")).collect::<String>());
        Ok(Plan { title: "Disconnect: review, then approve".into(), text, blocked: String::new(), kind: PlanKind::Disconnect(id.to_string()) })
    }
    fn vault_add(&self, name: &str, entry: &str, system_vault: bool) -> Result<String, String> {
        self.base.gate()?;
        if name.trim().is_empty() || entry.trim().is_empty() {
            return Err("Give the profile a name and the vault entry.".into());
        }
        if entry == "missing" {
            return Err(format!("There is no entry named `{entry}` in {}. Add the kubeconfig text there first (Settings \u{2192} Vault).", if system_vault { "the system vault" } else { "your vault" }));
        }
        let prefix = if system_vault { "vault:" } else { "uvault:" };
        self.st().rows.push(ClusterRow {
            kind: RowKind::Vault(name.to_string()),
            id: format!("{prefix}{entry}"),
            context: String::new(),
            title: name.to_string(),
            sub: format!("{prefix}{entry} \u{b7} the kubeconfig stays in the vault; a 0600 temp file exists only while a command runs"),
            chips: vec!["not tested".into(), "vault".into()],
            detail: "Test the connection to check it.".into(),
            detail_warn: false,
            unreadable: String::new(),
        });
        self.base.log("devcluster.vault_profile.add", &format!("{name} {prefix}{entry}"));
        Ok(format!("Added the profile {name}. The kubeconfig stays in the vault; test it from its card."))
    }
    fn vault_remove(&self, name: &str) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.rows.retain(|r| r.kind != RowKind::Vault(name.to_string()));
        self.base.log("devcluster.vault_profile.remove", name);
        Ok(format!("Removed the profile {name} (the vault entry itself is kept)."))
    }
    fn registry_plan(&self, workspace: usize, choice: &RegistryChoice) -> Result<(), String> {
        self.start_job("planning the registry")?;
        if choice.kind == "remote" && choice.host_port.trim().is_empty() {
            self.st().job = None;
            return Err("Give the registry as host:port.".into());
        }
        self.base.log("devcluster.registry.plan", &format!("{} {}", choice.kind, self.namespace(workspace)));
        self.st().registry_plans.push((workspace, choice.clone()));
        Ok(())
    }
    fn setup_plan(&self, podman: bool, registry: &str) -> Result<(), String> {
        if podman && !self.has_podman() {
            return Err("podman is not installed on this machine, so the Podman variant is not available. The image needs the podman packages (docs/K3S-DEV.md); use the native variant.".into());
        }
        if registry == "system" && !self.has_engine() {
            return Err("The system registry (B) needs podman or docker, and neither is installed. Choose A or None.".into());
        }
        self.start_job("looking up the latest k3s release")?;
        self.base.log("devcluster.setup.lookup", if podman { "podman" } else { "native" });
        self.st().lookups.push(format!("setup {} {registry}", if podman { "podman" } else { "native" }));
        Ok(())
    }
    fn upgrade_plan(&self) -> Result<(), String> {
        if matches!(self.st().machine.situation, Situation::Free(_)) {
            return Err("IYAKKI has not installed a cluster here.".into());
        }
        self.start_job("looking for a newer k3s release")?;
        self.base.log("devcluster.upgrade.lookup", "");
        self.st().lookups.push("upgrade".into());
        Ok(())
    }
    fn action_plan(&self, kind: &PlanKind) -> Result<Plan, String> {
        let s = self.st();
        if !matches!(s.machine.situation, Situation::Managed) {
            return Err("IYAKKI has not installed a cluster here (Set up a local cluster first).".into());
        }
        let running = matches!(s.machine.state.as_str(), "starting" | "running" | "stopping");
        match kind {
            PlanKind::Start if running => Err("The cluster is already running.".into()),
            PlanKind::Stop if !matches!(s.machine.state.as_str(), "starting" | "running" | "failed") => Err("The cluster is not running.".into()),
            PlanKind::Start => Ok(Plan { title: "Start the dev cluster".into(), text: "Start the dev cluster\n\nThis runs the k3s server.\n\nIt is refused if another cluster exists on this machine. The first start takes a minute or two.".into(), blocked: String::new(), kind: kind.clone() }),
            PlanKind::Stop => Ok(Plan { title: "Stop the dev cluster".into(), text: "Stop the dev cluster\n\nSIGTERM goes to the k3s process group; after 30 seconds a process that is still there is killed. Everything the cluster stores stays; Start brings it back.".into(), blocked: String::new(), kind: kind.clone() }),
            _ => Ok(Plan { title: "Restart the dev cluster".into(), text: "Restart the dev cluster\n\nStops it as described under Stop, then starts it again. Workloads are interrupted for a minute or two.".into(), blocked: String::new(), kind: PlanKind::Restart }),
        }
    }
    fn approve(&self, plan: &Plan) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.approved.push(plan.kind.clone());
        match &plan.kind {
            PlanKind::Disconnect(id) => {
                if s.default_me.as_deref() == Some(id.as_str()) {
                    s.default_me = None;
                }
                s.default_ws.retain(|(_, i)| i != id);
                self.base.log("devcluster.disconnect", id);
                Ok("Disconnected.".into())
            }
            PlanKind::Start => {
                s.machine.state = "starting".into();
                self.base.log("devcluster.start", "");
                Ok("Starting. The first start takes a minute or two.".into())
            }
            PlanKind::Stop => {
                s.machine.state = "stopped".into();
                self.base.log("devcluster.stop", "");
                Ok("Stopped. It starts again with Start (or at the next start of IYAKKI when Autostart is on).".into())
            }
            PlanKind::Restart => {
                self.base.log("devcluster.restart", "");
                Ok("Restarting.".into())
            }
            PlanKind::Setup => {
                s.machine.situation = Situation::Managed;
                s.machine.state = "starting".into();
                self.base.log("devcluster.setup", "native");
                Ok("Installed native k3s and started it. The first start takes a minute or two; SYSTEM and this page show when the node is Ready. The registry is the next step.".into())
            }
            PlanKind::Upgrade => {
                self.base.log("devcluster.upgrade", "");
                Ok("Upgraded. The old program is kept as k3s.prev next to it.".into())
            }
            PlanKind::Registry => {
                self.base.log("devcluster.registry.apply", "");
                Ok("Registry option in-cluster: done.".into())
            }
        }
    }
    fn reset(&self, typed: &str) -> Result<String, String> {
        self.base.gate()?;
        if typed != self.node_name() {
            return Err(format!("Type {} exactly to confirm; nothing was changed.", self.node_name()));
        }
        self.st().typed.push(("reset".into(), typed.to_string()));
        self.base.log("devcluster.reset", "");
        Ok("Reset: the cluster's data folder is empty again; Start brings up a fresh cluster.".into())
    }
    fn uninstall(&self, typed: &str) -> Result<String, String> {
        self.base.gate()?;
        if typed != self.node_name() {
            return Err(format!("Type {} exactly to confirm; nothing was changed.", self.node_name()));
        }
        let mut s = self.st();
        s.typed.push(("uninstall".into(), typed.to_string()));
        s.machine.situation = Situation::Free(Vec::new());
        self.base.log("devcluster.uninstall", "");
        Ok("Uninstalled: the cluster and its folder are gone.".into())
    }
    fn node_name(&self) -> String {
        "iyakki-dev".into()
    }
    fn copy_text(&self, text: &str) {
        self.st().copied.push(text.to_string());
    }
    fn logs(&self) -> Result<String, String> {
        if !matches!(self.st().machine.situation, Situation::Managed) {
            return Err("IYAKKI has not installed a cluster here, so there is no log of its own.".into());
        }
        Ok(self.st().logs.clone())
    }
    fn toggle_autostart(&self) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.machine.autostart = !s.machine.autostart;
        self.base.log("devcluster.autostart", if s.machine.autostart { "on" } else { "off" });
        Ok(if s.machine.autostart { "Autostart is on: the cluster starts when IYAKKI starts.".into() } else { "Autostart is off: the cluster only starts when you press Start.".into() })
    }
    fn toggle_fixed_ip(&self) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.machine.fixed_ip = !s.machine.fixed_ip;
        self.base.log("devcluster.fixed_ip", if s.machine.fixed_ip { "on" } else { "off" });
        Ok(if s.machine.fixed_ip { "A fixed node address (experimental) is on: it is tried at the next start, and switched off again by itself if k3s refuses it.".into() } else { "The fixed node address is off: k3s uses the network address from the next start.".into() })
    }
    fn toggle_offline(&self) -> Result<String, String> {
        self.base.gate()?;
        let mut s = self.st();
        s.machine.offline = !s.machine.offline;
        self.base.log("devcluster.offline", if s.machine.offline { "on" } else { "off" });
        Ok(if s.machine.offline { "Offline is on: when this machine has no network at the next start, k3s gets a route that goes nowhere so that it can start. A real network is used whenever there is one.".into() } else { "Offline is off: k3s waits for a real network.".into() })
    }
    fn busy(&self) -> Option<String> {
        self.base.with(|b| b.busy.clone())
    }
}

// ---- Fleet ------------------------------------------------------------------------------------------------------------------------------

/// What a confirmed fleet card does (the same set as the assistant's `fleet_*` tools).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FleetAct {
    Create(String, String),
    Offer(String),
    Join(String, String, String),
    Approve(String),
    Refuse(String),
    Accept(String),
    Drop(String),
    Remove(String, String),
    Leave(String),
    Admin(String, String, bool),
    Mode(String),
    Trust(String, String, bool),
    Decide(String, bool),
    Tls(bool),
    Address(String, String, String),
    Relay(bool),
    Integrate(String, bool),
    Finalize(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    pub me: bool,
    pub admin: bool,
    pub trusted: bool,
    /// `tls`, `relay`, `tls-left` or empty (plain).
    pub transport: String,
    /// `this computer`, `up`, `lost`, `refused` or `not heard yet`.
    pub state: String,
    /// The numbers it shared at its last heartbeat ("disk 40%, load 0.3, memory 2 GB free"), if any.
    pub heartbeat: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FleetGroup {
    pub id: String,
    pub name: String,
    pub members: Vec<Member>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinOffer {
    pub code: String,
    pub short: String,
    pub expires_in: u64,
}

/// A computer that asks to join one of our fleets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinRequest {
    pub id: String,
    pub fleet: String,
    pub name: String,
    pub short: String,
    pub fingerprint: String,
}

/// Our request to join another computer's fleet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub ticket: String,
    pub addr: String,
    /// The offer to accept ("Join fleet workshop run by ...?"), once the other side approved.
    pub offer: Option<String>,
    pub state: String,
}

/// Work sent to us.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inbox {
    pub id: String,
    pub fleet: String,
    pub from_name: String,
    pub title: String,
    /// `waiting`, `accepted`, `declined`.
    pub state: String,
}

/// Work we sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outbox {
    pub id: String,
    pub fleet: String,
    pub to_name: String,
    pub title: String,
    pub state: String,
}

/// Everything the Fleet page draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FleetView {
    pub my_fingerprint: String,
    pub listening: Option<u16>,
    /// `ask`, `never` or `members`, and its words.
    pub accept: String,
    pub accept_label: String,
    pub tls: bool,
    /// Where this computer is reached through the relay; empty: the relay is off.
    pub relay: String,
    pub offers: Vec<JoinOffer>,
    pub fleets: Vec<FleetGroup>,
    pub requests: Vec<JoinRequest>,
    pub pending: Vec<Pending>,
    pub inbox: Vec<Inbox>,
    pub outbox: Vec<Outbox>,
}

pub trait FleetPort: AreaPort {
    /// The state of the fleet service, or why it cannot be read now (busy, locked).
    fn view(&self) -> Result<FleetView, String>;
    /// The words of an accept-work setting (`ask`, `never`, `members`).
    fn accept_label(&self, mode: &str) -> String;
    /// Run a confirmed card (the core asks as well: `fleet.join`, `fleet.manage`, `fleet.assign`, `fleet.receive`).
    fn act(&self, a: FleetAct) -> Result<String, String>;
}

#[derive(Default)]
struct FleetState {
    view: FleetView,
    acts: Vec<FleetAct>,
    error: Option<String>,
}

/// The in-memory fleet.
#[derive(Clone, Default)]
pub struct MemFleet {
    base: Shared,
    st: Arc<Mutex<FleetState>>,
}
fake_area!(MemFleet);

impl MemFleet {
    pub fn new() -> MemFleet {
        let m = MemFleet::default();
        m.st().view = FleetView { my_fingerprint: "AB12 CD34".into(), listening: None, accept: "ask".into(), accept_label: "ask me each time".into(), ..FleetView::default() };
        m
    }
    fn st(&self) -> std::sync::MutexGuard<'_, FleetState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// What the page shows.
    pub fn set_view(&self, v: FleetView) {
        self.st().view = v;
    }
    /// The service cannot be read: the page says why.
    pub fn set_error(&self, e: Option<&str>) {
        self.st().error = e.map(str::to_string);
    }
    pub fn acts(&self) -> Vec<FleetAct> {
        self.st().acts.clone()
    }
    /// A fleet of this computer and one other member.
    pub fn workshop() -> FleetView {
        FleetView {
            my_fingerprint: "AB12 CD34".into(),
            listening: Some(7671),
            accept: "ask".into(),
            accept_label: "ask me each time".into(),
            tls: false,
            relay: String::new(),
            offers: vec![JoinOffer { code: "123456789".into(), short: "workshop".into(), expires_in: 540 }],
            fleets: vec![FleetGroup {
                id: "f1".into(),
                name: "workshop".into(),
                members: vec![
                    Member { id: "m1".into(), name: "desk".into(), fingerprint: "AB12 CD34".into(), me: true, admin: true, trusted: false, transport: String::new(), state: "this computer".into(), heartbeat: None },
                    Member { id: "m2".into(), name: "laptop".into(), fingerprint: "EF56 7890".into(), me: false, admin: false, trusted: false, transport: "tls".into(), state: "up".into(), heartbeat: Some("disk 40%, load 0.3".into()) },
                ],
            }],
            requests: vec![JoinRequest { id: "r1".into(), fleet: "f1".into(), name: "tablet".into(), short: "workshop".into(), fingerprint: "1111 2222".into() }],
            pending: vec![Pending { ticket: "p1".into(), addr: "192.168.1.30:7671".into(), offer: Some("The fleet garage offers to take you in.".into()), state: "offer".into() }],
            inbox: vec![Inbox { id: "i1".into(), fleet: "f1".into(), from_name: "laptop".into(), title: "Run the tests".into(), state: "waiting".into() }],
            outbox: vec![Outbox { id: "o1".into(), fleet: "f1".into(), to_name: "laptop".into(), title: "Build the docs".into(), state: "waiting".into() }],
        }
    }
}

impl FleetPort for MemFleet {
    fn view(&self) -> Result<FleetView, String> {
        let s = self.st();
        match &s.error {
            Some(e) => Err(e.clone()),
            None => Ok(s.view.clone()),
        }
    }
    fn accept_label(&self, mode: &str) -> String {
        match mode {
            "never" => "accept no work".into(),
            "members" => "accept work from trusted members".into(),
            _ => "ask me each time".into(),
        }
    }
    fn act(&self, a: FleetAct) -> Result<String, String> {
        self.base.gate()?;
        self.st().acts.push(a.clone());
        // the audit names what was done, never its values (a join code or an address is not in it)
        self.base.log("fleet.act", format!("{a:?}").split('(').next().unwrap_or(""));
        Ok(match a {
            FleetAct::Create(f, _) => format!("Created the fleet {f}."),
            FleetAct::Mode(m) => format!("Work sent by other members: {}.", self.accept_label(&m)),
            FleetAct::Leave(_) => "Left the fleet.".into(),
            other => format!("Done: {other:?}."),
        })
    }
}

// ---- Cluster registry (F-SDK-3701, first slice) -----------------------------------------------------------------------------------------

/// One cluster of the registry as the page shows it. To remove the slice: delete this section, `registry.rs` and `registry_tests.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryRow {
    /// The stable id the port acts on.
    pub id: String,
    /// The name the person gave it.
    pub name: String,
    /// "this machine", "local" or "remote".
    pub kind: String,
    /// One line: where it stands ("running", "stopped", "unreachable: connection refused").
    pub status: String,
    /// The cluster every Kubernetes tool works against now.
    pub active: bool,
    /// A cluster IYAKKI starts and stops (not the machine's own, not a remote one).
    pub local: bool,
    /// A local cluster that starts by itself when the computer does.
    pub autostart: bool,
    /// F-SDK-9201: the GPU badge ("2 x RTX 4090"), when the cluster's nodes have one.
    pub gpu: Option<String>,
    /// F-SDK-9201: whether people who are not administrators see this cluster in their list.
    pub visible: bool,
}

/// The words every action the older ports do not offer answers with (F-SDK-9201): a port written before these actions refuses in words, it never pretends.
pub const NOT_OFFERED: &str = "This computer's registry does not offer that yet.";

/// The registry of the clusters an account can work against (the old `clusters_panel.rs`). The real port is the shell adapter's over the registry
/// file and the fleet API; every change is the port's to refuse in words (a busy file, a cluster that is not there).
pub trait RegistryPort: AreaPort {
    /// Every cluster this person sees, or why the registry cannot be read.
    fn rows(&self) -> Result<Vec<RegistryRow>, String>;
    /// Make it the active cluster (everyone may switch among the clusters they see).
    fn set_active(&self, id: &str) -> Result<(), String>;
    /// Start a local cluster with the computer, or not.
    fn set_autostart(&self, id: &str, on: bool) -> Result<(), String>;
    /// Remove a local cluster, keeping its data or deleting it.
    fn remove_local(&self, id: &str, delete_data: bool) -> Result<(), String>;
    /// Forget a remote profile (its vault entry stays: only the registry line goes).
    fn forget_remote(&self, id: &str) -> Result<(), String>;
    // ---- F-SDK-9201: the other actions of the old page. Each has a default that refuses in words so a port written earlier still compiles.
    /// Give a cluster another name (its id and data stay).
    fn rename(&self, _id: &str, _name: &str) -> Result<(), String> {
        Err(NOT_OFFERED.into())
    }
    /// Start (`true`) or stop (`false`) a local cluster.
    fn set_running(&self, _id: &str, _on: bool) -> Result<(), String> {
        Err(NOT_OFFERED.into())
    }
    /// Begin the connection test of a remote cluster on a worker; the answer is read with [`RegistryPort::test_result`].
    fn test_start(&self, _id: &str) -> Result<(), String> {
        Err(NOT_OFFERED.into())
    }
    /// The answer of the test begun with `test_start`: `None` while it is still running, then the words of the outcome (`Err` is an unreachable cluster).
    fn test_result(&self, _id: &str) -> Option<Result<String, String>> {
        None
    }
    /// Add a remote cluster by a kubeconfig path or a vault entry such as `uvault:gpu-kubeconfig`.
    fn add_remote(&self, _name: &str, _kubeconfig: &str) -> Result<(), String> {
        Err(NOT_OFFERED.into())
    }
    /// Add a local cluster (not set up yet: its program is downloaded and checked in a later step).
    fn add_local(&self, _name: &str) -> Result<(), String> {
        Err(NOT_OFFERED.into())
    }
    /// Show or hide a cluster for people who are not administrators.
    fn set_visible(&self, _id: &str, _on: bool) -> Result<(), String> {
        Err(NOT_OFFERED.into())
    }
    /// Advanced: raise the maximum of local clusters (`true`) or lower it again.
    fn set_advanced(&self, _on: bool) -> Result<(), String> {
        Err(NOT_OFFERED.into())
    }
    /// One line about a cluster: version, nodes ready and the last error.
    fn detail(&self, _id: &str) -> Result<String, String> {
        Err(NOT_OFFERED.into())
    }
}

#[derive(Default)]
struct RegistryState {
    rows: Vec<RegistryRow>,
    calls: Vec<String>,
    error: Option<String>,
    /// How many times each test was polled (the first poll has no answer yet).
    polls: std::collections::HashMap<String, u32>,
}

/// The in-memory registry: the machine's own cluster (active), a local one that is stopped and a remote one that cannot be reached.
#[derive(Clone, Default)]
pub struct MemRegistry {
    base: Shared,
    st: Arc<Mutex<RegistryState>>,
}
fake_area!(MemRegistry);

impl MemRegistry {
    pub fn new() -> MemRegistry {
        let m = MemRegistry::default();
        let row = |id: &str, name: &str, kind: &str, status: &str, active: bool, local: bool| RegistryRow { id: id.into(), name: name.into(), kind: kind.into(), status: status.into(), active, local, autostart: false, gpu: None, visible: true };
        m.st().rows = vec![row("this-machine", "This machine", "this machine", "running", true, false), row("lab", "Lab k3s", "local", "stopped", false, true), row("prod", "Prod", "remote", "unreachable: connection refused", false, false)];
        m
    }
    fn st(&self) -> std::sync::MutexGuard<'_, RegistryState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The registry cannot be read: the page says why.
    pub fn set_error(&self, e: Option<&str>) {
        self.st().error = e.map(str::to_string);
    }
    /// The GPU badge of a cluster (F-SDK-9201).
    pub fn set_gpu(&self, id: &str, gpu: Option<&str>) {
        if let Some(r) = self.st().rows.iter_mut().find(|r| r.id == id) {
            r.gpu = gpu.map(str::to_string);
        }
    }
    /// The id of the active cluster.
    pub fn active(&self) -> String {
        self.st().rows.iter().find(|r| r.active).map(|r| r.id.clone()).unwrap_or_default()
    }
    /// The changes the page asked for, in words ("autostart lab true", "remove lab keep", "forget prod").
    pub fn calls(&self) -> Vec<String> {
        self.st().calls.clone()
    }
}

impl RegistryPort for MemRegistry {
    fn rows(&self) -> Result<Vec<RegistryRow>, String> {
        let s = self.st();
        match &s.error {
            Some(e) => Err(e.clone()),
            None => Ok(s.rows.clone()),
        }
    }
    fn set_active(&self, id: &str) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        if !s.rows.iter().any(|r| r.id == id) {
            return Err("No such cluster.".into());
        }
        for r in s.rows.iter_mut() {
            r.active = r.id == id;
        }
        Ok(())
    }
    fn set_autostart(&self, id: &str, on: bool) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        let Some(r) = s.rows.iter_mut().find(|r| r.id == id) else { return Err("No such cluster.".into()) };
        r.autostart = on;
        s.calls.push(format!("autostart {id} {on}"));
        Ok(())
    }
    fn remove_local(&self, id: &str, delete_data: bool) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        s.rows.retain(|r| r.id != id);
        s.calls.push(format!("remove {id} {}", if delete_data { "delete" } else { "keep" }));
        Ok(())
    }
    fn forget_remote(&self, id: &str) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        s.rows.retain(|r| r.id != id);
        s.calls.push(format!("forget {id}"));
        Ok(())
    }
    fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        let Some(r) = s.rows.iter_mut().find(|r| r.id == id) else { return Err("No such cluster.".into()) };
        r.name = name.to_string();
        s.calls.push(format!("rename {id} {name}"));
        Ok(())
    }
    fn set_running(&self, id: &str, on: bool) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        let Some(r) = s.rows.iter_mut().find(|r| r.id == id) else { return Err("No such cluster.".into()) };
        r.status = if on { "running" } else { "stopped" }.into();
        s.calls.push(format!("{} {id}", if on { "start" } else { "stop" }));
        Ok(())
    }
    fn test_start(&self, id: &str) -> Result<(), String> {
        let mut s = self.st();
        if !s.rows.iter().any(|r| r.id == id) {
            return Err("No such cluster.".into());
        }
        s.polls.insert(id.to_string(), 0);
        s.calls.push(format!("test {id}"));
        Ok(())
    }
    fn test_result(&self, id: &str) -> Option<Result<String, String>> {
        let mut s = self.st();
        let n = s.polls.get_mut(id)?;
        *n += 1;
        if *n < 2 {
            return None;
        }
        let unreachable = s.rows.iter().find(|r| r.id == id).is_some_and(|r| r.status.starts_with("unreachable"));
        s.polls.remove(id);
        Some(if unreachable { Err("connection refused".into()) } else { Ok("reachable".into()) })
    }
    fn add_remote(&self, name: &str, kubeconfig: &str) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        s.rows.push(RegistryRow { id: name.into(), name: name.into(), kind: "remote".into(), status: "not tested yet".into(), active: false, local: false, autostart: false, gpu: None, visible: true });
        s.calls.push(format!("add-remote {name} {kubeconfig}"));
        Ok(())
    }
    fn add_local(&self, name: &str) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        s.rows.push(RegistryRow { id: name.into(), name: name.into(), kind: "local".into(), status: "not set up yet".into(), active: false, local: true, autostart: false, gpu: None, visible: true });
        s.calls.push(format!("add-local {name}"));
        Ok(())
    }
    fn set_visible(&self, id: &str, on: bool) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        let Some(r) = s.rows.iter_mut().find(|r| r.id == id) else { return Err("No such cluster.".into()) };
        r.visible = on;
        s.calls.push(format!("visible {id} {on}"));
        Ok(())
    }
    fn set_advanced(&self, on: bool) -> Result<(), String> {
        self.base.gate()?;
        self.st().calls.push(format!("advanced {on}"));
        Ok(())
    }
    fn detail(&self, id: &str) -> Result<String, String> {
        let s = self.st();
        let Some(r) = s.rows.iter().find(|r| r.id == id) else { return Err("No such cluster.".into()) };
        Ok(if r.status.starts_with("unreachable") { "unreachable \u{b7} version unknown \u{b7} 0 of 0 nodes ready \u{b7} last error: connection refused".to_string() } else { format!("{} \u{b7} version v1.30.2 \u{b7} 3 of 3 nodes ready \u{b7} last error: none", r.status) })
    }
}


// ---- Platform services (F-SDK-3701, second slice) ---------------------------------------------------------------------------------------

/// The state words of an instance the cluster runs that IYAKKI has no record of (KI-4026): the page names them and offers no start or stop for them.
pub const FOUND_UNMANAGED: &str = "found, not managed by IYAKKI";

/// One installed instance of a service as the page shows it. To remove the slice: delete this section, `platform.rs` and `platform_tests.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformInstance {
    /// The name the person gave the instance (the port acts on it).
    pub name: String,
    /// The name of the cluster it runs on.
    pub cluster: String,
    /// "running", "stopped" or "unreachable: ...".
    pub state: String,
    /// The address of its page, when it has one.
    pub url: Option<String>,
}

/// One service the platform can run, with what is installed of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformService {
    pub id: String,
    pub title: String,
    /// What it is for ("git hosting", "private store", ...).
    pub kind: String,
    pub description: String,
    pub instances: Vec<PlatformInstance>,
}

/// The platform services of the person (the old `platform_services.rs`, read side). The real port is the shell adapter's over the core's `PlatformApi` and the
/// installed-services file; every change is the port's to refuse in words (the core's approval, a cluster that does not answer).
pub trait PlatformPort: AreaPort {
    /// Every service with what is installed of it, or why the list cannot be read.
    fn services(&self) -> Result<Vec<PlatformService>, String>;
    /// Start (`true`) or stop (`false`) an installed instance by its name.
    fn set_running(&self, _name: &str, _on: bool) -> Result<(), String> {
        Err(NOT_OFFERED.into())
    }
    /// What a backup of an installed instance will do, in words (the card shows it), or why there is no backup of it.
    fn backup_preview(&self, _name: &str) -> Result<String, String> {
        Err(NOT_OFFERED.into())
    }
    /// Back up an installed instance (a copy of its data inside the cluster and one brought here); the words say where the copy is.
    fn backup(&self, _name: &str) -> Result<String, String> {
        Err(NOT_OFFERED.into())
    }
}

#[derive(Default)]
struct PlatformState {
    services: Vec<PlatformService>,
    calls: Vec<String>,
    error: Option<String>,
}

/// The in-memory platform: Gitea with one running instance, the private store with a stopped one and one service that is not installed.
#[derive(Clone, Default)]
pub struct MemPlatform {
    base: Shared,
    st: Arc<Mutex<PlatformState>>,
}
fake_area!(MemPlatform);

impl MemPlatform {
    pub fn new() -> MemPlatform {
        let m = MemPlatform::default();
        let inst = |n: &str, c: &str, s: &str, u: Option<&str>| PlatformInstance { name: n.into(), cluster: c.into(), state: s.into(), url: u.map(str::to_string) };
        let svc = |id: &str, t: &str, k: &str, d: &str, i: Vec<PlatformInstance>| PlatformService { id: id.into(), title: t.into(), kind: k.into(), description: d.into(), instances: i };
        m.st().services = vec![
            svc("gitea", "Gitea", "git hosting", "Your own git server with issues and pull requests.", vec![inst("gitea-main", "Lab k3s", "running", Some("http://lab.local:3000"))]),
            svc("registry", "Container registry", "image registry", "Keeps the container images of your builds.", vec![inst("registry-1", "This machine", "stopped", None)]),
            svc("store", "Private store", "app store", "Your own catalog of apps for your computers.", vec![]),
        ];
        m
    }
    fn st(&self) -> std::sync::MutexGuard<'_, PlatformState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The list cannot be read: the page says why.
    pub fn set_error(&self, e: Option<&str>) {
        self.st().error = e.map(str::to_string);
    }
    /// The changes the page asked for, in words ("stop gitea-main", "start registry-1").
    pub fn calls(&self) -> Vec<String> {
        self.st().calls.clone()
    }
}

impl PlatformPort for MemPlatform {
    fn services(&self) -> Result<Vec<PlatformService>, String> {
        let s = self.st();
        match &s.error {
            Some(e) => Err(e.clone()),
            None => Ok(s.services.clone()),
        }
    }
    fn set_running(&self, name: &str, on: bool) -> Result<(), String> {
        self.base.gate()?;
        let mut s = self.st();
        let Some(i) = s.services.iter_mut().flat_map(|x| x.instances.iter_mut()).find(|i| i.name == name) else { return Err(format!("No installed service is named {name}.")) };
        i.state = if on { "running".into() } else { "stopped".into() };
        s.calls.push(format!("{} {name}", if on { "start" } else { "stop" }));
        Ok(())
    }
    fn backup_preview(&self, name: &str) -> Result<String, String> {
        let s = self.st();
        if !s.services.iter().flat_map(|x| x.instances.iter()).any(|i| i.name == name) {
            return Err(format!("No installed service is named {name}."));
        }
        Ok(format!("A copy of its data is made inside the cluster and one copy is brought to this computer. {name} keeps running."))
    }
    fn backup(&self, name: &str) -> Result<String, String> {
        self.base.gate()?;
        self.backup_preview(name)?;
        self.st().calls.push(format!("backup {name}"));
        Ok(format!("Backed up {name}: /backups/{name}.tar in the cluster, and a copy here."))
    }
}
