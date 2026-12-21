//! The GPU page over the UI socket (KI-1097): the shell's GPU page of the UI program. Before this file `gpu_page()` was the agent facade's quiet
//! default, so the page showed no devices and its background refresh never ran. The object is `CoreGpuPage`, one per connection, served by the core.
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused. The page is read-only: the report and the
//!   refresh read the kernel log and the cluster's pods; nothing is installed or changed here.
//! * What the screen names: nothing. The report reads the machine's own root (`/`) and the core's data folder; the refresh runs with the core's own
//!   service handle (the screen never hands a service or a closure over the socket).
//! * Audit: none. The page writes nothing.

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::{GpuPageFacet, ServicesHandle};
use iyakki_shared::gpu::Report;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreGpuPage";

/// The core's end: the real facet as the root object `CoreGpuPage`.
pub(crate) fn serve_gpu_page_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_gpu_page" => ServedParts::need(&root.parts.gpu_page, "GPU page").and_then(|facet| {
            let svc = root.svc.clone();
            ser(&reg.add(Obj::Served(Arc::new(GpuPageObj { facet, svc }))))
        }),
        _ => return None,
    })
}

struct GpuPageObj {
    facet: Arc<dyn GpuPageFacet>,
    svc: Arc<dyn ServicesHandle>,
}

impl Served for GpuPageObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        match method {
            "quick_report" => {
                acting(reg)?;
                ser(&self.facet.quick_report(Path::new("/"), self.svc.dir()))
            }
            "refresh" => {
                acting(reg)?;
                // the core's own handle, as the core's facet takes it: the screen never sends it
                self.facet.refresh_async(self.svc.clone().as_any_arc());
                ser(&true)
            }
            "take_background" => {
                acting(reg)?;
                // the answer of the refresh that ran in this (the core's) process, handed over once
                ser(&self.facet.take_background())
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The GPU page as the program has it: asks the core for the report and the refresh; keeps nothing.
pub struct RemoteGpuPage {
    rpc: Rpc,
    obj: u64,
}

impl RemoteGpuPage {
    /// Ask the core for its GPU object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteGpuPage>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_gpu_page", json!([]))?;
        Ok(Arc::new(RemoteGpuPage { rpc: rpc.clone(), obj }))
    }
}

impl GpuPageFacet for RemoteGpuPage {
    fn quick_report(&self, _root: &Path, _data: &Path) -> Report {
        match self.rpc.call::<Report>(IFACE, self.obj, "quick_report", json!([])) {
            Ok(r) => r,
            // the page shows the core's reason in its own line, not an empty page
            Err(why) => Report { pods_note: why, ..Report::default() },
        }
    }

    fn refresh_async(&self, _svc: Arc<dyn std::any::Any + Send + Sync>) {
        if let Err(why) = self.rpc.call::<bool>(IFACE, self.obj, "refresh", json!([])) {
            eprintln!("iyakki-ui: GPU page refresh: {why}");
        }
    }

    fn take_background(&self) -> Option<iyakki_shared::gpu_steps::Background> {
        self.rpc.call::<Option<iyakki_shared::gpu_steps::Background>>(IFACE, self.obj, "take_background", json!([])).unwrap_or(None)
    }
}
