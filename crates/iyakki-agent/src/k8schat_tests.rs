use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::agent::{Risk, Tools};
use crate::k8s::{FakeKube, Target};
use crate::k8sexptools::K8sExpTools;

struct Inner;
impl Tools for Inner {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _: &Value) -> Result<String, String> {
        Err(format!("inner got {name}"))
    }
    fn describe(&self, name: &str, _: &Value) -> String {
        name.into()
    }
}

struct Fake {
    kube: Arc<FakeKube>,
    /// Why changes are refused on every cluster (None: allowed).
    block: Option<&'static str>,
    audit: Mutex<Vec<String>>,
    dev_ns: Mutex<Option<String>>,
}

impl Backend for Fake {
    fn clusters(&self) -> Vec<Cluster1> {
        [("local", "Dev cluster"), ("lab", "Lab")].iter().map(|(id, name)| Cluster1 { id: id.to_string(), name: name.to_string(), target: Target::default(), kube: self.kube.clone() }).collect()
    }
    fn now(&self) -> u64 {
        2_000_000_000
    }
    fn audit(&self, a: &str, d: &str) {
        self.audit.lock().unwrap().push(format!("{a} {d}"));
    }
    fn default_namespace(&self, _id: &str) -> Result<Option<String>, String> {
        Ok(self.dev_ns.lock().unwrap().clone())
    }
    fn may_change(&self, _id: &str) -> Result<(), String> {
        self.block.map_or(Ok(()), |b| Err(b.to_string()))
    }
}

fn pod(name: &str, ns: &str) -> Value {
    json!({"kind":"Pod","metadata":{"name":name,"namespace":ns,"creationTimestamp":"2026-01-01T00:00:00Z"},
        "spec":{"nodeName":"node-a","containers":[{"name":"app","image":"reg/web:1"}]},
        "status":{"phase":"Running","podIP":"10.42.0.9","containerStatuses":[{"name":"app","ready":true,"restartCount":0,"state":{"running":{}},"lastState":{}}]}})
}

fn rig(block: Option<&'static str>) -> (K8sExpTools, Arc<Fake>) {
    let kube = Arc::new(FakeKube::new());
    let list = json!({"kind":"List","items":[pod("web-1", "shop"), pod("web-2", "shop")]}).to_string();
    kube.answer("get pods -A -o json", &list);
    kube.answer("-n shop get pods -o json", &list);
    kube.answer("get pods web-1 -o json", &pod("web-1", "shop").to_string());
    kube.answer("get secrets db -o json", &json!({"kind":"Secret","type":"Opaque","metadata":{"name":"db","namespace":"shop","creationTimestamp":"2026-01-01T00:00:00Z"},"data":{"pw":"aHVudGVyMg=="}}).to_string());
    kube.answer("get events", &json!({"kind":"List","items":[]}).to_string());
    kube.answer("logs web-1", "2026-10-22T10:00:00Z starting\n2026-10-22T10:00:01Z ready\n");
    kube.answer("rollout restart", "deployment.apps/web restarted");
    kube.answer("rollout status", "successfully rolled out");
    kube.answer("scale", "scaled");
    kube.answer("delete", "deleted");
    kube.answer("cordon", "cordoned");
    let f = Arc::new(Fake { kube, block, audit: Mutex::new(vec![]), dev_ns: Default::default() });
    (K8sExpTools::new(Arc::new(Inner), f.clone()), f)
}

fn writes(f: &Fake) -> Vec<String> {
    f.kube.calls().into_iter().filter(|c| ["rollout", "scale", "delete", "cordon", "apply"].iter().any(|w| c.contains(w))).collect()
}

#[test]
fn the_three_reads_are_free_and_untrusted_and_the_change_asks_every_time_and_cannot_be_granted() {
    let (t, _) = rig(None);
    let defs = t.defs();
    for n in READ_TOOLS {
        let d = defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}"));
        assert_eq!(d.risk, Risk::Safe);
        assert!(d.untrusted, "{n}: what a cluster prints is data");
        assert!(t.pre_approved(n) && crate::agent::hard_ask(n, &json!({})).is_none());
    }
    let c = defs.iter().find(|d| d.spec.name == CHANGE).unwrap();
    assert_eq!(c.risk, Risk::Ask);
    assert!(!t.pre_approved(CHANGE) && !t.approved_always(CHANGE));
    assert!(t.grant_blocker(CHANGE, &json!({})).is_some());
    assert!(crate::agent::hard_ask(CHANGE, &json!({})).is_some(), "Auto mode never approves it");
    assert_eq!(iyakki_shared::toolblock::group_of(CHANGE), iyakki_shared::toolblock::Group::Cluster);
    assert_eq!(iyakki_shared::toolblock::group_of(GET), iyakki_shared::toolblock::Group::Cluster);
}

