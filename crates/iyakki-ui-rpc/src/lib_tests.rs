//! Unit tests for the crate root: the quiet values of a lost call (`Lost`, `LostErr`, and the impls in `lost_default.rs` and
//! `lost_manual.rs`, which are included here), the object registry limits, the spool rule and the argument helpers.

use super::*;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};

/// A hand-written object that answers its own name, for the registry tests.
struct Dummy(&'static str);
impl Served for Dummy {
    fn iface(&self) -> &'static str {
        self.0
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        Ok(json!(method))
    }
}

fn dummy(iface: &'static str) -> Obj {
    Obj::Served(Arc::new(Dummy(iface)))
}

#[test]
fn plain_defaults_are_the_empty_value() {
    assert_eq!(<u8 as Lost>::lost("x"), 0);
    assert!(!<bool as Lost>::lost("x"));
    assert_eq!(<f64 as Lost>::lost("x"), 0.0);
    assert_eq!(<String as Lost>::lost("gone"), "");
    assert_eq!(<PathBuf as Lost>::lost("x"), PathBuf::new());
    assert_eq!(<Value as Lost>::lost("x"), Value::Null);
    assert_eq!(<std::time::Duration as Lost>::lost("x"), std::time::Duration::ZERO);
    assert!(<Option<u8> as Lost>::lost("x").is_none());
    assert!(<Vec<u8> as Lost>::lost("x").is_empty());
}

#[test]
fn a_lost_result_carries_the_reason_as_its_error() {
    assert_eq!(<Result<u8, String> as Lost>::lost("gone"), Err("gone".to_string()));
    assert_eq!(<Result<u8, usize> as Lost>::lost("gone"), Err(usize::MAX));
}

#[test]
fn lost_string_error_is_the_reason_and_lost_count_error_is_the_end_of_the_chain() {
    assert_eq!(<String as LostErr>::lost("net down"), "net down");
    assert_eq!(<usize as LostErr>::lost("x"), usize::MAX);
}

#[test]
fn lost_maps_and_tuples_are_empty_or_quiet_in_each_part() {
    assert!(<std::collections::BTreeMap<u8, u8> as Lost>::lost("x").is_empty());
    assert!(<std::collections::HashMap<u8, u8> as Lost>::lost("x").is_empty());
    assert_eq!(<(u8, bool) as Lost>::lost("x"), (0, false));
    assert_eq!(<(u8, u16, String) as Lost>::lost("why"), (0, 0, String::new()));
    assert_eq!(*<Arc<u8> as Lost>::lost("x"), 0);
}

#[test]
fn lost_settings_are_read_only_with_the_reason() {
    let s = <iyakki_agent_api::SettingsSnap as Lost>::lost("core gone");
    assert_eq!(s.generation, 0);
    assert_eq!(s.read_only.as_deref(), Some("core gone"));
}

#[test]
fn a_lost_sign_in_locks_both_vaults_and_keeps_the_browser_off() {
    let r = <iyakki_shared::services::LoginReport as Lost>::lost("nope");
    assert!(matches!(r.user_vault, iyakki_shared::services::VaultState::Locked(ref m) if m == "nope"));
    assert!(matches!(r.system_vault, iyakki_shared::services::VaultState::Locked(ref m) if m == "nope"));
    assert!(matches!(r.browser_data, iyakki_shared::profilestore::SignIn::Off));
}

#[test]
fn a_lost_settings_error_is_a_storage_error_with_the_reason() {
    let e = <iyakki_shared::settings::SettingsError as LostErr>::lost("disk");
    assert!(matches!(e, iyakki_shared::settings::SettingsError::Storage(ref m) if m == "disk"));
}

#[test]
fn a_lost_presence_and_auto_assign_are_the_careful_choice() {
    assert!(matches!(<iyakki_shared::quickinstall::Presence as Lost>::lost("x"), iyakki_shared::quickinstall::Presence::Missing));
    assert!(matches!(<iyakki_shared::tasks::AutoAssign as Lost>::lost("x"), iyakki_shared::tasks::AutoAssign::Off));
    assert!(matches!(<iyakki_shared::dictfix::Target as Lost>::lost("x"), iyakki_shared::dictfix::Target::NoModel));
}

#[test]
fn a_lost_cluster_situation_keeps_the_reason_as_its_only_problem() {
    match <iyakki_shared::k3sdev::Situation as Lost>::lost("no kube") {
        iyakki_shared::k3sdev::Situation::Free { problems } => assert_eq!(problems, vec!["no kube".to_string()]),
        _ => panic!("a lost situation is a free desktop with the reason"),
    }
}

