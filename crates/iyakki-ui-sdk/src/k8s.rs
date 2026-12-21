//! The K8S port: what an SDK app needs to explore a cluster and nothing else. The app never runs `kubectl`, never reads a kubeconfig, a file or the clock (the core
//! rule): it asks the port, which knows the signed-in person, which cluster is chosen and what that person may see, and which answers at once. A slow cluster is the
//! port's business: it keeps the last list on screen and says so in [`Feed`]; the details of one object ([`Detail`]) come back as [`Load`] states that turn from
//! `Loading` to `Ready` or `Failed` while the app asks again about twice a second.
//!
//! The types are plain data of this module (the shell's port converts from the cluster model, `iyakki-k8s-model`), so the app and the in-memory port need no
//! other crate. [`MemK8s`] is the in-memory port for tests and the browser preview: two clusters, five kinds, a handful of objects; clones share one state, so a
//! test keeps a handle, hands the other to the app and changes what the cluster "holds" while the app runs. Every ask is recorded in `asked()`.
//!
//! The read side: clusters and the switcher, namespaces, kinds, the table of objects, and the Summary, YAML, Events and Logs of one object. The changes
//! (restart, scale, delete, cordon, apply) are the second half of the trait ([`Change`], [`ChangeCard`], [`Allow`], [`RunState`]): the app asks the port to plan one,
//! shows the card in a dialog and only a yes runs it; every method has a default that refuses in words, so a port that cannot change anything stays read-only.
//! Row F-SDK-1122 adds the rest of what the usual screen has: port-forwards ([`FwdRow`], [`FwdAsk`]: the person's words are read by [`parse_forward`], the port starts,
//! lists and stops them and the core asks first), the shell in a pod through the SDK's `TerminalView` ([`K8sPort::terminal`], [`K8sPort::pod_session`]), the Related and
//! Instances tabs ([`RelRow`], [`Instances`]) and the reveal of a secret's values ([`K8sPort::reveal`], asked, audited by name). Launch cloud mode and the cluster's own
//! page are not in the SDK app (row F-SDK-1122 says why).

use std::cell::RefCell;
use std::rc::Rc;

/// The most lines of YAML or log the app keeps and draws.
pub const MAX_LINES: usize = 5000;

/// How a cluster of the switcher stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClusterState {
    Running,
    /// Starting, with the reason it waits when there is one.
    Starting(String),
    Stopped,
    NotSet,
    Failed(String),
    /// Not known (a cluster that is only a kubeconfig entry).
    Unknown,
}

impl ClusterState {
    pub fn label(&self) -> &str {
        match self {
            ClusterState::Running => "Running",
            ClusterState::Starting(w) if w.is_empty() => "Starting",
            ClusterState::Starting(_) => "Waiting for the network",
            ClusterState::Stopped => "Stopped",
            ClusterState::NotSet => "Not set up",
            ClusterState::Failed(_) => "Failed",
            ClusterState::Unknown => "",
        }
    }
}

/// One cluster of the switcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClusterRow {
    /// What the port knows it by (`managed`, `profile:<name>`).
    pub key: String,
    pub label: String,
    /// `cluster "gpu-box" (remote)`: what a confirmation and an audit line say.
    pub phrase: String,
    pub state: ClusterState,
    pub current: bool,
}

/// One kind of object the person can list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindRow {
    /// `pods`, `deployments` ... (the resource name).
    pub id: String,
    pub label: String,
    pub namespaced: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NsRow {
    pub name: String,
    pub phase: String,
    pub pods: usize,
    pub failing: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Namespaces {
    pub rows: Vec<NsRow>,
    /// The pod counts are real (false: this account may not list the pods of every namespace).
    pub pods_known: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Good,
    Warn,
    Bad,
    Idle,
}

/// One column of the table of objects: its title, its share of the width and how early a narrow pane drops it (0: never).
#[derive(Clone, Debug, PartialEq)]
pub struct ColSpec {
    pub title: String,
    pub weight: f32,
    pub prio: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResRow {
    pub name: String,
    pub ns: String,
    pub cells: Vec<String>,
    pub health: Health,
    /// An Event of type Warning.
    pub warn: bool,
}

impl ResRow {
    /// The id of the row (`namespace/name`, or the name alone for a cluster-wide object).
    pub fn id(&self) -> String {
        if self.ns.is_empty() {
            self.name.clone()
        } else {
            format!("{}/{}", self.ns, self.name)
        }
    }
}

/// How the list on screen stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feed {
    /// Nothing came back yet.
    Loading,
    Ready,
    /// The refresh is failing and the list on screen is the last good one, with the sentence to show.
    Stale(String),
    /// The cluster cannot be asked (not running, not reachable, not allowed): the sentence to show.
    Failed(String),
}

/// The table of one kind in one scope.
#[derive(Clone, Debug, PartialEq)]
pub struct ResTable {
    /// `Pods`.
    pub kind: String,
    pub columns: Vec<ColSpec>,
    pub rows: Vec<ResRow>,
    /// `12 pods, 2 failing` (what the list says about itself).
    pub count_line: String,
    pub feed: Feed,
}

impl ResTable {
    pub fn empty(kind: &str, feed: Feed) -> ResTable {
        ResTable { kind: kind.into(), columns: Vec::new(), rows: Vec::new(), count_line: String::new(), feed }
    }
}

/// One object: its kind (the resource name), namespace (empty when cluster-wide) and name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjKey {
    pub kind: String,
    pub ns: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Summary,
    Yaml,
    Events,
    Logs,
    /// The objects this one owns, is owned by or selects.
    Related,
    /// The instances of a custom resource definition.
    Instances,
}

/// One answer that may still be on its way.
#[derive(Clone, Debug, PartialEq)]
pub enum Load<T> {
    /// Not asked (the tab is not open).
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventLine {
    pub kind: String,
    pub reason: String,
    pub message: String,
    pub age: String,
    pub count: i64,
}

/// Which logs of a pod are wanted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogAsk {
    /// A container of the pod (empty: the pod's first).
    pub container: String,
    pub previous: bool,
    /// How many lines from the end.
    pub tail: usize,
}

impl LogAsk {
    pub const TAILS: [usize; 3] = [100, 500, 2000];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    /// The object's facts in order (`Status`, `Node`, `Images` ...).
    pub summary: Load<Vec<(String, String)>>,
    /// The object as YAML, one line each (a secret's values are masked).
    pub yaml: Load<Vec<String>>,
    pub events: Load<Vec<EventLine>>,
    /// Log lines, oldest first.
    pub logs: Load<Vec<String>>,
    /// The containers of a pod.
    pub containers: Vec<String>,
    /// Objects that belong with this one (owner, pods of a deployment, the service that selects a pod ...).
    pub related: Load<Vec<RelRow>>,
    /// The instances of a custom resource definition.
    pub instances: Load<Instances>,
    /// The YAML shows a secret's real values (the person asked and said yes); false: masked.
    pub revealed: bool,
}

