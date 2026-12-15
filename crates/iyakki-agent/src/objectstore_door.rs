//! The core's side of the object storage door (F-SDK-9580): [`AgentObjectDoor`] answers `Files::object_store` for the real core. WHAT: the dispatch of an
//! [`ObjectReq`] onto the engine of `objectstore` opened over the person's vault and the core's upstream (`objectstore_vault`), the save and forget of a store's four vault entries, the
//! list of the saved stores, and the audit: a line per step by label, key and size, never a key of the person, an address or a byte of a file. Only the Files app may use the door.
//! WHY here: the network, the signing and the vault belong to the core; the app sees names and sentences. HOW to remove: delete this file, its tests, its line in `lib.rs` and the
//! `object_store` method of `impl Files for AgentCore`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_core_api::objectdoor::{b64_decode, b64_encode, check_object_req, plain_label, ObjectEntry, ObjectReply, ObjectReq, GONE, MAX_OBJECT_LIST, TAKEN};
use iyakki_proxy::https::UreqUpstream;
use iyakki_proxy::Upstream;

use crate::objectstore::{ObjectStore, StoreError};
use crate::objectstore_vault::{open_store, parse_address, vault_names};
use crate::remotefiles::{Secrets, VaultSecrets};
use crate::services::Services;

/// The one app that may use the door.
pub const ONLY_APP: &str = "files";

pub struct AgentObjectDoor {
    services: Arc<Services>,
    up: Arc<dyn Upstream>,
    now: fn() -> i64,
    /// A vault other than the person's own (tests only).
    secrets_override: Mutex<HashMap<String, Arc<dyn Secrets>>>,
    audit: Mutex<Vec<String>>,
}

fn clock() -> i64 {
    crate::clock::now_unix()
}

impl AgentObjectDoor {
    pub fn new(services: Arc<Services>) -> AgentObjectDoor {
        AgentObjectDoor::with(services, Arc::new(UreqUpstream::with_timeout(Duration::from_secs(60))), clock)
    }

    pub fn with(services: Arc<Services>, up: Arc<dyn Upstream>, now: fn() -> i64) -> AgentObjectDoor {
        AgentObjectDoor { services, up, now, secrets_override: Mutex::new(HashMap::new()), audit: Mutex::new(Vec::new()) }
    }

    /// Use another vault for this person (tests, and the day the vault is not the services' own).
    pub fn use_secrets(&self, user: &str, s: Arc<dyn Secrets>) {
        self.secrets_override.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(user.to_string(), s);
    }

    fn secrets_of(&self, user: &str) -> Arc<dyn Secrets> {
        match self.secrets_override.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(user) {
            Some(s) => s.clone(),
            None => Arc::new(VaultSecrets { svc: self.services.clone(), user: user.to_string() }),
        }
    }

