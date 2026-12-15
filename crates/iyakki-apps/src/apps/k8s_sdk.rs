//! K8S on the UI SDK, the shell's side: the app's `K8sPort` over the person's clusters (the registry of `iyakki-cluster-model`, the managed k3s of this computer
//! through the same `Rig` the usual K8S tile uses), the explorer's feed (`ExpFeed`: one thread keeps the list and the namespaces fresh, the screen never waits) and one
//! thread per object for its details. The app is the crate `iyakki-app-k8s` (moved from the native tile `iyakki-tile-k8s`, read-only slice); the tile that carries it is
//! `sdk_apps::K8sSdkTile`, the person's choice under the id `k8s` (`display_sdk_apps_set` with app `k8s`); the usual screen (`k8s_tile.rs`) stays the default.
//!
//! What this port reads comes from the cluster and is shown as data. A secret's values are masked before the object leaves the port (`scrub_secret`); there is no
//! reveal. The changes of the old tile (restart, scale, delete a pod, cordon, uncordon, delete, apply a YAML file) go through the same model code it uses
//! (`iyakki_k8s_model::k8sexp::Action`, `run_action_reported`): behind the person's "Allow changes" switch of the cluster (administrators only, never a cluster whose
//! name looks like production), planned first (nothing is sent), run on a thread after the yes, with an audit line before it starts and the rollout reported to the
//! ledger of waiting work.
//!
//! F-SDK-1122 adds, over the same core calls the usual tile makes: the port-forwards (`CxPort::start_forward` is the core's facet, whose own card for the capability
//! `k8s.portforward` is asked there; administrators only; a cluster whose kubeconfig is in the vault is refused in words, as the usual tile does; an audit line
//! `k8s.port_forward` and `k8s.port_forward_stop`), the shell in a pod (the pod's session for the SDK's terminal view, carried by the core's terminal port named
//! `k8s`, which asks the person and checks the account's terminal level before anything runs), the Related and Instances reads (one thread each, the same model
//! functions `kx::related` and `k8scr::list_instances`) and the reveal of a secret (audited by name only before the values are fetched without the mask, hidden
//! again by `hide`). The cloud launch and the cluster page are not in the SDK app.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_cluster_model::clusters::{ClusterEntry as RegEntry, Registry};
use iyakki_k8s_model::k8s::{Cluster, Kube, Target};
use iyakki_k8s_model::k8scr::{CrList, CrdInfo};
use iyakki_k8s_model::k8sexp::{self as kx, Action, Confirm, ExpFeed, Kind, LogReq, Prefs, Scope, Want};
use iyakki_tile_k8s::tile::{clock, Job};
use iyakki_tile_k8s::{ClusterEntry, Managed, Rig};
use iyakki_ui_sdk::k8s::{self as sdk, Allow, Change, ChangeCard, ClusterRow, ClusterState, ColSpec, Detail, EventLine, Feed, FwdAsk, FwdRow, Health, InstRow, Instances, KindRow, Load, LogAsk, Namespaces, NsRow, ObjKey, RelRow, ResRow, ResTable, RunState, Tab};

use super::k8s_port::{CxPort, K8sPort as TilePort};
use super::AppCx;

#[cfg(test)]
#[path = "k8s_sdk_tests.rs"]
mod tests;

/// How often a followed log is read again.
const FOLLOW_EVERY: Duration = Duration::from_secs(2);

/// The cluster client the feed and the detail jobs use; the person's choice of cluster swaps what is inside.
struct Switch(Mutex<Arc<dyn Kube>>);

impl Switch {
    fn get(&self) -> Arc<dyn Kube> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Kube for Switch {
    fn run(&self, args: &[String]) -> iyakki_k8s_model::wsexec::Out {
        self.get().run(args)
    }
    fn run_with(&self, args: &[String], secs: u64) -> iyakki_k8s_model::wsexec::Out {
        self.get().run_with(args, secs)
    }
    fn apply_manifest(&self, args: &[String], yaml: &str, secs: u64) -> iyakki_k8s_model::wsexec::Out {
        self.get().apply_manifest(args, yaml, secs)
    }
}

/// One answer of a detail job: not asked, on its way, or here.
enum Slot<T> {
    None,
    Loading(Job<T>),
    Done(T),
}

impl<T: Send + 'static> Slot<T> {
    fn poll(&mut self) {
        if let Slot::Loading(j) = self {
            if let Some(v) = j.take() {
                *self = Slot::Done(v);
            }
        }
    }
}

/// The change that runs now or ran last.
struct RunSlot {
    title: String,
    lines: Vec<String>,
    done: Option<Result<String, String>>,
}