impl Detail {
    pub fn idle() -> Detail {
        Detail { summary: Load::Idle, yaml: Load::Idle, events: Load::Idle, logs: Load::Idle, containers: Vec::new(), related: Load::Idle, instances: Load::Idle, revealed: false }
    }
}

/// One object related to the open one: how (`Owner`, `Pods`, `Service`), which kind (the resource name), where, its name and a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelRow {
    pub relation: String,
    pub kind: String,
    pub namespace: String,
    pub name: String,
    pub note: String,
}

/// One instance of a custom resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstRow {
    pub name: String,
    pub namespace: String,
    pub age: String,
    pub status: String,
}

/// The instances of one custom resource definition; `total` is how many the cluster has (more than the rows when the port cut the list).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instances {
    pub crd: String,
    pub rows: Vec<InstRow>,
    pub total: usize,
}

/// One port-forward that runs: `127.0.0.1:local` goes to `target` (`svc/web`) of a namespace, port `remote`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FwdRow {
    pub id: u32,
    pub namespace: String,
    pub target: String,
    pub remote: u16,
    pub local: u16,
}

impl FwdRow {
    pub fn line(&self) -> String {
        format!("#{} 127.0.0.1:{} -> {}/{}:{}", self.id, self.local, self.namespace, self.target, self.remote)
    }
}

/// A forward to start: `kind` is `pod`, `svc` or `deployment`; `local` None lets the core choose a free port. The cluster is the chosen one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FwdAsk {
    pub namespace: String,
    pub kind: String,
    pub name: String,
    pub remote: u16,
    pub local: Option<u16>,
}

fn fwd_kind(word: &str) -> Option<&'static str> {
    match word.to_ascii_lowercase().as_str() {
        "pod" | "pods" | "po" => Some("pod"),
        "service" | "services" | "svc" => Some("svc"),
        "deployment" | "deployments" | "deploy" => Some("deployment"),
        _ => None,
    }
}

fn fwd_port(s: &str) -> Result<u16, String> {
    s.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| format!("`{s}` is not a port (1 to 65535)"))
}

/// What the person typed for a forward: `kind/name remote`, `kind/name local:remote` or `kind/name remote local`. Returns (kind, name, remote, local).
pub fn parse_forward(text: &str) -> Result<(String, String, u16, Option<u16>), String> {
    let mut words = text.split_whitespace();
    let obj = words.next().ok_or("type what to forward to, such as `svc/web 80`")?;
    let (k, name) = obj.split_once('/').ok_or("name the object as kind/name, such as `svc/web` or `pod/web-1`")?;
    let kind = fwd_kind(k).ok_or("the kind is pod, svc or deployment")?;
    if name.is_empty() {
        return Err("the object has no name after the slash".into());
    }
    let first = words.next().ok_or("add the port on the object, such as `svc/web 80`")?;
    let (remote, mut local) = match first.split_once(':') {
        Some((l, r)) => (fwd_port(r)?, Some(fwd_port(l)?)),
        None => (fwd_port(first)?, None),
    };
    if let Some(third) = words.next() {
        if local.is_some() {
            return Err("give the local port once: `18080:80` or `80 18080`".into());
        }
        local = Some(fwd_port(third)?);
    }
    if words.next().is_some() {
        return Err("that is more than an object, a port and a local port".into());
    }
    Ok((kind.to_string(), name.to_string(), remote, local))
}

/// One change of a cluster the person can ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Roll the pods of a deployment, stateful set or daemon set.
    Restart,
    /// Scale to this many replicas (`plan_change` with any number says the current one on the card).
    Scale(u32),
    DeletePod,
    Cordon,
    Uncordon,
    /// Delete the object (the card asks for its name typed).
    Delete,
    /// Apply a YAML manifest from a file of the person's files (a path); the object key is not used.
    Apply(String),
}

impl Change {
    /// The name the audit log and the chat tool use.
    pub fn id(&self) -> &'static str {
        match self {
            Change::Restart => "restart",
            Change::Scale(_) => "scale",
            Change::DeletePod => "delete_pod",
            Change::Cordon => "cordon",
            Change::Uncordon => "uncordon",
            Change::Delete => "delete",
            Change::Apply(_) => "apply",
        }
    }

    /// The changes the buttons of one kind of object offer, in order.
    pub fn for_kind(kind: &str) -> Vec<Change> {
        match kind {
            "deployments" | "statefulsets" => vec![Change::Restart, Change::Scale(1), Change::Delete],
            "daemonsets" => vec![Change::Restart, Change::Delete],
            "replicasets" => vec![Change::Scale(1), Change::Delete],
            "pods" => vec![Change::DeletePod],
            "nodes" => vec![Change::Cordon, Change::Uncordon],
            "namespaces" | "events" | "customresourcedefinitions" | "crds" => Vec::new(),
            _ => vec![Change::Delete],
        }
    }

    /// The button's words.
    pub fn label(&self) -> &'static str {
        match self {
            Change::Restart => "Restart",
            Change::Scale(_) => "Scale",
            Change::DeletePod => "Delete pod",
            Change::Cordon => "Cordon",
            Change::Uncordon => "Uncordon",
            Change::Delete => "Delete",
            Change::Apply(_) => "Apply YAML",
        }
    }
}

/// What the person is asked before a change: the title, what will happen in plain words, and what the person must do to say yes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeCard {
    pub title: String,
    /// What happens (several lines; for an apply one line for each object).
    pub warning: String,
    /// The name the person must type to confirm (a delete), or none for a plain yes.
    pub type_name: Option<String>,
    /// A scale asks for the number of replicas: the current one.
    pub replicas: Option<u32>,
    /// The words of the yes button (`Restart`, `Delete`).
    pub yes: String,
    /// The yes is destructive (drawn in the error colour, and Cancel is the safe default).
    pub danger: bool,
    /// The cluster the change is for (`cluster "gpu-box" (remote)`).
    pub cluster: String,
}

/// The "Allow changes" switch of the chosen cluster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allow {
    pub on: bool,
    /// Why the switch cannot be turned on here (not an administrator, a cluster that looks like production, a port that cannot change).
    pub blocked: Option<String>,
}

/// How the last change stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunState {
    Idle,
    Running { title: String, lines: Vec<String> },
    /// Finished: the title, the one-line result or the reason it failed, and the output lines.
    Done { title: String, result: Result<String, String>, lines: Vec<String> },
}

