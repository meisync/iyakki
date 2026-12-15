//! What the kernel offers about power, over the UI socket (KI-4027, KI-3974). Settings > Power of the UI program called `host_probe().power_caps(..)`, which
//! answered the trait's quiet default (no governors, no sleep state), so the page said "Power profile: not available" and "Sleep: not available" on a computer
//! whose kernel lists `performance powersave` and `freeze mem disk`. The reading is the core's (its own `/sys` and `/proc`); the folder the screen's
//! `PowerEnv` names is dropped. The object is `CorePowerRead`, one per connection.
//! WHAT: this file. WHY: KI-4027. HOW TO REMOVE: delete the file, its `mod`/`pub use` lines in lib.rs, the `power_read` field of `ServedParts`, the `power` field and
//! the two `power_*` methods of `RemoteHostProbe` (agent_api.rs), the line in `served_person.rs`, `with_power_read` and the `power_read` lines in `iyakki-compose/src/rpc.rs`.
//!
//! Rules: every call acts for the account signed in on the connection (nobody signed in gets "nothing offered" and nothing is read); reading is not audited;
//! the program keeps an answer for a second (the page asks on every drawn frame).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::PowerReadFacet;
use iyakki_shared::power::{Caps, Profile};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CorePowerRead";
const KEEP: Duration = Duration::from_secs(1);

/// The core's end: the real facet as the root object `CorePowerRead`.
pub(crate) fn serve_power_read_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_power_read" => ServedParts::need(&root.parts.power_read, "power facts").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(PowerObj { facet }))))),
        _ => return None,
    })
}

struct PowerObj {
    facet: Arc<dyn PowerReadFacet>,
}

impl Served for PowerObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        match method {
            "caps" => match acting(reg) {
                Ok(_) => ser(&self.facet.power_caps()),
                Err(_) => ser(&Caps::default()),
            },
            "current" => match acting(reg) {
                Ok(_) => ser(&self.facet.power_current()),
                Err(_) => ser(&Option::<Profile>::None),
            },
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

type Kept = Mutex<Option<(Instant, Caps, Option<Profile>)>>;

/// The facts as the program has them: asked from the core, kept for a second.
pub struct RemotePowerRead {
    rpc: Rpc,
    obj: u64,
    last: Kept,
}

impl RemotePowerRead {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemotePowerRead>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_power_read", json!([]))?;
        Ok(Arc::new(RemotePowerRead { rpc: rpc.clone(), obj, last: Mutex::new(None) }))
    }

    fn both(&self) -> (Caps, Option<Profile>) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, c, p)) = last.as_ref() {
            if at.elapsed() < KEEP {
                return (c.clone(), *p);
            }
        }
        let caps = self.rpc.call::<Caps>(IFACE, self.obj, "caps", json!([])).unwrap_or_default();
        let now = self.rpc.call::<Option<Profile>>(IFACE, self.obj, "current", json!([])).unwrap_or(None);
        *last = Some((Instant::now(), caps.clone(), now));
        (caps, now)
    }
}

impl PowerReadFacet for RemotePowerRead {
    fn power_caps(&self) -> Caps {
        self.both().0
    }
    fn power_current(&self) -> Option<Profile> {
        self.both().1
    }
}

/// What the program has when the core gives no such object: nothing is offered.
pub struct RefusingPowerRead(pub String);

impl PowerReadFacet for RefusingPowerRead {}
