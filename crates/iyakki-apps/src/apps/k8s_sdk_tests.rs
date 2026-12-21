//! The K8S SDK port and tile against a fake cluster client (`FakeKube` with canned JSON): no real cluster is ever asked.

use super::*;
use crate::apps::sdk_apps::{chosen, set_chosen, tile_for, K8sSdkTile};
use crate::apps::tests::cx_with_admin_store;
use crate::apps::App;
use crate::gfx::Gfx;
use crate::ui::R;
use iyakki_k8s_model::k8s::FakeKube;
use iyakki_ui_sdk::k8s::K8sPort as _;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};

fn pod(name: &str, ns: &str) -> serde_json::Value {
    json!({"kind":"Pod","metadata":{"name":name,"namespace":ns,"creationTimestamp":"2026-01-01T00:00:00Z"},
        "spec":{"nodeName":"node-a","containers":[{"name":"app","image":"reg/web:1"},{"name":"side","image":"reg/side:1"}]},
        "status":{"phase":"Running","podIP":"10.42.0.9","containerStatuses":[{"name":"app","ready":true,"restartCount":0,"state":{"running":{}},"lastState":{}},{"name":"side","ready":true,"restartCount":0,"state":{"running":{}},"lastState":{}}]}})
}

fn list(items: Vec<serde_json::Value>) -> String {
    json!({"kind":"List","items":items}).to_string()
}

fn cluster() -> Arc<FakeKube> {
    let k = Arc::new(FakeKube::new());
    let pods = list(vec![pod("web-1", "shop"), pod("web-2", "shop")]);
    k.answer("-n shop get pods -o json", &pods);
    k.answer("get pods -A -o json", &pods);
    k.answer("get pods web-1 -o json", &pod("web-1", "shop").to_string());
    k.answer("get namespaces,pods -A -o json", &list(vec![json!({"kind":"Namespace","metadata":{"name":"shop"},"status":{"phase":"Active"}}), pod("web-1", "shop"), pod("web-2", "shop")]));
    k.answer("get secrets db -o json", &json!({"kind":"Secret","type":"Opaque","metadata":{"name":"db","namespace":"shop","creationTimestamp":"2026-01-01T00:00:00Z"},"data":{"pw":"aHVudGVyMg=="}}).to_string());
    k.answer("logs web-1", "2026-10-22T10:00:00Z starting\n2026-10-22T10:00:01Z ready\n");
    k.answer("get events", &list(vec![]));
    k
}

fn rig(kube: Arc<FakeKube>, state: Managed, starts: Arc<AtomicUsize>) -> Rig {
    Rig {
        kube_for: Arc::new(move |_| kube.clone()),
        managed: Arc::new(move || (state.clone(), None)),
        start: Arc::new(move |_| {
            starts.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }),
        local_kubeconfig: Arc::new(|dir, e| iyakki_shared::clusters::ClusterEntryExt::kubeconfig_for(e, dir)),
    }
}

fn until<T>(mut f: impl FnMut() -> Option<T>) -> T {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || f().ok_or_else(|| "the answer is not there yet".to_string()))
}

fn port(tag: &str, state: Managed) -> (CoreK8sPort, Arc<AtomicUsize>) {
    let cx = cx_with_admin_store(tag);
    let starts = Arc::new(AtomicUsize::new(0));
    (CoreK8sPort::with_rig(&cx, rig(cluster(), state, starts.clone())), starts)
}

