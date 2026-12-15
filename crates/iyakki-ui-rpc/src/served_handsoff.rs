//! The Hands-off settings over the UI socket (F-IDE-84): the screen in the UI program asks the core for one workspace's Hands-off, and answers its question.
//! Served as one object, `CoreHandsOff`, made by the root call `core_handsoff`.
//! WHAT: this whole file. WHY: the settings are the core's (`HandsOffStore`, the trusted-computer switch, the vault's names); the screen holds none of them.
//! HOW TO REMOVE: delete the file, its `mod`/`pub use` lines in lib.rs, the `handsoff` field of `ServedParts` (served.rs) and its lines in `served_person.rs`,
//! `agent_api.rs` and `iyakki-compose/src/rpc.rs`.
//!
//! The rules, kept in this one file (the screen's own checks are not trusted):
//! * Who: every call acts for the account signed in on the connection; nobody signed in is refused. The role is read from the core's accounts: the
//!   screen sends neither.
//! * Change: a change is `propose` (a question, nothing written) and then `decide` with the yes; the question is audited as a card shown and the yes as
//!   `features`-style lines by the facet (`devmode.handsoff.set` / `.off`, folder name and secret names only).
//! * Sizes: a workspace path at most 4096 bytes, at most 32 secret names of at most 128 bytes, a namespace at most 63.

use std::sync::Arc;

use iyakki_agent_api::{HandsOffFacet, HandsOffInfo, HandsOffQuestion};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreHandsOff";
const MAX_PATH: usize = 4096;
const MAX_NAME: usize = 128;
const MAX_SECRETS: usize = 32;

pub(crate) fn serve_handsoff_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_handsoff" => ServedParts::need(&root.parts.handsoff, "Hands-off settings").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(HandsOffObj { facet }))))),
        _ => return None,
    })
}

/// The sizes of one call, in words (checked before anything reaches the facet).
fn check_sizes(workspace: &str, secrets: &[String], namespace: Option<&str>) -> Result<(), String> {
    if workspace.len() > MAX_PATH {
        return Err("a workspace path is at most 4096 bytes".into());
    }
    if secrets.len() > MAX_SECRETS || secrets.iter().any(|s| s.len() > MAX_NAME) {
        return Err(format!("at most {MAX_SECRETS} secrets, each named in at most {MAX_NAME} bytes"));
    }
    if namespace.is_some_and(|n| n.len() > 63) {
        return Err("a namespace name is at most 63 characters".into());
    }
    Ok(())
}

struct HandsOffObj {
    facet: Arc<dyn HandsOffFacet>,
}

impl Served for HandsOffObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = acting(reg)?;
        let policy = reg.policy_of(&me)?;
        match method {
            "state" => {
                let (workspace,): (String,) = de(a)?;
                if let Err(e) = check_sizes(&workspace, &[], None) {
                    return ser(&Err::<HandsOffInfo, String>(e));
                }
                ser(&self.facet.state(&policy, &me, &workspace))
            }
            "propose" => {
                let (workspace, on, secrets, namespace): (String, bool, Vec<String>, Option<String>) = de(a)?;
                if let Err(e) = check_sizes(&workspace, &secrets, namespace.as_deref()) {
                    return ser(&Err::<HandsOffQuestion, String>(e));
                }
                let r = self.facet.propose(&policy, &me, &workspace, on, &secrets, namespace.as_deref());
                if let Some(f) = reg.side().audit {
                    f("handsoff.question", &format!("{me} via the UI program: {}", if r.is_ok() { "a question was shown" } else { "refused" }));
                }
                ser(&r)
            }
            "decide" => {
                let (workspace, call, approve): (String, String, bool) = de(a)?;
                if let Err(e) = check_sizes(&workspace, &[], None) {
                    return ser(&Err::<String, String>(e));
                }
                if call.len() > 32 {
                    return ser(&Err::<String, String>("a question id is at most 32 characters".into()));
                }
                ser(&self.facet.decide(&policy, &me, &workspace, &call, approve))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The settings as the program has them: asks the core for everything; the screen sends no account name and no role.
pub struct RemoteHandsOff {
    rpc: Rpc,
    obj: u64,
}

impl RemoteHandsOff {
    /// Ask the core for its Hands-off object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteHandsOff>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_handsoff", json!([]))?;
        Ok(Arc::new(RemoteHandsOff { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl HandsOffFacet for RemoteHandsOff {
    fn state(&self, _policy: &iyakki_sec::policy::Policy, _user: &str, workspace: &str) -> Result<HandsOffInfo, String> {
        self.ask::<Result<HandsOffInfo, String>>("state", json!([workspace]))?
    }
    fn propose(&self, _policy: &iyakki_sec::policy::Policy, _user: &str, workspace: &str, on: bool, secrets: &[String], namespace: Option<&str>) -> Result<HandsOffQuestion, String> {
        self.ask::<Result<HandsOffQuestion, String>>("propose", json!([workspace, on, secrets, namespace]))?
    }
    fn decide(&self, _policy: &iyakki_sec::policy::Policy, _user: &str, workspace: &str, call: &str, approve: bool) -> Result<String, String> {
        self.ask::<Result<String, String>>("decide", json!([workspace, call, approve]))?
    }
}

/// What the program has when the core gives no Hands-off object: every call refuses with the core's reason.
pub struct RefusingHandsOff(pub String);

impl HandsOffFacet for RefusingHandsOff {
    fn state(&self, _p: &iyakki_sec::policy::Policy, _u: &str, _w: &str) -> Result<HandsOffInfo, String> {
        Err(self.0.clone())
    }
    fn propose(&self, _p: &iyakki_sec::policy::Policy, _u: &str, _w: &str, _on: bool, _s: &[String], _n: Option<&str>) -> Result<HandsOffQuestion, String> {
        Err(self.0.clone())
    }
    fn decide(&self, _p: &iyakki_sec::policy::Policy, _u: &str, _w: &str, _c: &str, _a: bool) -> Result<String, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_limited_before_anything_reaches_the_facet() {
        assert!(check_sizes("/work/shop", &["a".into()], Some("shop-dev")).is_ok());
        assert!(check_sizes(&"x".repeat(MAX_PATH + 1), &[], None).is_err());
        assert!(check_sizes("/w", &vec!["a".to_string(); MAX_SECRETS + 1], None).is_err());
        assert!(check_sizes("/w", &["x".repeat(MAX_NAME + 1)], None).is_err());
        assert!(check_sizes("/w", &[], Some(&"n".repeat(64))).is_err());
    }

    #[test]
    fn a_core_without_the_object_refuses_every_call_with_its_reason() {
        let r = RefusingHandsOff("no hands-off here".into());
        let p = iyakki_sec::policy::Role::Admin.template();
        assert_eq!(r.state(&p, "ann", "/w").unwrap_err(), "no hands-off here");
        assert!(r.propose(&p, "ann", "/w", true, &[], None).is_err() && r.decide(&p, "ann", "/w", "h1", true).is_err());
    }
}
