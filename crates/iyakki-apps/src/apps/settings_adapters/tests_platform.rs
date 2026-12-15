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
    fn plan_upgrade(&self, inst: &Installed, to: Option<&str>, backup_first: bool) -> Result<iyakki_shared::platform_types::UpgradePlan, String> {
        self.calls.lock().unwrap().push(format!("plan_upgrade {} to={to:?} backup_first={backup_first}", inst.id));
        let blockers = if inst.id == "registry-1" { vec!["registry-1 is already the newest version.".to_string()] } else { Vec::new() };
        Ok(iyakki_shared::platform_types::UpgradePlan { inst: inst.clone(), from: "1.21".into(), to: "1.22".into(), images: vec![], refs: vec![], mirror: None, backup_first, warnings: vec![], blockers })
    }
    fn preview_upgrade(&self, u: &iyakki_shared::platform_types::UpgradePlan) -> String {
        format!("{} goes from {} to {}.", u.inst.id, u.from, u.to)
    }
    fn preview_remove(&self, r: &iyakki_shared::platform_types::RemovePlan) -> String {
        format!("Remove {} (delete data: {}).", r.inst.id, r.delete_data)
    }
    fn remove(&self, r: &iyakki_shared::platform_types::RemovePlan, confirm: &str, approved: bool) -> Result<Vec<String>, String> {
        self.calls.lock().unwrap().push(format!("remove {} delete_data={} confirm={confirm} approved={approved}", r.inst.id, r.delete_data));
        Ok(vec!["removed".into()])
    }
    fn list_profiles(&self) -> Vec<iyakki_shared::platform_types::ListedProfile> {
        let p = |id: &str, name: &str, refusal: Option<&str>| iyakki_shared::platform_types::ListedProfile { id: id.into(), profile: profile(name), refusal: refusal.map(str::to_string) };
        vec![p("lab", "Lab k3s", None), p("edge", "Edge k3s", Some("Edge k3s does not answer."))]
    }
    fn profile_by_id(&self, id: &str) -> Result<iyakki_shared::devcluster::ClusterProfile, String> {
        self.list_profiles().into_iter().find(|l| l.id == id).map(|l| l.profile).ok_or_else(|| format!("There is no cluster {id}."))
    }
    fn common_options(&self, service: &str) -> Vec<iyakki_shared::platform_types::OptionDef> {
        use iyakki_shared::platform_types::{OptKind, OptionDef};
        if service == "nothing" {
            return Vec::new();
        }
        vec![
            OptionDef::new("namespace", "Namespace", "where it lives", OptKind::Text, service),
            OptionDef::new("version", "Version", "a known version", OptKind::Choice(vec!["1.21".into(), "1.22".into()]), "1.22"),
            OptionDef::new("storage_size", "Storage size", "size of its volume", OptKind::Size, "10Gi"),
            OptionDef::new("mirror", "Mirror images", "through the registry", OptKind::Bool, "false"),
            OptionDef::new("node_port", "Node port", "when exposed", OptKind::Port, ""),
        ]
    }
    fn validate_options(&self, _service: &str, given: &iyakki_shared::platform_types::Options) -> Result<iyakki_shared::platform_types::Options, String> {
        let size = given.get("storage_size");
        if !size.is_empty() && !size.ends_with("Gi") {
            return Err(format!("Storage size: `{size}` is not a size like 10Gi or 500Mi"));
        }
        Ok(given.clone())
    }
    fn plan(&self, service: &str, profile: &iyakki_shared::devcluster::ClusterProfile, given: &iyakki_shared::platform_types::Options) -> Result<iyakki_shared::platform_types::Plan, String> {
        let opts: Vec<String> = given.0.iter().map(|(k, v)| format!("{k}={v}")).collect();
        self.calls.lock().unwrap().push(if opts.is_empty() { format!("plan {service} {}", profile.name) } else { format!("plan {service} {} {}", profile.name, opts.join(",")) });
        Ok(a_plan(service, profile, service == "registry"))
    }
    fn preview(&self, p: &iyakki_shared::platform_types::Plan) -> String {
        format!("Install {} on {}.", p.title, p.cluster.name)
    }
    fn apply(&self, plan: &iyakki_shared::platform_types::Plan, approved: bool, progress: &mut dyn FnMut(&str)) -> Result<iyakki_shared::platform_types::Applied, String> {
        progress("copying images");
        self.calls.lock().unwrap().push(format!("apply {} approved={approved}", plan.service));
        if plan.service == "broken" {
            return Err("The pods did not become ready.".into());
        }
        Ok(iyakki_shared::platform_types::Applied { done: vec!["ok".into()], urls: vec![], reveal: vec![], ready: true, how_to_use: String::new(), instance: format!("{}-ns", plan.service) })
    }
    fn connect_existing(&self, url: &str, token: &str, cluster: Option<&ClusterRef>, namespace: &str, approved: bool) -> Result<Installed, String> {
        self.calls.lock().unwrap().push(format!("connect {url} token_len={} cluster={} ns={namespace} approved={approved}", token.len(), cluster.map(|c| c.name.as_str()).unwrap_or("none")));
        if url.contains("down") {
            return Err(format!("{url} did not answer."));
        }
        Ok(inst("gitea-existing-1", "gitea", true))
    }
    fn plan_connect(&self, inst: &Installed, ws: &iyakki_shared::platform_types::WsInfo, o: &iyakki_shared::platform_types::ConnectOpts) -> Result<iyakki_shared::platform_types::ConnectPlan, String> {
        self.calls.lock().unwrap().push(format!("plan_connect {} {} repo={}", inst.id, ws.name, o.repo));
        let blockers = if inst.id == "registry-1" { vec!["registry-1 is not a git service.".to_string()] } else { Vec::new() };
        Ok(iyakki_shared::platform_types::ConnectPlan { inst: inst.clone(), ws: ws.clone(), repo: if o.repo.is_empty() { ws.name.clone() } else { o.repo.clone() }, private: o.private, transport: o.transport, branch: "main".into(), origin: None, replace_origin: false, commits: 0, base: String::new(), blockers, warnings: vec![] })
    }
    fn preview_connect(&self, p: &iyakki_shared::platform_types::ConnectPlan) -> String {
        format!("The repository {} is made on {} for {}.", p.repo, p.inst.id, p.ws.name)
    }
    fn connect(&self, p: &iyakki_shared::platform_types::ConnectPlan, approved: bool) -> Result<iyakki_shared::platform_types::Connected, String> {
        self.calls.lock().unwrap().push(format!("connect_workspace {} {} repo={} approved={approved}", p.inst.id, p.ws.name, p.repo));
        Ok(iyakki_shared::platform_types::Connected { owner: "amy".into(), repo_url: format!("http://lab.local:3000/amy/{}", p.repo), remote_url: String::new(), created: true, origin_set: true })
    }
    fn upgrade(&self, u: &iyakki_shared::platform_types::UpgradePlan, approved: bool, _progress: &mut dyn FnMut(&str)) -> Result<Vec<String>, String> {
        self.calls.lock().unwrap().push(format!("upgrade {} approved={approved}", u.inst.id));
        Ok(vec!["done".into()])
    }
}