#[test]
fn the_port_lists_the_clusters_the_kinds_and_the_pods_of_the_chosen_scope_from_the_cluster_client() {
    let (mut p, _) = port("k8s-sdk-table", Managed::Running);
    let cl = p.clusters();
    assert!(cl.iter().any(|c| c.current && c.key == "managed" && c.state == ClusterState::Running), "{cl:?}");
    assert_eq!(p.kinds().len(), Kind::ALL.len());
    assert_eq!(p.view(), (String::new(), "pods".to_string()));
    let t = until(|| Some(p.table()).filter(|t| t.feed == Feed::Ready));
    assert_eq!(t.rows.iter().map(|r| r.id()).collect::<Vec<_>>(), ["shop/web-1", "shop/web-2"]);
    assert!(t.columns.iter().any(|c| c.title == "Namespace") && t.count_line.starts_with("2 pods"), "{t:?}");
    assert_eq!(t.rows[0].cells.len(), t.columns.len(), "a cell for every column");
    // a namespace: the namespace column goes away and the view is kept for the cluster
    p.set_view("shop", "pods");
    let t = until(|| Some(p.table()).filter(|t| t.feed == Feed::Ready && !t.columns.iter().any(|c| c.title == "Namespace")));
    assert_eq!(t.rows.len(), 2);
    assert_eq!(p.view(), ("shop".to_string(), "pods".to_string()));
    assert_eq!(Prefs::load(&p.dir, &p.user).of("managed").namespace, "shop");
    let ns = until(|| Some(p.namespaces()).filter(|n| !n.rows.is_empty()));
    assert_eq!((ns.rows[0].name.as_str(), ns.rows[0].pods), ("shop", 2));
}

#[test]
fn a_cluster_that_is_not_running_says_so_and_start_asks_the_rig() {
    let (mut p, starts) = port("k8s-sdk-stopped", Managed::Stopped);
    let t = p.table();
    assert!(matches!(&t.feed, Feed::Failed(s) if s.contains("not running")), "{:?}", t.feed);
    assert!(p.clusters().iter().any(|c| c.state == ClusterState::Stopped));
    let ask = LogAsk { container: String::new(), previous: false, tail: 100 };
    assert!(matches!(p.detail(&ObjKey { kind: "pods".into(), ns: "shop".into(), name: "web-1".into() }, Tab::Summary, &ask).summary, Load::Failed(_)));
    p.start_cluster().unwrap();
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert!(p.select_cluster("profile:nope").is_err());
}

#[test]
fn an_object_comes_back_as_summary_yaml_events_and_logs_without_waiting_and_a_secret_is_masked() {
    let (mut p, _) = port("k8s-sdk-detail", Managed::Running);
    let ask = LogAsk { container: String::new(), previous: false, tail: 100 };
    let key = ObjKey { kind: "pods".into(), ns: "shop".into(), name: "web-1".into() };
    let first = p.detail(&key, Tab::Summary, &ask);
    assert!(matches!(first.summary, Load::Loading | Load::Ready(_)), "never blocks");
    let d = until(|| Some(p.detail(&key, Tab::Logs, &ask)).filter(|d| d.summary.ready().is_some() && d.logs.ready().is_some()));
    assert_eq!(d.containers, ["app", "side"]);
    assert!(d.summary.ready().unwrap().iter().any(|(k, v)| k == "Node" && v == "node-a"), "{:?}", d.summary);
    assert!(d.yaml.ready().unwrap().iter().any(|l| l.contains("name: web-1")));
    assert!(d.logs.ready().unwrap().iter().any(|l| l.contains("ready")));
    let ev = until(|| Some(p.detail(&key, Tab::Events, &ask)).filter(|d| d.events.ready().is_some()));
    assert!(ev.events.ready().unwrap().is_empty());
    // a secret never leaves with its values
    let sk = ObjKey { kind: "secrets".into(), ns: "shop".into(), name: "db".into() };
    let s = until(|| Some(p.detail(&sk, Tab::Yaml, &ask)).filter(|d| d.yaml.ready().is_some()));
    let text = s.yaml.ready().unwrap().join("\n");
    assert!(!text.contains("aHVudGVyMg") && !text.contains("hunter2"), "{text}");
}

