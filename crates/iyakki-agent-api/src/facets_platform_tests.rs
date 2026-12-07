use super::*;
use iyakki_shared::wsexec::Runner;

/// A runner that never runs anything (the defaults never call it).
struct NoRunner;
impl Runner for NoRunner {
    fn run(&self, _cwd: &std::path::Path, _argv: &[String], _env: &[(String, String)], _timeout: std::time::Duration, _cap: usize, _sink: Option<iyakki_shared::wsexec::Sink>) -> iyakki_shared::wsexec::Out {
        iyakki_shared::wsexec::Out::default()
    }
    fn has(&self, _program: &str) -> bool {
        false
    }
}

struct Bare;
impl PlatformApi for Bare {
    fn private_store_state(&self, _s: Option<Arc<dyn std::any::Any + Send + Sync>>, _c: &ClusterRef, _n: &str) -> iyakki_shared::privatemanage::Report {
        unimplemented!("not called by these tests")
    }
    fn runner(&self) -> Arc<dyn Runner> {
        Arc::new(NoRunner)
    }
}

#[test]
fn the_unavailable_text_of_the_platform_is_fixed() {
    assert_eq!(UNAVAILABLE_PLATFORM, "unavailable: this core does not serve this call");
}

#[test]
fn a_bare_platform_has_no_folder_no_user_and_no_services() {
    let p = Bare;
    assert_eq!(p.dir(), PathBuf::new());
    assert_eq!(p.user(), "");
    assert!(p.services().is_empty());
    assert!(p.service("x").is_none());
    assert!(p.list_profiles().is_empty());
    assert!(p.common_options("x").is_empty());
}

#[test]
fn the_bare_platform_refuses_its_secrets_with_the_unavailable_text() {
    let p = Bare;
    assert_eq!(p.vault_get("admin").err(), Some(UNAVAILABLE_PLATFORM.to_string()));
}

#[test]
fn the_bare_platform_gives_empty_how_to_and_no_upgrade_path() {
    let p = Bare;
    assert!(p.upgrade_path("svc", "1.0").is_empty());
}

#[test]
fn a_service_info_round_trips_through_json_with_no_local_binary() {
    let s = ServiceInfo {
        id: "svc".into(),
        title: "Service".into(),
        kind: "app".into(),
        card: "card".into(),
        description: "d".into(),
        backup_hint: "b".into(),
        local_binary: None,
    };
    let json = serde_json::to_string(&s).unwrap();
    assert!(json.contains("\"local_binary\":null"));
    let back: ServiceInfo = serde_json::from_str(&json).unwrap();
    assert_eq!(back.id, "svc");
    assert_eq!(back.kind, "app");
    assert!(back.local_binary.is_none());
}
