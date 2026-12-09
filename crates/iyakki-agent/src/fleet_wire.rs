//! Fleet work, the door (F-FLEET-41): what the core gives the fleet hub at start-up so the pieces built in F-FLEET-31, 34, 35, 36 and 37
//! are called by the running core and not only by tests.
//!
//! * the job runner over the device's own cluster, with its source delivery over the fleet channel (`KubeJobRunner` over [`SvcKubeAccess`], a `KubectlRunner` per call, in the computer's
//!   own `dev-<computer>` namespace), only when this computer has a cluster and a name that makes a namespace;
//! * the facts a host says in its hello: processors and memory through the core's `Os`, the GPU from the shared GPU reader, the images the
//!   cluster holds, the tools found on the path, the models of the enabled providers, the layer versions of the layer record;
//! * the local clock the quiet-hours schedule follows (the person's time zone, minutes since Sunday 00:00);
//! * the hub as the update centre's drain (`Centre::real`) and as the sink of `task_plan` (`wrap_task_tools`), only on a computer that has a
//!   hub (one that is in a fleet or was).
//!
//! Wiring only hands closures over: nothing here starts a role, touches the cluster or asks anybody. A computer in no fleet does nothing.
//!
//! HOW TO REMOVE: delete this file, its tests, the `mod` line in `lib.rs` and the three calls named above.

use std::path::Path;
use std::sync::Arc;

use iyakki_core_api::Os;
use serde_json::Value;

use crate::devmode::kube::Kubectl;
use crate::fleet_hub::Hub;
use crate::fleet_job::{Caps, Quota};
use crate::fleet_job_kube::{KubeAccess, KubeJobRunner};
use crate::fleet_job_source::{ChannelBundles, SourceDelivery};
use crate::fleet_machine::MachineFacts;

/// Tools a work item may ask for that are looked for on the path.
pub const TOOLS: [&str; 6] = ["cargo", "git", "make", "python3", "node", "docker"];

type List = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// Everything the wiring reads, as closures, so a test gives fakes and the core gives the real ones.
pub struct Parts {
    /// The cluster of this computer and its own namespace; `None`: no cluster here (no job runner is installed).
    pub kube: Option<(Arc<dyn KubeAccess>, String)>,
    pub os: Arc<dyn Os>,
    pub gpu: Arc<dyn Fn() -> bool + Send + Sync>,
    pub images: List,
    pub tools: List,
    pub models: List,
    pub layers: List,
    pub unix_now: Arc<dyn Fn() -> i64 + Send + Sync>,
    pub zone: Arc<dyn Fn() -> iyakki_clock::Zone + Send + Sync>,
}

/// Minutes since Sunday 00:00 in `zone` at `unix`.
pub fn week_minute(zone: &iyakki_clock::Zone, unix: i64) -> u32 {
    let l = zone.local(unix);
    l.weekday * 1440 + l.hour * 60 + l.minute
}

/// The images the device's own cluster holds: the managed `kubectl` (its arguments, not a program of the image) asked for the node list; none when it fails.
fn cluster_images(svc: &crate::services::Services) -> Vec<String> {
    use crate::devmode::kube::Kubectl;
    let argv: Vec<String> = "get nodes -o json".split(' ').map(String::from).collect();
    let out = crate::devmode::kube::SvcKube(svc).run(&argv);
    if out.code == Some(0) { images_of_nodes(&out.stdout) } else { vec![] }
}

/// The tags of the images a node list (`kubectl get nodes -o json`) says the cluster holds: tags only (a digest is no name a job asks for),
/// once each.
pub fn images_of_nodes(json: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let mut out: Vec<String> = v["items"].as_array().into_iter().flatten().flat_map(|n| n["status"]["images"].as_array().into_iter().flatten()).flat_map(|i| i["names"].as_array().into_iter().flatten()).filter_map(Value::as_str).filter(|n| !n.contains('@') && !n.starts_with('<')).map(str::to_string).collect();
    out.sort();
    out.dedup();
    out
}

/// Give the hub the pieces. Called each time the fleet door is built; calling it again replaces the pieces with fresh ones.
pub fn wire(hub: &Hub, p: Parts) {
    let Parts { kube, os, gpu, images, tools, models, layers, unix_now, zone } = p;
    // the words of a hello, read afresh each time a work role starts (a restart after an update says the new versions)
    let facts_os = os.clone();
    let (g, im, tl, md, ly) = (gpu.clone(), images.clone(), tools, models, layers);
    hub.set_work_facts(Arc::new(move || MachineFacts::read(facts_os.as_ref(), g(), im(), tl(), md(), ly())));
    // the local clock of the quiet-hours schedule
    hub.set_work_wall(Arc::new(move || week_minute(&zone(), unix_now())));
    // the job runner, only where a cluster is
    if let Some((access, ns)) = kube {
        hub.set_work_job_runner(make_runner(hub, access, &ns, os, gpu, images), Quota::default());
    }
}

/// The job runner over a cluster's access, in the computer's own namespace.
fn make_runner(hub: &Hub, access: Arc<dyn KubeAccess>, ns: &str, os: Arc<dyn Os>, gpu: Arc<dyn Fn() -> bool + Send + Sync>, images: List) -> Arc<KubeJobRunner> {
    let caps = Arc::new(move || {
        let free_mb = os.sysinfo().meminfo().map(|m| m.available_kb / 1024).unwrap_or(0);
        Caps { cpu_free_m: os.sysinfo().cpu_count().unwrap_or(1).max(1).saturating_mul(1000), mem_free_mb: u32::try_from(free_mb).unwrap_or(u32::MAX), gpu: gpu(), images: images() }
    });
    // a job that names a source is fetched from the work master over the fleet channel and unpacked by an init container of the person's choosing
    // (F-FLEET-47); without the person's setting such a job is refused in words
    let (for_net, for_bytes) = (hub.weak(), hub.weak());
    let delivery = SourceDelivery {
        source: Arc::new(ChannelBundles::from_weak(for_bytes)),
        net: Arc::new(move || for_net.upgrade().ok_or_else(|| "the fleet is not running on this computer".to_string())?.work_source_net()),
    };
    Arc::new(KubeJobRunner::new(access, ns, caps).with_source(delivery))
}

