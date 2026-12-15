//! The protected browser data of the account (KI-1097 `profile_store`): the state, protect, unprotect, reset, the sealed file out and in, the
//! cloud tenant carry and the sign-out / unlock hooks over the UI socket. The object is `CoreProfileStore`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * The account is the one signed in on the connection. The user name, the data folder, the services handle and the clock the screen has are
//!   dropped: the core uses its own. Nobody signed in is refused (the reads answer nothing, the state is `off`).
//! * The browser key never crosses the socket, in either direction. For an import, a fetch and the unlock the core reads the key from the
//!   account's own vault; the key the screen may send is not part of any call. A locked vault or a vault with no key refuses in words, and no
//!   answer, error or audit line holds the key.
//! * The sealed file goes out only to a NEW file the account may write, and comes in only from a plain file the account may read: a path that is
//!   not absolute, holds `..`, is a link, or is outside the account's file rules is refused (the account's own rules, not another account's).
//! * Protect, unprotect and reset act on the account of the connection only. A reset is audited by name; there is no administrator override.
//! * The tenants are named by plain words (letters, digits, `-`, `_`, `.`). The carriers themselves (trait objects of the screen's cloud session)
//!   cannot cross: `set_tenant_carrier` does nothing on the program's end.
//! * The audit holds the account and an action word, never a path, a tenant secret or a key.
//! * Nothing is answered as a bare `Option`: the state is a list of zero or one word.

use std::any::Any;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use iyakki_agent_api::{ProfileStoreFacet, ServicesHandle};
use iyakki_shared::profilestore::{Status, VAULT_SECRET};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts, NOT_SERVED};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreProfileStore";
pub const MAX_TENANT_CHARS: usize = 64;
const MAX_PATH_BYTES: usize = 4096;
const NO_KEY: &str = "this account's vault has no browser key, so the data cannot be opened here (the key is not moved by the file)";
const BAD_PATH: &str = "that is not a place this account may use (give a full path in your own folders)";

/// The core's end: the real facet as the root object `CoreProfileStore`.
pub(crate) fn serve_profile_store_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_profile_store" => ServedParts::need(&root.parts.profile_store, "browser data store").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(ProfileObj { facet, svc: root.svc.clone() }))))),
        _ => return None,
    })
}

/// The state as one word on the wire.
pub fn status_word(s: Status) -> &'static str {
    match s {
        Status::Off => "off",
        Status::Sealed => "sealed",
        Status::Open => "open",
        Status::NeedsFinish => "needs_finish",
    }
}

/// The state of a word; a word that is none of them is `off`.
pub fn status_of_word(w: &str) -> Status {
    match w {
        "sealed" => Status::Sealed,
        "open" => Status::Open,
        "needs_finish" => Status::NeedsFinish,
        _ => Status::Off,
    }
}

/// The pure check of a tenant name: short and plain.
pub fn clean_tenant(name: &str) -> Result<String, String> {
    let plain = !name.is_empty() && name.chars().count() <= MAX_TENANT_CHARS && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if plain {
        Ok(name.to_string())
    } else {
        Err("that is not the name of a cloud tenant".into())
    }
}

/// The pure part of a path check: absolute, no `..`, not too long, not a link. The file rules of the account come after it.
pub fn plain_path(raw: &str) -> Result<PathBuf, String> {
    let p = Path::new(raw);
    if raw.is_empty() || raw.len() > MAX_PATH_BYTES || raw.contains('\0') || !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(BAD_PATH.into());
    }
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("a link is not accepted here: give the file itself".into());
    }
    Ok(p.to_path_buf())
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

struct ProfileObj {
    facet: Arc<dyn ProfileStoreFacet>,
    svc: Arc<dyn ServicesHandle>,
}

impl ProfileObj {
    /// The path the account may use, by the account's own file rules: a new file for `write`, an existing plain file otherwise.
    fn scoped(&self, reg: &Registry<'_>, me: &str, raw: &str, write: bool) -> Result<PathBuf, String> {
        let p = plain_path(raw)?;
        let side = reg.side();
        let scope = side.file_scope.ok_or_else(|| format!("{NOT_SERVED}: this core has no file rules"))?;
        let policy = reg.policy_of(me)?;
        let home = scope.home_root(me, self.svc.dir());
        if write {
            if std::fs::symlink_metadata(&p).is_ok() {
                return Err("that file already exists: give a new file".into());
            }
            let real = scope.resolve_for_write(&home, raw).map_err(|_| BAD_PATH.to_string())?;
            scope.check_write(&policy, me, &real).map_err(|_| BAD_PATH.to_string())?;
            Ok(real)
        } else {
            let real = scope.resolve(&home, raw).map_err(|_| BAD_PATH.to_string())?;
            if !std::fs::metadata(&real).is_ok_and(|m| m.is_file()) {
                return Err("that is not a file".into());
            }
            scope.check_read(&policy, me, &real).map_err(|_| BAD_PATH.to_string())?;
            Ok(real)
        }
    }