/// F-SDK-2100: one route of a cloud launch: a host name that goes to a service of the tenant's namespace, plain or over https with a certificate given by name.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CloudRoute {
    pub host: String,
    pub service: String,
    pub port: u16,
    /// https: TLS ends at the router with `cert`; else plain http and `cert` is empty.
    pub https: bool,
    /// The name of a Secret made from the person's certificate files, or of a vault entry (`cert_vault`). Never the certificate itself.
    pub cert: String,
    pub cert_vault: bool,
}

/// The most routes one launch takes.
pub const MAX_CLOUD_ROUTES: usize = 12;

impl CloudRoute {
    /// The words of the route as the preview says them.
    pub fn words(&self) -> String {
        let how = if self.https { format!("https with the certificate {} ({})", self.cert, if self.cert_vault { "a vault entry" } else { "a Secret" }) } else { "http".to_string() };
        format!("Route {} to {}:{} over {how}.", self.host, self.service, self.port)
    }
}

fn host_like(h: &str) -> bool {
    let body = h.strip_prefix("*.").unwrap_or(h);
    body.contains('.') && body.len() <= 253 && body.split('.').all(|l| !l.is_empty() && l.len() <= 63 && l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !l.starts_with('-') && !l.ends_with('-'))
}

/// The routes typed one to a line: `host service port`, then for https `https certificate-name` and optionally `vault` (the name is a vault entry, else a Secret). A sentence
/// that says what is wrong with the first line that cannot work. A certificate is a name, never pasted text.
pub fn parse_cloud_routes(text: &str) -> Result<Vec<CloudRoute>, String> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if out.len() >= MAX_CLOUD_ROUTES {
            return Err(format!("A launch takes {MAX_CLOUD_ROUTES} routes at most."));
        }
        let t: Vec<&str> = line.split_whitespace().collect();
        if t.len() < 3 {
            return Err("Write each route as host, service and port, such as: app.example.org iyakki 8080.".into());
        }
        let host = t[0].to_ascii_lowercase();
        if !host_like(&host) {
            return Err("The host is a name such as app.example.org (or *.example.org).".into());
        }
        let service = t[1];
        if service.is_empty() || service.len() > 63 || !service.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
            return Err("The service is the name of a service of the tenant, such as iyakki.".into());
        }
        let port: u16 = match t[2].parse() {
            Ok(p) if p >= 1 => p,
            _ => return Err("The port is a number from 1 to 65535.".into()),
        };
        let mut r = CloudRoute { host, service: service.to_string(), port, ..CloudRoute::default() };
        match t.get(3).copied() {
            None | Some("http") => {}
            Some("https") => {
                let Some(cert) = t.get(4).copied() else { return Err("An https route needs a certificate: write the name of the Secret or the vault entry after https.".into()) };
                if cert.len() > 200 || cert.contains("BEGIN") || !cert.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')) {
                    return Err("The certificate is given by name (a Secret or a vault entry), not pasted here.".into());
                }
                r.https = true;
                r.cert = cert.to_string();
                r.cert_vault = t.get(5).copied() == Some("vault");
            }
            Some(_) => return Err("After the port write https and the certificate name, or nothing.".into()),
        }
        out.push(r);
    }
    Ok(out)
}

/// F-SDK-2100: what the Launch cloud mode card asks for.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CloudSpec {
    /// The tenant's name (lower case letters, digits and `-`).
    pub tenant: String,
    /// The image the cluster runs; empty: the port's default.
    pub image: String,
    /// 0 no vault service, 1 a remote vault service (its address in `vault_url`), 2 one made in this cluster.
    pub vault: u8,
    pub vault_url: String,
    /// `host:port/repo:tag` to push the image to first; empty: the image is already where the cluster reads it.
    pub push_to: String,
    /// The routes the launch makes (host names that go to services of the tenant); none: only the tenant itself.
    pub routes: Vec<CloudRoute>,
}

/// F-SDK-2100: what launching would do, in words, and what stops it. Nothing is sent to the cluster to make it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CloudPlan {
    /// The preview, one line each: exactly what would be applied.
    pub lines: Vec<String>,
    /// What stops the launch; empty: it can go.
    pub blockers: Vec<String>,
}

/// F-SDK-2100: how the launch stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloudRun {
    Idle,
    Running { lines: Vec<String> },
    Done { result: Result<(), String>, lines: Vec<String> },
}

pub trait K8sPort {
    /// The clusters this person may use, and which one is chosen.
    fn clusters(&mut self) -> Vec<ClusterRow>;
    /// Choose a cluster by its key (the person's choice is kept per cluster: namespace, kind).
    fn select_cluster(&mut self, key: &str) -> Result<(), String>;
    /// Start the managed cluster of this computer (refuses in words when it cannot).
    fn start_cluster(&mut self) -> Result<(), String>;
    /// Hand the cluster `key` to the AI IDE as its active cluster (the core writes the choice to the registry with the role check and an audit line);
    /// the answer is the sentence to say. The app asks the person first. A port that cannot refuses in words.
    fn use_in_ide(&mut self, _key: &str) -> Result<String, String> {
        Err("This computer cannot hand a cluster to the AI IDE from here.".into())
    }
    /// The kinds of object that can be listed.
    fn kinds(&mut self) -> Vec<KindRow>;
    /// The namespaces of the chosen cluster with their pod counts.
    fn namespaces(&mut self) -> Namespaces;
    /// The namespace (empty: all) and kind (resource name) now chosen.
    fn view(&mut self) -> (String, String);
    /// Choose the namespace (empty: all) and kind; the table follows.
    fn set_view(&mut self, namespace: &str, kind: &str);
    /// The table now, at once (the last good one while a refresh runs or fails).
    fn table(&mut self) -> ResTable;
    /// Ask the cluster again now.
    fn refresh(&mut self);
    /// The parts of one object that the open tab needs; starts what is not there yet and returns what is.
    fn detail(&mut self, key: &ObjKey, tab: Tab, logs: &LogAsk) -> Detail;

    // ---- the changes (every method refuses in words by default: a port that cannot change a cluster stays read-only)
    /// The "Allow changes" switch of the chosen cluster.
    fn allow(&mut self) -> Allow {
        Allow { on: false, blocked: Some("Changes are not available here.".into()) }
    }
    /// Turn the switch of the chosen cluster on or off (refuses with the reason when it is blocked).
    fn set_allow(&mut self, _on: bool) -> Result<(), String> {
        Err("Changes are not available here.".into())
    }
    /// Check a change and say what it would do. Nothing is sent to the cluster.
    fn plan_change(&mut self, _key: &ObjKey, _change: &Change) -> Result<ChangeCard, String> {
        Err("Changes are not available here.".into())
    }
    /// Run a change the person said yes to. `typed` is what was typed for a card that asks for the name. Returns at once; [`K8sPort::run_state`] tells how it goes.
    fn run_change(&mut self, _key: &ObjKey, _change: &Change, _typed: &str) -> Result<(), String> {
        Err("Changes are not available here.".into())
    }
    /// How the last change stands.
    fn run_state(&mut self) -> RunState {
        RunState::Idle
    }