/// A cluster that appeared after the core started (F-FLEET-42): install the job runner now, once. `kube` is the cluster and the computer's namespace as
/// `wire` found them (`None`: still no cluster, nothing changes). A runner that is there is not replaced. True when this call installed it. The host role
/// lists the tool `job-runner` when it starts, so a role that is already running says it at its next start.
pub fn install_runner_late(hub: &Hub, kube: Option<(Arc<dyn KubeAccess>, String)>, os: Arc<dyn Os>, gpu: Arc<dyn Fn() -> bool + Send + Sync>, images: List) -> bool {
    let Some((access, ns)) = kube else { return false };
    if hub.job_runner_installed() {
        return false;
    }
    hub.set_work_job_runner(make_runner(hub, access, &ns, os, gpu, images), Quota::default());
    true
}

impl crate::services::Services {
    /// This computer's cluster as the fleet door asks for it each time (F-FLEET-44): `None` while there is none or the computer's name cannot make a
    /// namespace; the seam installs the job runner over it when asked.
    pub fn cluster_seam(self: &Arc<Self>, os: Arc<dyn Os>) -> crate::fleettools::ClusterFn {
        let svc = self.clone();
        Arc::new(move || {
            svc.k3sdev.installed()?;
            let computer = iyakki_core_local::machinefacts::hostname("");
            let ns = crate::devmode::kubedev::namespace_for(&computer).ok()?;
            let access: Arc<dyn KubeAccess> = Arc::new(SvcKubeAccess(svc.clone()));
            let (os, a2, s2) = (os.clone(), access.clone(), svc.clone());
            let install_runner: Arc<dyn Fn(&Hub) -> bool + Send + Sync> = Arc::new(move |hub| {
                let images: List = Arc::new({
                    let s = s2.clone();
                    move || cluster_images(&s)
                });
                install_runner_late(hub, Some((a2.clone(), ns.clone())), os.clone(), Arc::new(|| !crate::gpu::detect(Path::new("/")).is_empty()), images)
            });
            Some(crate::fleettools::ClusterSeam { access, computer, install_runner })
        })
    }
}

/// The device's own cluster as the job runner's access.
pub struct SvcKubeAccess(pub Arc<crate::services::Services>);

impl KubeAccess for SvcKubeAccess {
    fn with(&self, f: &mut dyn FnMut(&dyn crate::devmode::kubedev::KubeRunner)) {
        use crate::devmode::kubereal::KubectlRunner;
        let kube = crate::devmode::kube::SvcKube(&self.0);
        let runner = KubectlRunner { k: &kube, tmp: crate::devmode::DevMode::open(self.0.dir()).dir().join("kube-tmp") };
        f(&runner)
    }
}

/// The hub of `dir` as the plan sink of `task_plan`, when this computer has one.
pub fn plan_sink_for(dir: &Path) -> Option<Arc<dyn crate::tasktools::PlanSink>> {
    Hub::open_if_present(dir).map(|h| h as Arc<dyn crate::tasktools::PlanSink>)
}

/// The real pieces of these services.
impl crate::services::Services {
    pub fn fleet_wire(self: &Arc<Self>, hub: &Hub, os: Arc<dyn Os>) {
        // F-IDE-154: the chat tool `toolbox_run` runs its lines in this computer's own developer namespace through the same cluster access
        crate::toolbox_run::set_access(Arc::new(SvcKubeAccess(self.clone())));
        let svc = self.clone();
        // the cluster of this computer and its own namespace; a computer without a cluster, or with a name that cannot make a namespace, has none
        let kube = (self.k3sdev.installed().is_some())
            .then(|| {
                let name = iyakki_core_local::machinefacts::hostname("");
                crate::devmode::kubedev::namespace_for(&name).ok()
            })
            .flatten()
            .map(|ns| (Arc::new(SvcKubeAccess(self.clone())) as Arc<dyn KubeAccess>, ns));
        let s = svc.clone();
        let images: List = Arc::new(move || {
            cluster_images(&s)
        });
        let dir = self.dir().to_path_buf();
        let s = svc.clone();
        let models: List = Arc::new(move || {
            let st = s.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            st.get().providers.iter().filter(|p| p.enabled).flat_map(|p| p.models.iter().chain(p.default_model.iter()).cloned().collect::<Vec<_>>()).collect()
        });
        wire(
            hub,
            Parts {
                kube,
                os,
                gpu: Arc::new(|| !crate::gpu::detect(Path::new("/")).is_empty()),
                images,
                tools: Arc::new(|| TOOLS.iter().filter(|t| crate::wsexec::on_path(t)).map(|t| t.to_string()).collect()),
                models,
                layers: Arc::new(move || crate::fleet_machine::layer_words(Path::new("/"), &dir)),
                unix_now: Arc::new(crate::clock::now_unix),
                zone: Arc::new(|| crate::clock::Zone::system_with(None)),
            },
        );
    }
}

#[cfg(test)]
#[path = "fleet_wire_tests.rs"]
mod tests;
