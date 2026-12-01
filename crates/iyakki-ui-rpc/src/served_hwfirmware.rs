//! Hardware firmware over the UI socket (KI-1097): the Store's firmware button of the UI program. Before this file the agent facade left
//! `hw_firmware()` at its quiet default, so the card showed no plan and the accept did nothing (`plan_is_empty` said "nothing to do").
//! The object is `CoreHwFirmware`, one per connection, served by the core.
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused.
//! * Administrators: accepting the licences (`accept`) is for an administrator only, the rule the Setup page shows; the core checks it. Reading the
//!   plan and the card (`plan_is_empty`, `view_now`) needs only a signed-in person.
//! * The person accepts on the screen by sending the licence groups as WORDS (`LICENCE_GROUPS`, the groups the firmware knows). The screen never names
//!   a folder, a file, a stick, a cable, a path or a time: the core takes the data folder from its own service, the home of the account from the file
//!   rules, the clock from itself and the person's name from the connection. A group that is not a word of the list is refused in words.
//! * The install itself is not run here: the licence is recorded by the core and the install is the core's own start (`qi_start_hardware_firmware`,
//!   `served_quickinstall.rs`), which checks the recorded licence again.
//! * Audit: `hwfirmware.accept` with the account, the file count and the group words only (never a path, a file name or the digest).

// the names are the facade's own; the module is plain Rust
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use iyakki_agent_api::{HwAccepted, HwFirmwareFacet, HwView, ServicesHandle};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::{acting, administrator, LICENCE_GROUPS};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreHwFirmware";

/// The core's end: the real facet as the root object `CoreHwFirmware`.
pub(crate) fn serve_hw_firmware_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_hw_firmware" => ServedParts::need(&root.parts.hw_firmware, "hardware firmware").and_then(|facet| {
            let svc = root.svc.clone();
            let scope = root.parts.file_scope.clone();
            ser(&reg.add(Obj::Served(Arc::new(HwFirmwareObj { facet, svc, scope }))))
        }),
        _ => return None,
    })
}

/// The licence groups the screen may send: only the words of the list, each once.
fn groups(with: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for w in with {
        if !LICENCE_GROUPS.contains(&w.as_str()) {
            return Err("that licence group is not one this core knows".into());
        }
        if !out.contains(w) {
            out.push(w.clone());
        }
    }
    Ok(out)
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

struct HwFirmwareObj {
    facet: Arc<dyn HwFirmwareFacet>,
    svc: Arc<dyn ServicesHandle>,
    /// The file rules of the core: the account's home folder is read from them, never named by the screen.
    scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
}

impl HwFirmwareObj {
    fn home_of(&self, me: &str) -> Result<std::path::PathBuf, String> {
        let scope = ServedParts::need(&self.scope, "file rules")?;
        Ok(scope.home_root(me, self.svc.dir()))
    }
}

impl Served for HwFirmwareObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "plan_is_empty" => {
                acting(reg)?;
                ser(&self.facet.plan_is_empty(self.svc.dir()))
            }
            "view_now" => {
                let me = acting(reg)?;
                let home = self.home_of(&me)?;
                ser(&self.facet.view_now(self.svc.dir(), &home))
            }
            "accept" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let (with,): (Vec<String>,) = de(a)?;
                let with = groups(&with)?;
                let r: Result<HwAccepted, String> = self.facet.accept(self.svc.dir(), &with, &me, unix_now());
                if let Some(f) = reg.side().audit {
                    let outcome = match &r {
                        Ok(a) => format!("accepted {} files for the groups {with:?}", a.files),
                        Err(_) => format!("refused for the groups {with:?}"),
                    };
                    f("hwfirmware.accept", &format!("{me} via the UI program: {outcome}"));
                }
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The firmware facet as the program has it: asks the core for everything; names only the licence groups.
pub struct RemoteHwFirmware {
    rpc: Rpc,
    obj: u64,
}

impl RemoteHwFirmware {
    /// Ask the core for its firmware object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteHwFirmware>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_hw_firmware", json!([]))?;
        Ok(Arc::new(RemoteHwFirmware { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl HwFirmwareFacet for RemoteHwFirmware {
    fn plan_is_empty(&self, _data: &Path) -> bool {
        match self.ask::<bool>("plan_is_empty", json!([])) {
            Ok(v) => v,
            // the core did not answer: say there is a plan, so the card asks and the reason shows (never the quiet "nothing to do")
            Err(why) => {
                eprintln!("iyakki-ui: firmware plan: {why}");
                false
            }
        }
    }

    fn accept(&self, _data: &Path, with: &[String], _user: &str, _now: u64) -> Result<HwAccepted, String> {
        self.ask::<Result<HwAccepted, String>>("accept", json!([with]))?
    }

    fn view_now(&self, _data: &Path, _home: &Path) -> HwView {
        match self.ask::<HwView>("view_now", json!([])) {
            Ok(v) => v,
            Err(why) => HwView { summary: why, ..HwView::default() },
        }
    }
}

/// What the program has when the core gives no firmware object: the card shows the core's reason and every accept is refused with it.
pub struct RefusingHwFirmware(pub String);

impl HwFirmwareFacet for RefusingHwFirmware {
    fn plan_is_empty(&self, _data: &Path) -> bool {
        false
    }
    fn accept(&self, _data: &Path, _with: &[String], _user: &str, _now: u64) -> Result<HwAccepted, String> {
        Err(self.0.clone())
    }
    fn view_now(&self, _data: &Path, _home: &Path) -> HwView {
        HwView { summary: self.0.clone(), ..HwView::default() }
    }
}