/// What is known about the object that is open.
struct Open {
    key: ObjKey,
    obj: Slot<Result<serde_json::Value, String>>,
    events: Slot<Result<Vec<iyakki_k8s_model::k8s::EventRow>, String>>,
    logs: Slot<Result<Vec<iyakki_k8s_model::k8sexp::LogLine>, String>>,
    logs_for: Option<LogAsk>,
    logs_at: Option<Instant>,
    /// The person said yes to see a secret's values: the object is fetched without the mask.
    reveal: bool,
    related: Slot<Vec<iyakki_k8s_model::k8sexp::Rel>>,
    instances: Slot<Result<CrList, String>>,
}

pub struct CoreK8sPort {
    cx: AppCx,
    rig: Rig,
    user: String,
    dir: std::path::PathBuf,
    entries: Vec<ClusterEntry>,
    cur: usize,
    managed: Managed,
    switch: Arc<Switch>,
    feed: ExpFeed,
    scope: Scope,
    kind: Kind,
    prefs: Prefs,
    open: Option<Open>,
    admin: bool,
    run: Option<Arc<Mutex<RunSlot>>>,
    /// F-SDK-2100: the cloud launch that runs or ran last.
    cloud: Option<Arc<Mutex<CloudSlot>>>,
}

/// F-SDK-2100: the cloud launch's lines and its end.
struct CloudSlot {
    lines: Vec<String>,
    done: Option<Result<(), String>>,
}

fn state_of(managed: &Managed, e: &RegEntry) -> ClusterState {
    if !e.is_primary() {
        return ClusterState::Unknown;
    }
    match managed {
        Managed::Running => ClusterState::Running,
        Managed::Failed(r) => ClusterState::Failed(r.clone()),
        Managed::Starting { waiting_net } => ClusterState::Starting(if *waiting_net { "network".into() } else { String::new() }),
        Managed::NotSet => ClusterState::NotSet,
        _ => ClusterState::Stopped,
    }
}

fn cluster_text(c: &Cluster) -> String {
    match c {
        Cluster::Unreachable(m) | Cluster::Forbidden(m) | Cluster::Failed(m) => m.clone(),
        Cluster::KubectlMissing => "kubectl was not found on this computer.".to_string(),
        Cluster::Ok => String::new(),
    }
}

fn health(h: Option<iyakki_k8s_model::k8s::Health>) -> Health {
    use iyakki_k8s_model::k8s::Health as H;
    match h {
        Some(H::Good) => Health::Good,
        Some(H::Warn) => Health::Warn,
        Some(H::Bad) => Health::Bad,
        _ => Health::Idle,
    }
}

impl CoreK8sPort {
    pub fn new(cx: &AppCx) -> CoreK8sPort {
        let tile_port = CxPort(cx);
        let rig = tile_port.rig();
        Self::with_rig(cx, rig)
    }

    /// The port over any rig (tests give it a fake cluster client).
    pub fn with_rig(cx: &AppCx, rig: Rig) -> CoreK8sPort {
        let port = CxPort(cx);
        let (dir, user, role) = (TilePort::data_dir(&port), TilePort::user(&port), TilePort::role(&port));
        let admin = role == iyakki_sec::policy::Role::Admin;
        let prefs = Prefs::load(&dir, &user);
        let (managed, kc) = (rig.managed)();
        let placeholder = (rig.kube_for)(&ClusterEntry { key: "managed".into(), label: String::new(), managed: true, target: Target::default(), reg: RegEntry::local_primary() });
        let switch = Arc::new(Switch(Mutex::new(placeholder)));
        let feed = ExpFeed::start(switch.clone(), Duration::from_secs(5), Duration::from_secs(10));
        let mut p = CoreK8sPort { cx: cx.clone(), rig, user, dir, entries: Vec::new(), cur: 0, managed, switch, feed, scope: Scope::All, kind: Kind::Pods, prefs, open: None, admin, run: None, cloud: None };
        p.entries = p.build_entries(kc, role);
        let want = p.prefs.cluster.clone();
        let i = p.entries.iter().position(|e| e.key == want).or_else(|| (p.managed == Managed::Running).then_some(0)).or_else(|| (p.entries.len() > 1).then_some(1)).unwrap_or(0);
        p.choose(i, false);
        p
    }

    /// The clusters this account may use, the managed k3s first (the same rows as the usual tile).
    fn build_entries(&self, kc: Option<std::path::PathBuf>, role: iyakki_sec::policy::Role) -> Vec<ClusterEntry> {
        let reg = Registry::load_synced(&self.dir, &self.user);
        let mut v = Vec::new();
        for e in reg.visible_to(role) {
            if e.is_primary() {
                v.push(ClusterEntry { key: "managed".into(), label: "Dev cluster (managed k3s)".into(), managed: true, target: Target { kubeconfig: kc.clone().map(|p| p.display().to_string()).unwrap_or_default(), context: String::new(), ..Default::default() }, reg: e.clone() });
            } else if e.kind.is_local() {
                v.push(ClusterEntry { key: format!("local:{}", e.id), label: e.name.clone(), managed: false, target: Target { kubeconfig: (self.rig.local_kubeconfig)(&self.dir, e), ..Default::default() }, reg: e.clone() });
            } else {
                v.push(ClusterEntry { key: format!("profile:{}", e.name), label: e.name.clone(), managed: false, target: Target { kubeconfig: e.kubeconfig.clone(), context: e.context.clone(), ..Default::default() }, reg: e.clone() });
            }
        }
        if v.is_empty() {
            v.push(ClusterEntry { key: "managed".into(), label: "Dev cluster (managed k3s)".into(), managed: true, target: Target { kubeconfig: kc.map(|p| p.display().to_string()).unwrap_or_default(), ..Default::default() }, reg: RegEntry::local_primary() });
        }
        v
    }

