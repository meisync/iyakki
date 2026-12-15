//! The protected browser data around the screen lock (KI-1097 `profile_lock`): seal when the screen locks, open again at unlock and the timed
//! write-back, over the UI socket. The object is `CoreProfileLock`, one per connection. It is the family of `served_profile_store.rs` and keeps
//! its rules:
//! * The account is the one signed in on the connection; the name, the data folder and the clock the screen has are dropped. Nobody signed in is
//!   refused.
//! * The browser key never crosses: for the unlock the core reads it from the account's own vault. The key the screen may hold is not sent.
//! * The write-back closure of the screen cannot cross. The core runs the beat itself and hears its own result: a failed checkpoint is audited by
//!   the core (the account and a word, never the error text, a path or a key). The program asks about once every `BEAT_EVERY` seconds (the beat
//!   is cheap and its clock is the core's), so the screen's once-a-second heartbeat is not one call a second.
//! * The audit holds the account and an action word only.

use std::path::Path;
use std::sync::{Arc, Mutex};

use iyakki_agent_api::{ProfileLockFacet, ServicesHandle};
use iyakki_shared::profilepolicy::Beat;
use iyakki_shared::profilestore::VAULT_SECRET;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreProfileLock";
/// The program asks the core for a beat no oftener than this many seconds.
pub const BEAT_EVERY: u64 = 5;

/// The core's end: the real facet as the root object `CoreProfileLock`.
pub(crate) fn serve_profile_lock_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_profile_lock" => ServedParts::need(&root.parts.profile_lock, "browser data lock").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(LockObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

/// The pure rule of the program's end: is a beat due, `last` being the second of the last one asked (0: none yet).
pub fn beat_due(last: u64, now: u64) -> bool {
    last == 0 || now.saturating_sub(last) >= BEAT_EVERY
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

struct LockObj {
    facet: Arc<dyn ProfileLockFacet>,
    svc: Arc<dyn ServicesHandle>,
}

impl LockObj {
    fn audit(reg: &Registry<'_>, action: &str, me: &str) {
        if let Some(f) = reg.side().audit {
            f(action, &format!("{me} via the UI program"));
        }
    }
}

impl Served for LockObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        let data = self.svc.dir();
        match method {
            "lock" => {
                let me = acting(reg)?;
                let sealed = self.facet.on_screen_lock(data, &me)?;
                if sealed {
                    Self::audit(reg, "profile.lock", &me);
                }
                ser(&sealed)
            }
            "unlock" => {
                let me = acting(reg)?;
                let key = self.svc.vault_facet().user_get(&me, VAULT_SECRET).ok();
                let opened = self.facet.on_screen_unlock(data, &me, key.as_ref().map(|k| k.as_str()))?;
                if opened {
                    Self::audit(reg, "profile.unlock", &me);
                }
                ser(&opened)
            }
            "beat" => {
                let me = acting(reg)?;
                let audit = reg.side().audit;
                let who = me.clone();
                self.facet.tick_in_background(
                    data,
                    &me,
                    now(),
                    Box::new(move |b| {
                        if let (Beat::Failed(_), Some(f)) = (b, audit.as_ref()) {
                            f("profile.checkpoint.failed", &format!("{who} via the UI program"));
                        }
                    }),
                );
                ser(&true)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The lock hooks as the program has them: every call is the core's, the account of the connection decides.
pub struct RemoteProfileLock {
    rpc: Rpc,
    obj: u64,
    last_beat: Mutex<u64>,
}

impl RemoteProfileLock {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteProfileLock>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_profile_lock", json!([]))?;
        Ok(Arc::new(RemoteProfileLock { rpc: rpc.clone(), obj, last_beat: Mutex::new(0) }))
    }
}

impl ProfileLockFacet for RemoteProfileLock {
    fn on_screen_lock(&self, _data: &Path, _user: &str) -> Result<bool, String> {
        self.rpc.call::<bool>(IFACE, self.obj, "lock", json!([]))
    }
    /// The key is dropped: the core reads it from the account's own vault.
    fn on_screen_unlock(&self, _data: &Path, _user: &str, _vault_key_hex: Option<&str>) -> Result<bool, String> {
        self.rpc.call::<bool>(IFACE, self.obj, "unlock", json!([]))
    }
    /// The closure stays here and is never called: the core hears the result itself. The call is made about every `BEAT_EVERY` seconds.
    fn tick_in_background(&self, _data: &Path, _user: &str, now: u64, _report: Box<dyn Fn(&Beat) + Send>) {
        {
            let mut last = self.last_beat.lock().unwrap_or_else(|e| e.into_inner());
            if !beat_due(*last, now) {
                return;
            }
            *last = now;
        }
        let _ = self.rpc.call::<bool>(IFACE, self.obj, "beat", json!([]));
    }
}

/// What the program has when the core gives no such object: the lock seals nothing and says why.
pub struct RefusingProfileLock(pub String);

impl ProfileLockFacet for RefusingProfileLock {
    fn on_screen_lock(&self, _data: &Path, _user: &str) -> Result<bool, String> {
        Err(self.0.clone())
    }
    fn on_screen_unlock(&self, _data: &Path, _user: &str, _vault_key_hex: Option<&str>) -> Result<bool, String> {
        Err(self.0.clone())
    }
}