#[test]
fn the_tile_is_the_k8s_tile_in_name_and_the_sdk_version_opens_only_when_the_person_chose_it() {
    use iyakki_sec::policy::App as P;
    let mut cx = cx_with_admin_store("k8s-sdk-tile");
    let mut t = K8sSdkTile::new();
    assert_eq!((App::title(&t), App::accent(&t)), ("K8S", iyakki_tile_k8s::ACCENT));
    let mut g = Gfx::new(1280, 720);
    t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
    assert_eq!(t.app().page(), iyakki_app_k8s::Page::Browse);
    let core = Arc::new(iyakki_core_fake::FakeCore::new());
    cx.core = core.clone();
    // owner 2026-12-16: the new screens are the default; going back is the person's choice
    assert!(chosen(&cx, "k8s") && tile_for(&cx, P::K8s).is_some(), "the new screens are the default");
    assert_eq!(tile_for(&cx, P::K8s).unwrap().hint(), iyakki_app_k8s::HINT);
    let said = set_chosen(&*core, &cx.session.user, "k8s", false).unwrap();
    assert!(said.contains("K8S: the usual screen"), "{said}");
    assert!(tile_for(&cx, P::K8s).is_none());
    let said = set_chosen(&*core, &cx.session.user, "k8s", true).unwrap();
    assert!(said.contains("K8S: the SDK version"), "{said}");
    assert_eq!(tile_for(&cx, P::K8s).unwrap().hint(), iyakki_app_k8s::HINT);
}

// ---- the changes (F-SDK-1500): through the model's own actions, behind the switch, asked first, audited

fn changer(tag: &str) -> (CoreK8sPort, Arc<FakeKube>) {
    let cx = cx_with_admin_store(tag);
    let kube = cluster();
    kube.answer("rollout restart", "deployment.apps/web restarted");
    kube.answer("rollout status", "deployment \"web\" successfully rolled out");
    kube.answer("scale", "deployment.apps/web scaled");
    kube.answer("delete pod", "pod \"web-1\" deleted");
    kube.answer("cordon", "node/n1 cordoned");
    (CoreK8sPort::with_rig(&cx, rig(kube.clone(), Managed::Running, Arc::new(AtomicUsize::new(0)))), kube)
}

fn audit_of(p: &CoreK8sPort) -> String {
    std::fs::read_to_string(p.cx.audit.path_buf()).unwrap_or_default().replace("\\\"", "\"")
}

fn deployment() -> ObjKey {
    ObjKey { kind: "deployments".into(), ns: "shop".into(), name: "web".into() }
}

fn finished(p: &mut CoreK8sPort) -> (String, Result<String, String>) {
    until(|| match sdk::K8sPort::run_state(p) {
        RunState::Done { title, result, .. } => Some((title, result)),
        _ => None,
    })
}

#[test]
fn changes_are_off_until_the_person_turns_them_on_and_nothing_reaches_the_cluster_before() {
    let (mut p, kube) = changer("k8s-sdk-allow");
    let a = p.allow();
    assert!(!a.on && a.blocked.is_none(), "{a:?}");
    assert!(p.plan_change(&deployment(), &Change::Restart).unwrap_err().contains("Allow changes"));
    assert!(p.run_change(&deployment(), &Change::Restart, "").is_err());
    p.set_allow(true).unwrap();
    assert!(p.allow().on);
    assert_eq!(Prefs::load(&p.dir, &p.user).of("managed").allow_changes, true, "kept for the cluster like the usual screen");
    assert!(audit_of(&p).contains("k8s.allow_changes.on"));
    p.set_allow(false).unwrap();
    assert!(!p.allow().on && audit_of(&p).contains("k8s.allow_changes.off"));
    assert!(!kube.calls().iter().any(|c| c.contains("rollout") || c.contains("scale") || c.contains("delete")), "{:?}", kube.calls());
}