    fn entry(&self) -> &ClusterEntry {
        &self.entries[self.cur.min(self.entries.len() - 1)]
    }

    fn usable(&self) -> bool {
        !self.entry().managed || self.managed == Managed::Running
    }

    fn choose(&mut self, i: usize, save: bool) {
        if i >= self.entries.len() {
            return;
        }
        self.cur = i;
        let key = self.entries[i].key.clone();
        if save {
            self.prefs.cluster = key.clone();
            let _ = self.prefs.save(&self.dir, &self.user);
            self.cx.audit.record(&self.user, "k8s.cluster", &format!("cluster={key}"));
        }
        let p = self.prefs.of(&key);
        self.scope = Scope::from_id(&p.namespace);
        self.kind = Kind::from_resource(&p.kind).unwrap_or(Kind::Pods);
        *self.switch.0.lock().unwrap_or_else(|e| e.into_inner()) = (self.rig.kube_for)(&self.entries[i]);
        self.open = None;
        self.want();
    }

    fn want(&self) {
        self.feed.set_want(Want { target: self.entry().target.clone(), scope: self.scope.clone(), kind: self.kind });
    }

    fn remember(&mut self) {
        let key = self.entry().key.clone();
        let (ns, kind) = (self.scope.id(), self.kind.resource().to_string());
        self.prefs.edit(&key, |c| {
            c.namespace = ns;
            c.kind = kind;
        });
        let _ = self.prefs.save(&self.dir, &self.user);
    }

    /// The managed cluster's state, read at most once a second.
    fn refresh_managed(&mut self) {
        let (m, _) = (self.rig.managed)();
        self.managed = m;
        let managed_now = self.entry().managed;
        self.feed.set_starting(managed_now && matches!(self.managed, Managed::Starting { .. }));
        self.feed.set_local(managed_now);
        self.feed.set_visible(self.usable());
    }

    /// Why changes are off for this person and cluster (None: they can be turned on).
    fn change_block(&self) -> Option<String> {
        if !self.admin {
            return Some("Only administrators can change things in a cluster".into());
        }
        let e = self.entry();
        let l = e.label.to_lowercase();
        if !e.managed && l.contains("prod") && !l.contains("nonprod") && !l.contains("non-prod") {
            return Some(format!("\"{}\" looks like production, so this screen only reads from it", e.label));
        }
        None
    }

    fn allow_on(&self) -> bool {
        self.change_block().is_none() && self.prefs.of(&self.entry().key).allow_changes
    }

    /// The model's action for a change of an object (an apply reads its file through the core's files, the person's own only).
    fn action_of(&self, key: &ObjKey, change: &Change) -> Result<Action, String> {
        if let Change::Apply(path) = change {
            if path.is_empty() {
                return Err("Give the path of the YAML file.".into());
            }
            let yaml = self.cx.core.files().read_text(&self.user, path, iyakki_k8s_model::k8sexptools::MAX_YAML).map_err(|e| format!("The file could not be read: {e}"))?;
            let a = Action::Apply { yaml, ns: String::new() };
            return a.validate().map(|()| a).map_err(|e| format!("That file is not a manifest this screen can apply: {e}"));
        }
        let kind = Kind::from_resource(&key.kind).ok_or_else(|| format!("{} is not a kind this screen knows.", key.kind))?;
        let (ns, name) = (key.ns.clone(), key.name.clone());
        let a = match change {
            Change::Restart => Action::Restart { kind, ns, name },
            Change::Scale(replicas) => Action::Scale { kind, ns, name, replicas: *replicas },
            Change::DeletePod => Action::DeletePod { ns, name },
            Change::Cordon => Action::Cordon { node: name },
            Change::Uncordon => Action::Uncordon { node: name },
            Change::Delete => Action::Delete { kind, ns, name },
            Change::Apply(_) => unreachable!("handled above"),
        };
        a.validate().map(|()| a)
    }

    /// The object of the open page, when it is the one asked about and has arrived.
    fn cached(&self, key: &ObjKey) -> Option<&serde_json::Value> {
        match self.open.as_ref().filter(|o| o.key == *key).map(|o| &o.obj) {
            Some(Slot::Done(Ok(v))) => Some(v),
            _ => None,
        }
    }

