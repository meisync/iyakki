//! The media add-on check of the Browser pages over the UI socket (KI-1097 `avaddon`): is the add-on in the image, installed, complete? The Browser and the
//! browser sites page ask on every drawn frame. The object is `CoreAvAddon`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * The folder the screen passes is dropped: the core looks in its own data folder (`svc.dir()`).
//! * Nobody signed in is refused: the program then reads the add-on as not in the image (nothing it could offer would help).
//! * Reading is not audited and changes nothing.
//! * The wire carries a kind word and a list of words (no Option, no enum): `not_in_image`, `absent`, `incomplete` (with the missing libraries), `ready`.
//! * The page asks on every drawn frame, so the program keeps the answer for five seconds instead of calling the core each time.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::{AvAddonFacet, ServicesHandle};
use iyakki_shared::avaddon::Addon;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreAvAddon";
const KEEP: Duration = Duration::from_secs(5);

fn enc(a: &Addon) -> (String, Vec<String>) {
    match a {
        Addon::NotInImage => ("not_in_image".into(), Vec::new()),
        Addon::Absent => ("absent".into(), Vec::new()),
        Addon::Incomplete(m) => ("incomplete".into(), m.clone()),
        Addon::Ready => ("ready".into(), Vec::new()),
    }
}

/// A word the program does not know is read as "not in the image": it claims nothing is installed.
fn dec(kind: &str, missing: Vec<String>) -> Addon {
    match kind {
        "absent" => Addon::Absent,
        "incomplete" => Addon::Incomplete(missing),
        "ready" => Addon::Ready,
        _ => Addon::NotInImage,
    }
}

/// The core's end: the real facet as the root object `CoreAvAddon`.
pub(crate) fn serve_avaddon_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_avaddon" => ServedParts::need(&root.parts.avaddon, "media add-on check").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(AddonObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

struct AddonObj {
    facet: Arc<dyn AvAddonFacet>,
    svc: Arc<dyn ServicesHandle>,
}

impl Served for AddonObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        match method {
            "detect" => {
                acting(reg)?;
                ser(&enc(&self.facet.detect(self.svc.dir())))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The add-on check as the program has it: asked from the core, kept for five seconds.
pub struct RemoteAvAddon {
    rpc: Rpc,
    obj: u64,
    last: Mutex<Option<(Instant, Addon)>>,
}

impl RemoteAvAddon {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteAvAddon>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_avaddon", json!([]))?;
        Ok(Arc::new(RemoteAvAddon { rpc: rpc.clone(), obj, last: Mutex::new(None) }))
    }
}

impl Drop for RemoteAvAddon {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl AvAddonFacet for RemoteAvAddon {
    /// The folder is dropped: the core looks in its own data folder.
    fn detect(&self, _data: &Path) -> Addon {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, a)) = &*last {
            if at.elapsed() < KEEP {
                return a.clone();
            }
        }
        let a = self.rpc.call::<(String, Vec<String>)>(IFACE, self.obj, "detect", json!([])).map(|(k, m)| dec(&k, m)).unwrap_or(Addon::NotInImage);
        *last = Some((Instant::now(), a.clone()));
        a
    }
}

/// What the program has when the core gives no such object: the add-on reads as not in the image.
pub struct RefusingAvAddon(pub String);

impl AvAddonFacet for RefusingAvAddon {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_addon_state_survives_the_wire() {
        for a in [Addon::NotInImage, Addon::Absent, Addon::Incomplete(vec!["libx".into()]), Addon::Ready] {
            let (k, m) = enc(&a);
            assert_eq!(dec(&k, m), a);
        }
        assert_eq!(dec("nonsense", vec!["x".into()]), Addon::NotInImage);
    }

    #[test]
    fn a_refusing_check_says_not_in_the_image() {
        assert_eq!(RefusingAvAddon("not served".into()).detect(Path::new("/")), Addon::NotInImage);
    }
}
