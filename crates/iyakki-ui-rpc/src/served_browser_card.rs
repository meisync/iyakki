//! The Store card of the optional browser package, over the UI socket (KI-16420). The Store page of the UI program asked `b0().quickinstall()
//! .browser_package_card(..)`, which in that program is the facade's quiet default ("the browser package card is not available here"), so the card showed
//! the helper package's text and a store error although the pinned store was fine and Install (a job of the core) worked. The card is the core's: it
//! holds the pinned store's key and certificate and the transport; the program only asks, and the core reads its own data folder (the program's folder
//! never crosses). The reason of a failed read is the core's own sentence.
//! WHAT: this file. WHY: KI-16420. HOW TO REMOVE: delete the file, its `mod`/`pub use` lines in lib.rs, the `quickinstall` field of `ProgramB0` and its
//! method (agent_api.rs), the line in `served_person.rs`.
//!
//! Rules: every call acts for the account signed in on the connection (nobody signed in is refused and nothing is read); reading is not audited.

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::QuickInstallFacet;
use serde_json::{json, Value};

use crate::served_quickinstall::acting;
use crate::{ser, Registry, Rpc, ServicesRoot};

const METHOD: &str = "core_browser_package_card";

/// The core's end: the card of the pinned store, read with the core's own data folder and transport.
pub(crate) fn serve_browser_card_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    if method != METHOD {
        return None;
    }
    Some(acting(reg).and_then(|_| {
        let facet = crate::served::ServedParts::need(&root.parts.quick_card, "the browser package card")?;
        let svc = &root.svc;
        let lines = facet.browser_package_card(svc.dir(), svc.quick_upstream())?;
        ser(&lines)
    }))
}

/// The quick-install facet of the program: the card is asked of the core; every other call keeps the facet's own default.
pub struct RemoteQuickCard {
    rpc: Rpc,
}

impl RemoteQuickCard {
    pub fn new(rpc: &Rpc) -> RemoteQuickCard {
        RemoteQuickCard { rpc: rpc.clone() }
    }
}

impl QuickInstallFacet for RemoteQuickCard {
    /// A network read in the core: the callers run it off the screen's thread. The program's folder and transport are not sent.
    fn browser_package_card(&self, _data: &Path, _upstream: Arc<dyn iyakki_proxy::Upstream>) -> Result<Vec<String>, String> {
        self.rpc.call::<Vec<String>>("ServicesHandle", 0, METHOD, json!([]))
    }
}