    /// F-SDK-2100: the launch the card's words make on the chosen cluster (its routes are the card's lines, checked by the route table as the usual routes page did). Changes are blocked in the
    /// plan itself while the cluster's Allow changes switch is off or the person may not change this cluster.
    fn cloud_launch_of(&self, spec: &sdk::CloudSpec) -> iyakki_cluster_model::cloudlaunch::LaunchSpec {
        use iyakki_cluster_model::cloudlaunch::{ClusterRef, ImageStep, LaunchSpec, VaultPlan};
        let image_step = if spec.push_to.trim().is_empty() { ImageStep::Existing } else { ImageStep::Push { dest: spec.push_to.trim().to_string() } };
        let vault = match spec.vault {
            0 => VaultPlan::None,
            1 => VaultPlan::Remote(spec.vault_url.trim().to_string()),
            _ => VaultPlan::Own,
        };
        let read_only = self.change_block().or_else(|| (!self.allow_on()).then(|| "turn on Allow changes in this screen first".to_string()));
        let cluster = ClusterRef { name: self.entry().label.clone(), looks_like_production: false, read_only, changes_allowed: true };
        use iyakki_cluster_model::cloudroute::{CertRef, Route, RouteTable, Scheme, Target};
        let routes: Vec<Route> = spec
            .routes
            .iter()
            .map(|r| Route {
                host: r.host.clone(),
                path_prefix: "/".into(),
                target: Target::Service { name: r.service.clone(), port: r.port },
                scheme: if r.https { Scheme::Https } else { Scheme::Http },
                listen: None,
                websocket: true,
                redirect_http: false,
                cert: r.https.then(|| if r.cert_vault { CertRef::Vault(r.cert.clone()) } else { CertRef::Secret(r.cert.clone()) }),
                access: Default::default(),
                client_ca: None,
            })
            .collect();
        LaunchSpec { tenant: spec.tenant.trim().to_string(), image: spec.image.trim().to_string(), vault, routes: RouteTable { routes, ingress_class: None }, step: image_step, cluster }
    }

    fn not_running(&self) -> String {
        match &self.managed {
            Managed::NotSet => "The dev cluster is not set up on this computer. Settings, Dev cluster sets it up.".into(),
            Managed::Failed(r) => format!("The dev cluster failed: {r}"),
            m => format!("The dev cluster is not running ({}). Start it to read it.", m.chip().to_lowercase()),
        }
    }
}

impl sdk::K8sPort for CoreK8sPort {
    fn clusters(&mut self) -> Vec<ClusterRow> {
        self.refresh_managed();
        self.entries.iter().enumerate().map(|(i, e)| ClusterRow { key: e.key.clone(), label: e.label.clone(), phrase: e.reg.phrase(), state: state_of(&self.managed, &e.reg), current: i == self.cur }).collect()
    }

    fn select_cluster(&mut self, key: &str) -> Result<(), String> {
        let i = self.entries.iter().position(|e| e.key == key).ok_or_else(|| format!("There is no cluster {key} in your list."))?;
        self.choose(i, true);
        Ok(())
    }

    fn use_in_ide(&mut self, key: &str) -> Result<String, String> {
        let reg = self.entries.iter().find(|e| e.key == key).map(|e| e.reg.clone()).ok_or_else(|| format!("There is no cluster {key} in your list."))?;
        // the registry decides by the person's role and writes the audit line `cluster.switch`; the same switch the old tile makes through ClusterHost
        let mut host = super::cluster_host::new(0, &self.cx, "");
        host.switch_audited(&reg.id, &|_| None).map(|c| format!("The AI IDE now uses {}.", c.phrase()))
    }

    fn start_cluster(&mut self) -> Result<(), String> {
        if !self.entry().managed {
            return Err("Only the dev cluster of this computer can be started from here.".into());
        }
        (self.rig.start)(&self.user)
    }

    fn kinds(&mut self) -> Vec<KindRow> {
        Kind::ALL.iter().map(|k| KindRow { id: k.resource().into(), label: k.label().into(), namespaced: k.namespaced() }).collect()
    }

    fn namespaces(&mut self) -> Namespaces {
        self.refresh_managed();
        match self.feed.ns() {
            Some(n) => Namespaces { rows: n.items.iter().map(|i| NsRow { name: i.name.clone(), phase: i.phase.clone(), pods: i.pods, failing: i.failing }).collect(), pods_known: n.pods_known },
            None => Namespaces::default(),
        }
    }

    fn view(&mut self) -> (String, String) {
        (if self.scope == Scope::All { String::new() } else { self.scope.id() }, self.kind.resource().to_string())
    }

    fn set_view(&mut self, namespace: &str, kind: &str) {
        self.scope = Scope::from_id(namespace);
        if let Some(k) = Kind::from_resource(kind) {
            self.kind = k;
        }
        self.remember();
        self.want();
    }

