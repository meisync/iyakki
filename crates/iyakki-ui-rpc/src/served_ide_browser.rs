//! The address rules of the IDE's Browser tab over the UI socket (KI-44703). A person typed `https://example.com` in the tab and the program's facade
//! answered `unavailable: this core does not serve this call`, so nothing loaded. The rules (what a typed address becomes, which hosts are the workspace's
//! own) live in the core, next to the assistant's own browser tools that share the list. The object is `CoreIdeBrowser`, one per connection.
//! WHAT: this file. WHY: KI-44703. HOW TO REMOVE: delete the file, its `mod`/`pub use` lines in lib.rs, the `ide_browser` field of `ServedParts` and of `RemoteAgentApi`
//! (agent_api.rs, with its two `idebrowser_*` methods), the line in `served_person.rs` and the `ide_browser` lines in `iyakki-compose/src/rpc.rs`.
//!
//! Rules: every call acts for the account signed in on the connection (the name the program sends is dropped); nobody signed in gets a refusal in words and
//! nothing is kept; the workspace name is only a key (at most 200 characters) and the host list at most 64 names of 253 characters.

use std::sync::Arc;

use iyakki_agent_api::IdeAddressFacet;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreIdeBrowser";
const MAX_WS: usize = 200;
const MAX_HOSTS: usize = 64;
const MAX_HOST: usize = 253;

/// The core's end: the real facet as the root object `CoreIdeBrowser`.
pub(crate) fn serve_ide_browser_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_ide_browser" => ServedParts::need(&root.parts.ide_browser, "the IDE browser rules").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(IdeBrowserObj { facet }))))),
        _ => return None,
    })
}

struct IdeBrowserObj {
    facet: Arc<dyn IdeAddressFacet>,
}

impl Served for IdeBrowserObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = acting(reg)?;
        match method {
            "normalize" => {
                let (ws, raw): (String, String) = de(a)?;
                if ws.len() > MAX_WS {
                    return ser(&Err::<String, String>("the workspace name is too long".into()));
                }
                ser(&self.facet.normalize(&me, &ws, &raw))
            }
            "set_trusted" => {
                let (ws, hosts): (String, Vec<String>) = de(a)?;
                if ws.len() > MAX_WS || hosts.len() > MAX_HOSTS || hosts.iter().any(|h| h.len() > MAX_HOST) {
                    return Err("too many or too long names".into());
                }
                self.facet.set_trusted(&me, &ws, hosts);
                ser(&true)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The program's end: the core's rules as the program's facet.
pub struct RemoteIdeBrowser {
    rpc: Rpc,
    obj: u64,
}

impl RemoteIdeBrowser {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteIdeBrowser>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_ide_browser", json!([]))?;
        Ok(Arc::new(RemoteIdeBrowser { rpc: rpc.clone(), obj }))
    }
}

impl IdeAddressFacet for RemoteIdeBrowser {
    // the account name the program names is dropped: the core acts for the account signed in on the connection
    fn normalize(&self, _user: &str, ws: &str, raw: &str) -> Result<String, String> {
        self.rpc.call::<Result<String, String>>(IFACE, self.obj, "normalize", json!([ws, raw]))?
    }
    fn set_trusted(&self, _user: &str, ws: &str, hosts: Vec<String>) {
        let _ = self.rpc.call::<bool>(IFACE, self.obj, "set_trusted", json!([ws, hosts]));
    }
}

impl Drop for RemoteIdeBrowser {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

#[cfg(test)]
#[path = "served_ide_browser_tests.rs"]
mod tests;