#[test]
fn only_an_administrator_can_turn_changes_on() {
    let mut cx = cx_with_admin_store("k8s-sdk-notadmin");
    cx.session.role = iyakki_sec::policy::Role::User;
    let mut p = CoreK8sPort::with_rig(&cx, rig(cluster(), Managed::Running, Arc::new(AtomicUsize::new(0))));
    let a = p.allow();
    assert!(!a.on && a.blocked.as_deref().is_some_and(|b| b.contains("administrators")), "{a:?}");
    assert!(p.set_allow(true).unwrap_err().contains("administrators"));
}

#[test]
fn a_restart_is_planned_first_then_run_with_the_models_steps_and_an_audit_line_before_it() {
    let (mut p, kube) = changer("k8s-sdk-restart");
    p.set_allow(true).unwrap();
    let card = p.plan_change(&deployment(), &Change::Restart).unwrap();
    assert_eq!((card.title.as_str(), card.yes.as_str(), card.type_name.clone(), card.danger), ("Restart deployment web", "Restart", None, false));
    assert!(card.warning.contains("replaced one after another") && card.cluster.contains("cluster"), "{card:?}");
    assert!(!kube.calls().iter().any(|c| c.contains("rollout")), "planning sends nothing");
    p.run_change(&deployment(), &Change::Restart, "").unwrap();
    let (title, r) = finished(&mut p);
    assert_eq!(title, "Restart deployment web");
    assert!(r.unwrap().contains("done"));
    let calls = kube.calls();
    assert!(calls.iter().any(|c| c.contains("-n shop rollout restart deployment/web")) && calls.iter().any(|c| c.contains("rollout status deployment/web")), "{calls:?}");
    let a = audit_of(&p);
    assert!(a.contains("k8s.restart") && a.contains("Deployment/web"), "{a}");
}

#[test]
fn a_delete_needs_the_name_typed_a_scale_carries_its_number_and_a_bad_name_is_refused_by_the_model() {
    let (mut p, kube) = changer("k8s-sdk-delete");
    p.set_allow(true).unwrap();
    kube.answer("delete deployments", "deployment.apps \"web\" deleted");
    let del = p.plan_change(&deployment(), &Change::Delete).unwrap();
    assert_eq!((del.type_name.as_deref(), del.danger), (Some("web"), true));
    assert!(p.run_change(&deployment(), &Change::Delete, "wrong").unwrap_err().contains("exactly"));
    assert!(!kube.calls().iter().any(|c| c.contains("delete")), "a wrong name sends nothing");
    p.run_change(&deployment(), &Change::Delete, "web").unwrap();
    assert!(finished(&mut p).1.is_ok());
    assert!(kube.calls().iter().any(|c| c.contains("-n shop delete deployments web")));
    let sc = p.plan_change(&deployment(), &Change::Scale(3)).unwrap();
    assert_eq!(sc.replicas, Some(1));
    p.run_change(&deployment(), &Change::Scale(3), "").unwrap();
    assert!(finished(&mut p).1.is_ok());
    assert!(kube.calls().iter().any(|c| c.contains("scale deployment/web --replicas=3")));
    // a name that is not a resource name never gets to kubectl
    let bad = ObjKey { kind: "deployments".into(), ns: "shop".into(), name: "web; rm".into() };
    assert!(p.plan_change(&bad, &Change::Restart).is_err());
    // a kind that cannot be restarted
    let svc = ObjKey { kind: "services".into(), ns: "shop".into(), name: "web".into() };
    assert!(p.plan_change(&svc, &Change::Restart).unwrap_err().contains("cannot be restarted"));
}

#[test]
fn a_change_the_cluster_refuses_comes_back_as_its_reason_and_a_second_waits_for_the_first() {
    let (mut p, kube) = changer("k8s-sdk-fail");
    p.set_allow(true).unwrap();
    kube.fail("rollout restart", "Error from server (Forbidden): deployments.apps \"web\" is forbidden");
    p.run_change(&deployment(), &Change::Restart, "").unwrap();
    let (_, r) = finished(&mut p);
    assert!(r.unwrap_err().contains("Forbidden"));
    assert!(matches!(sdk::K8sPort::run_state(&mut p), RunState::Done { .. }));
}