    fn table(&mut self) -> ResTable {
        self.refresh_managed();
        let label = self.kind.label();
        if !self.usable() {
            return ResTable::empty(label, Feed::Failed(self.not_running()));
        }
        let Some(l) = self.feed.listing().filter(|l| l.kind == self.kind && l.scope == self.scope) else {
            return ResTable::empty(label, Feed::Loading);
        };
        let st = self.feed.status();
        let with_ns = self.scope == Scope::All && self.kind.namespaced();
        let feed = match &l.cluster {
            Cluster::Ok if st.failing => Feed::Stale("The cluster does not answer; this is the last list it gave. Trying again.".into()),
            Cluster::Ok => Feed::Ready,
            other => Feed::Failed(cluster_text(other)),
        };
        let columns = kx::columns(self.kind, with_ns).into_iter().map(|c| ColSpec { title: c.title.into(), weight: c.weight, prio: c.prio }).collect();
        let rows = l.rows.iter().map(|r| ResRow { name: r.name.clone(), ns: r.namespace.clone(), cells: r.cells.clone(), health: health(r.health), warn: r.warn }).collect();
        ResTable { kind: label.into(), columns, rows, count_line: kx::count_line(self.kind, &l.rows, l.total), feed }
    }

    fn refresh(&mut self) {
        self.feed.refresh();
    }

    fn detail(&mut self, key: &ObjKey, tab: Tab, ask: &LogAsk) -> Detail {
        let Some(kind) = Kind::from_resource(&key.kind) else {
            let mut d = Detail::idle();
            d.summary = Load::Failed(format!("{} is not a kind this screen knows.", key.kind));
            return d;
        };
        if !self.usable() {
            let mut d = Detail::idle();
            d.summary = Load::Failed(self.not_running());
            return d;
        }
        if self.open.as_ref().is_none_or(|o| o.key != *key) {
            self.open = Some(Open { key: key.clone(), obj: Slot::None, events: Slot::None, logs: Slot::None, logs_for: None, logs_at: None, reveal: false, related: Slot::None, instances: Slot::None });
        }
        let kube: Arc<dyn Kube> = self.switch.clone();
        let tg: Target = self.entry().target.clone();
        let o = self.open.as_mut().expect("opened above");
        o.obj.poll();
        o.events.poll();
        o.logs.poll();
        o.related.poll();
        o.instances.poll();
        if matches!(o.obj, Slot::None) {
            let (k, ns, name, kb, t, reveal) = (kind, key.ns.clone(), key.name.clone(), kube.clone(), tg.clone(), o.reveal);
            o.obj = Slot::Loading(Job::spawn(move || {
                let mut v = kx::get_object(&*kb, &t, k, &ns, &name)?;
                if k == Kind::Secrets && !reveal {
                    kx::scrub_secret(&mut v);
                }
                Ok(v)
            }));
        }
        if let Slot::Done(Ok(v)) = &o.obj {
            if tab == Tab::Related && matches!(o.related, Slot::None) {
                let (ns, kb, t, v) = (key.ns.clone(), kube.clone(), tg.clone(), v.clone());
                o.related = Slot::Loading(Job::spawn(move || kx::related(&*kb, &t, kind, &ns, &v)));
            }
            if tab == Tab::Instances && kind == Kind::Crds && matches!(o.instances, Slot::None) {
                let (kb, t, v, now) = (kube.clone(), tg.clone(), v.clone(), clock());
                o.instances = Slot::Loading(Job::spawn(move || {
                    let crd = CrdInfo::from_object(&v).ok_or("this definition does not say its group and plural name, so its instances cannot be listed")?;
                    iyakki_k8s_model::k8scr::list_instances(&*kb, &t, &crd, &Scope::All, now)
                }));
            }
        }
        if tab == Tab::Events && matches!(o.events, Slot::None) {
            let (k, ns, name, kb, t, now) = (kind, key.ns.clone(), key.name.clone(), kube.clone(), tg.clone(), clock());
            o.events = Slot::Loading(Job::spawn(move || kx::object_events(&*kb, &t, k, &ns, &name, now)));
        }
        if tab == Tab::Logs && kind == Kind::Pods && !matches!(o.logs, Slot::Loading(_)) {
            let changed = o.logs_for.as_ref() != Some(ask);
            let due = !ask.previous && o.logs_at.is_none_or(|t| t.elapsed() >= FOLLOW_EVERY);
            if changed || due {
                let req = LogReq { container: ask.container.clone(), previous: ask.previous, tail: ask.tail, since_time: None };
                let (ns, name, kb, t) = (key.ns.clone(), key.name.clone(), kube, tg);
                o.logs = Slot::Loading(Job::spawn(move || kx::fetch_logs(&*kb, &t, &ns, &name, &req)));
                o.logs_for = Some(ask.clone());
                o.logs_at = Some(Instant::now());
            }
        }
        // what is known now
        let mut d = Detail::idle();
        d.revealed = o.reveal;
        d.related = match &o.related {
            Slot::None => Load::Idle,
            Slot::Loading(_) => Load::Loading,
            Slot::Done(r) => Load::Ready(r.iter().map(|r| RelRow { relation: r.relation.clone(), kind: r.kind.resource().into(), namespace: r.namespace.clone(), name: r.name.clone(), note: r.note.clone() }).collect()),
        };
        d.instances = match &o.instances {
            Slot::None => Load::Idle,
            Slot::Loading(_) => Load::Loading,
            Slot::Done(Err(e)) => Load::Failed(e.clone()),
            Slot::Done(Ok(l)) => Load::Ready(Instances { crd: l.crd.clone(), total: l.total, rows: l.rows.iter().map(|r| InstRow { name: r.name.clone(), namespace: r.namespace.clone(), age: r.age.clone(), status: r.status.clone() }).collect() }),
        };
        d.summary = match &o.obj {
            Slot::None | Slot::Loading(_) => Load::Loading,
            Slot::Done(Err(e)) => Load::Failed(e.clone()),
            Slot::Done(Ok(v)) => Load::Ready(kx::summary(kind, v, clock())),
        };
        if let Slot::Done(Ok(v)) = &o.obj {
            if kind == Kind::Pods {
                d.containers = kx::pod_containers(v);
            }
        }
        d.yaml = match &o.obj {
            Slot::Done(Ok(v)) => Load::Ready(kx::object_yaml(kind, v, o.reveal).lines().take(sdk::MAX_LINES).map(String::from).collect()),
            Slot::Done(Err(e)) => Load::Failed(e.clone()),
            _ => Load::Loading,
        };
        d.events = match &o.events {
            Slot::None => Load::Idle,
            Slot::Loading(_) => Load::Loading,
            Slot::Done(Err(e)) => Load::Failed(e.clone()),
            Slot::Done(Ok(ev)) => Load::Ready(ev.iter().map(|e| EventLine { kind: e.kind.clone(), reason: e.reason.clone(), message: e.message.clone(), age: iyakki_k8s_model::k8s::age_text(e.age), count: e.count }).collect()),
        };
        d.logs = match &o.logs {
            Slot::None => Load::Idle,
            Slot::Loading(_) => Load::Loading,
            Slot::Done(Err(e)) => Load::Failed(e.clone()),
            Slot::Done(Ok(l)) => Load::Ready(l.iter().rev().take(sdk::MAX_LINES).rev().map(|x| if x.ts.is_empty() { x.text.clone() } else { format!("{} {}", x.ts, x.text) }).collect()),
        };
        d
    }

