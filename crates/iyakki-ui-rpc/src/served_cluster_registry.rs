//! The cluster registry of the clusters panel and the cluster host over the UI socket (KI-1097 `cluster_registry`): switch, GPU summary and the
//! GPU look. The object is `CoreClusterRegistry`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * The account is the one signed in on the connection and its role is read from the core's accounts. The user name and the role the screen
//!   sends are dropped.
//! * The folders are the core's own. The folders the screen sends are dropped.
//! * The GPU look runs with the core's own program runner and the account's own registry. The screen sends at most 16 cluster ids, words only:
//!   no runner and no entries cross the socket. The look is always a background one, and the cache keeps its own back-off.
//! * The GPU summary is answered for a signed-in account and a cluster that account may see, else as nothing.
//! * Nobody signed in is refused (the reads answer nothing).
//! * The audit holds the account and the cluster id, never a path. The reads are not audited.
//! * Nothing is answered as a bare `Option`: a missing value is a list of zero or one.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::{ClusterFacet, ExecFacet, ServicesHandle};
use iyakki_sec::policy::Role;
use iyakki_shared::clusters::{ClusterEntry, Registry as ClusterRegistry};
use iyakki_shared::wsexec::Runner;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreClusterRegistry";
pub const MAX_IDS: usize = 16;
pub const MAX_ID_CHARS: usize = 64;
/// The program asks again no sooner than this for the GPU look.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The core's end: the real facet as the root object `CoreClusterRegistry`.
pub(crate) fn serve_cluster_registry_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_cluster_registry" => ServedParts::need(&root.parts.cluster_registry, "cluster registry").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(ClusterObj { facet, exec: root.parts.exec.clone(), svc: root.svc.clone() }))))),
        _ => return None,
    })
}

/// The pure check: the cluster ids the screen names, each short and plain, at most `MAX_IDS`, no repeats.
pub fn clean_ids(ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let plain = !id.is_empty() && id.chars().count() <= MAX_ID_CHARS && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if plain && !out.contains(id) {
            out.push(id.clone());
        }
        if out.len() == MAX_IDS {
            break;
        }
    }
    out
}

struct ClusterObj {
    facet: Arc<dyn ClusterFacet>,
    exec: Option<Arc<dyn ExecFacet>>,
    svc: Arc<dyn ServicesHandle>,
}

impl ClusterObj {
    /// The entries the account may see, by the role the core knows.
    fn visible(&self, me: &str, role: Role) -> Vec<ClusterEntry> {
        let dir = self.svc.dir();
        ClusterRegistry::load(dir, me).visible_to(role).into_iter().cloned().collect()
    }
}

impl Served for ClusterObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "switch" => {
                let (id,): (String,) = de(a)?;
                let me = acting(reg)?;
                let role = reg.role_of(&me)?;
                let dir = self.svc.dir();
                let entry = self.facet.switch(dir, dir, &me, role, &id)?;
                if let Some(f) = reg.side().audit {
                    f("cluster.switch", &format!("{me} via the UI program, {}", entry.id));
                }
                ser(&entry)
            }
            "gpu_summary" => {
                let (id,): (String,) = de(a)?;
                let Ok(me) = acting(reg) else {
                    return ser(&Vec::<String>::new());
                };
                let Ok(role) = reg.role_of(&me) else {
                    return ser(&Vec::<String>::new());
                };
                if !self.visible(&me, role).iter().any(|e| e.id == id) {
                    return ser(&Vec::<String>::new());
                }
                ser(&self.facet.gpu_summary(&id).into_iter().collect::<Vec<String>>())
            }
            "refresh_gpus" => {
                let (ids,): (Vec<String>,) = de(a)?;
                let me = acting(reg)?;
                let role = reg.role_of(&me)?;
                let Some(exec) = self.exec.as_ref() else {
                    return ser(&0u64);
                };
                let ids = clean_ids(&ids);
                let entries: Vec<ClusterEntry> = self.visible(&me, role).into_iter().filter(|e| ids.contains(&e.id)).collect();
                let run: Arc<dyn Runner> = exec.system();
                ser(&(self.facet.refresh_gpus(&run, &entries, true) as u64))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The registry as the program has it: the switch, the summary and the look come from the core.
pub struct RemoteClusterRegistry {
    rpc: Rpc,
    obj: u64,
    last_look: Mutex<Option<Instant>>,
}

impl RemoteClusterRegistry {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteClusterRegistry>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_cluster_registry", json!([]))?;
        Ok(Arc::new(RemoteClusterRegistry { rpc: rpc.clone(), obj, last_look: Mutex::new(None) }))
    }
}

impl ClusterFacet for RemoteClusterRegistry {
    /// The folders, the name and the role are dropped: the core uses its own and the account of the connection.
    fn switch(&self, _dir: &Path, _data_dir: &Path, _user: &str, _role: Role, id: &str) -> Result<ClusterEntry, String> {
        self.rpc.call::<ClusterEntry>(IFACE, self.obj, "switch", json!([id]))
    }

    fn gpu_summary(&self, cluster_id: &str) -> Option<String> {
        self.rpc.call::<Vec<String>>(IFACE, self.obj, "gpu_summary", json!([cluster_id])).ok().and_then(|v| v.into_iter().next())
    }

    /// The runner is dropped, and only the ids of the entries go: the core runs its own on the account's own entries.
    fn refresh_gpus(&self, _run: &Arc<dyn Runner>, entries: &[ClusterEntry], _background: bool) -> usize {
        {
            let mut last = self.last_look.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|at| at.elapsed() < LOOK_EVERY) {
                return 0;
            }
            *last = Some(Instant::now());
        }
        let ids: Vec<&str> = entries.iter().filter(|e| !e.kind.is_local()).map(|e| e.id.as_str()).collect();
        self.rpc.call::<u64>(IFACE, self.obj, "refresh_gpus", json!([ids])).map_or(0, |n| n as usize)
    }
}

/// What the program has when the core gives no such object: the switch refused with the core's reason, no summary, no look.
pub struct RefusingClusterRegistry(pub String);

impl ClusterFacet for RefusingClusterRegistry {
    fn switch(&self, _dir: &Path, _data_dir: &Path, _user: &str, _role: Role, _id: &str) -> Result<ClusterEntry, String> {
        Err(self.0.clone())
    }
}