    /// The audit lines kept in memory (tests and the doctor).
    pub fn audit_lines(&self) -> Vec<String> {
        self.audit.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn log(&self, user: &str, line: String) {
        self.services.browser.audit(user, "object_store", &line);
        let mut a = self.audit.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        a.push(line);
        if a.len() > 300 {
            a.remove(0);
        }
    }

    /// The labels of the stores whose address and both keys are in the vault.
    fn labels(&self, user: &str) -> Vec<String> {
        let names = self.secrets_of(user).names();
        let mut out: Vec<String> = names
            .iter()
            .filter_map(|n| n.strip_prefix("object-storage-").and_then(|r| r.strip_suffix("-address")))
            .filter(|l| plain_label(l))
            .filter(|l| vault_names(l).is_ok_and(|v| names.contains(&v.access_key) && names.contains(&v.secret_key)))
            .map(str::to_string)
            .collect();
        out.sort();
        out
    }

    fn store(&self, user: &str, label: &str) -> Result<ObjectStore, String> {
        open_store(self.secrets_of(user).as_ref(), label, self.up.clone(), self.now)
    }

    pub fn call(&self, user: &str, app: &str, req: &ObjectReq) -> Result<ObjectReply, String> {
        if app != ONLY_APP {
            self.log(user, format!("refuse {app}: only the Files app uses object storage"));
            return Err("Only the Files app can use object storage.".into());
        }
        check_object_req(req)?;
        let words = |e: StoreError| match e {
            StoreError::NotFound => GONE.to_string(),
            StoreError::Exists => TAKEN.to_string(),
            StoreError::Refused(s) => s,
        };
        let label = req.label().unwrap_or_default().to_string();
        match req {
            ObjectReq::Places => Ok(ObjectReply::Places { labels: self.labels(user) }),
            ObjectReq::Save { address, access_key, secret_key, region, .. } => {
                parse_address(address)?;
                let n = vault_names(&label)?;
                let v = self.secrets_of(user);
                v.set(&n.address, address.trim())?;
                v.set(&n.access_key, access_key.0.trim())?;
                v.set(&n.secret_key, secret_key.0.trim())?;
                if region.trim().is_empty() {
                    let _ = v.delete(&n.region);
                } else {
                    v.set(&n.region, region.trim())?;
                }
                self.log(user, format!("save {label}"));
                Ok(ObjectReply::Done { words: format!("The storage {label} is saved in your vault.") })
            }
            ObjectReq::Forget { .. } => {
                let n = vault_names(&label)?;
                let v = self.secrets_of(user);
                if !v.names().contains(&n.address) {
                    return Err(format!("The storage {label} is not set up."));
                }
                for name in [&n.address, &n.access_key, &n.secret_key, &n.region] {
                    let _ = v.delete(name);
                }
                self.log(user, format!("forget {label}"));
                Ok(ObjectReply::Done { words: format!("The storage {label} is taken out of your vault.") })
            }
            ObjectReq::List { prefix, .. } => {
                let s = self.store(user, &label)?;
                let mut entries: Vec<ObjectEntry> = s.list(prefix).map_err(words)?.into_iter().map(|i| ObjectEntry { name: i.name, is_dir: i.is_dir, size: i.size }).collect();
                let truncated = entries.len() > MAX_OBJECT_LIST;
                entries.truncate(MAX_OBJECT_LIST);
                let bucket = parse_address(self.secrets_of(user).get(&vault_names(&label)?.address)?.as_str()).map(|a| a.2)?;
                Ok(ObjectReply::Entries { bucket, entries, truncated })
            }
            ObjectReq::Get { key, .. } => {
                let bytes = self.store(user, &label)?.read(key).map_err(words)?;
                self.log(user, format!("get {label} {key} {}", bytes.len()));
                Ok(ObjectReply::Bytes { bytes_b64: b64_encode(&bytes) })
            }
            ObjectReq::Exists { key, .. } => Ok(ObjectReply::Flag { yes: self.store(user, &label)?.exists(key).map_err(words)? }),
            ObjectReq::Put { key, bytes_b64, .. } => {
                let bytes = b64_decode(bytes_b64).ok_or("The file bytes are not valid base64.")?;
                self.store(user, &label)?.write(key, &bytes, false).map_err(words)?;
                self.log(user, format!("put {label} {key} {}", bytes.len()));
                Ok(ObjectReply::Done { words: format!("Saved {key}.") })
            }
            ObjectReq::Delete { key, .. } => {
                self.store(user, &label)?.delete(key).map_err(words)?;
                self.log(user, format!("delete {label} {key}"));
                Ok(ObjectReply::Done { words: format!("Deleted {key}.") })
            }
            ObjectReq::Link { key, secs, .. } => {
                let link = self.store(user, &label)?.share_link(key, *secs).map_err(words)?;
                // the engine does not know the scheme of the address; a store on https gets an https link
                let (scheme, ..) = parse_address(self.secrets_of(user).get(&vault_names(&label)?.address)?.as_str())?;
                let link = link.strip_prefix("http://").map_or(link.clone(), |rest| format!("{scheme}://{rest}"));
                self.log(user, format!("link {label} {key} {secs}"));
                Ok(ObjectReply::Text { text: link })
            }
        }
    }
}

#[cfg(test)]
#[path = "objectstore_door_tests.rs"]
mod tests;