    // ---- F-SDK-2100: Launch cloud mode on the chosen cluster (each refuses in words by default; the person is asked before launch)
    /// The image a cloud tenant runs unless the person names another.
    fn cloud_default_image(&mut self) -> String {
        String::new()
    }
    /// What launching would do and what blocks it. Nothing is sent to the cluster.
    fn cloud_preview(&mut self, _spec: &CloudSpec) -> Result<CloudPlan, String> {
        Err("Cloud mode is not available here.".into())
    }
    /// Apply exactly what [`K8sPort::cloud_preview`] shows (administrators only; behind the cluster's Allow changes switch). Returns at once; [`K8sPort::cloud_state`] tells how it goes.
    fn cloud_launch(&mut self, _spec: &CloudSpec) -> Result<(), String> {
        Err("Cloud mode is not available here.".into())
    }
    fn cloud_state(&mut self) -> CloudRun {
        CloudRun::Idle
    }

    // ---- port-forwards, the shell in a pod and the secret's values (row F-SDK-1122); each refuses in words by default
    /// The forwards that run now (all of this person's).
    fn forwards(&mut self) -> Vec<FwdRow> {
        Vec::new()
    }
    /// Start a forward to an object of the chosen cluster. The core asks the person first (the card of the capability `k8s.portforward`); the answer is the running forward.
    fn start_forward(&mut self, _ask: &FwdAsk) -> Result<FwdRow, String> {
        Err("Port-forwards are not available here.".into())
    }
    /// Stop a forward; false when it was already gone.
    fn stop_forward(&mut self, _id: u32) -> bool {
        false
    }
    /// A terminal for the shell in a pod: the host's own terminal port (the core asks the person before anything runs). None: this host has none.
    fn terminal(&mut self) -> Option<Box<dyn crate::terminal::TerminalPort>> {
        None
    }
    /// The pod session of a pod of the chosen cluster (the cluster's kubeconfig and context are the port's business), or the sentence that says why not.
    fn pod_session(&mut self, _key: &ObjKey, _container: &str) -> Result<crate::terminal::PodSession, String> {
        Err("A shell in a pod is not available here.".into())
    }
    /// The YAML of a secret with its values shown. Only after the person said yes; the port writes an audit line with the name and never the values.
    fn reveal(&mut self, _key: &ObjKey) -> Result<Vec<String>, String> {
        Err("Showing a secret's values is not available here.".into())
    }
    /// Mask the secret again (the next read of the object is masked).
    fn hide(&mut self, _key: &ObjKey) {}
}

// ------------------------------------------------------------------------------------------------ the in-memory port

struct Cl {
    row: ClusterRow,
    namespace: String,
    kind: String,
}

struct Inner {
    clusters: Vec<Cl>,
    down: Option<String>,
    asked: Vec<String>,
    /// How many `detail` asks still answer `Loading` before the answer comes (tests the poll).
    slow: u32,
    extra: usize,
    /// "Allow changes" per cluster key, and whether the person is an administrator.
    allowed: Vec<String>,
    admin: bool,
    /// The cluster handed to the AI IDE.
    ide: Option<String>,
    run: RunState,
    /// How many `run_state` asks still answer `Running` before the result (tests the poll).
    run_slow: u32,
    /// F-SDK-2100: the cloud launch that runs or ran, and how many `cloud_state` asks still answer `Running`.
    cloud: CloudRun,
    cloud_slow: u32,
    /// The files an apply can read (path, text).
    files: Vec<(String, String)>,
    /// The next change fails with this sentence.
    fail_next: Option<String>,
    /// The forwards that run, the next id, and why forwards are refused (None: they are allowed).
    fwds: Vec<FwdRow>,
    next_fwd: u32,
    fwd_refused: Option<String>,
    /// The secrets (`ns/name`) whose values are shown now.
    revealed: Vec<String>,
    /// The terminal and the shell in a pod are available.
    shell: bool,
    /// More instances of the demo definition, and how many rows the port keeps of them (the rest are only counted).
    extra_inst: usize,
    cut_inst: Option<usize>,
}

/// The in-memory port. Clones share one state.
#[derive(Clone)]
pub struct MemK8s(Rc<RefCell<Inner>>);

const DEMO_PODS: [(&str, &str, &str, &str, &str); 5] = [
    ("web-6d8f9c7b5-abcde", "default", "1/1", "Running", "0"),
    ("web-6d8f9c7b5-fghij", "default", "1/1", "Running", "2"),
    ("db-0", "data", "1/1", "Running", "0"),
    ("api-7c9d4f8b6-klmno", "kube-system", "0/1", "CrashLoopBackOff", "14"),
    ("batch-28391", "data", "0/1", "Completed", "0"),
];

fn health_of(status: &str) -> Health {
    match status {
        "Running" | "Active" | "Ready" => Health::Good,
        "Completed" => Health::Idle,
        "CrashLoopBackOff" | "Failed" | "ImagePullBackOff" => Health::Bad,
        _ => Health::Warn,
    }
}

impl MemK8s {
    /// Two clusters: the managed one (running, chosen) and a remote one.
    pub fn demo() -> MemK8s {
        let cl = |key: &str, label: &str, phrase: &str, state: ClusterState, current: bool| Cl { row: ClusterRow { key: key.into(), label: label.into(), phrase: phrase.into(), state, current }, namespace: String::new(), kind: "pods".into() };
        MemK8s(Rc::new(RefCell::new(Inner {
            clusters: vec![cl("managed", "Dev cluster (managed k3s)", "cluster \"dev\" (local)", ClusterState::Running, true), cl("profile:gpu-box", "gpu-box", "cluster \"gpu-box\" (remote)", ClusterState::Unknown, false)],
            down: None,
            asked: Vec::new(),
            slow: 0,
            extra: 0,
            allowed: Vec::new(),
            admin: true,
            ide: None,
            run: RunState::Idle,
            run_slow: 0,
            cloud: CloudRun::Idle,
            cloud_slow: 0,
            files: Vec::new(),
            fail_next: None,
            fwds: Vec::new(),
            next_fwd: 1,
            fwd_refused: None,
            revealed: Vec::new(),
            shell: true,
            extra_inst: 0,
            cut_inst: None,
        })))
    }

    /// F-SDK-2100 test helper: no cluster at all (the switcher then says what to do).
    pub fn set_no_clusters(&self) {
        self.0.borrow_mut().clusters.clear();
    }

    /// The person is (not) an administrator: only an administrator can turn changes on.
    pub fn set_admin(&self, on: bool) {
        self.0.borrow_mut().admin = on;
    }

    /// The cluster key last handed to the AI IDE, if any.
    pub fn ide_cluster(&self) -> Option<String> {
        self.0.borrow().ide.clone()
    }