    /// The browser key of the account, read from the account's own vault by the core. Never put in an error.
    fn key(&self, me: &str) -> Option<zeroize::Zeroizing<String>> {
        self.svc.vault_facet().user_get(me, VAULT_SECRET).ok()
    }

    fn audit(reg: &Registry<'_>, action: &str, me: &str) {
        if let Some(f) = reg.side().audit {
            f(action, &format!("{me} via the UI program"));
        }
    }
}

impl Served for ProfileObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let data = self.svc.dir();
        let svc: &dyn Any = &self.svc;
        match method {
            "status" => {
                let Ok(me) = acting(reg) else {
                    return ser(&Vec::<String>::new());
                };
                ser(&vec![status_word(self.facet.status_of(svc, &me)).to_string()])
            }
            "is_protected" => {
                let Ok(me) = acting(reg) else {
                    return ser(&false);
                };
                ser(&self.facet.is_protected(data, &me))
            }
            "tenants" => {
                if acting(reg).is_err() {
                    return ser(&Vec::<String>::new());
                }
                ser(&self.facet.tenant_carriers())
            }
            "protect" => {
                let me = acting(reg)?;
                let text = self.facet.protect_for(svc, &me)?;
                Self::audit(reg, "profile.protect", &me);
                ser(&text)
            }
            "unprotect" => {
                let me = acting(reg)?;
                let text = self.facet.unprotect_for(svc, &me)?;
                Self::audit(reg, "profile.unprotect", &me);
                ser(&text)
            }
            "reset" => {
                let me = acting(reg)?;
                let text = self.facet.reset_for(svc, &me);
                Self::audit(reg, "profile.reset", &me);
                ser(&text)
            }
            "export" => {
                let (path,): (String,) = de(a)?;
                let me = acting(reg)?;
                let to = self.scoped(reg, &me, &path, true)?;
                let n = self.facet.export_sealed(data, &me, &to, now())?;
                Self::audit(reg, "profile.export", &me);
                ser(&n)
            }
            "import" => {
                let (path,): (String,) = de(a)?;
                let me = acting(reg)?;
                let from = self.scoped(reg, &me, &path, false)?;
                let key = self.key(&me).ok_or_else(|| NO_KEY.to_string())?;
                self.facet.import_sealed(data, &me, &from, &key, now())?;
                Self::audit(reg, "profile.import", &me);
                ser(&true)
            }
            "send" => {
                let (tenant,): (String,) = de(a)?;
                let me = acting(reg)?;
                let tenant = clean_tenant(&tenant)?;
                let n = self.facet.send_to_tenant(data, &me, &tenant, now())?;
                Self::audit(reg, "profile.send", &me);
                ser(&n)
            }
            "fetch" => {
                let (tenant,): (String,) = de(a)?;
                let me = acting(reg)?;
                let tenant = clean_tenant(&tenant)?;
                let key = self.key(&me).ok_or_else(|| NO_KEY.to_string())?;
                self.facet.fetch_from_tenant(data, &me, &tenant, &key, now())?;
                Self::audit(reg, "profile.fetch", &me);
                ser(&true)
            }
            "sign_out" => {
                let me = acting(reg)?;
                ser(&self.facet.on_sign_out(data, &me)?)
            }
            "screen_unlock" => {
                let me = acting(reg)?;
                let key = self.key(&me);
                ser(&self.facet.on_screen_unlock(data, &me, key.as_ref().map(|k| k.as_str()))?)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The browser data as the program has it: every call is the core's, the account of the connection decides.
pub struct RemoteProfileStore {
    rpc: Rpc,
    obj: u64,
}

impl RemoteProfileStore {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteProfileStore>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_profile_store", json!([]))?;
        Ok(Arc::new(RemoteProfileStore { rpc: rpc.clone(), obj }))
    }

    fn state(&self) -> Status {
        self.rpc.call::<Vec<String>>(IFACE, self.obj, "status", json!([])).ok().and_then(|v| v.into_iter().next()).map_or(Status::Off, |w| status_of_word(&w))
    }
}

impl ProfileStoreFacet for RemoteProfileStore {
    /// The services handle, the name, the folder and the clock are dropped: the core uses its own and the account of the connection.
    fn status_of(&self, _svc: &dyn Any, _user: &str) -> Status {
        self.state()
    }
    fn status(&self, _data: &Path, _user: &str) -> Status {
        self.state()
    }
    fn is_protected(&self, _data: &Path, _user: &str) -> bool {
        self.rpc.call::<bool>(IFACE, self.obj, "is_protected", json!([])).unwrap_or(false)
    }
    fn protect_for(&self, _svc: &dyn Any, _user: &str) -> Result<String, String> {
        self.rpc.call::<String>(IFACE, self.obj, "protect", json!([]))
    }
    fn unprotect_for(&self, _svc: &dyn Any, _user: &str) -> Result<String, String> {
        self.rpc.call::<String>(IFACE, self.obj, "unprotect", json!([]))
    }
    fn reset_for(&self, _svc: &dyn Any, _user: &str) -> String {
        self.rpc.call::<String>(IFACE, self.obj, "reset", json!([])).unwrap_or_else(|why| why)
    }
    fn export_sealed(&self, _data: &Path, _user: &str, to: &Path, _now: u64) -> Result<u64, String> {
        self.rpc.call::<u64>(IFACE, self.obj, "export", json!([to.to_string_lossy()]))
    }
    /// The key is dropped: the core reads it from the account's own vault.
    fn import_sealed(&self, _data: &Path, _user: &str, from: &Path, _key_hex: &str, _now: u64) -> Result<(), String> {
        self.rpc.call::<bool>(IFACE, self.obj, "import", json!([from.to_string_lossy()])).map(|_| ())
    }
    fn tenant_carriers(&self) -> Vec<String> {
        self.rpc.call::<Vec<String>>(IFACE, self.obj, "tenants", json!([])).unwrap_or_default()
    }
    fn send_to_tenant(&self, _data: &Path, _user: &str, tenant: &str, _now: u64) -> Result<u64, String> {
        self.rpc.call::<u64>(IFACE, self.obj, "send", json!([tenant]))
    }
    /// The key is dropped: the core reads it from the account's own vault.
    fn fetch_from_tenant(&self, _data: &Path, _user: &str, tenant: &str, _key_hex: &str, _now: u64) -> Result<(), String> {
        self.rpc.call::<bool>(IFACE, self.obj, "fetch", json!([tenant])).map(|_| ())
    }
    fn on_sign_out(&self, _data: &Path, _user: &str) -> Result<bool, String> {
        self.rpc.call::<bool>(IFACE, self.obj, "sign_out", json!([]))
    }
    /// The key is dropped: the core reads it from the account's own vault.
    fn on_screen_unlock(&self, _data: &Path, _user: &str, _key_hex: Option<&str>) -> Result<bool, String> {
        self.rpc.call::<bool>(IFACE, self.obj, "screen_unlock", json!([]))
    }
}

/// What the program has when the core gives no such object: the state is off and every action is refused with the core's reason.
pub struct RefusingProfileStore(pub String);

impl ProfileStoreFacet for RefusingProfileStore {
    fn protect_for(&self, _svc: &dyn Any, _user: &str) -> Result<String, String> {
        Err(self.0.clone())
    }
    fn unprotect_for(&self, _svc: &dyn Any, _user: &str) -> Result<String, String> {
        Err(self.0.clone())
    }
    fn reset_for(&self, _svc: &dyn Any, _user: &str) -> String {
        self.0.clone()
    }
    fn export_sealed(&self, _data: &Path, _user: &str, _to: &Path, _now: u64) -> Result<u64, String> {
        Err(self.0.clone())
    }
    fn import_sealed(&self, _data: &Path, _user: &str, _from: &Path, _key_hex: &str, _now: u64) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn send_to_tenant(&self, _data: &Path, _user: &str, _tenant: &str, _now: u64) -> Result<u64, String> {
        Err(self.0.clone())
    }
    fn fetch_from_tenant(&self, _data: &Path, _user: &str, _tenant: &str, _key_hex: &str, _now: u64) -> Result<(), String> {
        Err(self.0.clone())
    }
}
