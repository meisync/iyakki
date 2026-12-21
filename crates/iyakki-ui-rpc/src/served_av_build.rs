//! The media add-on's build consent and codec policy over the UI socket (KI-1097 `av_build`). The Store page asks `consent` for the words the person
//! reads before the add-on is built on this computer, and the Browser settings ask `codecs_policy` for what the tenant says about the add-on's decoders.
//! Both answered the quiet default (an error, then "no tenant setting"), so the consent card said it was unavailable and a tenant's "no decoders"
//! was not seen by the page. The object is `CoreAvBuild`, made by the root call `core_av_build`.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Who: the account signed in on the connection. Nobody signed in is refused in words (`consent`) or reads as "no tenant setting" (`codecs_policy`).
//! * `codecs_policy` takes NO user name: the core uses the account of the connection, so a screen cannot ask what the tenant says about another person.
//! * `consent` takes the text of the add-on map the page holds (at most 256 KiB); the words come back from the core's own reading of it. The build itself
//!   is not part of this object and is not started by it.
//! * The wire carries words and lists only: the policy is a list of zero or one yes/no (a bare `None` would arrive as null).
//! * Reading only: nothing is written and nothing is audited.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::AvBuildFacet;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreAvBuild";
/// The longest add-on map text the core reads.
pub const MAX_MAP: usize = 256 * 1024;
/// How long the program keeps the codec policy (the page asks on drawn frames).
const KEEP: Duration = Duration::from_secs(5);

/// The core's end: the real facet as the root object `CoreAvBuild`, made by the root call `core_av_build`.
pub(crate) fn serve_av_build_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_av_build" => ServedParts::need(&root.parts.av_build, "media add-on build consent").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(BuildObj { facet }))))),
        _ => return None,
    })
}

struct BuildObj {
    facet: Arc<dyn AvBuildFacet>,
}

impl Served for BuildObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "consent" => {
                let (map_text,): (String,) = de(a)?;
                acting(reg)?;
                if map_text.len() > MAX_MAP {
                    return ser(&Err::<Vec<String>, String>("That add-on map is too long to read.".into()));
                }
                ser(&self.facet.consent(&map_text))
            }
            "codecs_policy" => {
                let me = acting(reg)?;
                ser(&self.facet.codecs_policy(&me).into_iter().collect::<Vec<bool>>())
            }
            // the person pressed the button after the consent text: the core records the request in its own data folder (the program
            // is not the one that owns it), for the account signed in
            "request_build" => {
                acting(reg)?;
                ser(&self.facet.request_build())
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The build consent as the program has it: asked from the core; the codec policy is kept for five seconds.
pub struct RemoteAvBuild {
    rpc: Rpc,
    obj: u64,
    policy: Mutex<Option<(Instant, Option<bool>)>>,
}

impl RemoteAvBuild {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteAvBuild>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_av_build", json!([]))?;
        Ok(Arc::new(RemoteAvBuild { rpc: rpc.clone(), obj, policy: Mutex::new(None) }))
    }
}

impl Drop for RemoteAvBuild {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl AvBuildFacet for RemoteAvBuild {
    fn consent(&self, map_text: &str) -> Result<Vec<String>, String> {
        self.rpc.call::<Result<Vec<String>, String>>(IFACE, self.obj, "consent", json!([map_text])).unwrap_or_else(Err)
    }
    /// The user name the program passes is not sent: the core uses the account of the connection.
    fn codecs_policy(&self, _user: &str) -> Option<bool> {
        let mut last = self.policy.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, p)) = &*last {
            if at.elapsed() < KEEP {
                return *p;
            }
        }
        let p = self.rpc.call::<Vec<bool>>(IFACE, self.obj, "codecs_policy", json!([])).ok().and_then(|v| v.into_iter().next());
        *last = Some((Instant::now(), p));
        p
    }
    fn request_build(&self) -> Result<(), String> {
        self.rpc.call::<Result<(), String>>(IFACE, self.obj, "request_build", json!([])).unwrap_or_else(Err)
    }
}

/// What the program has when the core serves no such object: the consent says why, and no tenant setting is read.
pub struct RefusingAvBuild(pub String);

impl AvBuildFacet for RefusingAvBuild {
    fn consent(&self, _map_text: &str) -> Result<Vec<String>, String> {
        Err(self.0.clone())
    }
    fn request_build(&self) -> Result<(), String> {
        Err(self.0.clone())
    }
}