#[test]
fn clusters_and_the_table_of_a_kind_are_read_with_reads_only_and_audited() {
    let (t, f) = rig(Some("only administrators"));
    let cl = t.call(CLUSTERS, &json!({})).unwrap();
    assert!(cl.contains("local  Dev cluster") && cl.contains("lab  Lab") && cl.contains("read-only"), "{cl}");
    let pods = t.call(LIST, &json!({})).unwrap();
    assert!(pods.contains("Dev cluster: 2 pods") && pods.contains("web-1") && pods.contains("web-2") && pods.contains("Status"), "{pods}");
    let ns = t.call(LIST, &json!({"kind": "pods", "namespace": "shop", "cluster": "Lab"})).unwrap();
    assert!(ns.starts_with("Lab: 2 pods") && ns.contains("in shop"), "{ns}");
    assert!(t.call(LIST, &json!({"kind": "nonsense"})).unwrap_err().contains("not a kind"));
    assert!(t.call(LIST, &json!({"namespace": "A B"})).is_err());
    assert!(t.call(LIST, &json!({"cluster": "nowhere"})).unwrap_err().contains("Dev cluster, Lab"));
    assert!(writes(&f).is_empty(), "{:?}", f.kube.calls());
    let log = f.audit.lock().unwrap().join("|");
    assert!(log.contains("k8s.chat.clusters") && log.contains("k8s.chat.list local pods"), "{log}");
}

#[test]
fn one_object_is_read_as_summary_yaml_events_and_logs_and_a_secret_never_leaves_with_its_values() {
    let (t, f) = rig(None);
    let a = json!({"kind": "pods", "namespace": "shop", "name": "web-1"});
    let sum = t.call(GET, &a).unwrap();
    assert!(sum.contains("(summary)") && sum.contains("Node: node-a"), "{sum}");
    let y = t.call(GET, &json!({"kind": "pods", "namespace": "shop", "name": "web-1", "what": "yaml"})).unwrap();
    assert!(y.contains("name: web-1"), "{y}");
    let ev = t.call(GET, &json!({"kind": "pods", "namespace": "shop", "name": "web-1", "what": "events"})).unwrap();
    assert!(ev.contains("No events"), "{ev}");
    let lg = t.call(GET, &json!({"kind": "pods", "namespace": "shop", "name": "web-1", "what": "logs", "tail": 50})).unwrap();
    assert!(lg.contains("starting") && lg.contains("ready"), "{lg}");
    for what in ["summary", "yaml"] {
        let s = t.call(GET, &json!({"kind": "secrets", "namespace": "shop", "name": "db", "what": what})).unwrap();
        assert!(!s.contains("aHVudGVyMg") && !s.contains("hunter2"), "{what}: {s}");
    }
    assert!(t.call(GET, &json!({"kind": "deployments", "namespace": "shop", "name": "web", "what": "logs"})).unwrap_err().contains("pods"));
    assert!(t.call(GET, &json!({"kind": "pods", "name": "web-1"})).unwrap_err().contains("namespace"));
    assert!(t.call(GET, &json!({"kind": "pods", "namespace": "shop", "name": "a/b"})).is_err());
    assert!(t.call(GET, &json!({"kind": "pods", "namespace": "shop", "name": "web-1", "what": "all"})).unwrap_err().contains("summary, yaml"));
    assert!(writes(&f).is_empty(), "{:?}", f.kube.calls());
}

#[test]
fn a_change_shows_its_card_first_and_only_the_call_after_the_yes_reaches_the_cluster() {
    let (t, f) = rig(None);
    let a = json!({"action": "restart", "kind": "deployments", "namespace": "shop", "name": "web"});
    let card = t.preview(CHANGE, &a).unwrap();
    assert!(card.contains("Restart deployment web") && card.contains("Dev cluster") && card.contains("replaced one after another"), "{card}");
    assert!(t.refusal(CHANGE, &a).is_none());
    assert!(writes(&f).is_empty(), "the card sends nothing");
    let r = t.call(CHANGE, &a).unwrap();
    assert!(r.contains("done"), "{r}");
    let calls = writes(&f);
    assert!(calls.iter().any(|c| c.contains("-n shop rollout restart deployment/web")), "{calls:?}");
    assert!(f.audit.lock().unwrap().iter().any(|l| l.starts_with("k8s.restart") && l.contains("Deployment/web") && l.contains("via chat")));
}