#[test]
fn applying_a_yaml_file_reads_it_through_the_core_checks_it_with_a_dry_run_and_lists_the_objects() {
    let (mut p, kube) = changer("k8s-sdk-apply");
    let core = Arc::new(iyakki_core_fake::FakeCore::new());
    core.file_tree_fake().put_file(&p.cx.session.user, "deploy.yaml", "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n  namespace: shop\nspec: {}\n");
    p.cx.core = core;
    p.set_allow(true).unwrap();
    kube.answer("apply", "deployment.apps/web configured");
    let none = ObjKey { kind: String::new(), ns: String::new(), name: String::new() };
    assert!(p.plan_change(&none, &Change::Apply("nothing.yaml".into())).unwrap_err().contains("could not be read"));
    let card = p.plan_change(&none, &Change::Apply("deploy.yaml".into())).unwrap();
    assert_eq!(card.title, "Apply a manifest (1 object)");
    assert!(card.warning.contains("dry run") && card.warning.contains("Deployment web"), "{}", card.warning);
    assert!(!kube.calls().iter().any(|c| c.contains("apply")), "planning sends nothing");
    p.run_change(&none, &Change::Apply("deploy.yaml".into()), "").unwrap();
    assert!(finished(&mut p).1.is_ok());
    let calls = kube.calls();
    let dry = calls.iter().position(|c| c.contains("apply") && c.contains("--dry-run=server")).expect("a dry run first");
    assert!(calls.iter().skip(dry + 1).any(|c| c.contains("apply") && !c.contains("dry-run")), "{calls:?}");
    let a = audit_of(&p);
    assert!(a.contains("k8s.apply_yaml") && a.contains("Deployment/web") && !a.contains("apiVersion"), "the audit names kinds and names only: {a}");
}

// ---- port-forwards, the shell in a pod, Related, Instances and reveal (F-SDK-1122)

fn forwarder(tag: &str) -> (CoreK8sPort, Arc<iyakki_core_fake::FakeOs>) {
    let cx = cx_with_admin_store(tag);
    let kube = cluster();
    let mut p = CoreK8sPort::with_rig(&cx, rig(kube, Managed::Running, Arc::new(AtomicUsize::new(0))));
    let os = Arc::new(iyakki_core_fake::FakeOs::new());
    p.cx.os = os.clone();
    (p, os)
}

fn web_ask() -> FwdAsk {
    FwdAsk { namespace: "shop".into(), kind: "svc".into(), name: "web".into(), remote: 80, local: None }
}

#[test]
fn a_forward_starts_through_the_cores_facet_is_listed_and_stopped_with_an_audit_line_each() {
    let (mut p, os) = forwarder("k8s-sdk-fwd");
    assert!(sdk::K8sPort::forwards(&mut p).is_empty());
    let row = sdk::K8sPort::start_forward(&mut p, &web_ask()).unwrap();
    assert_eq!((row.id, row.local, row.target.as_str(), row.remote), (1, 40000, "svc/web", 80));
    assert_eq!(os.port_forwards_fake().spawned().len(), 1, "the core's facet started it, not the app");
    assert_eq!(sdk::K8sPort::forwards(&mut p).len(), 1);
    assert!(sdk::K8sPort::stop_forward(&mut p, 1) && !sdk::K8sPort::stop_forward(&mut p, 1));
    let log = audit_of(&p);
    assert!(log.contains("k8s.port_forward") && log.contains("svc/web:80 in shop") && log.contains("k8s.port_forward_stop"), "{log}");
    assert_eq!(log.matches("k8s.port_forward_stop").count(), 1, "a stop that found nothing is not recorded");
}

