//! The plain calls of `HelpersB6` over the UI socket (KI-1097 `helpers_b6`): the Apps access page (`access_revoke`, `access_limit`), the download-list check
//! (`dl_fetch_*`), the add-on plan of the Store card (`avaddon_plan`) and the privacy zone of a model provider (`router_zone`). The object is
//! `CoreHelpersB6`, one per connection.
//!
//! NOT served, and named in the golden list with the reason: `camera_feed` (a live hub and a closure) and `deploy_kit`
//! (a live object of many calls). In the program they answer the trait defaults.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused.
//! * Folders: the screen passes none. The core uses its own data folder (`svc.dir()`) and its own download-list folder (`svc.clis().manifest_dir()`).
//! * Administrators: `access_revoke`, `access_limit`, `dl_fetch_start` and `dl_fetch_take_audit` need the administrator rule of the page
//!   (`manage_settings`, read from the core's accounts). Reading the status, the add-on plan and the zone need only a signed-in person.
//! * Words: an installation and a capability are short words of letters, digits and `-_.:@+`; anything else is refused in words. The time limit is sent as a
//!   list of none or one number (no Option on the wire); the core's own range check (1 hour to 366 days) is the last word.
//! * Zone: a pure reading of the provider's kind and address. The screen's copy is sent without its key reference or model lists; a missing or unreadable
//!   answer is the least private zone (the internet).
//! * Audit: `access.revoke` and `access.limit` with the account and the two words and the outcome only; `dl_fetch_take_audit` returns the core's own lines.
//! * The wire carries lists and words only: the check status is `[running, [at], result, [notice]]`, the plan is `[has_source, review]`.
//! * The pages ask on every drawn frame, so the program keeps the status for one second, the plan for five and the zone of an address for good (up to 64).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::{AvaddonPlan, HelpersB6, ServicesHandle};
use iyakki_shared::dlmanifest_fetch::CheckStatus;
use iyakki_shared::providers::ProviderCfg;
use iyakki_shared::router_registry::Zone;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::{acting, administrator};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreHelpersB6";
const STATUS_KEEP: Duration = Duration::from_secs(1);
const PLAN_KEEP: Duration = Duration::from_secs(5);
const ZONES_MAX: usize = 64;
const MAX_WORD: usize = 96;
const MAX_URL: usize = 2048;
const BAD_WORD: &str = "That installation or capability is not a name this core accepts.";

/// A word the Apps access page names: short, no path, no space.
fn word_ok(w: &str) -> bool {
    !w.is_empty() && w.len() <= MAX_WORD && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:@+".contains(c))
}

fn audit(reg: &Registry<'_>, call: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("access.{call}"), &format!("{who} via the UI program: {what}"));
    }
}

fn enc_status(s: &CheckStatus) -> (bool, Vec<u64>, String, Vec<String>) {
    (s.running, s.at.into_iter().collect(), s.result.clone(), s.notice.clone().into_iter().collect())
}

fn dec_status(w: (bool, Vec<u64>, String, Vec<String>)) -> CheckStatus {
    CheckStatus { running: w.0, at: w.1.first().copied(), result: w.2, notice: w.3.into_iter().next() }
}

/// What the screen's copy of a provider carries over the wire: the kind and the address decide the zone, nothing else.
fn trimmed(cfg: &ProviderCfg) -> ProviderCfg {
    let mut c = cfg.clone();
    c.key_ref = None;
    c.models.clear();
    c.default_model = None;
    c.model_kinds.clear();
    c
}

/// The core's end: the real helpers as the root object `CoreHelpersB6`.
pub(crate) fn serve_helpers_b6_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_helpers_b6" => ServedParts::need(&root.parts.helpers_b6, "helpers of the access, download and router pages").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(HelpersObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

struct HelpersObj {
    facet: Arc<dyn HelpersB6>,
    svc: Arc<dyn ServicesHandle>,
}

