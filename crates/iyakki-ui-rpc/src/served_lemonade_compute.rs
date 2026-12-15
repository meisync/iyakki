//! Where Lemonade runs its models, over the UI socket (KI-1097 `lemonade_compute`): the choice read from the core. The object is
//! `CoreLemonadeCompute`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * The choice is the core's own, read from its own data folder. The folder the screen passes is dropped.
//! * Nobody signed in gets the default (the GPU) and nothing is read.
//! * Reading is not audited; the change goes through the compute backend, which has its own rules.
//! * The page asks on every drawn frame, so the program keeps the answer for a second instead of calling the core each time.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::{LemonadeComputeFacet, ServicesHandle};
use iyakki_shared::gpu_steps::Compute;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreLemonadeCompute";
const KEEP: Duration = Duration::from_secs(1);

/// The core's end: the real facet as the root object `CoreLemonadeCompute`.
pub(crate) fn serve_lemonade_compute_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_lemonade_compute" => ServedParts::need(&root.parts.lemonade_compute, "Lemonade compute choice").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(LemonadeObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

struct LemonadeObj {
    facet: Arc<dyn LemonadeComputeFacet>,
    svc: Arc<dyn ServicesHandle>,
}

impl Served for LemonadeObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        match method {
            "compute" => match acting(reg) {
                Ok(_) => ser(&self.facet.lemonade_compute(self.svc.dir())),
                Err(_) => ser(&Compute::Gpu),
            },
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The choice as the program has it: asked from the core, kept for a second.
pub struct RemoteLemonadeCompute {
    rpc: Rpc,
    obj: u64,
    last: Mutex<Option<(Instant, Compute)>>,
}

impl RemoteLemonadeCompute {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteLemonadeCompute>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_lemonade_compute", json!([]))?;
        Ok(Arc::new(RemoteLemonadeCompute { rpc: rpc.clone(), obj, last: Mutex::new(None) }))
    }
}

impl LemonadeComputeFacet for RemoteLemonadeCompute {
    /// The folder is dropped: the core reads its own.
    fn lemonade_compute(&self, _data: &Path) -> Compute {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, c)) = *last {
            if at.elapsed() < KEEP {
                return c;
            }
        }
        let c = self.rpc.call::<Compute>(IFACE, self.obj, "compute", json!([])).unwrap_or(Compute::Gpu);
        *last = Some((Instant::now(), c));
        c
    }
}

/// What the program has when the core gives no such object: the default.
pub struct RefusingLemonadeCompute(pub String);

impl LemonadeComputeFacet for RefusingLemonadeCompute {}