    /// A file of the person's files an apply can read.
    pub fn add_file(&self, path: &str, text: &str) {
        self.0.borrow_mut().files.push((path.into(), text.into()));
    }

    /// Forwards are refused with this sentence (the core said no, or the cluster has no kubeconfig file).
    pub fn refuse_forwards(&self, why: Option<&str>) {
        self.0.borrow_mut().fwd_refused = why.map(String::from);
    }

    /// `n` more instances of the demo definition (`inst-0` ...): a long list to scroll.
    pub fn add_instances(&self, n: usize) {
        self.0.borrow_mut().extra_inst = n;
    }

    /// The port keeps only the first `n` instance rows and counts the rest.
    pub fn cut_instances_to(&self, n: usize) {
        self.0.borrow_mut().cut_inst = Some(n);
    }

    /// The host has no terminal (the shell in a pod is not offered).
    pub fn set_shell(&self, on: bool) {
        self.0.borrow_mut().shell = on;
    }

    /// A forward that already runs (what another screen started).
    pub fn add_forward(&self, namespace: &str, target: &str, remote: u16, local: u16) -> u32 {
        let mut s = self.0.borrow_mut();
        let id = s.next_fwd;
        s.next_fwd += 1;
        s.fwds.push(FwdRow { id, namespace: namespace.into(), target: target.into(), remote, local });
        id
    }

    /// The next change fails with this sentence.
    pub fn fail_next(&self, why: &str) {
        self.0.borrow_mut().fail_next = Some(why.into());
    }

    /// The next change runs for `n` asks of `run_state` before it is done.
    pub fn set_run_slow(&self, n: u32) {
        self.0.borrow_mut().run_slow = n;
    }

    /// The cluster cannot be asked: the table says why.
    /// The state the cluster `key` reads now (a test stops or starts the managed cluster while the screen is open).
    pub fn set_cluster_state(&self, key: &str, state: ClusterState) {
        if let Some(c) = self.0.borrow_mut().clusters.iter_mut().find(|c| c.row.key == key) {
            c.row.state = state;
        }
    }

    pub fn set_down(&self, why: Option<&str>) {
        self.0.borrow_mut().down = why.map(String::from);
    }

    /// The next `n` detail asks answer `Loading`.
    pub fn set_slow(&self, n: u32) {
        self.0.borrow_mut().slow = n;
    }

    /// Every call the app made that the cluster would have felt, in order (`list pods default`, `detail pods default/web`, `logs ...`, `select ...`).
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }

    fn cur(&self) -> usize {
        self.0.borrow().clusters.iter().position(|c| c.row.current).unwrap_or(0)
    }

    /// `n` more pods in `default` (`pod-0` ...): a long list to scroll.
    pub fn add_pods(&self, n: usize) {
        self.0.borrow_mut().extra = n;
    }

    fn pod_row(p: &(&str, &str, &str, &str, &str)) -> ResRow {
        ResRow { name: p.0.into(), ns: p.1.into(), cells: vec![p.0.into(), p.2.into(), p.3.into(), p.4.into(), "3d".into()], health: health_of(p.3), warn: false }
    }

    fn rows_of(kind: &str, ns: &str) -> Vec<ResRow> {
        let keep = |r: &ResRow| ns.is_empty() || r.ns == ns;
        let rows: Vec<ResRow> = match kind {
            "pods" => DEMO_PODS.iter().map(Self::pod_row).collect(),
            "deployments" => vec![
                ResRow { name: "web".into(), ns: "default".into(), cells: vec!["web".into(), "2/2".into(), "2".into(), "2".into(), "3d".into()], health: Health::Good, warn: false },
                ResRow { name: "db".into(), ns: "data".into(), cells: vec!["db".into(), "1/1".into(), "1".into(), "1".into(), "9d".into()], health: Health::Good, warn: false },
            ],
            "services" => vec![ResRow { name: "web".into(), ns: "default".into(), cells: vec!["web".into(), "ClusterIP".into(), "10.43.0.12".into(), "80/TCP".into(), "—".into(), "3d".into()], health: Health::Good, warn: false }],
            "secrets" => vec![ResRow { name: "db-password".into(), ns: "data".into(), cells: vec!["db-password".into(), "Opaque".into(), "1".into(), "9d".into()], health: Health::Idle, warn: false }],
            "customresourcedefinitions" => vec![ResRow { name: "widgets.example.org".into(), ns: String::new(), cells: vec!["widgets.example.org".into(), "2d".into()], health: Health::Idle, warn: false }],
            "nodes" => vec![ResRow { name: "dev-node".into(), ns: String::new(), cells: vec!["dev-node".into(), "Ready".into(), "control-plane".into(), "v1.30".into(), "8".into(), "15.6Gi".into(), "12%".into(), "40%".into(), "20d".into()], health: Health::Good, warn: false }],
            _ => Vec::new(),
        };
        let mut rows: Vec<ResRow> = rows.into_iter().filter(keep).collect();
        // all namespaces: the table has a Namespace column after the name
        if ns.is_empty() && kind != "nodes" && kind != "customresourcedefinitions" {
            for r in &mut rows {
                let n = r.ns.clone();
                r.cells.insert(1, n);
            }
        }
        rows
    }

    fn columns_of(kind: &str, with_ns: bool) -> Vec<ColSpec> {
        let c = |t: &str, w: f32, p: u8| ColSpec { title: t.into(), weight: w, prio: p };
        let mut v = match kind {
            "pods" => vec![c("Name", 0.34, 0), c("Ready", 0.1, 1), c("Status", 0.2, 0), c("Restarts", 0.1, 2), c("Age", 0.1, 1)],
            "deployments" => vec![c("Name", 0.34, 0), c("Ready", 0.14, 0), c("Up-to-date", 0.16, 2), c("Available", 0.16, 1), c("Age", 0.12, 1)],
            "services" => vec![c("Name", 0.22, 0), c("Type", 0.12, 1), c("Cluster IP", 0.15, 2), c("Ports", 0.2, 1), c("External", 0.2, 3), c("Age", 0.08, 1)],
            "secrets" => vec![c("Name", 0.5, 0), c("Type", 0.28, 1), c("Keys", 0.1, 1), c("Age", 0.1, 1)],
            "customresourcedefinitions" => vec![c("Name", 0.8, 0), c("Age", 0.2, 1)],
            _ => vec![c("Name", 0.2, 0), c("Status", 0.12, 0), c("Roles", 0.14, 2), c("Version", 0.12, 3), c("CPU", 0.07, 1), c("Memory", 0.09, 1), c("CPU use", 0.09, 2), c("Mem use", 0.09, 2), c("Age", 0.06, 3)],
        };
        if with_ns && kind != "nodes" && kind != "customresourcedefinitions" {
            v.insert(1, c("Namespace", 0.14, 1));
        }
        v
    }

    fn label_of(kind: &str) -> &'static str {
        match kind {
            "pods" => "Pods",
            "deployments" => "Deployments",
            "services" => "Services",
            "secrets" => "Secrets",
            "customresourcedefinitions" => "Custom resources",
            _ => "Nodes",
        }
    }
}