    fn allow(&mut self) -> Allow {
        Allow { on: self.allow_on(), blocked: self.change_block() }
    }

    fn cloud_default_image(&mut self) -> String {
        TilePort::cloud_kit(&CxPort(&self.cx)).cloud_default_image()
    }

    fn cloud_preview(&mut self, spec: &sdk::CloudSpec) -> Result<sdk::CloudPlan, String> {
        let l = self.cloud_launch_of(spec);
        let kit = TilePort::cloud_kit(&CxPort(&self.cx));
        let plan = kit.cloud_plan(&l);
        let text = kit.cloud_preview(&l, &plan);
        let mut blockers = plan.blockers.clone();
        // the routes are checked with the validators of the route table (a host name, a port that is free, no two routes alike), as the usual card did when one was added
        if let Err(e) = l.routes.check(&[]) {
            blockers.push(e);
        }
        Ok(sdk::CloudPlan { lines: text.lines().filter(|t| !t.trim().is_empty()).map(str::to_string).collect(), blockers })
    }

    /// F-SDK-2100: apply what the preview showed to the chosen cluster. Administrators only, behind the cluster's Allow changes switch (the kit's plan blocks otherwise),
    /// one launch at a time, an audit line before it starts; the work runs on a thread with the cluster client of this port and reports its lines.
    fn cloud_launch(&mut self, spec: &sdk::CloudSpec) -> Result<(), String> {
        if !self.admin {
            return Err("Only administrators can launch cloud mode.".into());
        }
        if self.cloud.as_ref().is_some_and(|c| c.lock().unwrap_or_else(|e| e.into_inner()).done.is_none()) {
            return Err("A cloud launch is still running. Wait for it to finish.".into());
        }
        let l = self.cloud_launch_of(spec);
        let kit = TilePort::cloud_kit(&CxPort(&self.cx));
        let plan = kit.cloud_plan(&l);
        if let Some(b) = plan.blockers.first() {
            return Err(b.clone());
        }
        l.routes.check(&[])?;
        let phrase = self.entry().reg.phrase();
        self.cx.audit.record(&self.user, "k8s.cloud.launch", &format!("tenant={} routes={} on {phrase}", l.tenant, l.routes.routes.len()));
        let slot = Arc::new(Mutex::new(CloudSlot { lines: Vec::new(), done: None }));
        self.cloud = Some(slot.clone());
        let kube: Arc<dyn Kube> = self.switch.clone();
        let tg = self.entry().target.clone();
        let work = self.dir.join("cloud-launch");
        crate::tab::spawn(move || {
            let say = |t: &str| slot.lock().unwrap_or_else(|e| e.into_inner()).lines.extend(t.lines().map(str::to_string));
            let mut kubectl = |a: &[String]| {
                let mut args = tg.base_args_secs(60);
                args.extend(a.iter().cloned());
                say(&format!("$ kubectl {}", a.join(" ")));
                let o = kube.run_with(&args, 90);
                if o.missing {
                    return Err("kubectl was not found".to_string());
                }
                if o.ok() {
                    Ok(o.combined())
                } else {
                    let t = o.combined();
                    Err(t.trim().lines().last().unwrap_or("kubectl failed").to_string())
                }
            };
            let mut push = |dest: &str| {
                let mut out = Vec::new();
                kit.cloud_cli(&["image".into(), "--push".into(), dest.to_string(), "--name".into(), dest.to_string()], &mut |l| out.push(l.to_string()))?;
                Ok(out.join("\n"))
            };
            let r = match kit.cloud_execute(&l, &plan, &work, &mut kubectl, &mut push) {
                Ok(v) => {
                    for t in v {
                        say(&t);
                    }
                    Ok(())
                }
                Err(e) => {
                    say(&e);
                    Err(e)
                }
            };
            slot.lock().unwrap_or_else(|e| e.into_inner()).done = Some(r);
        });
        Ok(())
    }

