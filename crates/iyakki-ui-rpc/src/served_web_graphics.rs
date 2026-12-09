//! The Browser's graphics settings over the UI socket (KI-1097): status, the mode (automatic, software, hardware), "try hardware again" and the
//! sentences a decision queues for the status line. Before this the program's facade answered the quiet default, so the Browser graphics page
//! showed "automatic" for ever and a change did nothing. Object: `CoreWebGraphics`, one per connection.
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection (nobody signed in: refused). A change (`set_mode`, `try_hardware_again`) needs
//!   an administrator: the machine's graphics is one setting for everybody. Reads need only a signed-in account.
//! * What: the data folder is the core's own; the screen never names a folder. A mode is one of three words (`Automatic`, `Software`, `Hardware`),
//!   anything else is refused by the wire. "Try hardware again" takes the GPU name from the core's own status, never from the screen.
//! * Audit: each change is one line of the core (`graphics.ui.<call>`: who, the mode word, done or the reason). Reads are not audited.

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::WebGraphicsFacet;
use iyakki_shared::webgraphics::{Mode, Pending, Status};
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreWebGraphics";
const NOT_ADMIN: &str = "Only an administrator can change the browser's graphics for the whole machine. Ask an administrator.";

/// The core's root accessor: the object for the connection, with the core's own data folder.
pub(crate) fn serve_web_graphics_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_web_graphics" => crate::served::ServedParts::need(&root.parts.web_graphics, "browser graphics").and_then(|facet| {
            let data = root.svc.dir().to_path_buf();
            ser(&reg.add(Obj::Served(Arc::new(WebGraphicsObj { facet, data }))))
        }),
        _ => return None,
    })
}

struct WebGraphicsObj {
    facet: Arc<dyn WebGraphicsFacet>,
    data: std::path::PathBuf,
}

fn audit_line(reg: &Registry<'_>, call: &str, who: &str, what: &str, outcome: &Result<(), String>) {
    if let Some(f) = reg.side().audit {
        let end = match outcome {
            Ok(()) => "done".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        f(&format!("graphics.ui.{call}"), &format!("{who} via the UI program: {what} {end}"));
    }
}

impl Served for WebGraphicsObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))?;
        let data: &Path = &self.data;
        match method {
            "status" => ser(&self.facet.status(data)),
            "load_mode" => ser(&self.facet.load_mode(data)),
            "take_pending" => ser(&self.facet.take_pending()),
            "set_mode" => {
                let (mode,): (Mode,) = de(a)?;
                let r = if reg.admin_of(&me)? { self.facet.set_mode(data, mode) } else { Err(NOT_ADMIN.to_string()) };
                audit_line(reg, "set_mode", &me, &format!("mode {}", mode.id()), &r);
                ser(&r)
            }
            "try_hardware_again" => {
                // the GPU the decision is about is the core's own reading, never the screen's word (the arguments are not read)
                let gpu = self.facet.status(data).gpu;
                let r = if reg.admin_of(&me)? { self.facet.try_hardware_again(data, &gpu) } else { Err(NOT_ADMIN.to_string()) };
                audit_line(reg, "try_hardware_again", &me, "hardware again", &r);
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// `WebGraphicsFacet` over the connection. A call the core did not answer is told in the status line (`line`, `detail`) with the core's reason
/// and logged once; a change that was not made is an `Err` with that reason, never a silent success.
pub struct RemoteWebGraphics {
    rpc: Rpc,
    obj: u64,
}

impl Drop for RemoteWebGraphics {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl RemoteWebGraphics {
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteWebGraphics>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_web_graphics", json!([]))?;
        Ok(Arc::new(RemoteWebGraphics { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args).map_err(|e| {
            eprintln!("iyakki-ui: browser graphics {method}: the core did not answer: {e}");
            e
        })
    }
}

impl WebGraphicsFacet for RemoteWebGraphics {
    fn status(&self, _data: &Path) -> Status {
        match self.ask::<Status>("status", json!([])) {
            Ok(s) => s,
            Err(why) => Status { mode: Mode::Automatic, software: false, gpu: String::new(), line: format!("unavailable: {why}"), detail: why, fallback: false, offer: false, read_only: None, accel_parts: Vec::new() },
        }
    }
    fn load_mode(&self, _data: &Path) -> (Mode, Option<String>) {
        self.ask::<(Mode, Option<String>)>("load_mode", json!([])).unwrap_or((Mode::Automatic, None))
    }
    fn set_mode(&self, _data: &Path, mode: Mode) -> Result<(), String> {
        self.ask::<Result<(), String>>("set_mode", json!([mode])).unwrap_or_else(Err)
    }
    fn try_hardware_again(&self, _data: &Path, _gpu: &str) -> Result<(), String> {
        self.ask::<Result<(), String>>("try_hardware_again", json!([])).unwrap_or_else(Err)
    }
    fn take_pending(&self) -> Vec<Pending> {
        self.ask::<Vec<Pending>>("take_pending", json!([])).unwrap_or_default()
    }
}

/// What the program holds when the core gives no object: the status says why, and every change is refused with that reason.
pub struct RefusingWebGraphics(pub String);

impl WebGraphicsFacet for RefusingWebGraphics {
    fn status(&self, _data: &Path) -> Status {
        Status { mode: Mode::Automatic, software: false, gpu: String::new(), line: format!("unavailable: {}", self.0), detail: self.0.clone(), fallback: false, offer: false, read_only: None, accel_parts: Vec::new() }
    }
    fn set_mode(&self, _data: &Path, _mode: Mode) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn try_hardware_again(&self, _data: &Path, _gpu: &str) -> Result<(), String> {
        Err(self.0.clone())
    }
}
