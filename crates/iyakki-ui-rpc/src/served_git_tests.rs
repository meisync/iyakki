//! Unit tests for the git key names the socket may write and list, and the object that serves them. The fake store is the core's own
//! `MemStore`, so a test sees exactly what was written and audited.

use super::*;
use crate::Host;
use iyakki_shared::gitkeys::{MemStore, SecretStore};
use serde_json::{json, Value};
use std::sync::Mutex;

type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

/// The served store over a fresh memory store, with the audit lines it wrote.
fn store() -> (GitStoreObj, Arc<MemStore>, AuditLog) {
    let mem = Arc::new(MemStore::default());
    let log: AuditLog = Arc::new(Mutex::new(Vec::new()));
    let l2 = log.clone();
    let audit: AuditFn = Arc::new(move |what: &str, name: &str| l2.lock().unwrap_or_else(|e| e.into_inner()).push((what.to_string(), name.to_string())));
    let obj = GitStoreObj { store: mem.clone() as Arc<dyn SecretStore>, audit };
    (obj, mem, log)
}

#[test]
fn a_git_key_name_starts_with_ssh_dot_or_git_dot_and_follows_the_vault_rule() {
    assert!(git_name("ssh.key"));
    assert!(git_name("git.origin"));
    assert!(!git_name("vault.key"));
    assert!(!git_name("ssh"));
    assert!(!git_name("ssh.Key"));
    assert!(!git_name("ssh.a b"));
    assert!(!git_name("git./x"));
}

#[test]
fn a_git_key_name_is_at_most_the_vault_limit_of_64_characters() {
    let fits = format!("git.{}", "a".repeat(60));
    let too_long = format!("git.{}", "a".repeat(61));
    assert_eq!(fits.len(), 64);
    assert!(git_name(&fits));
    assert!(!git_name(&too_long));
}

#[test]
fn the_list_shows_only_the_git_key_names() {
    let (obj, mem, _log) = store();
    {
        let mut m = mem.map.lock().unwrap_or_else(|e| e.into_inner());
        m.insert("ssh.a".to_string(), "1".to_string());
        m.insert("vault.x".to_string(), "2".to_string());
        m.insert("git.b".to_string(), "3".to_string());
    }
    let host = Host::new();
    let reg = Registry { host: &host, conn: 1 };
    assert_eq!(obj.serve(&reg, "names", json!([])), Ok(json!({"Ok": ["git.b", "ssh.a"]})));
}

#[test]
fn a_git_key_is_written_and_the_write_is_audited() {
    let (obj, mem, log) = store();
    let host = Host::new();
    let reg = Registry { host: &host, conn: 1 };
    assert_eq!(obj.serve(&reg, "set", json!(["ssh.new", "secret"])), Ok(json!({"Ok": null})));
    assert_eq!(mem.map.lock().unwrap_or_else(|e| e.into_inner()).get("ssh.new").map(String::as_str), Some("secret"));
    assert_eq!(*log.lock().unwrap_or_else(|e| e.into_inner()), vec![("git.store.set".to_string(), "ssh.new".to_string())]);
}

#[test]
fn a_write_of_a_name_outside_the_git_keys_is_refused_and_not_stored() {
    let (obj, mem, log) = store();
    let host = Host::new();
    let reg = Registry { host: &host, conn: 1 };
    let err = obj.serve(&reg, "set", json!(["vault.x", "v"])).unwrap_err();
    assert_eq!(err, "not served over the UI socket: `vault.x` is not a name the git keys use");
    assert!(mem.map.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
    assert!(log.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
}

#[test]
fn a_git_key_is_deleted_and_the_delete_is_audited() {
    let (obj, mem, log) = store();
    mem.map.lock().unwrap_or_else(|e| e.into_inner()).insert("git.b".to_string(), "3".to_string());
    let host = Host::new();
    let reg = Registry { host: &host, conn: 1 };
    assert_eq!(obj.serve(&reg, "delete", json!(["git.b"])), Ok(json!({"Ok": null})));
    assert!(mem.map.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
    assert_eq!(*log.lock().unwrap_or_else(|e| e.into_inner()), vec![("git.store.delete".to_string(), "git.b".to_string())]);
}

#[test]
fn a_delete_of_a_foreign_name_is_refused() {
    let (obj, _mem, _log) = store();
    let host = Host::new();
    let reg = Registry { host: &host, conn: 1 };
    let err = obj.serve(&reg, "delete", json!(["vault.x"])).unwrap_err();
    assert_eq!(err, "not served over the UI socket: `vault.x` is not a name the git keys use");
}

#[test]
fn a_secret_is_never_answered_to_the_ui() {
    let (obj, _mem, _log) = store();
    let host = Host::new();
    let reg = Registry { host: &host, conn: 1 };
    let v: Value = json!(["ssh.a"]);
    assert_eq!(
        obj.serve(&reg, "get", v),
        Err("not served over the UI socket: a key, a passphrase or a token is read in the core, never handed to the UI".to_string())
    );
}

#[test]
fn an_unknown_call_on_the_git_store_is_named() {
    let (obj, _mem, _log) = store();
    let host = Host::new();
    let reg = Registry { host: &host, conn: 1 };
    assert_eq!(obj.serve(&reg, "zap", json!([])), Err("GitSecretStore has no call zap".to_string()));
}