    fn cloud_state(&mut self) -> sdk::CloudRun {
        let Some(slot) = &self.cloud else { return sdk::CloudRun::Idle };
        let s = slot.lock().unwrap_or_else(|e| e.into_inner());
        match &s.done {
            None => sdk::CloudRun::Running { lines: s.lines.clone() },
            Some(r) => sdk::CloudRun::Done { result: r.clone(), lines: s.lines.clone() },
        }
    }

    fn set_allow(&mut self, on: bool) -> Result<(), String> {
        if on {
            if let Some(why) = self.change_block() {
                return Err(why);
            }
        }
        let key = self.entry().key.clone();
        self.prefs.edit(&key, |c| c.allow_changes = on);
        let _ = self.prefs.save(&self.dir, &self.user);
        let phrase = self.entry().reg.phrase();
        self.cx.audit.record(&self.user, if on { "k8s.allow_changes.on" } else { "k8s.allow_changes.off" }, &format!("cluster={key} on {phrase}"));
        Ok(())
    }

    fn plan_change(&mut self, key: &ObjKey, change: &Change) -> Result<ChangeCard, String> {
        if !self.allow_on() {
            return Err(self.change_block().unwrap_or_else(|| "Turn on Allow changes first.".into()));
        }
        if !self.usable() {
            return Err(self.not_running());
        }
        let action = self.action_of(key, change)?;
        let obj = self.cached(key);
        let owned = obj.is_none_or(|v| v["metadata"]["ownerReferences"].as_array().is_some_and(|a| !a.is_empty()));
        let replicas = matches!(change, Change::Scale(_)).then(|| obj.and_then(|v| v["spec"]["replicas"].as_u64()).unwrap_or(1) as u32);
        let type_name = match action.confirm() {
            Confirm::TypeName(n) => Some(n),
            Confirm::Click => None,
        };
        let (yes, danger) = match &action {
            Action::Restart { .. } => ("Restart", false),
            Action::Scale { .. } => ("Scale", false),
            Action::DeletePod { .. } => ("Delete pod", true),
            Action::Cordon { .. } => ("Cordon", false),
            Action::Uncordon { .. } => ("Uncordon", false),
            Action::Delete { .. } => ("Delete", true),
            Action::Apply { .. } => ("Apply", false),
        };
        Ok(ChangeCard { title: action.title(), warning: action.warning(owned), type_name, replicas, yes: yes.into(), danger, cluster: self.entry().reg.phrase() })
    }

    fn run_change(&mut self, key: &ObjKey, change: &Change, typed: &str) -> Result<(), String> {
        if self.run.as_ref().is_some_and(|r| r.lock().unwrap_or_else(|e| e.into_inner()).done.is_none()) {
            return Err("A change is still running. Wait for it to finish.".into());
        }
        if !self.allow_on() {
            return Err(self.change_block().unwrap_or_else(|| "Changes are not allowed on this cluster.".into()));
        }
        let action = self.action_of(key, change)?;
        if let Confirm::TypeName(n) = action.confirm() {
            if typed.trim() != n {
                return Err("Type the name exactly as shown to confirm.".into());
            }
        }
        let cluster = self.entry().key.clone();
        let phrase = self.entry().reg.phrase();
        self.cx.audit.record(&self.user, action.audit_name(), &format!("{} on {phrase}", action.audit_detail(&cluster)));
        let slot = Arc::new(Mutex::new(RunSlot { title: action.title(), lines: Vec::new(), done: None }));
        self.run = Some(slot.clone());
        let kube: Arc<dyn Kube> = self.switch.clone();
        let tg = self.entry().target.clone();
        let ledger = TilePort::work_report(&CxPort(&self.cx));
        crate::tab::spawn(move || {
            let s2 = slot.clone();
            let r = kx::run_action_reported(&*kube, &tg, &action, &mut |l: &str| s2.lock().unwrap_or_else(|e| e.into_inner()).lines.push(l.to_string()), ledger.as_ref().map(|l| &**l as &dyn kx::WorkReport));
            slot.lock().unwrap_or_else(|e| e.into_inner()).done = Some(r);
        });
        Ok(())
    }