#[test]
fn a_forward_is_refused_in_words_for_a_non_administrator_a_stopped_cluster_a_vault_kubeconfig_and_a_bad_kind() {
    let mut cx = cx_with_admin_store("k8s-sdk-fwd-no");
    cx.session.role = iyakki_sec::policy::Role::User;
    let mut p = CoreK8sPort::with_rig(&cx, rig(cluster(), Managed::Running, Arc::new(AtomicUsize::new(0))));
    assert!(sdk::K8sPort::start_forward(&mut p, &web_ask()).unwrap_err().contains("administrators"));
    let (mut p, os) = forwarder("k8s-sdk-fwd-stopped");
    p.managed = Managed::Stopped;
    assert!(sdk::K8sPort::start_forward(&mut p, &web_ask()).unwrap_err().contains("not running"));
    p.managed = Managed::Running;
    p.entries[0].target.kubeconfig = "uvault:cluster".into();
    assert!(sdk::K8sPort::start_forward(&mut p, &web_ask()).unwrap_err().contains("vault"));
    p.entries[0].target.kubeconfig = String::new();
    let bad = FwdAsk { kind: "node".into(), ..web_ask() };
    assert!(sdk::K8sPort::start_forward(&mut p, &bad).is_err());
    assert!(os.port_forwards_fake().spawned().is_empty(), "nothing started in any of these");
    assert!(!audit_of(&p).contains("k8s.port_forward"));
}

#[test]
fn the_shell_of_a_pod_is_a_session_the_cores_terminal_carries_and_only_a_pod_has_one() {
    let (mut p, _) = port("k8s-sdk-shell", Managed::Running);
    let pod = ObjKey { kind: "pods".into(), ns: "shop".into(), name: "web-1".into() };
    let s = sdk::K8sPort::pod_session(&mut p, &pod, "side").unwrap();
    assert_eq!((s.namespace.as_str(), s.pod.as_str(), s.container.as_str(), s.shell.as_str()), ("shop", "web-1", "side", ""));
    assert!(sdk::K8sPort::pod_session(&mut p, &deployment(), "").unwrap_err().contains("pod"));
    assert!(sdk::K8sPort::terminal(&mut p).is_some(), "the core's terminal carries it and asks the person before anything runs");
    p.entries[0].target.kubeconfig = "uvault:cluster".into();
    assert!(sdk::K8sPort::pod_session(&mut p, &pod, "").unwrap_err().contains("vault"));
}

#[test]
fn related_objects_come_from_the_model_in_one_thread_and_a_pod_names_its_node() {
    let (mut p, _) = port("k8s-sdk-related", Managed::Running);
    let ask = LogAsk { container: String::new(), previous: false, tail: 100 };
    let key = ObjKey { kind: "pods".into(), ns: "shop".into(), name: "web-1".into() };
    let first = p.detail(&key, Tab::Related, &ask);
    assert!(matches!(first.related, Load::Loading | Load::Idle | Load::Ready(_)), "never blocks");
    let d = until(|| Some(p.detail(&key, Tab::Related, &ask)).filter(|d| d.related.ready().is_some()));
    let rows = d.related.ready().unwrap();
    assert!(rows.iter().any(|r| r.relation == "Runs on node" && r.kind == "nodes" && r.name == "node-a"), "{rows:?}");
    let other = p.detail(&key, Tab::Summary, &ask);
    assert!(matches!(other.related, Load::Ready(_)), "what was read stays");
}

