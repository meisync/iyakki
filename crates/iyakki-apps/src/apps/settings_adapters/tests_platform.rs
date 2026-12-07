//! F-SDK-3701 (tests first): the real `PlatformPort` of the Platform services page over the core's `PlatformApi` and the installed-services file the old
//! `platform_services.rs` read. A made-up core (`FakePl`) stands for the facet; nothing reaches a cluster. The live state of each instance is asked of the
//! core on a worker, never on the thread that draws.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::{PlatformApi, ServiceInfo};
use iyakki_app_settings_cluster::ports::PlatformPort;
use iyakki_shared::platform_installed as installed;
use iyakki_shared::platform_types::{ClusterRef, FoundService, Installed, Status, SvcState, UrlInfo};
use iyakki_shared::wsexec::Runner;
use iyakki_testkit::wait_until;

use super::cluster::RealPlatform;
use super::Env;
use crate::apps::tests::{cx_with_admin_store, temp_dir};

struct NoRunner;
impl Runner for NoRunner {
    fn run(&self, _cwd: &std::path::Path, _argv: &[String], _env: &[(String, String)], _timeout: Duration, _cap: usize, _sink: Option<iyakki_shared::wsexec::Sink>) -> iyakki_shared::wsexec::Out {
        iyakki_shared::wsexec::Out::default()
    }
    fn has(&self, _program: &str) -> bool {
        false
    }
}

/// A core that serves two services and answers the state of an instance by its name; `serves` false makes it the bare core that serves nothing.
struct FakePl {
    dir: std::path::PathBuf,
    serves: bool,
    calls: Mutex<Vec<String>>,
    /// What the cluster runs that nothing recorded (KI-4026).
    found: Vec<FoundService>,
}

impl PlatformApi for FakePl {
    fn dir(&self) -> std::path::PathBuf {
        self.dir.clone()
    }
    fn user(&self) -> String {
        "amy".into()
    }
    fn runner(&self) -> Arc<dyn Runner> {
        Arc::new(NoRunner)
    }
    fn private_store_state(&self, _s: Option<Arc<dyn std::any::Any + Send + Sync>>, _c: &ClusterRef, _n: &str) -> iyakki_shared::privatemanage::Report {
        unimplemented!("the page never asks")
    }
    fn services(&self) -> Vec<ServiceInfo> {
        if !self.serves {
            return Vec::new();
        }
        let svc = |id: &str, t: &str| ServiceInfo { id: id.into(), title: t.into(), kind: "git hosting".into(), card: "card".into(), description: format!("{t} for you."), backup_hint: String::new(), local_binary: None };
        vec![svc("gitea", "Gitea"), svc("registry", "Container registry")]
    }
    fn found(&self) -> Vec<FoundService> {
        self.found.clone()
    }
    fn status(&self, inst: &Installed, _check_url: bool) -> Status {
        let state = if inst.id == "gitea-main" { SvcState::Running } else { SvcState::Stopped };
        Status { state, ready: 1, desired: 1, pods: vec![], live_images: vec![], notes: vec![], reachable: None }
    }
    fn power(&self, inst: &Installed, start: bool, approved: bool) -> Result<Vec<String>, String> {
        self.calls.lock().unwrap().push(format!("{} {} approved={approved}", if start { "start" } else { "stop" }, inst.id));
        Ok(vec!["done".into()])
    }
    fn preview_backup(&self, inst: &Installed, copy_local: bool) -> String {
        format!("Back up {} (copy here: {copy_local}).", inst.id)
    }
    fn backup(&self, inst: &Installed, copy_local: bool, approved: bool) -> Result<iyakki_shared::platform_types::BackupResult, String> {
        self.calls.lock().unwrap().push(format!("backup {} local={copy_local} approved={approved}", inst.id));
        Ok(iyakki_shared::platform_types::BackupResult { remote: format!("/backups/{}.tar", inst.id), local: Some(std::path::PathBuf::from(format!("/home/amy/{}.tar", inst.id))) })
    }
}

fn inst(id: &str, service: &str, connected: bool) -> Installed {
    let cluster = ClusterRef { name: "Lab k3s".into(), kubeconfig: String::new(), context: String::new(), server: String::new(), source: iyakki_shared::devcluster::Source::Remembered };
    Installed { id: id.into(), service: service.into(), title: service.into(), connected, cluster: Some(cluster), namespace: "ns".into(), urls: vec![UrlInfo { label: "web".into(), url: "http://lab.local:3000".into(), kind: "web".into() }], ..Installed::default() }
}