    fn run_state(&mut self) -> RunState {
        let Some(slot) = &self.run else { return RunState::Idle };
        let s = slot.lock().unwrap_or_else(|e| e.into_inner());
        match &s.done {
            None => RunState::Running { title: s.title.clone(), lines: s.lines.clone() },
            Some(r) => RunState::Done { title: s.title.clone(), result: r.clone(), lines: s.lines.clone() },
        }
    }

    fn forwards(&mut self) -> Vec<FwdRow> {
        TilePort::forwards(&CxPort(&self.cx)).into_iter().map(|f| FwdRow { id: f.id, namespace: f.namespace, target: f.target, remote: f.remote, local: f.local }).collect()
    }

    fn start_forward(&mut self, ask: &FwdAsk) -> Result<FwdRow, String> {
        if !self.admin {
            return Err("Only administrators can start port-forwards.".into());
        }
        if !self.usable() {
            return Err(self.not_running());
        }
        let t = self.entry().target.clone();
        if t.kubeconfig.starts_with("uvault:") {
            return Err("This cluster's kubeconfig is in the vault; a port-forward needs a kubeconfig file.".into());
        }
        let spec = iyakki_tile_k8s::forwards::FwdSpec { kubeconfig: t.kubeconfig, context: t.context, namespace: ask.namespace.clone(), kind: ask.kind.clone(), name: ask.name.clone(), remote: ask.remote, local: ask.local };
        let row = TilePort::start_forward(&CxPort(&self.cx), &spec)?;
        self.cx.audit.record(&self.user, "k8s.port_forward", &format!("{}/{}:{} in {}", ask.kind, ask.name, ask.remote, ask.namespace));
        Ok(FwdRow { id: row.id, namespace: row.namespace, target: row.target, remote: row.remote, local: row.local })
    }

    fn stop_forward(&mut self, id: u32) -> bool {
        let line = TilePort::forwards(&CxPort(&self.cx)).into_iter().find(|f| f.id == id).map(|f| f.line());
        let gone = TilePort::stop_forward(&CxPort(&self.cx), id);
        if gone {
            self.cx.audit.record(&self.user, "k8s.port_forward_stop", &line.unwrap_or_else(|| format!("#{id}")));
        }
        gone
    }

    fn terminal(&mut self) -> Option<Box<dyn iyakki_ui_sdk::terminal::TerminalPort>> {
        Some(Box::new(super::sample::CoreTerminalPort::for_app(self.cx.core.clone(), self.user.clone(), "k8s")))
    }

    fn pod_session(&mut self, key: &ObjKey, container: &str) -> Result<iyakki_ui_sdk::terminal::PodSession, String> {
        if key.kind != "pods" {
            return Err("A shell opens in a pod: open a pod first.".into());
        }
        if !self.usable() {
            return Err(self.not_running());
        }
        let t = self.entry().target.clone();
        if t.kubeconfig.starts_with("uvault:") {
            return Err("This cluster's kubeconfig is in the vault; a shell in a pod needs a kubeconfig file.".into());
        }
        Ok(iyakki_ui_sdk::terminal::PodSession { kubeconfig: t.kubeconfig, context: t.context, namespace: key.ns.clone(), pod: key.name.clone(), container: container.into(), shell: String::new() })
    }

    fn reveal(&mut self, key: &ObjKey) -> Result<Vec<String>, String> {
        if key.kind != "secrets" {
            return Err("Only a secret has values to show.".into());
        }
        if !self.usable() {
            return Err(self.not_running());
        }
        // recorded by name only, never the values
        self.cx.audit.record(&self.user, "k8s.secret.reveal", &format!("cluster={} ns={} Secret/{}", self.entry().key, key.ns, key.name));
        match self.open.as_mut().filter(|o| o.key == *key) {
            Some(o) => {
                o.reveal = true;
                o.obj = Slot::None;
            }
            None => return Err("Open the secret first.".into()),
        }
        Ok(Vec::new())
    }

    fn hide(&mut self, key: &ObjKey) {
        if let Some(o) = self.open.as_mut().filter(|o| o.key == *key && o.reveal) {
            o.reveal = false;
            o.obj = Slot::None;
        }
    }
}