#[test]
fn the_instances_of_a_definition_are_listed_through_the_models_own_call_and_a_bad_definition_says_why() {
    let cx = cx_with_admin_store("k8s-sdk-instances");
    let kube = cluster();
    kube.answer("get customresourcedefinitions widgets.example.org -o json", &json!({"kind":"CustomResourceDefinition","metadata":{"name":"widgets.example.org"},"spec":{"group":"example.org","scope":"Namespaced","names":{"plural":"widgets","kind":"Widget"},"versions":[{"name":"v1","served":true,"storage":true}]}}).to_string());
    kube.answer("get widgets.example.org -A -o json", &list(vec![json!({"kind":"Widget","metadata":{"name":"gear","namespace":"shop","creationTimestamp":"2026-01-01T00:00:00Z"},"status":{"phase":"Ready"}})]));
    kube.answer("get customresourcedefinitions broken -o json", &json!({"kind":"CustomResourceDefinition","metadata":{"name":"broken"},"spec":{}}).to_string());
    let mut p = CoreK8sPort::with_rig(&cx, rig(kube, Managed::Running, Arc::new(AtomicUsize::new(0))));
    let ask = LogAsk { container: String::new(), previous: false, tail: 100 };
    let key = ObjKey { kind: "customresourcedefinitions".into(), ns: String::new(), name: "widgets.example.org".into() };
    let d = until(|| Some(p.detail(&key, Tab::Instances, &ask)).filter(|d| d.instances.ready().is_some() || matches!(d.instances, Load::Failed(_))));
    let i = d.instances.ready().unwrap_or_else(|| panic!("{:?}", d.instances));
    assert_eq!((i.total, i.rows.len(), i.rows[0].name.as_str(), i.rows[0].namespace.as_str(), i.rows[0].status.as_str()), (1, 1, "gear", "shop", "Ready"));
    let bad = ObjKey { kind: "customresourcedefinitions".into(), ns: String::new(), name: "broken".into() };
    let d = until(|| Some(p.detail(&bad, Tab::Instances, &ask)).filter(|d| matches!(d.instances, Load::Failed(_))));
    assert!(matches!(&d.instances, Load::Failed(e) if e.contains("instances cannot be listed")), "{:?}", d.instances);
}

#[test]
fn a_secrets_values_show_only_after_reveal_which_is_audited_by_name_and_hide_masks_them_again() {
    let (mut p, _) = port("k8s-sdk-reveal", Managed::Running);
    let ask = LogAsk { container: String::new(), previous: false, tail: 100 };
    let sk = ObjKey { kind: "secrets".into(), ns: "shop".into(), name: "db".into() };
    assert!(sdk::K8sPort::reveal(&mut p, &sk).unwrap_err().contains("Open the secret first"), "a value is not fetched for an object that was not opened");
    until(|| Some(p.detail(&sk, Tab::Yaml, &ask)).filter(|d| d.yaml.ready().is_some()));
    assert!(sdk::K8sPort::reveal(&mut p, &deployment()).unwrap_err().contains("secret"));
    sdk::K8sPort::reveal(&mut p, &sk).unwrap();
    let log = audit_of(&p);
    assert!(log.contains("k8s.secret.reveal") && log.contains("Secret/db") && !log.contains("hunter2") && !log.contains("aHVudGVyMg"), "{log}");
    let shown = until(|| Some(p.detail(&sk, Tab::Yaml, &ask)).filter(|d| d.yaml.ready().is_some() && d.revealed));
    assert!(shown.yaml.ready().unwrap().join("\n").contains("hunter2"), "{:?}", shown.yaml);
    sdk::K8sPort::hide(&mut p, &sk);
    let masked = until(|| Some(p.detail(&sk, Tab::Yaml, &ask)).filter(|d| d.yaml.ready().is_some() && !d.revealed));
    let text = masked.yaml.ready().unwrap().join("\n");
    assert!(!text.contains("hunter2") && !text.contains("aHVudGVyMg"), "{text}");
    // another object closes the reveal for good
    sdk::K8sPort::reveal(&mut p, &sk).unwrap();
    let other = ObjKey { kind: "pods".into(), ns: "shop".into(), name: "web-1".into() };
    p.detail(&other, Tab::Summary, &ask);
    let back = until(|| Some(p.detail(&sk, Tab::Yaml, &ask)).filter(|d| d.yaml.ready().is_some()));
    assert!(!back.revealed && !back.yaml.ready().unwrap().join("\n").contains("hunter2"), "a secret opened again is masked");
}