#[test]
fn a_lost_platform_status_is_unreachable_with_the_reason_as_a_note() {
    let s = <iyakki_shared::platform_types::Status as Lost>::lost("cluster off");
    assert!(matches!(s.state, iyakki_shared::platform_types::SvcState::Unreachable));
    assert_eq!((s.ready, s.desired), (0, 0));
    assert_eq!(s.notes, vec!["cluster off".to_string()]);
    assert!(s.reachable.is_none());
    assert!(s.pods.is_empty());
}

#[test]
fn a_lost_store_review_is_refused_with_the_socket_sentence() {
    let r = <iyakki_shared::store_install::Review as Lost>::lost("no net");
    let sentence = "not served over the UI socket: no net";
    assert_eq!(r.refusal.as_deref(), Some(sentence));
    assert_eq!(r.verdict.refusal.as_deref(), Some(sentence));
    assert!(matches!(r.verdict.level, iyakki_shared::store_trust::Level::Unsigned));
    assert!(matches!(r.scope, iyakki_shared::skills::Scope::Shared));
    assert!(!r.locked);
    assert!(r.steps.is_empty());
}

#[test]
fn a_lost_kubectl_says_it_is_not_served_and_is_missing() {
    let k = <Arc<dyn iyakki_shared::modelhost::Kube + Send + Sync> as Lost>::lost("x");
    let out = k.kubectl(&["get"]);
    assert!(out.missing);
    assert_eq!(out.stderr, "not served over the UI socket");
}

#[test]
fn a_lost_git_check_carries_the_reason_as_its_message() {
    match <iyakki_shared::gitjobs::GitCheck as Lost>::lost("why") {
        iyakki_shared::gitjobs::GitCheck::Missing { message } => assert_eq!(message, "why"),
        _ => panic!("a lost git check is Missing with the reason"),
    }
}

#[test]
fn lost_store_errors_are_failures_with_the_reason() {
    assert!(matches!(<iyakki_shared::store_install::InstallError as LostErr>::lost("x"), iyakki_shared::store_install::InstallError::Failed(ref m) if m == "x"));
    assert!(matches!(<iyakki_shared::store_lifecycle::LifeError as LostErr>::lost("x"), iyakki_shared::store_lifecycle::LifeError::Failed(ref m) if m == "x"));
    assert!(matches!(<iyakki_shared::store_publishflow::Stop as LostErr>::lost("x"), iyakki_shared::store_publishflow::Stop::Refused(ref m) if m == "x"));
}

#[test]
fn spool_free_is_only_the_byte_carrying_calls() {
    assert!(spool_free("Upload", "put"));
    assert!(spool_free("Download", "get"));
    assert!(spool_free("ServicesHandle", "upload_new"));
    assert!(!spool_free("ServicesHandle", "flows_jobs"));
    assert!(!spool_free("ServicesHandle", "upload_other"));
}

#[test]
fn de_reads_the_arguments_and_names_a_wrong_shape() {
    assert_eq!(de::<(String, u8)>(json!(["a", 1])), Ok(("a".to_string(), 1)));
    let err = de::<u8>(json!("x")).unwrap_err();
    assert!(err.starts_with("the arguments are wrong: invalid type"), "got {err}");
}

#[test]
fn ser_encodes_a_list_as_a_json_array() {
    assert_eq!(ser(&vec![1u8, 2]), Ok(json!([1, 2])));
    assert_eq!(ser(&"x"), Ok(json!("x")));
}

#[test]
fn why_is_the_message_of_the_call_error() {
    let e = CallError::new(ErrorCode::NotFound, "rpc.no_object", "There is no X object 3 on this connection.");
    assert_eq!(why(&e), "There is no X object 3 on this connection.");
}

#[test]
fn a_root_is_found_by_its_trait_and_zero_id_only() {
    let host = Host::new().with_root(dummy("GitSecretStore"));
    assert!(host.find(9, 0, "GitSecretStore").is_some());
    assert!(host.find(9, 0, "Nope").is_none());
    assert!(host.find(9, 5, "GitSecretStore").is_none());
}

#[test]
fn registry_ids_start_at_one_and_are_counted_per_connection() {
    let host = Host::new();
    let reg = Registry { host: &host, conn: 4 };
    assert_eq!(reg.add(dummy("A")), 1);
    assert_eq!(reg.add(dummy("A")), 2);
    assert_eq!(host.held(4), 2);
    assert_eq!(host.held(5), 0);
    assert_eq!(host.held_total(), 2);
}