fn setup(tag: &str, admin: bool, serves: bool) -> (Env, Arc<FakePl>, RealPlatform) {
    setup_with(tag, admin, serves, Vec::new())
}

fn found(service: &str, title: &str, kind: &str, ns: &str, workload: &str) -> FoundService {
    FoundService { service: service.into(), title: title.into(), kind: kind.into(), cluster: "k3s".into(), namespace: ns.into(), workload: workload.into(), ready: 1, desired: 1 }
}

fn setup_with(tag: &str, admin: bool, serves: bool, found: Vec<FoundService>) -> (Env, Arc<FakePl>, RealPlatform) {
    let mut env = cx_with_admin_store(tag).settings_env();
    env.admin = admin;
    let dir = temp_dir(&format!("{tag}-platform"));
    installed::save(&dir, "amy", &[inst("gitea-main", "gitea", false), inst("registry-1", "registry", false), inst("old-gitea", "gitea", true)]).unwrap();
    let api = Arc::new(FakePl { dir, serves, calls: Mutex::new(Vec::new()), found });
    let port = RealPlatform::with(&env, api.clone());
    (env, api, port)
}

#[test]
fn the_services_come_from_the_core_with_the_installed_instances_and_their_live_state_read_on_a_worker() {
    let (_env, _api, p) = setup("pl-list", true, true);
    let first = p.services().unwrap();
    assert_eq!(first.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["gitea", "registry"]);
    let gitea = &first[0];
    assert_eq!(gitea.instances.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["gitea-main", "old-gitea"]);
    assert_eq!((gitea.instances[0].cluster.as_str(), gitea.instances[0].url.as_deref()), ("Lab k3s", Some("http://lab.local:3000")));
    assert_eq!(gitea.instances[0].state, "checking\u{2026}", "the first read never waits for the cluster");
    wait_until(Duration::from_secs(20), || p.services().is_ok_and(|s| s[0].instances[0].state == "running"));
    let now = p.services().unwrap();
    assert_eq!(now[1].instances[0].state, "stopped", "{now:?}");
}

#[test]
fn a_core_that_serves_no_platform_is_said_and_never_shown_as_no_services() {
    let (_env, _api, p) = setup("pl-bare", true, false);
    let e = p.services().unwrap_err();
    assert!(e.contains("did not answer") || e.contains("not serve"), "{e}");
}

#[test]
fn start_and_stop_go_to_the_core_approved_by_the_card_and_only_for_an_administrator() {
    let (_env, api, p) = setup("pl-power", true, true);
    p.set_running("gitea-main", false).unwrap();
    p.set_running("registry-1", true).unwrap();
    assert_eq!(api.calls.lock().unwrap().clone(), vec!["stop gitea-main approved=true".to_string(), "start registry-1 approved=true".to_string()]);
    assert!(p.set_running("nothing", true).unwrap_err().contains("No installed service is named nothing"));
    let e = p.set_running("old-gitea", false).unwrap_err();
    assert!(e.contains("existing service"), "a connected service is not ours to stop: {e}");
    assert_eq!(api.calls.lock().unwrap().len(), 2, "neither refusal reached the core");
    let (_env, api, user) = setup("pl-power-user", false, true);
    assert!(user.set_running("gitea-main", false).unwrap_err().contains("Only administrators"));
    assert!(api.calls.lock().unwrap().is_empty());
}

/// F-SDK-3701, Backup slice (red first: no `backup` on the port): the core's backup, approved by the card, for an administrator only; a connected service is
/// not ours to back up and neither is one the cluster runs without a record.
#[test]
fn a_backup_goes_to_the_core_approved_by_the_card_says_where_the_copy_is_and_only_for_an_administrator() {
    let (_env, api, p) = setup("pl-backup", true, true);
    assert!(p.backup_preview("gitea-main").unwrap().contains("gitea-main"));
    let said = p.backup("gitea-main").unwrap();
    assert!(said.contains("/backups/gitea-main.tar") && said.contains("/home/amy/gitea-main.tar"), "{said}");
    assert_eq!(api.calls.lock().unwrap().clone(), vec!["backup gitea-main local=true approved=true".to_string()]);
    assert!(p.backup("nothing").unwrap_err().contains("No installed service is named nothing"));
    assert!(p.backup("old-gitea").unwrap_err().contains("existing service"), "a connected service is not ours to back up");
    assert_eq!(api.calls.lock().unwrap().len(), 1, "neither refusal reached the core");
    let (_env, api, user) = setup("pl-backup-user", false, true);
    assert!(user.backup("gitea-main").unwrap_err().contains("Only administrators"));
    assert!(api.calls.lock().unwrap().is_empty());
}

