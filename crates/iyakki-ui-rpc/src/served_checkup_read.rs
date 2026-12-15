//! The machine check-up's reading, over the UI socket (KI-9172). The Check-up app of the UI program asked `b0().checkup().inventory(..)`, which in that program is the
//! facade's quiet default (an empty machine), so every step that reads the machine said "No network adapter is listed", "No Bluetooth adapter is listed" or "No
//! graphics card is listed" on a computer that has them. The reading is the core's (its own `/sys` and `/proc`); the screens are the program's (it drives them) and are
//! passed along. The speaker test's tone is served the same way. The object is `CoreCheckupRead`, one per connection.
//! WHAT: this file. WHY: KI-9172. HOW TO REMOVE: delete the file, its `mod`/`pub use` lines in lib.rs, the `checkup_read` field of `ServedParts`, the `checkup` field of
//! `ProgramB0` and its `checkup` method (agent_api.rs), the line in `served_person.rs`, `with_checkup_read` and the `checkup_read` lines in `iyakki-compose/src/rpc.rs`.
//!
//! Rules: every call acts for the account signed in on the connection (nobody signed in gets an empty machine and no tone, nothing is read); reading is not audited.

use std::sync::Arc;

use iyakki_agent_api::CheckupFacet;
use iyakki_shared::checkup::{Inventory, ScreenOut};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreCheckupRead";

/// The core's end: the real facet as the root object `CoreCheckupRead`.
pub(crate) fn serve_checkup_read_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_checkup_read" => ServedParts::need(&root.parts.checkup_read, "the check-up reading").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(CheckupObj { facet }))))),
        _ => return None,
    })
}

struct CheckupObj {
    facet: Arc<dyn CheckupFacet>,
}

impl Served for CheckupObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "inventory" => match acting(reg) {
                Ok(_) => {
                    let (screens,): (Vec<ScreenOut>,) = de(a)?;
                    ser(&self.facet.inventory(screens))
                }
                Err(_) => ser(&Inventory::default()),
            },
            "tone_wav" => match acting(reg) {
                Ok(_) => ser(&self.facet.tone_wav()),
                Err(_) => ser(&Vec::<u8>::new()),
            },
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The reading as the program has it: asked from the core each time (a step reads when the person presses Check now, not on every frame).
pub struct RemoteCheckupRead {
    rpc: Rpc,
    obj: u64,
}

impl RemoteCheckupRead {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteCheckupRead>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_checkup_read", json!([]))?;
        Ok(Arc::new(RemoteCheckupRead { rpc: rpc.clone(), obj }))
    }
}

impl CheckupFacet for RemoteCheckupRead {
    fn inventory(&self, screens: Vec<ScreenOut>) -> Inventory {
        self.rpc.call::<Inventory>(IFACE, self.obj, "inventory", json!([screens])).unwrap_or_default()
    }
    fn tone_wav(&self) -> Vec<u8> {
        self.rpc.call::<Vec<u8>>(IFACE, self.obj, "tone_wav", json!([])).unwrap_or_default()
    }
}

/// What the program has when the core gives no such object: an empty machine, as before.
pub struct RefusingCheckupRead(pub String);

impl CheckupFacet for RefusingCheckupRead {}
