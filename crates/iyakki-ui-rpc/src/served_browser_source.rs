//! The wake-word page's "is this person in a web browser session" over the UI socket (KI-1097). Before this the program's facade answered the quiet
//! default (`false`), so the shell's wake word listened to a person whose media came from a browser: the answer was never asked of the core.
//! Object: `CoreBrowserSource`, one per connection.
//!
//! The rules, kept in this one file:
//! * Who: the call acts for the account signed in on the connection (nobody signed in: refused). A name that is not that account is answered `false`
//!   (the core never says whether another person is in a session).
//! * What: a yes or no. Nothing is written, nothing is audited (a read of a session flag is not a change).

use std::sync::Arc;

use iyakki_agent_api::BrowserSourceFacet;
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreBrowserSource";

/// The core's root accessor: the object for the connection.
pub(crate) fn serve_browser_source_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_browser_source" => crate::served::ServedParts::need(&root.parts.browser_source, "browser sessions").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(BrowserSourceObj { facet }))))),
        _ => return None,
    })
}

struct BrowserSourceObj {
    facet: Arc<dyn BrowserSourceFacet>,
}

impl Served for BrowserSourceObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))?;
        match method {
            "browser_session_active" => {
                let (user,): (String,) = de(a)?;
                // only the account of this connection is asked about; any other name is answered no
                ser(&(user == me && self.facet.browser_session_active(&me)))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// `BrowserSourceFacet` over the connection. A call the core did not answer reads as "a session is active" (fail closed): the wake word then does
/// not listen on this machine's microphone, and the failure is logged. The screen never decides this on its own.
pub struct RemoteBrowserSource {
    rpc: Rpc,
    obj: u64,
}

impl Drop for RemoteBrowserSource {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl RemoteBrowserSource {
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteBrowserSource>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_browser_source", json!([]))?;
        Ok(Arc::new(RemoteBrowserSource { rpc: rpc.clone(), obj }))
    }
}

impl BrowserSourceFacet for RemoteBrowserSource {
    fn browser_session_active(&self, user: &str) -> bool {
        match self.rpc.call::<bool>(IFACE, self.obj, "browser_session_active", json!([user])) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("iyakki-ui: browser sessions: the core did not answer: {e}");
                true
            }
        }
    }
}

/// What the program holds when the core gives no object: a wake word that cannot ask the core listens on nothing (fail closed); the reason is
/// written once when the program starts (`RemoteAgentApi::new`).
pub struct RefusingBrowserSource(pub String);

impl BrowserSourceFacet for RefusingBrowserSource {
    fn browser_session_active(&self, _user: &str) -> bool {
        true
    }
}