impl Served for HelpersObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "access_revoke" => {
                let (installation, capability): (String, String) = de(a)?;
                let me = acting(reg)?;
                administrator(reg, &me)?;
                if !word_ok(&installation) || !word_ok(&capability) {
                    return ser(&Err::<bool, String>(BAD_WORD.into()));
                }
                let r = self.facet.access_revoke(self.svc.dir(), &installation, &capability);
                audit(reg, "revoke", &me, &format!("{installation} {capability}: {}", outcome(&r)));
                ser(&r)
            }
            "access_limit" => {
                let (installation, capability, hours): (String, String, Vec<u32>) = de(a)?;
                let me = acting(reg)?;
                administrator(reg, &me)?;
                if !word_ok(&installation) || !word_ok(&capability) || hours.len() > 1 {
                    return ser(&Err::<bool, String>(BAD_WORD.into()));
                }
                let r = self.facet.access_limit(self.svc.dir(), &installation, &capability, hours.first().copied());
                audit(reg, "limit", &me, &format!("{installation} {capability}: {}", outcome(&r)));
                ser(&r)
            }
            "dl_fetch_start" => {
                let (force,): (bool,) = de(a)?;
                let me = acting(reg)?;
                administrator(reg, &me)?;
                ser(&self.facet.dl_fetch_start(&self.svc.clis().manifest_dir(), force))
            }
            "dl_fetch_take_audit" => {
                let me = acting(reg)?;
                // the lines are taken once: a person who may not run the check does not empty them
                if !reg.admin_of(&me)? {
                    return ser(&Vec::<(String, String)>::new());
                }
                ser(&self.facet.dl_fetch_take_audit())
            }
            "dl_fetch_status" => {
                acting(reg)?;
                ser(&enc_status(&self.facet.dl_fetch_status(&self.svc.clis().manifest_dir())))
            }
            "avaddon_plan" => {
                acting(reg)?;
                let p = self.facet.avaddon_plan(self.svc.dir());
                ser(&(p.has_source, p.review))
            }
            "git_http" => {
                let me = acting(reg)?;
                let audit = reg.side().audit;
                let keys = self.svc.git_keys(&me, std::sync::Arc::new(|_, _| {}), Arc::new(iyakki_shared::gitkeys::Session { pass: Default::default(), approved: Default::default() }));
                crate::served_githost::host_send(self.facet.git_http().as_ref(), &keys.conns(), &|w, d| {
                    if let Some(f) = &audit {
                        f(w, &format!("{me} via the UI program: {d}"))
                    }
                }, a)
            }
            "router_zone" => {
                let (cfg,): (ProviderCfg,) = de(a)?;
                acting(reg)?;
                if cfg.base_url.as_ref().is_some_and(|u| u.len() > MAX_URL) {
                    return ser(&Zone::Internet);
                }
                ser(&self.facet.router_zone(&trimmed(&cfg)))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

fn outcome(r: &Result<bool, String>) -> &'static str {
    match r {
        Ok(true) => "changed",
        Ok(false) => "not held",
        Err(_) => "refused",
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The helpers as the program has them: asked from the core. `git_http`, `camera_feed` and `deploy_kit` stay the trait defaults.
pub struct RemoteHelpersB6 {
    rpc: Rpc,
    obj: u64,
    status: Mutex<Option<(Instant, CheckStatus)>>,
    plan: Mutex<Option<(Instant, (bool, Vec<String>))>>,
    zones: Mutex<HashMap<String, Zone>>,
}

impl RemoteHelpersB6 {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteHelpersB6>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b6", json!([]))?;
        Ok(Arc::new(RemoteHelpersB6 { rpc: rpc.clone(), obj, status: Mutex::new(None), plan: Mutex::new(None), zones: Mutex::new(HashMap::new()) }))
    }
}

impl Drop for RemoteHelpersB6 {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl HelpersB6 for RemoteHelpersB6 {
    /// Every read of a git host is made by the core with its own token (KI-9560): the program holds none.
    fn git_http(&self) -> Arc<dyn iyakki_shared::gitconn::GitHttp> {
        match crate::served_githost::RemoteGitHttp::connect(&self.rpc) {
            Ok(h) => Arc::new(h),
            Err(_) => Arc::new(iyakki_shared::gitconn::FakeGitHttp::default()),
        }
    }

    /// The folder is dropped: the core uses its own.
    fn access_revoke(&self, _data: &Path, installation: &str, capability: &str) -> Result<bool, String> {
        self.rpc.call::<Result<bool, String>>(IFACE, self.obj, "access_revoke", json!([installation, capability]))?
    }

    fn access_limit(&self, _data: &Path, installation: &str, capability: &str, hours: Option<u32>) -> Result<bool, String> {
        let hours: Vec<u32> = hours.into_iter().collect();
        self.rpc.call::<Result<bool, String>>(IFACE, self.obj, "access_limit", json!([installation, capability, hours]))?
    }

    /// The folder is dropped: the core uses its own download-list folder.
    fn dl_fetch_start(&self, _dir: &Path, force: bool) -> bool {
        *lock(&self.status) = None;
        self.rpc.call::<bool>(IFACE, self.obj, "dl_fetch_start", json!([force])).unwrap_or(false)
    }

    fn dl_fetch_take_audit(&self) -> Vec<(String, String)> {
        self.rpc.call::<Vec<(String, String)>>(IFACE, self.obj, "dl_fetch_take_audit", json!([])).unwrap_or_default()
    }

    fn dl_fetch_status(&self, _dir: &Path) -> CheckStatus {
        let mut last = lock(&self.status);
        if let Some((at, s)) = &*last {
            if at.elapsed() < STATUS_KEEP {
                return s.clone();
            }
        }
        let s = self.rpc.call::<(bool, Vec<u64>, String, Vec<String>)>(IFACE, self.obj, "dl_fetch_status", json!([])).map(dec_status).unwrap_or_default();
        *last = Some((Instant::now(), s.clone()));
        s
    }

    fn avaddon_plan(&self, _data: &Path) -> AvaddonPlan {
        let mut last = lock(&self.plan);
        if let Some((at, p)) = &*last {
            if at.elapsed() < PLAN_KEEP {
                return AvaddonPlan { has_source: p.0, review: p.1.clone() };
            }
        }
        let p = self.rpc.call::<(bool, Vec<String>)>(IFACE, self.obj, "avaddon_plan", json!([])).unwrap_or((false, Vec::new()));
        *last = Some((Instant::now(), p.clone()));
        AvaddonPlan { has_source: p.0, review: p.1 }
    }

    /// An answer that does not come is the least private zone.
    fn router_zone(&self, cfg: &ProviderCfg) -> Zone {
        let sent = trimmed(cfg);
        let key = serde_json::to_string(&sent).unwrap_or_default();
        if let Some(z) = lock(&self.zones).get(&key) {
            return *z;
        }
        match self.rpc.call::<Zone>(IFACE, self.obj, "router_zone", json!([sent])) {
            Ok(z) => {
                let mut zones = lock(&self.zones);
                if zones.len() >= ZONES_MAX {
                    zones.clear();
                }
                zones.insert(key, z);
                z
            }
            Err(_) => Zone::Internet,
        }
    }
}

/// What the program has when the core gives no such object: the two access calls say why, the rest answer the trait defaults.
pub struct RefusingHelpersB6(pub String);

impl HelpersB6 for RefusingHelpersB6 {
    fn access_revoke(&self, _data: &Path, _installation: &str, _capability: &str) -> Result<bool, String> {
        Err(self.0.clone())
    }

    fn access_limit(&self, _data: &Path, _installation: &str, _capability: &str, _hours: Option<u32>) -> Result<bool, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_status_survives_the_wire() {
        for s in [CheckStatus::default(), CheckStatus { running: true, at: Some(77), result: "up to date".into(), notice: Some("2 items changed".into()) }] {
            assert_eq!(dec_status(enc_status(&s)), s);
        }
    }

    #[test]
    fn a_word_is_short_and_plain() {
        assert!(word_ok("app.example-1"));
        assert!(word_ok("net:read"));
        assert!(!word_ok(""));
        assert!(!word_ok("../etc"));
        assert!(!word_ok("a b"));
        assert!(!word_ok(&"x".repeat(MAX_WORD + 1)));
    }

    #[test]
    fn a_refusing_core_refuses_the_access_calls_and_keeps_the_defaults() {
        let r = RefusingHelpersB6("not served".into());
        assert_eq!(r.access_revoke(Path::new("/"), "a", "b"), Err("not served".into()));
        assert_eq!(r.access_limit(Path::new("/"), "a", "b", Some(1)), Err("not served".into()));
        assert!(!r.dl_fetch_start(Path::new("/"), true));
        assert!(!r.avaddon_plan(Path::new("/")).has_source);
        assert_eq!(r.dl_fetch_status(Path::new("/")), CheckStatus::default());
    }
}