fn profile(name: &str) -> iyakki_shared::devcluster::ClusterProfile {
    iyakki_shared::devcluster::ClusterProfile { name: name.into(), kubeconfig: "/tmp/k.yaml".into(), context: "default".into(), server: "https://127.0.0.1:6443".into(), source: iyakki_shared::devcluster::Source::K3s, exists: true, readable: true, tested: true, reachable: true, k3s: true, local: true, version: String::new(), can_i: String::new(), problem: String::new(), fix: String::new() }
}

fn a_plan(service: &str, profile: &iyakki_shared::devcluster::ClusterProfile, needs_registry: bool) -> iyakki_shared::platform_types::Plan {
    let v = serde_json::json!({
        "service": service, "title": service, "version": "1", "instance": format!("{service}-ns"),
        "cluster": ClusterRef::of(profile), "profile": profile, "namespace": "ns", "create_namespace": true, "opts": {},
        "images": [], "image_refs": [], "mirror": null, "needs_registry": needs_registry, "manifest": "", "manifest_path": "",
        "secrets": [], "urls": [], "exposes": [], "warnings": [], "blockers": [], "notes": [], "existing": [], "storage_class": null,
        "network_policy": null, "how_to_use": "", "vault_prefix": "", "notes_lint": [], "target_arch": "amd64"
    });
    serde_json::from_value(v).expect("a plan")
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

/// F-SDK-9971, Upgrade slice (red first: no `upgrade` on the port): the core's plan, shown by the card, then the core's upgrade approved by the card, backup
/// first; a plan with a blocker, a connected service and a user are refused before the core upgrades anything.
#[test]
fn an_upgrade_is_planned_by_the_core_shown_then_run_approved_with_a_backup_first_and_only_for_an_administrator() {
    let (_env, api, p) = setup("pl-upgrade", true, true);
    assert_eq!(p.upgrade_preview("gitea-main").unwrap(), "gitea-main goes from 1.21 to 1.22.");
    assert!(api.calls.lock().unwrap().iter().all(|c| c.starts_with("plan_upgrade")), "a preview upgrades nothing");
    let said = p.upgrade("gitea-main").unwrap();
    assert!(said.contains("1.21") && said.contains("1.22"), "{said}");
    assert!(api.calls.lock().unwrap().contains(&"upgrade gitea-main approved=true".to_string()));
    assert!(api.calls.lock().unwrap().iter().any(|c| c == "plan_upgrade gitea-main to=None backup_first=true"), "the newest version, backup first");
    let before = api.calls.lock().unwrap().len();
    assert!(p.upgrade("registry-1").unwrap_err().contains("already the newest"), "a blocker of the plan is said and stops it");
    assert!(p.upgrade_preview("registry-1").unwrap_err().contains("already the newest"));
    assert!(p.upgrade("nothing").unwrap_err().contains("No installed service is named nothing"));
    assert!(p.upgrade("old-gitea").unwrap_err().contains("existing service"), "a connected service is not ours to upgrade");
    assert!(!api.calls.lock().unwrap()[before..].iter().any(|c| c.starts_with("upgrade ")), "no refusal reached the core's upgrade");
    let (_env, api, user) = setup("pl-upgrade-user", false, true);
    assert!(user.upgrade("gitea-main").unwrap_err().contains("Only administrators"));
    assert!(api.calls.lock().unwrap().is_empty());
}

/// F-SDK-9971, Remove slice (red first: no `remove` on the port): the core's plan is shown, the removal runs approved with the instance id as the typed
/// confirmation the old page asked for, the data kept unless asked; a connected service, a stranger and a user are refused before the core removes anything.
#[test]
fn a_removal_is_shown_by_the_core_then_run_approved_with_the_id_as_confirmation_data_kept_unless_asked_and_only_for_an_administrator() {
    let (_env, api, p) = setup("pl-remove", true, true);
    assert_eq!(p.remove_preview("gitea-main", false).unwrap(), "Remove gitea-main (delete data: false).");
    assert_eq!(p.remove_preview("gitea-main", true).unwrap(), "Remove gitea-main (delete data: true).");
    assert!(api.calls.lock().unwrap().is_empty(), "a preview removes nothing");
    assert!(p.remove("gitea-main", false).unwrap().contains("data is kept"));
    assert!(p.remove("registry-1", true).unwrap().contains("data was deleted"));
    assert_eq!(api.calls.lock().unwrap().clone(), vec!["remove gitea-main delete_data=false confirm=gitea-main approved=true".to_string(), "remove registry-1 delete_data=true confirm=registry-1 approved=true".to_string()]);
    assert!(p.remove("nothing", false).unwrap_err().contains("No installed service is named nothing"));
    assert!(p.remove("old-gitea", false).unwrap_err().contains("existing service"), "a connected service is only forgotten elsewhere, not removed here");
    assert_eq!(api.calls.lock().unwrap().len(), 2, "neither refusal reached the core");
    let (_env, api, user) = setup("pl-remove-user", false, true);
    assert!(user.remove("gitea-main", false).unwrap_err().contains("Only administrators"));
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

// ---- F-SDK-9971, third slice (tests first): deploy and Connect to an existing service through the core ----------------------------------------------

fn finished(p: &RealPlatform) -> Result<iyakki_app_settings_cluster::ports::PlatformFinished, String> {
    let mut got = None;
    wait_until(Duration::from_secs(5), || {
        got = p.take_finished();
        got.is_some()
    });
    got.expect("the worker ended")
}

#[test]
fn the_clusters_come_from_the_core_with_the_reason_one_cannot_be_used() {
    let (_env, _api, p) = setup("pl-clusters", true, true);
    let c = p.clusters().unwrap();
    assert_eq!(c.iter().map(|c| (c.id.as_str(), c.name.as_str(), c.refusal.is_some())).collect::<Vec<_>>(), vec![("lab", "Lab k3s", false), ("edge", "Edge k3s", true)]);
    assert!(c[1].refusal.as_deref().unwrap().contains("does not answer"));
}

#[test]
fn a_deploy_is_planned_by_the_core_shown_then_applied_approved_on_a_worker_and_its_end_is_read_once_and_only_for_an_administrator() {
    let (_env, api, p) = setup("pl-deploy", true, true);
    assert_eq!(p.deploy_preview("gitea", "lab").unwrap(), "Install gitea on Lab k3s.");
    assert!(api.calls.lock().unwrap().iter().all(|c| c.starts_with("plan ")), "a preview applies nothing");
    assert!(p.deploy_preview("gitea", "edge").unwrap_err().contains("does not answer"), "a refused cluster is refused");
    assert!(p.deploy_preview("gitea", "nowhere").unwrap_err().contains("no cluster"));
    assert!(p.deploy_preview("registry", "lab").unwrap_err().contains("registry"), "a cluster that needs its registry first says so and applies nothing");
    let said = p.deploy("gitea", "lab").unwrap();
    assert!(said.contains("Deploying gitea on Lab k3s"), "{said}");
    let done = finished(&p).unwrap();
    assert_eq!((done.action.as_str(), done.detail.as_str()), ("platform.deploy", "gitea on Lab k3s"));
    assert!(api.calls.lock().unwrap().contains(&"apply gitea approved=true".to_string()));
    assert!(p.take_finished().is_none(), "an end is read once");
    p.deploy("broken", "lab").unwrap();
    assert!(finished(&p).unwrap_err().contains("did not become ready"), "a failure is an Err with the core's words");
    let (_env, api, user) = setup("pl-deploy-user", false, true);
    assert!(user.deploy_preview("gitea", "lab").unwrap_err().contains("Only administrators"));
    assert!(user.deploy("gitea", "lab").unwrap_err().contains("Only administrators"));
    assert!(user.connect_existing("https://g.example.org", "0123456789abcdef0123456789", None, "").unwrap_err().contains("Only administrators"));
    assert!(api.calls.lock().unwrap().is_empty());
}

#[test]
fn connecting_an_existing_service_goes_to_the_core_approved_with_the_cluster_and_the_end_never_carries_the_token() {
    let (_env, api, p) = setup("pl-connect", true, true);
    let token = "0123456789abcdef0123456789abcdef";
    p.connect_existing("https://git.example.org", token, Some("lab"), "gitea").unwrap();
    let done = finished(&p).unwrap();
    assert_eq!((done.action.as_str(), done.detail.as_str()), ("platform.connect", "https://git.example.org"));
    assert!(!done.words.contains(token) && !done.detail.contains(token));
    assert!(api.calls.lock().unwrap().contains(&format!("connect https://git.example.org token_len={} cluster=Lab k3s ns=gitea approved=true", token.len())));
    p.connect_existing("https://git.example.org", token, None, "").unwrap();
    assert!(finished(&p).is_ok());
    assert!(api.calls.lock().unwrap().iter().any(|c| c.contains("cluster=none")), "a service outside any cluster has none");
    p.connect_existing("https://down.example.org", token, None, "").unwrap();
    let e = finished(&p).unwrap_err();
    assert!(e.contains("did not answer") && !e.contains(token), "{e}");
    assert!(p.connect_existing("https://git.example.org", token, Some("nowhere"), "").unwrap_err().contains("no cluster"));
    assert!(p.connect_existing("https://git.example.org", " ", None, "").unwrap_err().contains("token"));
}

// ---- F-SDK-9971a, first slice (tests first): the options of the core's schema, the progress lines -------------------------------------------------

#[test]
fn the_options_are_made_from_the_cores_schema_and_only_for_an_administrator() {
    use iyakki_app_settings_cluster::ports::PlatformOptionKind as K;
    let (_env, _api, p) = setup("pl-opts", true, true);
    let o = p.deploy_options("gitea").unwrap();
    assert_eq!(o.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["namespace", "version", "storage_size", "mirror", "node_port"]);
    assert_eq!(o[1].kind, K::Choice(vec!["1.21".into(), "1.22".into()]));
    assert_eq!((o[0].kind.clone(), o[2].kind.clone(), o[3].kind.clone(), o[4].kind.clone()), (K::Text, K::Size, K::Bool, K::Port));
    assert_eq!((o[2].label.as_str(), o[2].default.as_str()), ("Storage size", "10Gi"));
    assert!(p.deploy_options("nothing").unwrap_err().contains("no options"), "a service with no schema says so");
    let (_env, _api, user) = setup("pl-opts-user", false, true);
    assert!(user.deploy_options("gitea").unwrap_err().contains("Only administrators"));
}

#[test]
fn options_the_core_refuses_are_the_refusal_in_words_and_the_ones_given_reach_the_plan_and_the_apply() {
    let (_env, api, p) = setup("pl-opts-run", true, true);
    let opt = |k: &str, v: &str| vec![(k.to_string(), v.to_string())];
    let e = p.deploy_preview_with("gitea", "lab", &opt("storage_size", "lots")).unwrap_err();
    assert!(e.contains("Storage size") && e.contains("lots"), "{e}");
    assert!(p.deploy_with("gitea", "lab", &opt("storage_size", "lots")).is_err());
    assert!(api.calls.lock().unwrap().iter().all(|c| !c.starts_with("apply")), "a refused option applies nothing");
    assert_eq!(p.deploy_preview_with("gitea", "lab", &opt("storage_size", "20Gi")).unwrap(), "Install gitea on Lab k3s.");
    p.deploy_with("gitea", "lab", &opt("storage_size", "20Gi")).unwrap();
    assert!(finished(&p).is_ok());
    let calls = api.calls.lock().unwrap().clone();
    assert!(calls.contains(&"plan gitea Lab k3s storage_size=20Gi".to_string()), "{calls:?}");
    assert!(calls.contains(&"apply gitea approved=true".to_string()));
    let (_env, _api, user) = setup("pl-opts-run-user", false, true);
    assert!(user.deploy_with("gitea", "lab", &opt("storage_size", "20Gi")).unwrap_err().contains("Only administrators"));
}

#[test]
fn the_progress_lines_of_the_core_are_read_once_each() {
    let (_env, _api, p) = setup("pl-progress", true, true);
    assert!(p.take_progress().is_empty());
    p.deploy("gitea", "lab").unwrap();
    assert!(finished(&p).is_ok());
    assert_eq!(p.take_progress(), vec!["copying images".to_string()]);
    assert!(p.take_progress().is_empty(), "each line once");
}

fn with_workspace(api: &FakePl, name: &str, tag: &str) {
    let root = temp_dir(&format!("{tag}-ws-{name}"));
    iyakki_shared::workspace::Registry::load(&api.dir, "amy").add(name, &root).unwrap();
}

/// F-SDK-9971a, Connect a workspace over the core (red first: the port offered no workspaces): the names come from the person's registry, the core plans and
/// previews, the connect runs approved by the card, a connected service, a blocker, a stranger and a user are refused before the core connects anything.
#[test]
fn a_workspace_is_connected_as_the_core_plans_it_shown_then_run_approved_and_only_for_an_administrator() {
    let (_env, api, p) = setup("pl-connect-ws", true, true);
    assert!(p.workspace_names().unwrap().is_empty());
    with_workspace(&api, "notes", "pl-connect-ws");
    assert_eq!(p.workspace_names().unwrap(), vec!["notes".to_string()]);
    assert_eq!(p.connect_workspace_preview("gitea-main", "notes", "").unwrap(), "The repository notes is made on gitea-main for notes.");
    assert!(api.calls.lock().unwrap().iter().all(|c| c.starts_with("plan_connect")), "a preview connects nothing");
    let said = p.connect_workspace("gitea-main", "notes", "docs").unwrap();
    assert!(said.contains("notes") && said.contains("gitea-main") && said.contains("http://lab.local:3000/amy/docs"), "{said}");
    assert!(api.calls.lock().unwrap().contains(&"connect_workspace gitea-main notes repo=docs approved=true".to_string()));
    let before = api.calls.lock().unwrap().len();
    assert!(p.connect_workspace("registry-1", "notes", "").unwrap_err().contains("not a git service"), "a blocker of the plan is said and stops it");
    assert!(p.connect_workspace("nothing", "notes", "").unwrap_err().contains("No installed service is named nothing"));
    assert!(p.connect_workspace("gitea-main", "missing", "").unwrap_err().contains("no workspace named missing"));
    assert!(p.connect_workspace("old-gitea", "notes", "").unwrap_err().contains("existing service"), "a connected service has no repository of ours");
    assert!(!api.calls.lock().unwrap()[before..].iter().any(|c| c.starts_with("connect_workspace")), "no refusal reached the core's connect");
    let (_env, api, user) = setup("pl-connect-ws-user", false, true);
    assert!(user.connect_workspace("gitea-main", "notes", "").unwrap_err().contains("Only administrators"));
    assert!(api.calls.lock().unwrap().is_empty());
}