#[test]
fn the_chosen_cluster_is_handed_to_the_ai_ide_through_the_registry_with_an_audit_line_and_an_unknown_key_is_refused() {
    let (mut p, _) = port("k8s-sdk-ide", Managed::Running);
    let e = p.use_in_ide("profile:nope").unwrap_err();
    assert!(e.contains("no cluster"), "{e}");
    let said = p.use_in_ide("managed").expect("an administrator may hand the managed cluster over");
    assert!(said.starts_with("The AI IDE now uses"), "{said}");
    assert!(audit_of(&p).contains("cluster.switch"), "{}", audit_of(&p));
}

// ---- F-SDK-2100: Launch cloud mode through the agent's deploy kit

#[test]
fn a_cloud_launch_is_previewed_from_the_kit_is_blocked_until_changes_are_allowed_and_is_audited_when_it_starts() {
    let (mut p, _) = port("k8s-sdk-cloud", Managed::Running);
    let spec = sdk::CloudSpec { tenant: "acme".into(), image: "registry.example.org/iyakki:1".into(), ..Default::default() };
    let before = p.cloud_preview(&spec).unwrap();
    assert!(!before.lines.is_empty(), "the kit says what it would apply");
    assert!(before.blockers.iter().any(|b| b.contains("Allow changes")), "blocked while the switch is off: {:?}", before.blockers);
    let e = p.cloud_launch(&spec).unwrap_err();
    assert!(e.contains("Allow changes"), "{e}");
    assert!(!audit_of(&p).contains("k8s.cloud.launch"), "nothing started, nothing written");
    assert_eq!(p.cloud_state(), sdk::CloudRun::Idle);
    p.set_allow(true).unwrap();
    let after = p.cloud_preview(&spec).unwrap();
    assert!(after.blockers.is_empty(), "{:?}", after.blockers);
    p.cloud_launch(&spec).unwrap();
    assert!(audit_of(&p).contains("k8s.cloud.launch") && audit_of(&p).contains("tenant=acme"), "{}", audit_of(&p));
    let done = until(|| match p.cloud_state() {
        sdk::CloudRun::Done { result, lines } => Some((result, lines)),
        _ => None,
    });
    assert!(done.1.iter().any(|l| l.starts_with("$ kubectl")), "the cluster client was asked through the port's own switch: {:?}", done.1);
    // a bad tenant name is a blocker of the plan, in the kit's words
    let bad = p.cloud_preview(&sdk::CloudSpec { tenant: "Bad Name!".into(), ..spec.clone() }).unwrap();
    assert!(!bad.blockers.is_empty());
}

#[test]
fn the_routes_of_a_launch_are_checked_by_the_route_table_and_counted_in_the_audit_line() {
    let (mut p, _) = port("k8s-sdk-cloud-routes", Managed::Running);
    p.set_allow(true).unwrap();
    let route = |host: &str| sdk::CloudRoute { host: host.into(), service: "iyakki".into(), port: 8080, ..Default::default() };
    let good = sdk::CloudSpec { tenant: "acme".into(), image: "registry.example.org/iyakki:1".into(), routes: vec![route("app.example.org")], ..Default::default() };
    let plan = p.cloud_preview(&good).unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    // a host that is not a host name, and two routes for one host and path, are blockers of the plan in the route table's words
    let bad = sdk::CloudSpec { routes: vec![route("not a host")], ..good.clone() };
    assert!(!p.cloud_preview(&bad).unwrap().blockers.is_empty());
    let twice = sdk::CloudSpec { routes: vec![route("app.example.org"), route("app.example.org")], ..good.clone() };
    assert!(!p.cloud_preview(&twice).unwrap().blockers.is_empty());
    assert!(p.cloud_launch(&bad).is_err(), "nothing is launched with a route that cannot work");
    assert!(!audit_of(&p).contains("k8s.cloud.launch"));
    p.cloud_launch(&good).unwrap();
    assert!(audit_of(&p).contains("tenant=acme routes=1"), "{}", audit_of(&p));
}