#[test]
fn a_connection_refuses_handles_past_the_limit_and_others_still_get_ids() {
    assert_eq!(MAX_OBJECTS, 4096);
    let host = Host::new();
    let reg = Registry { host: &host, conn: 4 };
    let mut last = 0;
    for _ in 0..MAX_OBJECTS {
        last = reg.add(dummy("A"));
        assert_ne!(last, 0);
    }
    assert_eq!(last, MAX_OBJECTS as u64);
    assert_eq!(reg.add(dummy("A")), 0);
    assert_eq!(host.held(4), MAX_OBJECTS);
    let other = Registry { host: &host, conn: 5 };
    assert_eq!(other.add(dummy("A")), (MAX_OBJECTS + 1) as u64);
}

#[test]
fn release_drops_one_handle_then_a_whole_connection() {
    let host = Host::new();
    let reg = Registry { host: &host, conn: 4 };
    let a = reg.add(dummy("A"));
    let b = reg.add(dummy("A"));
    host.release(4, Some(a));
    assert_eq!(host.held(4), 1);
    assert!(host.find(4, a, "A").is_none());
    assert!(host.find(4, b, "A").is_some());
    host.release(4, None);
    assert_eq!(host.held(4), 0);
    assert_eq!(host.held_total(), 0);
}

/// Owner 2026-12-20 (the audit of locks every UI request takes): an object that takes long to end (a page's engine, a stream, a helper program)
/// was dropped while the registry of ALL connections was locked, so every call that names an object waited for it.
struct SlowToEnd {
    /// Bumped when the drop begins.
    ending: Arc<iyakki_testkit::sync::Counter>,
    /// The drop is over when the test opens this (or after 3 s, so a registry that is locked meanwhile fails the test and does not hang it).
    ended: Arc<iyakki_testkit::sync::Watch<bool>>,
}
impl Served for SlowToEnd {
    fn iface(&self) -> &'static str {
        "A"
    }
    fn serve(&self, _reg: &Registry<'_>, _method: &str, _a: Value) -> Result<Value, String> {
        Ok(Value::Null)
    }
}
impl Drop for SlowToEnd {
    fn drop(&mut self) {
        self.ending.bump();
        let _ = self.ended.wait_quiet(std::time::Duration::from_secs(3), |open| *open);
    }
}

#[test]
fn an_object_that_is_slow_to_end_is_dropped_outside_the_registry_lock() {
    for whole_connection in [false, true] {
        let host = Host::new();
        let (ending, ended) = (Arc::new(iyakki_testkit::sync::Counter::new()), Arc::new(iyakki_testkit::sync::Watch::new(false)));
        let slow = Registry { host: &host, conn: 4 }.add(Obj::Served(Arc::new(SlowToEnd { ending: ending.clone(), ended: ended.clone() })));
        let quick = Registry { host: &host, conn: 5 }.add(dummy("A"));
        std::thread::scope(|s| {
            s.spawn(|| host.release(4, if whole_connection { None } else { Some(slow) }));
            ending.wait_at_least(1, "the object is being dropped", std::time::Duration::from_secs(30));
            let t = std::time::Instant::now();
            assert!(host.find(5, quick, "A").is_some());
            let took = t.elapsed();
            ended.set(true);
            assert!(took < std::time::Duration::from_millis(500), "another connection's call waited {took:?} for the object to end (whole connection: {whole_connection})");
        });
        assert_eq!(host.held(4), 0);
    }
}

// Owner bug 37 (Q-IOERROR-DISK-1209): a read that fails with EIO on the pulled disk crosses the core's one call gate, and no page ever
// sees the raw "I/O error (os error 5)": it gets the one plain sentence. The file layer's fake is the OS error itself (no sleep, no clock).
struct DiskPulled;
impl Served for DiskPulled {
    fn iface(&self) -> &'static str {
        "GitSecretStore"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        let eio = std::io::Error::from_raw_os_error(5).to_string();
        match method {
            "plain_err" => Err(eio),
            "result_in_value" => Ok(json!({"Err": format!("Config: {eio}")})),
            _ => Ok(json!({"Ok": "fine"})),
        }
    }
}

fn pulled_call(method: &str) -> CallResult<Value> {
    let host = Host::new().with_root(Obj::Served(Arc::new(DiskPulled)));
    RpcServe::call(&host, &iyakki_core_api::contract::CallContext::local("admin", true), 1, 0, "GitSecretStore", method, json!([]))
}

#[test]
fn a_pulled_disk_never_shows_the_raw_io_error_to_a_page() {
    let want = iyakki_shared::voicedesk::DISK_GONE_TEXT;
    let e = pulled_call("plain_err").unwrap_err();
    assert_eq!(e.message, want);
    assert!(!e.message.contains("os error"));
    let v = pulled_call("result_in_value").unwrap();
    assert_eq!(v, json!({"Err": want}));
    // everything else passes unchanged
    assert_eq!(pulled_call("other").unwrap(), json!({"Ok": "fine"}));
}