#[test]
fn scale_delete_a_pod_cordon_and_delete_go_through_the_models_actions() {
    let (t, f) = rig(None);
    for (a, want) in [
        (json!({"action": "scale", "kind": "deployments", "namespace": "shop", "name": "web", "replicas": 4}), "scale deployment/web --replicas=4"),
        (json!({"action": "delete_pod", "namespace": "shop", "name": "web-1"}), "-n shop delete pod web-1"),
        (json!({"action": "cordon", "name": "n1"}), "cordon n1"),
        (json!({"action": "uncordon", "name": "n1"}), "uncordon n1"),
        (json!({"action": "delete", "kind": "services", "namespace": "shop", "name": "web"}), "-n shop delete services web"),
    ] {
        t.call(CHANGE, &a).unwrap_or_else(|e| panic!("{a}: {e}"));
        assert!(writes(&f).iter().any(|c| c.contains(want)), "{want}: {:?}", writes(&f));
    }
    let card = t.preview(CHANGE, &json!({"action": "delete", "kind": "services", "namespace": "shop", "name": "web"})).unwrap();
    assert!(card.contains("cannot be undone") && card.contains("your yes here is the confirmation"), "{card}");
}

#[test]
fn a_change_that_is_not_allowed_or_not_valid_has_no_card_and_sends_nothing() {
    let (t, f) = rig(Some("Only administrators can change things in a cluster"));
    let a = json!({"action": "restart", "kind": "deployments", "namespace": "shop", "name": "web"});
    assert!(t.preview(CHANGE, &a).is_none());
    assert!(t.refusal(CHANGE, &a).unwrap().contains("administrators"));
    assert!(t.call(CHANGE, &a).is_err());
    let (t2, f2) = rig(None);
    for bad in [
        json!({"action": "explode", "name": "x"}),
        json!({"action": "restart", "kind": "services", "namespace": "shop", "name": "web"}),
        json!({"action": "restart", "kind": "deployments", "name": "web"}),
        json!({"action": "scale", "kind": "deployments", "namespace": "shop", "name": "web"}),
        json!({"action": "scale", "kind": "deployments", "namespace": "shop", "name": "web", "replicas": 5000}),
        json!({"action": "delete", "kind": "namespaces", "name": "shop"}),
        json!({"action": "restart", "kind": "deployments", "namespace": "shop", "name": "web; rm -rf"}),
    ] {
        assert!(t2.refusal(CHANGE, &bad).is_some() && t2.call(CHANGE, &bad).is_err(), "{bad}");
    }
    assert!(writes(&f).is_empty() && writes(&f2).is_empty(), "{:?} {:?}", f.kube.calls(), f2.kube.calls());
}

#[test]
fn a_change_the_cluster_refuses_comes_back_with_its_reason() {
    let (t, f) = rig(None);
    f.kube.fail("rollout restart", "Error from server (Forbidden): deployments.apps \"web\" is forbidden");
    let e = t.call(CHANGE, &json!({"action": "restart", "kind": "deployments", "namespace": "shop", "name": "web"})).unwrap_err();
    assert!(e.contains("failed") && e.contains("Forbidden"), "{e}");
}

/// KI-48312: the chat could not delete what it made: `deployment` (singular) was "not a kind this screen knows" and no namespace meant an error.
#[test]
fn the_chat_deletes_what_it_made_with_the_kind_written_either_way_in_the_developer_namespace_with_a_card() {
    let (t, f) = rig(None);
    *f.dev_ns.lock().unwrap() = Some("dev-box".into());
    for (kind, want) in [("deployment", "Delete deployment rtc"), ("Deployment", "Delete deployment rtc"), ("svc", "Delete service rtc"), ("service", "Delete service rtc"), ("ingress", "Delete ingress rtc"), ("configmap", "Delete configmap rtc"), ("job", "Delete job rtc"), ("cronjob", "Delete cronjob rtc")] {
        let a = json!({"action": "delete", "kind": kind, "name": "rtc"});
        let card = t.preview(CHANGE, &a).unwrap_or_else(|| panic!("{kind}: no card: {:?}", t.refusal(CHANGE, &a)));
        assert!(card.contains(want) && card.contains("In the namespace dev-box"), "{kind}: {card}");
    }
    assert!(writes(&f).is_empty(), "the cards send nothing");
    t.call(CHANGE, &json!({"action": "delete", "kind": "deployment", "name": "rtc"})).unwrap();
    assert!(writes(&f).iter().any(|c| c.contains("-n dev-box delete deployments rtc")), "{:?}", writes(&f));
    // a namespace named wins; the system namespaces are never changed by chat
    t.call(CHANGE, &json!({"action": "delete", "kind": "service", "name": "rtc", "namespace": "shop"})).unwrap();
    assert!(writes(&f).iter().any(|c| c.contains("-n shop delete services rtc")));
    let e = t.refusal(CHANGE, &json!({"action": "delete", "kind": "deployment", "name": "coredns", "namespace": "kube-system"})).unwrap();
    assert!(e.contains("system namespace"), "{e}");
    // a node or a pod is still not deleted with this action
    assert!(t.refusal(CHANGE, &json!({"action": "delete", "kind": "node", "name": "n1"})).is_some());
}