// ---- KI-4026: what the cluster has, not only what IYAKKI recorded -----------------------------------------------------------------------

#[test]
fn what_the_cluster_runs_without_a_record_is_listed_as_found_not_managed_by_iyakki() {
    // the Mac mini: Gitea in iyakki-gitea and the registry in iyakki-registry, running for a month, no record of either in the installed-services file
    let f = vec![found("gitea", "Gitea", "git", "iyakki-gitea", "gitea"), found("registry", "In-cluster registry", "registry", "iyakki-registry", "registry")];
    let (_env, _api, p) = setup_with("pl-found", true, true, f);
    // the first read never waits for a cluster: the worker reads it and the next draw has it
    assert!(!p.services().unwrap().iter().any(|x| x.instances.iter().any(|i| i.state.starts_with("found"))));
    wait_until(Duration::from_secs(20), || p.services().is_ok_and(|s| s.iter().any(|x| x.instances.iter().any(|i| i.state.starts_with("found")))));
    let s = p.services().unwrap();
    let gitea = s.iter().find(|x| x.id == "gitea").unwrap();
    let ours: Vec<&str> = gitea.instances.iter().filter(|i| !i.state.starts_with("found")).map(|i| i.name.as_str()).collect();
    assert_eq!(ours, ["gitea-main", "old-gitea"], "the recorded ones are as before");
    let seen = gitea.instances.iter().find(|i| i.state.starts_with("found")).unwrap_or_else(|| panic!("{gitea:?}"));
    assert_eq!((seen.name.as_str(), seen.cluster.as_str(), seen.state.as_str()), ("gitea in iyakki-gitea", "k3s", "found, not managed by IYAKKI (1 of 1 ready)"));
    let registry = s.iter().find(|x| x.id == "registry").unwrap();
    assert!(registry.instances.iter().any(|i| i.name == "registry in iyakki-registry" && i.state.starts_with("found, not managed by IYAKKI")), "{registry:?}");
}

#[test]
fn a_found_service_the_platform_has_no_entry_for_gets_a_row_of_its_own_and_a_recorded_one_is_not_listed_twice() {
    // the fake core knows gitea and registry only; the private store is found; gitea in the namespace of the record (`ns`) is the record, not a new one
    let f = vec![found("store", "Private store", "store", "shop", "private-store"), found("gitea", "Gitea", "git", "ns", "gitea")];
    let (_env, _api, p) = setup_with("pl-found2", true, true, f);
    p.services().unwrap();
    wait_until(Duration::from_secs(20), || p.services().is_ok_and(|s| s.len() == 3));
    let s = p.services().unwrap();
    assert_eq!(s.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["gitea", "registry", "store"]);
    assert_eq!(s[2].title, "Private store");
    assert!(s[2].instances[0].state.starts_with("found, not managed by IYAKKI"));
    assert!(!s[0].instances.iter().any(|i| i.state.starts_with("found")), "already recorded in that namespace: {:?}", s[0].instances);
}

#[test]
fn start_and_stop_of_a_found_service_are_refused_in_words_and_never_reach_the_core() {
    let (_env, api, p) = setup_with("pl-found3", true, true, vec![found("gitea", "Gitea", "git", "iyakki-gitea", "gitea")]);
    p.services().unwrap();
    wait_until(Duration::from_secs(20), || p.services().is_ok_and(|s| s[0].instances.iter().any(|i| i.state.starts_with("found"))));
    let e = p.set_running("gitea in iyakki-gitea", false).unwrap_err();
    assert!(e.contains("not managed by IYAKKI") && e.contains("cannot start or stop"), "{e}");
    assert!(api.calls.lock().unwrap().is_empty());
}