impl K8sPort for MemK8s {
    fn clusters(&mut self) -> Vec<ClusterRow> {
        self.0.borrow().clusters.iter().map(|c| c.row.clone()).collect()
    }

    fn select_cluster(&mut self, key: &str) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        if !s.clusters.iter().any(|c| c.row.key == key) {
            return Err(format!("There is no cluster {key}."));
        }
        for c in &mut s.clusters {
            c.row.current = c.row.key == key;
        }
        s.asked.push(format!("select {key}"));
        Ok(())
    }

    fn use_in_ide(&mut self, key: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        if !s.admin {
            return Err("Only an administrator can hand a cluster to the AI IDE.".into());
        }
        let Some(phrase) = s.clusters.iter().find(|c| c.row.key == key).map(|c| c.row.phrase.clone()) else {
            return Err(format!("There is no cluster {key}."));
        };
        s.asked.push(format!("use in ide {key}"));
        s.ide = Some(key.to_string());
        Ok(format!("The AI IDE now uses {phrase}."))
    }

    fn start_cluster(&mut self) -> Result<(), String> {
        self.0.borrow_mut().asked.push("start".into());
        Ok(())
    }

    fn kinds(&mut self) -> Vec<KindRow> {
        [("pods", true), ("deployments", true), ("services", true), ("secrets", true), ("nodes", false), ("customresourcedefinitions", false)].iter().map(|(id, ns)| KindRow { id: (*id).into(), label: Self::label_of(id).into(), namespaced: *ns }).collect()
    }

    fn namespaces(&mut self) -> Namespaces {
        let mut rows: Vec<NsRow> = Vec::new();
        for p in DEMO_PODS.iter() {
            let bad = health_of(p.3) == Health::Bad;
            match rows.iter_mut().find(|r| r.name == p.1) {
                Some(r) => {
                    r.pods += 1;
                    r.failing += usize::from(bad);
                }
                None => rows.push(NsRow { name: p.1.into(), phase: "Active".into(), pods: 1, failing: usize::from(bad) }),
            }
        }
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Namespaces { rows, pods_known: true }
    }

    fn view(&mut self) -> (String, String) {
        let i = self.cur();
        let s = self.0.borrow();
        // F-SDK-2100: with no cluster at all there is no namespace or kind to show
        match s.clusters.get(i) {
            Some(c) => (c.namespace.clone(), c.kind.clone()),
            None => (String::new(), "pods".into()),
        }
    }

    fn set_view(&mut self, namespace: &str, kind: &str) {
        let i = self.cur();
        let mut s = self.0.borrow_mut();
        // F-SDK-2100: with no cluster there is nothing to remember the view for
        if let Some(c) = s.clusters.get_mut(i) {
            c.namespace = namespace.into();
            c.kind = kind.into();
        }
    }

    fn table(&mut self) -> ResTable {
        let (ns, kind) = self.view();
        let label = Self::label_of(&kind);
        let mut s = self.0.borrow_mut();
        if let Some(why) = s.down.clone() {
            return ResTable::empty(label, Feed::Failed(why));
        }
        s.asked.push(format!("list {kind} {}", if ns.is_empty() { "all" } else { ns.as_str() }));
        let extra = s.extra;
        drop(s);
        let mut rows = Self::rows_of(&kind, &ns);
        if kind == "pods" && (ns.is_empty() || ns == "default") {
            rows.extend((0..extra).map(|i| {
                let mut cells = vec![format!("pod-{i}"), "1/1".into(), "Running".into(), "0".into(), "1d".into()];
                if ns.is_empty() {
                    cells.insert(1, "default".into());
                }
                ResRow { name: format!("pod-{i}"), ns: "default".into(), cells, health: Health::Good, warn: false }
            }));
        }
        let count_line = format!("{} {}", rows.len(), label.to_lowercase());
        ResTable { kind: label.into(), columns: Self::columns_of(&kind, ns.is_empty()), rows, count_line, feed: Feed::Ready }
    }

    fn refresh(&mut self) {
        self.0.borrow_mut().asked.push("refresh".into());
    }

    fn detail(&mut self, key: &ObjKey, tab: Tab, logs: &LogAsk) -> Detail {
        let mut s = self.0.borrow_mut();
        if s.slow > 0 {
            s.slow -= 1;
            let mut d = Detail::idle();
            d.summary = Load::Loading;
            return d;
        }
        if let Some(why) = s.down.clone() {
            let mut d = Detail::idle();
            d.summary = Load::Failed(why);
            return d;
        }
        s.asked.push(format!("detail {} {}/{}", key.kind, key.ns, key.name));
        let mut d = Detail::idle();
        let shown = s.revealed.contains(&format!("{}/{}", key.ns, key.name));
        d.revealed = shown;
        let facts = vec![("Name".to_string(), key.name.clone()), ("Namespace".to_string(), key.ns.clone()), ("Status".to_string(), "Running".to_string()), ("Node".to_string(), "dev-node".to_string())];
        d.summary = Load::Ready(facts);
        if key.kind == "pods" {
            d.containers = vec!["app".into(), "sidecar".into()];
        }
        match tab {
            Tab::Summary => {}
            Tab::Yaml => {
                let masked = key.kind == "secrets";
                let mut y = vec!["apiVersion: v1".to_string(), format!("kind: {}", if masked { "Secret" } else { "Pod" }), "metadata:".into(), format!("  name: {}", key.name), format!("  namespace: {}", key.ns)];
                if masked {
                    y.push("data:".into());
                    y.push(if shown { "  password: hunter2".to_string() } else { "  password: \u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}".to_string() });
                } else {
                    y.push(format!("  note: {}", "a long line of words that does not fit a narrow pane and so goes on in the next row ".repeat(3).trim_end()));
                    y.extend(["  labels:".to_string(), "    app: web".to_string(), "    tier: front".to_string()]);
                    y.push("spec:".into());
                    for i in 0..200 {
                        y.push(format!("  field{i}: value{i}"));
                    }
                }
                d.yaml = Load::Ready(y);
            }
            Tab::Related => {
                d.related = Load::Ready(match key.kind.as_str() {
                    "pods" => vec![RelRow { relation: "Owner".into(), kind: "deployments".into(), namespace: key.ns.clone(), name: "web".into(), note: "recreates this pod if it goes away".into() }, RelRow { relation: "Service".into(), kind: "services".into(), namespace: key.ns.clone(), name: "web".into(), note: "selects this pod".into() }],
                    "deployments" => vec![RelRow { relation: "Pods".into(), kind: "pods".into(), namespace: key.ns.clone(), name: "web-6d8f9c7b5-abcde".into(), note: "Running".into() }],
                    _ => Vec::new(),
                });
            }
            Tab::Instances => {
                d.instances = if key.kind == "customresourcedefinitions" {
                    let mut rows = vec![InstRow { name: "gear".into(), namespace: "default".into(), age: "2d".into(), status: "Ready".into() }, InstRow { name: "spring".into(), namespace: "data".into(), age: "1d".into(), status: "Not ready: Pending".into() }];
                    rows.extend((0..s.extra_inst).map(|i| InstRow { name: format!("inst-{i}"), namespace: "default".into(), age: "1h".into(), status: "Ready".into() }));
                    let total = rows.len();
                    if let Some(n) = s.cut_inst {
                        rows.truncate(n);
                    }
                    Load::Ready(Instances { crd: key.name.clone(), rows, total })
                } else {
                    Load::Failed("Instances are for custom resource definitions.".into())
                };
            }
            Tab::Events => d.events = Load::Ready(vec![EventLine { kind: "Normal".into(), reason: "Scheduled".into(), message: format!("Successfully assigned {} to dev-node", key.name), age: "3d".into(), count: 1 }, EventLine { kind: "Warning".into(), reason: "BackOff".into(), message: "Back-off restarting failed container".into(), age: "5m".into(), count: 14 }]),
            Tab::Logs => {
                let c = if logs.container.is_empty() { "app" } else { logs.container.as_str() };
                let total = logs.tail.min(400);
                d.logs = Load::Ready((0..total).map(|i| format!("2031-01-01T10:00:{:02}Z [{c}] line {i}{}", i % 60, if logs.previous { " (previous)" } else { "" })).collect());
                s.asked.push(format!("logs {}/{} {c} previous={} tail={}", key.ns, key.name, logs.previous, logs.tail));
            }
        }
        d
    }

    fn allow(&mut self) -> Allow {
        // F-SDK-2100: with no cluster nothing can be changed
        if self.0.borrow().clusters.is_empty() {
            return Allow { on: false, blocked: Some("There is no cluster to change.".into()) };
        }
        let i = self.cur();
        let s = self.0.borrow();
        let key = s.clusters[i].row.key.clone();
        if !s.admin {
            return Allow { on: false, blocked: Some("Only administrators can change things in a cluster".into()) };
        }
        if s.clusters[i].row.label.to_lowercase().contains("prod") {
            return Allow { on: false, blocked: Some(format!("\"{}\" looks like production, so this screen only reads from it", s.clusters[i].row.label)) };
        }
        Allow { on: s.allowed.contains(&key), blocked: None }
    }

    fn set_allow(&mut self, on: bool) -> Result<(), String> {
        if on {
            if let Some(why) = self.allow().blocked {
                return Err(why);
            }
        }
        if self.0.borrow().clusters.is_empty() {
            return Err("There is no cluster to change.".into());
        }
        let i = self.cur();
        let mut s = self.0.borrow_mut();
        let key = s.clusters[i].row.key.clone();
        s.allowed.retain(|k| *k != key);
        if on {
            s.allowed.push(key.clone());
        }
        s.asked.push(format!("allow {key} {on}"));
        Ok(())
    }

    fn plan_change(&mut self, key: &ObjKey, change: &Change) -> Result<ChangeCard, String> {
        if !self.allow().on {
            return Err("Turn on Allow changes first.".into());
        }
        let cluster = self.0.borrow().clusters[self.cur()].row.phrase.clone();
        let target = format!("{} {}", key.kind.trim_end_matches('s'), key.name);
        let card = |title: String, warning: &str, type_name: Option<String>, replicas: Option<u32>, yes: &str, danger: bool| ChangeCard { title, warning: warning.into(), type_name, replicas, yes: yes.into(), danger, cluster: cluster.clone() };
        match change {
            Change::Restart => Ok(card(format!("Restart {target}"), "The pods are replaced one after another with new ones. Traffic keeps flowing while that happens.", None, None, "Restart", false)),
            Change::Scale(_) => Ok(card(format!("Scale {target}"), "The number of pods changes to the number you choose.", None, Some(2), "Scale", false)),
            Change::DeletePod => Ok(card(format!("Delete pod {}", key.name), "The pod stops. Its controller creates a new one at once, so this restarts it.", None, None, "Delete pod", true)),
            Change::Cordon => Ok(card(format!("Cordon node {}", key.name), "No new pods are placed on this node. Pods already on it keep running.", None, None, "Cordon", false)),
            Change::Uncordon => Ok(card(format!("Uncordon node {}", key.name), "The node accepts new pods again.", None, None, "Uncordon", false)),
            Change::Delete => Ok(card(format!("Delete {target}"), "It is removed from the cluster. This cannot be undone, and anything that depends on it stops working.", Some(key.name.clone()), None, "Delete", true)),
            Change::Apply(path) => {
                let text = self.0.borrow().files.iter().find(|f| f.0 == *path).map(|f| f.1.clone()).ok_or_else(|| format!("The file {path} could not be read."))?;
                let kinds: Vec<String> = text.lines().filter_map(|l| l.strip_prefix("kind:")).map(|k| format!("\u{2022} {}", k.trim())).collect();
                if kinds.is_empty() {
                    return Err("That file is not a manifest: it names no kind.".into());
                }
                let title = format!("Apply a manifest ({} object{})", kinds.len(), if kinds.len() == 1 { "" } else { "s" });
                Ok(card(title, &format!("The cluster checks it with a dry run first and nothing is changed if that fails.\n{}", kinds.join("\n")), None, None, "Apply", false))
            }
        }
    }

    fn run_change(&mut self, key: &ObjKey, change: &Change, typed: &str) -> Result<(), String> {
        let card = self.plan_change(key, change)?;
        if let Some(n) = &card.type_name {
            if typed.trim() != n {
                return Err("Type the name exactly as shown to confirm.".into());
            }
        }
        let mut s = self.0.borrow_mut();
        let what = match change {
            Change::Scale(n) => format!("scale {}/{}/{} {n}", key.kind, key.ns, key.name),
            Change::Apply(p) => format!("apply {p}"),
            c => format!("{} {}/{}/{}", c.id(), key.kind, key.ns, key.name),
        };
        s.asked.push(what.clone());
        let lines = vec![format!("$ kubectl {what}")];
        s.run = match s.fail_next.take() {
            Some(why) => RunState::Done { title: card.title, result: Err(why), lines },
            None if s.run_slow > 0 => RunState::Running { title: card.title, lines },
            None => RunState::Done { title: card.title.clone(), result: Ok(format!("{} done.", card.title)), lines },
        };
        Ok(())
    }

    fn cloud_default_image(&mut self) -> String {
        "registry.example.org/iyakki:cloud".into()
    }

    fn cloud_preview(&mut self, spec: &CloudSpec) -> Result<CloudPlan, String> {
        if self.0.borrow().clusters.is_empty() {
            return Err("There is no cluster to launch on.".into());
        }
        let cl = self.cur();
        let s = self.0.borrow();
        let on = s.clusters[cl].row.label.clone();
        let mut plan = CloudPlan::default();
        let t = spec.tenant.trim();
        if t.len() < 2 || t.len() > 30 || !t.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') || t.starts_with('-') || t.ends_with('-') {
            plan.blockers.push("The tenant name is 2 to 30 lower case letters, digits and -, not at either end.".into());
        }
        if !s.admin {
            plan.blockers.push("Only administrators can launch cloud mode.".into());
        } else if !s.allowed.contains(&s.clusters[cl].row.key) {
            plan.blockers.push("Turn on Allow changes for this cluster first.".into());
        }
        if spec.vault == 1 && !spec.vault_url.trim().starts_with("https://") {
            plan.blockers.push("A remote vault is an https:// address.".into());
        }
        plan.lines.push(format!("Tenant {t} on {on}."));
        plan.lines.push(format!("Image {}.", if spec.image.trim().is_empty() { "registry.example.org/iyakki:cloud (the default)" } else { spec.image.trim() }));
        plan.lines.push(match spec.vault {
            0 => "No vault service: the vaults stay on the tenant's volume.".to_string(),
            1 => format!("A remote vault service at {}.", spec.vault_url.trim()),
            _ => "A vault service made in this cluster.".to_string(),
        });
        if !spec.push_to.trim().is_empty() {
            plan.lines.push(format!("Push the image to {} first.", spec.push_to.trim()));
        }
        for r in &spec.routes {
            plan.lines.push(r.words());
        }
        let hosts: Vec<&str> = spec.routes.iter().map(|r| r.host.as_str()).collect();
        if let Some(d) = hosts.iter().enumerate().find(|(i, h)| hosts[..*i].contains(h)) {
            plan.blockers.push(format!("The host {} has two routes.", d.1));
        }
        plan.lines.push("Apply: namespace, volume, deployment and service of the tenant.".into());
        Ok(plan)
    }

    fn cloud_launch(&mut self, spec: &CloudSpec) -> Result<(), String> {
        let plan = self.cloud_preview(spec)?;
        if !plan.blockers.is_empty() {
            return Err(plan.blockers[0].clone());
        }
        let mut s = self.0.borrow_mut();
        s.asked.push(if spec.routes.is_empty() { format!("cloud launch {}", spec.tenant.trim()) } else { format!("cloud launch {} routes={}", spec.tenant.trim(), spec.routes.len()) });
        let lines = vec![format!("$ kubectl apply -f tenant-{}.yaml", spec.tenant.trim())];
        if s.fail_next.is_some() {
            let why = s.fail_next.take().unwrap_or_default();
            s.cloud = CloudRun::Done { result: Err(why), lines };
        } else if s.run_slow > 0 {
            s.cloud_slow = s.run_slow;
            s.cloud = CloudRun::Running { lines };
        } else {
            s.cloud = CloudRun::Done { result: Ok(()), lines };
        }
        Ok(())
    }

    fn cloud_state(&mut self) -> CloudRun {
        let mut s = self.0.borrow_mut();
        if s.cloud_slow > 0 {
            s.cloud_slow -= 1;
            if s.cloud_slow == 0 {
                if let CloudRun::Running { lines } = s.cloud.clone() {
                    s.cloud = CloudRun::Done { result: Ok(()), lines };
                }
            }
        }
        s.cloud.clone()
    }

    fn run_state(&mut self) -> RunState {
        let mut s = self.0.borrow_mut();
        if s.run_slow > 0 {
            s.run_slow -= 1;
            if s.run_slow == 0 {
                if let RunState::Running { title, lines } = s.run.clone() {
                    s.run = RunState::Done { title: title.clone(), result: Ok(format!("{title} done.")), lines };
                }
            }
        }
        s.run.clone()
    }

    fn forwards(&mut self) -> Vec<FwdRow> {
        self.0.borrow().fwds.clone()
    }

    fn start_forward(&mut self, ask: &FwdAsk) -> Result<FwdRow, String> {
        let mut s = self.0.borrow_mut();
        if let Some(why) = s.fwd_refused.clone() {
            return Err(why);
        }
        if ask.namespace.is_empty() {
            return Err("Pick one namespace first: a forward goes to one namespace.".into());
        }
        let id = s.next_fwd;
        s.next_fwd += 1;
        let row = FwdRow { id, namespace: ask.namespace.clone(), target: format!("{}/{}", ask.kind, ask.name), remote: ask.remote, local: ask.local.unwrap_or(40_000 + id as u16) };
        s.asked.push(format!("forward {} {}:{}", row.target, row.local, row.remote));
        s.fwds.push(row.clone());
        Ok(row)
    }

    fn stop_forward(&mut self, id: u32) -> bool {
        let mut s = self.0.borrow_mut();
        let n = s.fwds.len();
        s.fwds.retain(|f| f.id != id);
        let gone = s.fwds.len() < n;
        if gone {
            s.asked.push(format!("stop forward {id}"));
        }
        gone
    }

    fn terminal(&mut self) -> Option<Box<dyn crate::terminal::TerminalPort>> {
        self.0.borrow().shell.then(|| Box::new(crate::terminal::MemTerminal::new()) as Box<dyn crate::terminal::TerminalPort>)
    }

    fn pod_session(&mut self, key: &ObjKey, container: &str) -> Result<crate::terminal::PodSession, String> {
        if key.kind != "pods" {
            return Err("A shell opens in a pod: open a pod first.".into());
        }
        self.0.borrow_mut().asked.push(format!("shell {}/{} {container}", key.ns, key.name));
        Ok(crate::terminal::PodSession { namespace: key.ns.clone(), pod: key.name.clone(), container: container.into(), ..Default::default() })
    }

    fn reveal(&mut self, key: &ObjKey) -> Result<Vec<String>, String> {
        if key.kind != "secrets" {
            return Err("Only a secret has values to show.".into());
        }
        let mut s = self.0.borrow_mut();
        let id = format!("{}/{}", key.ns, key.name);
        s.asked.push(format!("reveal {} {id}", key.kind));
        if !s.revealed.contains(&id) {
            s.revealed.push(id);
        }
        Ok(vec!["apiVersion: v1".into(), "kind: Secret".into(), "data:".into(), "  password: hunter2".into()])
    }

    fn hide(&mut self, key: &ObjKey) {
        let id = format!("{}/{}", key.ns, key.name);
        self.0.borrow_mut().revealed.retain(|r| *r != id);
    }
}
