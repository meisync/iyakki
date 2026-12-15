//! Developer mode on the cluster, in a namespace of its own (F-K8S-32, slice 1): the `kube:write` scope, the namespace rules, the
//! guard rails the core puts in a new namespace, the manifest check, Secrets as write-only, the approvals, the end of life at unpair,
//! the quota refusal, the `kubectl` adapter's argument lists and the command line. Everything runs against an in-memory cluster and a
//! fake `kubectl`: nothing here has talked to a real cluster.

use std::cell::RefCell;
use std::collections::BTreeMap;

use iyakki_sec::policy::Role;
use serde_json::{json, Value};

use super::api::{self, Ctx, Out};
use super::cli_kubew::{self, ManifestSource};
use super::kube::{KubeOut, Kubectl};
use super::kubeappr::KubeAsk;
use super::kubecheck;
use super::kubedev::{self, KubeErr, KubeRunner};
use super::kubereal::KubectlRunner;
use super::scopes::{self, Scope};
use super::tests_adb::{key, rig, Rig};
use super::grants::ShellStatus;
use super::*;

// ------------------------------------------------------------------------------------------------ an in-memory cluster

#[derive(Default)]
struct Cl {
    ns: BTreeMap<String, Value>,
    objs: BTreeMap<(String, String, String), Value>,
    calls: Vec<String>,
}

struct FakeCluster {
    st: RefCell<Cl>,
    installed: bool,
    max_pods: usize,
    fail: RefCell<Option<KubeErr>>,
    vol: RefCell<Option<std::path::PathBuf>>,
    fail_delete_ns: std::cell::Cell<bool>,
    /// the cluster ignores a new NetworkPolicy (a repair that cannot take)
    freeze_netpol: std::cell::Cell<bool>,
}

impl FakeCluster {
    fn new() -> FakeCluster {
        FakeCluster { st: RefCell::new(Cl::default()), installed: true, max_pods: 20, fail: RefCell::new(None), vol: RefCell::new(None), fail_delete_ns: std::cell::Cell::new(false), freeze_netpol: std::cell::Cell::new(false) }
    }
    fn calls(&self) -> Vec<String> {
        self.st.borrow().calls.clone()
    }
    fn changes(&self) -> usize {
        self.calls().iter().filter(|c| c.starts_with("apply") || c.starts_with("delete") || c.starts_with("core")).count()
    }
    fn objects_in(&self, ns: &str) -> Vec<(String, String)> {
        self.st.borrow().objs.keys().filter(|(n, _, _)| n == ns).map(|(_, k, n)| (k.clone(), n.clone())).collect()
    }
    fn has(&self, ns: &str, kind: &str, name: &str) -> bool {
        self.st.borrow().objs.contains_key(&(ns.into(), kind.into(), name.into()))
    }
    fn obj(&self, ns: &str, kind: &str, name: &str) -> Value {
        self.st.borrow().objs.get(&(ns.into(), kind.into(), name.into())).cloned().unwrap_or(Value::Null)
    }
}

fn b64(data: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(A[(n >> 18) as usize & 63] as char);
        s.push(A[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    s
}

impl KubeRunner for FakeCluster {
    fn installed(&self) -> bool {
        self.installed
    }
    fn namespace(&self, ns: &str) -> Result<Option<Value>, KubeErr> {
        self.st.borrow_mut().calls.push(format!("namespace {ns}"));
        Ok(self.st.borrow().ns.get(ns).cloned())
    }
    fn apply_core(&self, objects: &[Value]) -> Result<(), KubeErr> {
        let mut st = self.st.borrow_mut();
        st.calls.push(format!("core apply {}", objects.len()));
        for o in objects {
            let (kind, name) = (o["kind"].as_str().unwrap_or("").to_string(), o["metadata"]["name"].as_str().unwrap_or("").to_string());
            if kind == "NetworkPolicy" && self.freeze_netpol.get() {
                continue;
            }
            if kind == "Namespace" {
                st.ns.insert(name.clone(), o.clone());
            } else {
                let ns = o["metadata"]["namespace"].as_str().unwrap_or("").to_string();
                st.objs.insert((ns, kind, name), o.clone());
            }
        }
        Ok(())
    }
    fn core_get(&self, ns: &str, kind: &str, name: &str) -> Result<Option<Value>, KubeErr> {
        let mut st = self.st.borrow_mut();
        st.calls.push(format!("core get {kind} {name}"));
        Ok(st.objs.get(&(ns.into(), kind.into(), name.into())).cloned())
    }
    fn delete_namespace(&self, ns: &str) -> Result<(), KubeErr> {
        let mut st = self.st.borrow_mut();
        st.calls.push(format!("delete namespace {ns}"));
        if self.fail_delete_ns.get() {
            return Err(KubeErr::Other("the cluster is busy".into()));
        }
        st.ns.remove(ns);
        st.objs.retain(|(n, _, _), _| n != ns);
        Ok(())
    }
    fn apply(&self, ns: &str, objects: &[Value], create_only: bool) -> Result<Vec<String>, KubeErr> {
        let mut st = self.st.borrow_mut();
        st.calls.push(format!("apply ns={ns} create={create_only} n={}", objects.len()));
        if let Some(e) = self.fail.borrow().clone() {
            return Err(e);
        }
        // what the namespace's Role allows: its own namespace and six kinds
        for o in objects {
            if o["metadata"]["namespace"] != ns || !kubedev::KINDS.iter().any(|(k, _)| o["kind"] == *k) {
                return Err(KubeErr::Forbidden("forbidden by the Role".into()));
            }
        }
        let used = st.objs.keys().filter(|(n, k, _)| n == ns && (k == "Pod" || k == "Job")).count();
        let adding = objects.iter().filter(|o| o["kind"] == "Pod" || o["kind"] == "Job").count();
        if used + adding > self.max_pods {
            return Err(KubeErr::Quota(format!("exceeded quota: dev-quota, requested: pods={adding}, used: pods={used}, limited: pods={}", self.max_pods)));
        }
        let mut lines = Vec::new();
        for o in objects {
            let mut o = o.clone();
            if o["kind"] == "Secret" {
                // the cluster keeps values base64-encoded under data
                let mut data = o["data"].as_object().cloned().unwrap_or_default();
                for (k, v) in o["stringData"].as_object().cloned().unwrap_or_default() {
                    data.insert(k, json!(b64(v.as_str().unwrap_or("").as_bytes())));
                }
                o["data"] = Value::Object(data);
                o.as_object_mut().unwrap().remove("stringData");
            }
            let key = (ns.to_string(), o["kind"].as_str().unwrap().to_string(), o["metadata"]["name"].as_str().unwrap().to_string());
            if create_only && st.objs.contains_key(&key) {
                return Err(KubeErr::Other(format!("{}/{} already exists", key.1, key.2)));
            }
            lines.push(format!("{}/{}", key.1.to_ascii_lowercase(), key.2));
            st.objs.insert(key, o);
        }
        Ok(lines)
    }
    fn delete(&self, ns: &str, kind: &str, name: &str) -> Result<String, KubeErr> {
        let mut st = self.st.borrow_mut();
        st.calls.push(format!("delete ns={ns} {kind}/{name}"));
        match st.objs.remove(&(ns.into(), kind.into(), name.into())) {
            Some(_) => Ok(format!("{}/{name} deleted", kind.to_ascii_lowercase())),
            None => Err(KubeErr::NotFound(format!("{kind} {name}"))),
        }
    }
    fn get(&self, ns: &str, kind: &str, name: Option<&str>) -> Result<Value, KubeErr> {
        let mut st = self.st.borrow_mut();
        st.calls.push(format!("get ns={ns} {kind} {}", name.unwrap_or("*")));
        match name {
            Some(n) => st.objs.get(&(ns.into(), kind.into(), n.into())).cloned().ok_or_else(|| KubeErr::NotFound(format!("{kind} {n}"))),
            None => Ok(json!({ "items": st.objs.iter().filter(|((n, k, _), _)| n == ns && k == kind).map(|(_, v)| v.clone()).collect::<Vec<_>>() })),
        }
    }
    fn logs(&self, ns: &str, target: &str, _c: Option<&str>, tail: u32) -> Result<String, KubeErr> {
        self.st.borrow_mut().calls.push(format!("logs ns={ns} {target} tail={tail}"));
        Ok("compiling\nfinished\n".into())
    }
    fn pvc_dir(&self, ns: &str, pvc: &str) -> Result<std::path::PathBuf, KubeErr> {
        self.st.borrow_mut().calls.push(format!("pvc_dir {ns} {pvc}"));
        self.vol.borrow().clone().ok_or_else(|| KubeErr::Other("the claim has no volume yet".into()))
    }
    fn pvc_dir_ro(&self, ns: &str, pvc: &str) -> Result<std::path::PathBuf, KubeErr> {
        self.st.borrow_mut().calls.push(format!("pvc_dir_ro {ns} {pvc}"));
        self.vol.borrow().clone().ok_or_else(|| KubeErr::Other("the claim has no volume yet".into()))
    }
    fn wait(&self, ns: &str, kind: &str, name: &str, cond: &str, secs: u32) -> Result<String, KubeErr> {
        self.st.borrow_mut().calls.push(format!("wait ns={ns} {kind}/{name} {cond} {secs}"));
        Ok(format!("{}/{name} condition met", kind.to_ascii_lowercase()))
    }
}

// ------------------------------------------------------------------------------------------------ the harness

struct Env {
    r: Rig,
    cl: FakeCluster,
    audit: RefCell<Vec<String>>,
}

fn env(tag: &str) -> Env {
    Env { r: rig(&format!("kubew-{tag}")), cl: FakeCluster::new(), audit: RefCell::new(vec![]) }
}

fn admin() -> iyakki_sec::policy::Policy {
    Role::Admin.template()
}

fn wkey(name: &str) -> DevKey {
    key(name, "root", &[Scope::KubeWrite])
}

/// A pairing under `name` with a key of its own (the hex pair makes the key; the helper `key` gives every name of a length the same one).
fn pkey(name: &str, hex: &str) -> DevKey {
    DevKey { key: hex.repeat(32), ..wkey(name) }
}

fn jv(o: &Out) -> Value {
    serde_json::from_slice(&o.body).unwrap_or(Value::Null)
}

fn text(o: &Out) -> String {
    String::from_utf8_lossy(&o.body).to_string()
}

impl Env {
    fn with_cluster(&self, k: &DevKey, policy: &iyakki_sec::policy::Policy, cluster: Option<&dyn KubeRunner>, verb: &str, args: &[&str], manifest: Option<&str>) -> Out {
        let audit = |a: &str, d: &str| self.audit.borrow_mut().push(format!("{a} {d}"));
        let tail = |n: usize| vec!["1 root login ok".to_string(); n.min(3)];
        let cx = Ctx { dm: &self.r.dm, key: k, policy, role: "admin", hostname: "iyakki-test", paths: &self.r.paths, audit_tail: &tail, audit: &audit, firewall_file: self.r.dir.join("firewall.json"), home: None, svc: None, ext: None, own_port: 7979, power: &|_| {}, boot: None, release: "", volatile: false, data_free: None, kube: None, kubew: cluster };
        let mut body = json!({ "verb": verb, "args": args });
        if let Some(m) = manifest {
            body["manifest"] = json!(m);
        }
        api::handle(&cx, "POST", "/v1/dev/kubew", &|_| String::new(), body.to_string().as_bytes()).unwrap()
    }

    fn call(&self, k: &DevKey, verb: &str, args: &[&str], manifest: Option<&str>) -> Out {
        self.with_cluster(k, &admin(), Some(&self.cl), verb, args, manifest)
    }

    /// Answer the first waiting request (yes or no).
    fn answer(&self, allow: bool) -> kubeappr::KubeApproval {
        let id = self.r.dm.kube_pending().first().expect("a request is waiting").id;
        self.r.dm.kube_decide(&admin(), "root", id, allow).unwrap()
    }

    /// Make the namespace of `k`: the first call waits, the person approves, the second call makes it.
    fn open_ns(&self, k: &DevKey) {
        let o = self.call(k, "get", &["job"], None);
        assert_eq!(jv(&o)["pending"], true, "{}", text(&o));
        self.answer(true);
        let o = self.call(k, "get", &["job"], None);
        assert_eq!(o.status, 200, "{}", text(&o));
    }

    fn pair(&self, keys: &[&DevKey]) {
        std::fs::create_dir_all(self.r.dm.dir()).unwrap();
        let v: Vec<DevKey> = keys.iter().map(|k| (*k).clone()).collect();
        std::fs::write(self.r.dm.dir().join("keys.json"), serde_json::to_vec(&v).unwrap()).unwrap();
    }

    fn log_text(&self) -> String {
        let act = self.r.dm.activity(200).iter().map(|a| format!("{} {} {} {}", a.who, a.action, a.detail, a.ok)).collect::<Vec<_>>().join("\n");
        format!("{act}\n{}", self.audit.borrow().join("\n"))
    }
}

fn job(name: &str) -> String {
    json!({ "apiVersion": "batch/v1", "kind": "Job", "metadata": { "name": name }, "spec": { "template": { "spec": { "restartPolicy": "Never", "containers": [{ "name": "build", "image": "rust:1.90", "command": ["cargo", "build"], "securityContext": { "runAsUser": 10001 } }] } } } }).to_string()
}

fn pod_with(extra: Value) -> String {
    let mut spec = json!({ "restartPolicy": "Never", "containers": [{ "name": "c", "image": "busybox:1" }] });
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        spec[k] = v;
    }
    json!({ "apiVersion": "v1", "kind": "Pod", "metadata": { "name": "p" }, "spec": spec }).to_string()
}

fn secret(name: &str, value: &str) -> String {
    json!({ "apiVersion": "v1", "kind": "Secret", "metadata": { "name": name }, "stringData": { "payload": value } }).to_string()
}

// ------------------------------------------------------------------------------------------------ the scope

#[test]
fn kube_write_is_a_scope_of_its_own_granted_by_an_administrator_and_never_implied_by_kube() {
    assert_eq!(Scope::parse("kube:write"), Some(Scope::KubeWrite));
    assert_eq!(Scope::KubeWrite.id(), "kube:write");
    assert_ne!(Scope::parse("kube"), Some(Scope::KubeWrite));
    assert!(Scope::ALL.contains(&Scope::KubeWrite) && Scope::ALL.len() == 14, "Settings lists every scope of ALL");
    assert!(Scope::KubeWrite.needs_admin() && Scope::KubeWrite.dangerous() && Scope::KubeWrite.requires().is_none());
    assert!(Scope::KubeWrite.label().contains("KUBE") && Scope::KubeWrite.describe().contains("dev-<computer>"));
    assert!(!Scope::DIAGNOSTIC.contains(&Scope::KubeWrite), "grant-all-diagnostic never gives it");
    assert_eq!(api::scope_of("POST", "/v1/dev/kubew"), Some(Some(Scope::KubeWrite)));
    // holding kube is not holding kube:write, in either direction
    let only_read = key("laptop", "root", &[Scope::Kube]);
    assert!(!only_read.has(Scope::KubeWrite) && scopes::check(&only_read, &admin(), Scope::KubeWrite).unwrap_err().contains("kube:write"));
    let only_write = key("laptop", "root", &[Scope::KubeWrite]);
    assert!(!only_write.has(Scope::Kube));
    // granting kube leaves kube:write off
    let list = scopes::toggled(&["install".to_string()], Scope::Kube, true).unwrap();
    assert!(!list.iter().any(|s| s == "kube:write"));
    // a user account may not use it even when the key holds it
    assert!(scopes::check(&key("laptop", "bob", &[Scope::KubeWrite]), &Role::User.template(), Scope::KubeWrite).unwrap_err().contains("administrator"));
}

#[test]
fn only_an_administrator_on_the_device_grants_kube_write_and_the_grant_is_audited() {
    let e = env("grant");
    e.pair(&[&key("laptop", "root", &[Scope::Install])]);
    assert!(e.r.dm.set_scope(&Role::User.template(), "bob", "laptop", Scope::KubeWrite, true).is_err());
    assert!(!e.r.dm.keys()[0].has(Scope::KubeWrite));
    let k = e.r.dm.set_scope(&admin(), "root", "laptop", Scope::KubeWrite, true).unwrap();
    assert!(k.has(Scope::KubeWrite) && !k.has(Scope::Kube));
    assert!(e.log_text().contains("devmode.scope.grant") && e.log_text().contains("kube:write"));
    let k = e.r.dm.set_scope(&admin(), "root", "laptop", Scope::KubeWrite, false).unwrap();
    assert!(!k.has(Scope::KubeWrite));
}

#[test]
fn a_computer_without_the_scope_gets_a_plain_refusal_that_names_it_and_the_cluster_is_not_touched() {
    let e = env("noscope");
    for scopes in [vec![Scope::Install], vec![Scope::Kube], vec![Scope::Kube, Scope::Shell, Scope::Debug]] {
        let k = key("laptop", "root", &scopes);
        let o = e.call(&k, "apply", &[], Some(&job("b")));
        assert_eq!(o.status, 403);
        assert!(text(&o).contains("kube:write"), "{}", text(&o));
    }
    assert!(e.cl.calls().is_empty(), "{:?}", e.cl.calls());
    assert!(e.r.dm.kube_pending().is_empty(), "no approval is asked for a computer without the scope");
    assert!(e.log_text().contains("laptop"), "the refusal is in the activity log");
}

#[test]
fn without_a_cluster_the_answer_says_so() {
    let e = env("nocluster");
    let o = e.with_cluster(&wkey("laptop"), &admin(), None, "get", &["job"], None);
    assert_eq!(o.status, 503);
    let mut cl = FakeCluster::new();
    cl.installed = false;
    let o = e.with_cluster(&wkey("laptop"), &admin(), Some(&cl), "get", &["job"], None);
    assert_eq!(o.status, 503);
    assert!(text(&o).contains("no dev cluster"), "{}", text(&o));
    assert!(e.r.dm.kube_pending().is_empty() && cl.changes() == 0);
}

// ------------------------------------------------------------------------------------------------ the namespace name

#[test]
fn a_namespace_name_with_dots_capitals_underscores_or_too_many_characters_is_refused_and_a_good_one_is_the_identity() {
    assert_eq!(kubedev::namespace_for("laptop"), Ok("dev-laptop".to_string()));
    assert_eq!(kubedev::namespace_for("mac-mini-2"), Ok("dev-mac-mini-2".to_string()));
    let long59 = "a".repeat(59);
    assert_eq!(kubedev::namespace_for(&long59).unwrap().len(), 63);
    for bad in ["", "..", "a..b", "a.b", "Laptop", "LAPTOP", "my_laptop", "-lead", "trail-", &"a".repeat(60), &"a".repeat(64), &"a".repeat(200), "sp ace", "slash/x", "kube-system/../x", "ünï", "a\nb", "dev-x\0"] {
        let r = kubedev::namespace_for(bad);
        assert!(r.is_err(), "{bad:?} must not make a namespace, got {r:?}");
    }
    assert!(kubedev::owns("laptop", "dev-laptop") && !kubedev::owns("laptop", "dev-desk") && !kubedev::owns("laptop", "kube-system"));
    assert!(kubedev::dns_label("abc-1") && !kubedev::dns_label("Abc") && !kubedev::dns_label("a_b") && !kubedev::dns_label(&"a".repeat(64)));
}

#[test]
fn a_computer_with_an_unusable_name_is_refused_before_anything_is_asked_or_made() {
    let e = env("badname");
    for name in ["Laptop", "my_laptop", "a.b", &"x".repeat(60)] {
        let o = e.call(&wkey(name), "get", &["job"], None);
        assert_eq!(o.status, 403, "{name}: {}", text(&o));
        assert!(text(&o).contains("cannot make a namespace"));
    }
    assert!(e.cl.calls().is_empty() && e.r.dm.kube_pending().is_empty());
}

// ------------------------------------------------------------------------------------------------ the namespace and its guard rails

#[test]
fn the_namespace_is_made_on_first_use_after_exactly_one_approval_and_a_denial_makes_nothing() {
    let e = env("first");
    let k = wkey("laptop");
    e.pair(&[&k]);
    // first call: waits, nothing is made, the card says what the namespace carries
    let o = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(o.status, 200);
    assert_eq!(jv(&o)["pending"], true);
    assert!(jv(&o)["text"].as_str().unwrap().contains("Waiting for approval"));
    let waiting = e.r.dm.kube_pending();
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0].text.contains("dev-laptop") && waiting[0].text.contains("quota") && waiting[0].kind == "create_ns");
    assert_eq!(e.cl.changes(), 0, "nothing is changed while waiting");
    // asking again does not stack a second card
    let _ = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(e.r.dm.kube_pending().len(), 1);
    // denied: a plain refusal, nothing made
    e.answer(false);
    let o = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(o.status, 403);
    assert!(text(&o).contains("refused"), "{}", text(&o));
    assert_eq!(e.cl.changes(), 0);
    assert!(e.cl.st.borrow().ns.is_empty());
    // asking once more files a new card; approved: the namespace and the Job are made
    let o = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(jv(&o)["pending"], true);
    e.answer(true);
    let o = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(e.cl.has("dev-laptop", "Job", "b1"));
    // ONE approval: the next call needs no card
    let o = e.call(&k, "apply", &[], Some(&job("b2")));
    assert_eq!(o.status, 200);
    assert!(e.r.dm.kube_pending().is_empty());
    assert_eq!(e.cl.calls().iter().filter(|c| c.starts_with("core apply")).count(), 1, "the namespace is made once");
    let rec = e.r.dm.kube_namespace_of("laptop").unwrap();
    assert!(rec.ns == "dev-laptop" && !rec.retiring);
    let log = e.log_text();
    assert!(log.contains("dev.kube.request") && log.contains("devmode.kube.approve") && log.contains("dev.kube.ns.create"), "{log}");
}

#[test]
fn a_new_namespace_carries_quota_limits_default_deny_restricted_level_and_a_role_bound_to_it_alone() {
    let e = env("rails");
    let k = wkey("laptop");
    e.open_ns(&k);
    let ns = e.cl.st.borrow().ns.get("dev-laptop").cloned().unwrap();
    let l = &ns["metadata"]["labels"];
    assert_eq!(l["pod-security.kubernetes.io/enforce"], "restricted");
    assert_eq!(l["iyakki.dev/computer"], "laptop");
    assert!(kubedev::made_for(&ns, "laptop", &kubedev::key_id(&k.key)) && !kubedev::made_for(&ns, "desk", &kubedev::key_id(&k.key)));
    let quota = e.cl.obj("dev-laptop", "ResourceQuota", "dev-quota");
    for f in ["requests.cpu", "requests.memory", "limits.cpu", "limits.memory", "pods", "persistentvolumeclaims", "requests.storage"] {
        assert!(quota["spec"]["hard"][f].is_string(), "quota {f}");
    }
    assert!(e.cl.has("dev-laptop", "LimitRange", "dev-limits"));
    let net = e.cl.obj("dev-laptop", "NetworkPolicy", "dev-default-deny");
    assert_eq!(net["spec"]["podSelector"], json!({ "matchExpressions": [{ "key": "iyakki.dev/toolbox", "operator": "DoesNotExist" }] }), "every pod except a toolbox pod (D-TOOLBOX-MAP-1: it has its own deny-all policy)");
    assert_eq!(net["spec"]["policyTypes"], json!(["Ingress", "Egress"]));
    assert_eq!(net["spec"]["ingress"], json!([{ "from": [{ "podSelector": {} }] }]), "ingress only from the namespace itself");
    let egress = net["spec"]["egress"].as_array().unwrap();
    assert_eq!(egress.len(), 1, "internet and cluster DNS in ONE rule");
    let peers = egress[0]["to"].as_array().unwrap();
    assert!(peers.iter().any(|p| p["ipBlock"]["cidr"] == "0.0.0.0/0" && p["ipBlock"]["except"].as_array().unwrap().iter().any(|c| c == "10.0.0.0/8")), "the internet, not the private ranges");
    assert!(peers.iter().any(|p| p["podSelector"]["matchLabels"]["k8s-app"] == "kube-dns"), "the cluster DNS");
    // the service account, its Role and the binding: this namespace only, no exec, no wildcard, no cluster-wide kind
    let role = e.cl.obj("dev-laptop", "Role", "dev-role");
    let rules = role["rules"].as_array().unwrap();
    for r in rules {
        for res in r["resources"].as_array().unwrap() {
            assert!(res != "*" && !res.as_str().unwrap().contains("exec") && res != "nodes" && res != "namespaces" && res != "clusterroles", "{res}");
        }
        for v in r["verbs"].as_array().unwrap() {
            assert!(v != "*" && v != "escalate" && v != "bind" && v != "impersonate", "{v}");
        }
    }
    assert!(rules.iter().all(|r| r["apiGroups"].as_array().unwrap().iter().all(|g| ["", "batch", "apps"].contains(&g.as_str().unwrap()))));
    let bind = e.cl.obj("dev-laptop", "RoleBinding", "dev-binding");
    assert_eq!(bind["subjects"], json!([{ "kind": "ServiceAccount", "name": "dev", "namespace": "dev-laptop" }]));
    assert_eq!(bind["roleRef"]["kind"], "Role", "a Role, never a ClusterRole");
    assert_eq!(e.cl.obj("dev-laptop", "ServiceAccount", "dev")["automountServiceAccountToken"], false);
    // nothing outside the namespace was made, and nothing cluster-wide besides the Namespace itself
    assert!(e.cl.st.borrow().objs.keys().all(|(n, k, _)| n == "dev-laptop" && !k.starts_with("Cluster")));
    assert_eq!(e.cl.st.borrow().ns.len(), 1);
}

#[test]
fn a_namespace_that_exists_but_was_not_made_for_this_pairing_is_never_adopted() {
    let e = env("adopt");
    // made by somebody else, with no labels
    e.cl.st.borrow_mut().ns.insert("dev-laptop".into(), json!({ "metadata": { "name": "dev-laptop", "labels": {} } }));
    let o = e.call(&wkey("laptop"), "get", &["job"], None);
    assert_eq!(o.status, 403);
    assert!(text(&o).contains("not made for this pairing"), "{}", text(&o));
    e.cl.st.borrow_mut().ns.clear();
    // made for another pairing under the same name (a computer that paired again): not inherited either
    let first = pkey("laptop", "ab");
    e.open_ns(&first);
    let again = pkey("laptop", "cd");
    let o = e.call(&again, "get", &["job"], None);
    assert_eq!(o.status, 403, "{}", text(&o));
    assert!(text(&o).contains("not made for this pairing"));
    assert!(e.cl.has("dev-laptop", "Role", "dev-role"), "and the first one's namespace is left alone");
}

#[test]
fn a_namespace_that_is_being_deleted_is_not_used_and_nothing_is_applied_to_it() {
    let e = env("terminating");
    let k = wkey("laptop");
    e.open_ns(&k);
    e.cl.st.borrow_mut().ns.get_mut("dev-laptop").unwrap()["status"] = json!({ "phase": "Terminating" });
    let before = e.cl.changes();
    let o = e.call(&k, "apply", &[], Some(&job("b")));
    assert_eq!(o.status, 409);
    assert_eq!(e.cl.changes(), before);
}

// ------------------------------------------------------------------------------------------------ one computer, one namespace

#[test]
fn a_second_computer_cannot_use_the_first_ones_namespace_by_flag_or_by_manifest_and_has_its_own() {
    let e = env("two");
    let (a, b) = (pkey("laptop", "ab"), pkey("desk", "cd"));
    e.open_ns(&a);
    e.call(&a, "apply", &[], Some(&job("secret-build")));
    assert!(e.cl.has("dev-laptop", "Job", "secret-build"));
    // the desk asks for the laptop's namespace in every way a request can name one
    for args in [vec!["job", "-n", "dev-laptop"], vec!["job", "--namespace=dev-laptop"], vec!["job", "-A"], vec!["job", "--all-namespaces"]] {
        let o = e.call(&b, "get", &args, None);
        assert_eq!(o.status, 403, "{args:?}: {}", text(&o));
    }
    let manifest = job("x").replace("\"name\":\"x\"", "\"name\":\"x\",\"namespace\":\"dev-laptop\"");
    assert!(manifest.contains("dev-laptop"));
    let o = e.call(&b, "apply", &[], Some(&manifest));
    assert_eq!(o.status, 403, "{}", text(&o));
    assert!(text(&o).contains("your objects live in dev-desk only"), "{}", text(&o));
    assert_eq!(e.cl.calls().iter().filter(|c| c.starts_with("apply ns=dev-laptop")).count(), 1, "nothing the desk asked reached the laptop's namespace");
    assert!(e.cl.calls().iter().all(|c| !c.starts_with("apply ns=dev-desk")), "and nothing was applied for the desk");
    assert!(!e.cl.has("dev-laptop", "Job", "x"));
    // its own namespace needs its own approval and shows none of the laptop's objects
    e.open_ns(&b);
    assert!(e.cl.st.borrow().ns.contains_key("dev-desk"));
    let o = e.call(&b, "get", &["job"], None);
    assert_eq!(o.status, 200);
    assert!(!text(&o).contains("secret-build"), "{}", text(&o));
    // a namespace in the body of the request (not an argument) is not taken either
    let audit = |_: &str, _: &str| {};
    let tail = |n: usize| vec![String::new(); n.min(1)];
    let cx = Ctx { dm: &e.r.dm, key: &b, policy: &admin(), role: "admin", hostname: "t", paths: &e.r.paths, audit_tail: &tail, audit: &audit, firewall_file: e.r.dir.join("fw.json"), home: None, svc: None, ext: None, own_port: 1, power: &|_| {}, boot: None, release: "", volatile: false, data_free: None, kube: None, kubew: Some(&e.cl) };
    let body = json!({ "verb": "apply", "namespace": "dev-laptop", "ns": "kube-system", "args": [], "manifest": job("sneaky") }).to_string();
    let o = api::handle(&cx, "POST", "/v1/dev/kubew", &|_| String::new(), body.as_bytes()).unwrap();
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(e.cl.has("dev-desk", "Job", "sneaky") && !e.cl.has("dev-laptop", "Job", "sneaky") && !e.cl.has("kube-system", "Job", "sneaky"));
}

#[test]
fn an_approval_of_one_computer_cannot_be_used_by_another_and_does_not_last() {
    let e = env("approvals");
    let (a, b) = (pkey("laptop", "ab"), pkey("desk", "cd"));
    let _ = e.call(&a, "get", &["job"], None);
    e.answer(true);
    // the desk asks for the same thing: it gets its own card, the laptop's approval is not its approval
    let o = e.call(&b, "get", &["job"], None);
    assert_eq!(jv(&o)["pending"], true);
    assert!(e.cl.st.borrow().ns.is_empty());
    assert_eq!(e.r.dm.kube_pending().len(), 1);
    assert_eq!(e.r.dm.kube_pending()[0].computer, "desk");
    // an approval nobody uses is dropped after ten minutes
    e.r.clock.fetch_add(kubeappr::USE_SECS + 1, std::sync::atomic::Ordering::SeqCst);
    let o = e.call(&a, "get", &["job"], None);
    assert_eq!(jv(&o)["pending"], true, "the laptop's approved card expired and a new one is filed");
    // a waiting card that nobody answers is dropped after two minutes
    assert_eq!(e.r.dm.kube_pending().len(), 1);
    e.r.clock.fetch_add(kubeappr::WAIT_SECS + 1, std::sync::atomic::Ordering::SeqCst);
    assert!(e.r.dm.kube_pending().is_empty());
    // only an administrator answers; a user account gets a plain refusal
    let _ = e.call(&a, "get", &["job"], None);
    let id = e.r.dm.kube_pending()[0].id;
    assert!(e.r.dm.kube_decide(&Role::User.template(), "bob", id, true).is_err());
    assert_eq!(e.r.dm.kube_pending().len(), 1);
    assert!(e.r.dm.kube_decide(&admin(), "root", 9999, true).unwrap_err().contains("no request"));
}

#[test]
fn too_many_waiting_cards_are_refused_instead_of_piling_up() {
    let e = env("cap");
    for i in 0..8 {
        let k = pkey(&format!("pc{i}"), "ab");
        let o = e.call(&k, "get", &["job"], None);
        assert_eq!(jv(&o)["pending"], true);
    }
    let o = e.call(&pkey("pc9", "ab"), "get", &["job"], None);
    assert_eq!(o.status, 429, "{}", text(&o));
    assert_eq!(e.r.dm.kube_pending().len(), 8);
    assert!(e.r.dm.kube_ask(&wkey("laptop"), "bogus", "x", "y").is_err());
}

// ------------------------------------------------------------------------------------------------ the manifest check

fn refused_by_the_core(e: &Env, k: &DevKey, manifest: &str, expect: &str) {
    let before = e.cl.changes();
    let o = e.call(k, "apply", &[], Some(manifest));
    assert_eq!(o.status, 403, "must be refused: {manifest}\n{}", text(&o));
    assert!(text(&o).contains(expect), "wanted {expect:?} in {}", text(&o));
    assert_eq!(e.cl.changes(), before, "nothing reached the cluster for {manifest}");
}

#[test]
fn every_dangerous_manifest_is_refused_by_the_core_before_the_cluster_is_touched() {
    let e = env("adversarial");
    let k = wkey("laptop");
    e.open_ns(&k);
    let cases: Vec<(String, &str)> = vec![
        // another namespace
        (json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "c", "namespace": "kube-system" } }).to_string(), "your objects live in dev-laptop only"),
        (json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "c", "namespace": "default" } }).to_string(), "your objects live in dev-laptop only"),
        (json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "c", "namespace": 5 } }).to_string(), "must be text"),
        // kinds outside the list, cluster-wide ones by name
        (json!({ "apiVersion": "rbac.authorization.k8s.io/v1", "kind": "ClusterRoleBinding", "metadata": { "name": "pwn" }, "subjects": [{ "kind": "ServiceAccount", "name": "dev", "namespace": "dev-laptop" }], "roleRef": { "kind": "ClusterRole", "name": "cluster-admin", "apiGroup": "rbac.authorization.k8s.io" } }).to_string(), "Cluster-wide kinds are never allowed"),
        (json!({ "apiVersion": "v1", "kind": "Namespace", "metadata": { "name": "evil" } }).to_string(), "is not allowed in a developer namespace"),
        (json!({ "apiVersion": "rbac.authorization.k8s.io/v1", "kind": "RoleBinding", "metadata": { "name": "rb" } }).to_string(), "is not allowed in a developer namespace"),
        (json!({ "apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy", "metadata": { "name": "dev-default-deny" }, "spec": { "podSelector": {}, "ingress": [{}] } }).to_string(), "is not allowed in a developer namespace"),
        (json!({ "apiVersion": "v1", "kind": "ResourceQuota", "metadata": { "name": "dev-quota" }, "spec": { "hard": { "pods": "9999" } } }).to_string(), "is not allowed in a developer namespace"),
        (json!({ "apiVersion": "v1", "kind": "Service", "metadata": { "name": "s" }, "spec": { "type": "NodePort" } }).to_string(), "is not allowed in a developer namespace"),
        (json!({ "apiVersion": "v1", "kind": "ServiceAccount", "metadata": { "name": "dev" } }).to_string(), "is not allowed in a developer namespace"),
        (json!({ "apiVersion": "v1", "kind": "PersistentVolume", "metadata": { "name": "pv" }, "spec": { "hostPath": { "path": "/" } } }).to_string(), "Cluster-wide kinds are never allowed"),
        // the wrong API group for an allowed kind
        (json!({ "apiVersion": "evil.example/v1", "kind": "Pod", "metadata": { "name": "p" } }).to_string(), "must have apiVersion v1"),
        // host access
        (pod_with(json!({ "volumes": [{ "name": "root", "hostPath": { "path": "/" } }] })), "hostPath is not allowed"),
        (pod_with(json!({ "volumes": [{ "name": "root", "nfs": { "server": "x", "path": "/" } }] })), "kind of volume is not allowed"),
        (pod_with(json!({ "volumes": [{ "name": "root", "projected": { "sources": [{ "serviceAccountToken": { "path": "t" } }] } }] })), "kind of volume is not allowed"),
        (pod_with(json!({ "hostNetwork": true })), "hostNetwork must be false"),
        (pod_with(json!({ "hostPID": true })), "hostPID must be false"),
        (pod_with(json!({ "hostIPC": true })), "hostIPC must be false"),
        (pod_with(json!({ "nodeName": "node-main" })), "nodeName is not allowed"),
        (pod_with(json!({ "tolerations": [{ "operator": "Exists" }] })), "tolerations is not allowed"),
        (pod_with(json!({ "affinity": { "podAffinity": {} } })), "affinity is not allowed"),
        (pod_with(json!({ "priorityClassName": "system-node-critical" })), "priorityClassName is not allowed"),
        (pod_with(json!({ "runtimeClassName": "x" })), "runtimeClassName is not allowed"),
        (pod_with(json!({ "serviceAccountName": "dev" })), "serviceAccountName must be default"),
        (pod_with(json!({ "containers": [{ "name": "c", "image": "x", "ports": [{ "containerPort": 80, "hostPort": 80 }] }] })), "hostPort is not allowed"),
        // privilege
        (pod_with(json!({ "containers": [{ "name": "c", "image": "x", "securityContext": { "privileged": true } }] })), "privileged must be false"),
        (pod_with(json!({ "containers": [{ "name": "c", "image": "x", "securityContext": { "allowPrivilegeEscalation": true } }] })), "allowPrivilegeEscalation must be false"),
        (pod_with(json!({ "containers": [{ "name": "c", "image": "x", "securityContext": { "capabilities": { "add": ["SYS_ADMIN"] } } }] })), "capabilities beyond NET_BIND_SERVICE"),
        (pod_with(json!({ "containers": [{ "name": "c", "image": "x", "securityContext": { "capabilities": { "add": ["NET_BIND_SERVICE", "NET_RAW"] } } }] })), "capabilities beyond NET_BIND_SERVICE"),
        (pod_with(json!({ "containers": [{ "name": "c", "image": "x", "securityContext": { "runAsUser": 0 } }] })), "0 (root) is not allowed"),
        (pod_with(json!({ "securityContext": { "runAsNonRoot": false } })), "runAsNonRoot must be true"),
        (pod_with(json!({ "securityContext": { "seccompProfile": { "type": "Unconfined" } } })), "seccomp profile must be RuntimeDefault"),
        (pod_with(json!({ "securityContext": { "sysctls": [{ "name": "kernel.shm_rmid_forced", "value": "1" }] } })), "sysctls is not allowed"),
        (pod_with(json!({ "securityContext": { "seLinuxOptions": { "type": "spc_t" } } })), "seLinuxOptions is not allowed"),
        (pod_with(json!({ "ephemeralContainers": [{ "name": "d", "image": "x" }] })), "ephemeralContainers is not allowed"),
        // a spec with no image, no container, an odd image
        (pod_with(json!({ "containers": [{ "name": "c" }] })), "has no usable image"),
        (pod_with(json!({ "containers": [{ "name": "c", "image": "" }] })), "has no usable image"),
        (pod_with(json!({ "containers": [{ "name": "c", "image": "--privileged x" }] })), "has no usable image"),
        (pod_with(json!({ "containers": [] })), "has no container"),
        (pod_with(json!({ "containers": [{ "name": "c", "image": "x" }], "initContainers": [{ "name": "i" }] })), "has no usable image"),
        (json!({ "apiVersion": "v1", "kind": "Pod", "metadata": { "name": "p" } }).to_string(), "has no pod spec"),
        (json!({ "apiVersion": "apps/v1", "kind": "Deployment", "metadata": { "name": "d" }, "spec": { "template": { "spec": { "hostNetwork": true, "containers": [{ "name": "c", "image": "x" }] } } } }).to_string(), "hostNetwork must be false"),
        (json!({ "apiVersion": "batch/v1", "kind": "Job", "metadata": { "name": "j" }, "spec": { "template": { "spec": { "containers": [{ "name": "c" }] } } } }).to_string(), "has no usable image"),
        // names and metadata
        (json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "../../etc" } }).to_string(), "needs metadata.name"),
        (json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "Upper" } }).to_string(), "needs metadata.name"),
        (json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "generateName": "x-" } }).to_string(), "needs metadata.name"),
        (json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "c", "ownerReferences": [{ "kind": "Node", "name": "n", "uid": "1", "apiVersion": "v1" }] } }).to_string(), "ownerReferences is not allowed"),
        (json!({ "apiVersion": "v1", "kind": "Secret", "metadata": { "name": "t" }, "type": "kubernetes.io/service-account-token" }).to_string(), "this type of Secret is not allowed"),
        (json!({ "apiVersion": "v1", "kind": "Secret", "metadata": { "name": "t" }, "type": "bootstrap.kubernetes.io/token" }).to_string(), "this type of Secret is not allowed"),
        // not a manifest at all
        ("not json".to_string(), "not JSON"),
        ("".to_string(), "empty"),
        ("[]".to_string(), "holds no object"),
        ("3".to_string(), "an object, a list"),
        ("[1]".to_string(), "is a map"),
        ("{\"kind\":\"\"}".to_string(), "has no kind"),
    ];
    for (m, why) in &cases {
        refused_by_the_core(&e, &k, m, why);
    }
    // a List with one good and one bad item is refused as a whole: nothing is applied
    let list = json!({ "apiVersion": "v1", "kind": "List", "items": [serde_json::from_str::<Value>(&job("good")).unwrap(), serde_json::from_str::<Value>(&pod_with(json!({ "hostPID": true }))).unwrap()] }).to_string();
    refused_by_the_core(&e, &k, &list, "hostPID must be false");
    assert!(!e.cl.has("dev-laptop", "Job", "good"));
    // too many objects, too long
    let many = Value::Array((0..41).map(|i| json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": format!("c{i}") } })).collect()).to_string();
    refused_by_the_core(&e, &k, &many, "at most 40 objects");
    let big = json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "big" }, "data": { "k": "x".repeat(kubecheck::MAX_BYTES) } }).to_string();
    refused_by_the_core(&e, &k, &big, "at most 256 KiB");
    // every refusal is in the audit log, and the log holds no value of the manifest
    let log = e.log_text();
    assert!(log.matches("devmode.kubew.refused").count() >= cases.len(), "{log}");
    assert!(!log.contains("node-main") && !log.contains("cluster-admin"));
}

#[test]
fn a_good_manifest_is_applied_into_the_own_namespace_and_rewritten_to_the_restricted_profile() {
    let e = env("good");
    let k = wkey("laptop");
    e.open_ns(&k);
    let o = e.call(&k, "apply", &[], Some(&job("build-1")));
    assert_eq!(o.status, 200, "{}", text(&o));
    let applied = e.cl.obj("dev-laptop", "Job", "build-1");
    assert_eq!(applied["metadata"]["namespace"], "dev-laptop", "the namespace is set by the core");
    let spec = &applied["spec"]["template"]["spec"];
    assert_eq!(spec["automountServiceAccountToken"], false);
    assert_eq!(spec["securityContext"]["runAsNonRoot"], true);
    assert_eq!(spec["securityContext"]["seccompProfile"]["type"], "RuntimeDefault");
    assert_eq!(spec["containers"][0]["securityContext"]["allowPrivilegeEscalation"], false);
    assert_eq!(spec["containers"][0]["securityContext"]["capabilities"]["drop"], json!(["ALL"]));
    assert_eq!(spec["containers"][0]["securityContext"]["runAsUser"], 10001, "what the developer set stays");
    assert!(text(&o).contains("changed:") && text(&o).contains("job/build-1"), "{}", text(&o));
    // YAML-made lists, a List, and several kinds at once
    let multi = json!([{ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "src" }, "data": { "main.rs": "fn main(){}" } }, { "apiVersion": "v1", "kind": "PersistentVolumeClaim", "metadata": { "name": "work" }, "spec": { "accessModes": ["ReadWriteOnce"], "resources": { "requests": { "storage": "10Gi" } } } }, serde_json::from_str::<Value>(&job("b2")).unwrap()]).to_string();
    let o = e.call(&k, "apply", &[], Some(&multi));
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(e.cl.has("dev-laptop", "ConfigMap", "src") && e.cl.has("dev-laptop", "PersistentVolumeClaim", "work") && e.cl.has("dev-laptop", "Job", "b2"));
    let audit = e.log_text();
    assert!(audit.contains("devmode.kubew") && audit.contains("laptop") && audit.contains("dev-laptop") && audit.contains("Job/build-1") && audit.contains("true"), "{audit}");
    // create fails on an existing object, apply does not
    assert_eq!(e.call(&k, "create", &[], Some(&job("b2"))).status, 502);
    assert_eq!(e.call(&k, "apply", &[], Some(&job("b2"))).status, 200);
    // a manifest with names after the verb, and no manifest, are refused
    assert_eq!(e.call(&k, "apply", &["job", "x"], Some(&job("b3"))).status, 403);
    assert_eq!(e.call(&k, "apply", &[], None).status, 403);
}

// ------------------------------------------------------------------------------------------------ the other verbs

#[test]
fn run_wait_logs_get_and_delete_work_in_the_own_namespace_and_refuse_everything_else() {
    let e = env("verbs");
    let k = wkey("laptop");
    e.open_ns(&k);
    // run: a restricted Pod from an image; an image-less run and bad names are refused
    let o = e.call(&k, "run", &["probe", "--image", "busybox:1", "--", "sleep", "5"], None);
    assert_eq!(o.status, 200, "{}", text(&o));
    let pod = e.cl.obj("dev-laptop", "Pod", "probe");
    assert_eq!(pod["spec"]["containers"][0]["command"], json!(["sleep", "5"]));
    assert_eq!(pod["spec"]["restartPolicy"], "Never");
    assert_eq!(pod["spec"]["securityContext"]["runAsNonRoot"], true);
    assert_eq!(e.call(&k, "run", &["probe2"], None).status, 403, "no image");
    assert!(text(&e.call(&k, "run", &["probe2"], None)).contains("--image"));
    assert_eq!(e.call(&k, "run", &["-x", "--image", "busybox"], None).status, 403);
    assert_eq!(e.call(&k, "run", &["Bad_Name", "--image", "busybox"], None).status, 403);
    assert_eq!(e.call(&k, "run", &["p3", "--image", "busybox", "--privileged"], None).status, 403);
    // wait: bounded
    let o = e.call(&k, "wait", &["job", "b1", "--for=condition=Complete", "--timeout=30"], None);
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(e.cl.calls().iter().any(|c| c == "wait ns=dev-laptop Job/b1 condition=Complete 30"));
    assert_eq!(e.call(&k, "wait", &["job/b1", "--for", "delete"], None).status, 200);
    for bad in [vec!["job", "b1", "--timeout=100000"], vec!["job", "b1", "--timeout=0"], vec!["job", "b1", "--for=condition=A;rm"], vec!["node", "n1"], vec!["job"], vec!["job", "../x"]] {
        assert_eq!(e.call(&k, "wait", &bad, None).status, 403, "{bad:?}");
    }
    // logs
    let o = e.call(&k, "logs", &["probe", "--tail", "50"], None);
    assert_eq!(o.status, 200);
    assert!(jv(&o)["text"].as_str().unwrap().contains("compiling"));
    assert!(e.cl.calls().iter().any(|c| c == "logs ns=dev-laptop pod/probe tail=50"));
    assert_eq!(e.call(&k, "logs", &["job/b1"], None).status, 200);
    assert!(e.cl.calls().iter().any(|c| c == "logs ns=dev-laptop job/b1 tail=200"));
    for bad in [vec!["secret/tok"], vec!["configmap/x"], vec!["probe", "--tail", "99999"], vec!["probe", "-c", "../x"], vec!["Probe"], vec![]] {
        assert_eq!(e.call(&k, "logs", &bad, None).status, 403, "{bad:?}");
    }
    // get and delete
    e.call(&k, "apply", &[], Some(&job("b1")));
    let o = e.call(&k, "get", &["jobs"], None);
    assert!(jv(&o)["text"].as_str().unwrap().contains("job/b1"), "{}", text(&o));
    assert!(e.call(&k, "get", &["pods", "-o", "name"], None).body.len() > 0);
    for bad in [vec!["nodes"], vec!["namespaces"], vec!["clusterroles"], vec!["serviceaccounts"], vec!["pods", "-o", "yaml"], vec!["pods", "-o", "jsonpath={.x}"], vec!["pods", "--show-managed-fields"], vec!["pods", "-l", "a=b"]] {
        assert_eq!(e.call(&k, "get", &bad, None).status, 403, "{bad:?}");
    }
    assert_eq!(e.call(&k, "delete", &["job", "b1"], None).status, 200);
    assert!(!e.cl.has("dev-laptop", "Job", "b1"));
    assert_eq!(e.call(&k, "delete", &["job/nope"], None).status, 404);
    for bad in [vec!["clusterrole", "cluster-admin"], vec!["namespace", "dev-laptop"], vec!["node", "n"], vec!["job", "b1", "--all"], vec!["pod", "-A"], vec!["job", "b1", "--force"], vec!["--all"]] {
        assert_eq!(e.call(&k, "delete", &bad, None).status, 403, "{bad:?}");
    }
    // delete -f names the objects of the manifest, checked the same way
    e.call(&k, "apply", &[], Some(&job("b9")));
    assert_eq!(e.call(&k, "delete", &[], Some(&job("b9"))).status, 200);
    assert!(!e.cl.has("dev-laptop", "Job", "b9"));
    let before = e.cl.changes();
    assert_eq!(e.call(&k, "delete", &[], Some(&json!({ "apiVersion": "v1", "kind": "Namespace", "metadata": { "name": "dev-laptop" } }).to_string())).status, 403);
    assert_eq!(e.cl.changes(), before);
    // verbs that are not on the list, and flags that pick another cluster or identity
    for verb in ["exec", "cp", "port-forward", "edit", "patch", "scale", "rollout", "proxy", "config", "auth", "label", ""] {
        assert_eq!(e.call(&k, verb, &["pod", "x"], None).status, 403, "{verb}");
    }
    for flag in ["--kubeconfig=/root/.kube/config", "--as=system:admin", "--as-group=system:masters", "--server=https://x", "--token=abc", "--context=prod", "--raw", "-s"] {
        assert_eq!(e.call(&k, "get", &["job", flag], None).status, 403, "{flag}");
    }
    assert_eq!(e.call(&k, "get", &["job", "--", "x"], None).status, 403);
    assert_eq!(e.call(&k, "apply", &["-f", "/etc/shadow"], None).status, 403, "a file name is never read on the device");
    assert_eq!(e.call(&k, "apply", &["--filename=../../x"], None).status, 403);
    assert_eq!(e.call(&k, "get", &(0..30).map(|_| "job").collect::<Vec<_>>(), None).status, 403, "too many arguments");
    assert_eq!(e.call(&k, "get", &["job\u{7}"], None).status, 403, "control characters");
}

#[test]
fn a_used_up_quota_is_a_plain_refusal_at_once_and_a_cluster_that_does_not_answer_is_a_timeout_not_a_hang() {
    let mut e = env("quota");
    e.cl.max_pods = 2;
    let k = wkey("laptop");
    e.open_ns(&k);
    assert_eq!(e.call(&k, "apply", &[], Some(&job("a"))).status, 200);
    assert_eq!(e.call(&k, "run", &["b", "--image", "busybox"], None).status, 200);
    let o = e.call(&k, "apply", &[], Some(&job("c")));
    assert_eq!(o.status, 429, "{}", text(&o));
    let msg = jv(&o)["error"].as_str().unwrap().to_string();
    assert!(msg.contains("quota of your namespace is used up") && msg.contains("pods"), "{msg}");
    assert!(!e.cl.has("dev-laptop", "Job", "c"));
    let o = e.call(&k, "run", &["d", "--image", "busybox"], None);
    assert_eq!(o.status, 429);
    // after something is deleted it works again
    assert_eq!(e.call(&k, "delete", &["job", "a"], None).status, 200);
    assert_eq!(e.call(&k, "apply", &[], Some(&job("c"))).status, 200);
    // a cluster that does not answer
    *e.cl.fail.borrow_mut() = Some(KubeErr::Timeout);
    let o = e.call(&k, "apply", &[], Some(&job("z")));
    assert_eq!(o.status, 504);
    assert!(text(&o).contains("did not answer in time"));
    *e.cl.fail.borrow_mut() = None;
    assert!(e.log_text().contains("devmode.kubew.refused"), "quota refusals are audited too");
}

// ------------------------------------------------------------------------------------------------ Secrets

#[test]
fn secrets_are_write_only_get_shows_names_and_sizes_and_never_a_value_anywhere() {
    let e = env("secrets");
    let k = wkey("laptop");
    e.open_ns(&k);
    let value = "hunter2-very-secret-value";
    let o = e.call(&k, "apply", &[], Some(&secret("registry", value)));
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(!text(&o).contains(value));
    // the cluster holds it; the client cannot read it back through get in any form
    assert!(e.cl.has("dev-laptop", "Secret", "registry"));
    for args in [vec!["secret"], vec!["secrets"], vec!["secret", "registry"], vec!["secret/registry"], vec!["secrets", "-o", "name"], vec!["secret", "registry", "-o", "wide"]] {
        let o = e.call(&k, "get", &args, None);
        assert_eq!(o.status, 200, "{args:?} {}", text(&o));
        let t = text(&o);
        assert!(!t.contains(value) && !t.contains(&b64(value.as_bytes())), "{args:?}: {t}");
    }
    let listing = jv(&e.call(&k, "get", &["secrets"], None))["text"].as_str().unwrap().to_string();
    assert!(listing.contains("secret/registry") && listing.contains("payload (25 bytes)"), "{listing}");
    for args in [vec!["secret", "registry", "-o", "json"], vec!["secrets", "--output=json"], vec!["Secret", "registry", "-o", "yaml"], vec!["secret", "registry", "-o", "jsonpath={.data}"], vec!["secrets", "-o", "go-template={{.data}}"], vec!["secret", "registry", "--show-managed-fields"]] {
        let o = e.call(&k, "get", &args, None);
        assert_eq!(o.status, 403, "{args:?}: {}", text(&o));
        assert!(!text(&o).contains(value) && !text(&o).contains(&b64(value.as_bytes())));
    }
    // logs of a secret, a mixed list that tries to hide it
    assert_eq!(e.call(&k, "logs", &["secret/registry"], None).status, 403);
    assert_eq!(e.call(&k, "get", &["pods,secrets"], None).status, 403);
    // update and delete are allowed (write-only means exactly this)
    assert_eq!(e.call(&k, "apply", &[], Some(&secret("registry", "second-value-here"))).status, 200);
    let listing = jv(&e.call(&k, "get", &["secrets"], None))["text"].as_str().unwrap().to_string();
    assert!(listing.contains("payload (17 bytes)"), "{listing}");
    // no line of any log, and no answer, holds a value
    let log = e.log_text();
    for v in [value, "second-value-here", &b64(value.as_bytes())] {
        assert!(!log.contains(v), "a log line holds a Secret value: {v}");
    }
    assert!(log.contains("Secret/registry"), "the Secret's name is audited");
    assert_eq!(e.call(&k, "delete", &["secret", "registry"], None).status, 200);
    assert!(!e.cl.has("dev-laptop", "Secret", "registry"));
}

#[test]
fn reading_a_secret_back_needs_a_card_on_the_device_every_time_and_the_value_is_never_logged() {
    let e = env("reveal");
    let k = wkey("laptop");
    e.open_ns(&k);
    let value = "p4ss-w0rd-xyz";
    e.call(&k, "apply", &[], Some(&secret("tok", value)));
    // asking waits and shows nothing
    let o = e.call(&k, "reveal", &["tok"], None);
    assert_eq!(jv(&o)["pending"], true);
    assert!(!text(&o).contains(value));
    let card = e.r.dm.kube_pending().remove(0);
    assert!(card.kind == "reveal" && card.text.contains("READ the values") && card.text.contains("tok") && card.subject == "dev-laptop/tok");
    // denied: refused, nothing shown
    e.answer(false);
    let o = e.call(&k, "reveal", &["tok"], None);
    assert_eq!(o.status, 403);
    assert!(!text(&o).contains(value));
    // approved: shown once; the next reveal asks again
    let o = e.call(&k, "reveal", &["tok"], None);
    assert_eq!(jv(&o)["pending"], true);
    e.answer(true);
    let o = e.call(&k, "reveal", &["tok"], None);
    assert_eq!(o.status, 200, "{}", text(&o));
    assert_eq!(jv(&o)["text"], format!("payload={value}"));
    let o = e.call(&k, "reveal", &["tok"], None);
    assert_eq!(jv(&o)["pending"], true, "an approval is used up by the reveal it was for");
    e.answer(true);
    // an approval for one secret is not an approval for another
    e.call(&k, "apply", &[], Some(&secret("other", "other-value-1")));
    let o = e.call(&k, "reveal", &["other"], None);
    assert_eq!(jv(&o)["pending"], true);
    // the audit says who revealed what, never the value
    let log = e.log_text();
    assert!(log.contains("reveal in dev-laptop: secret/tok") && log.contains("approved on the device"), "{log}");
    for v in [value, "other-value-1", &b64(value.as_bytes())] {
        assert!(!log.contains(v), "{v}");
    }
    // bad names and the other computer's secret
    assert_eq!(e.call(&k, "reveal", &["../x"], None).status, 403);
    assert_eq!(e.call(&k, "reveal", &[], None).status, 403);
    assert_eq!(e.call(&k, "reveal", &["a", "b"], None).status, 403);
}

// ------------------------------------------------------------------------------------------------ unpairing

#[test]
fn unpairing_deletes_the_namespace_after_an_approval_that_the_audit_log_lists_and_nobody_uses_it_meanwhile() {
    let e = env("unpair");
    let k = pkey("laptop", "ab");
    e.pair(&[&k]);
    e.open_ns(&k);
    e.call(&k, "apply", &[], Some(&job("b")));
    // unpair: a card asks to delete the namespace; until then the namespace is not used by anyone
    e.r.dm.remove_pairing(&admin(), "root", "laptop").unwrap();
    let rec = e.r.dm.kube_namespace_of("laptop").unwrap();
    assert!(rec.retiring);
    let card = e.r.dm.kube_pending().remove(0);
    assert!(card.kind == "delete_ns" && card.subject == "dev-laptop" && card.text.contains("unpaired"), "{card:?}");
    e.r.dm.kube_sweep(&e.cl, &|a, d| e.audit.borrow_mut().push(format!("{a} {d}")));
    assert!(e.cl.st.borrow().ns.contains_key("dev-laptop"), "not deleted before the person approves");
    // the same name paired again (even with the old key) gets no use of the old namespace
    let o = e.call(&k, "get", &["job"], None);
    assert_eq!(o.status, 409, "{}", text(&o));
    // a card that nobody answers does not expire: the deletion waits as long as it takes
    e.r.clock.fetch_add(100_000, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(e.r.dm.kube_pending().len(), 1);
    // a user account cannot approve it
    assert!(e.r.dm.kube_decide(&Role::User.template(), "bob", card.id, true).is_err());
    // the person approves: the sweep deletes the namespace and everything in it, and the record is gone
    e.r.dm.kube_decide(&admin(), "root", card.id, true).unwrap();
    e.r.dm.kube_sweep(&e.cl, &|a, d| e.audit.borrow_mut().push(format!("{a} {d}")));
    assert!(e.cl.st.borrow().ns.is_empty() && e.cl.objects_in("dev-laptop").is_empty());
    assert!(e.r.dm.kube_namespace_of("laptop").is_none() && e.r.dm.kube_pending().is_empty());
    let log = e.log_text();
    assert!(log.contains("devmode.kube.approve") && log.contains("devmode.kube.ns.delete") && log.contains("dev-laptop deleted") && log.contains("approved by root"), "{log}");
    // a computer that pairs again under the name starts clean: a new card, a new namespace
    let k2 = pkey("laptop", "cd");
    e.open_ns(&k2);
    assert!(e.cl.st.borrow().ns.contains_key("dev-laptop") && !e.cl.has("dev-laptop", "Job", "b"));
}

#[test]
fn unpairing_a_computer_that_never_made_a_namespace_asks_nothing_and_a_denied_deletion_keeps_the_namespace_locked() {
    let e = env("unpair2");
    let idle = pkey("idle", "ab");
    e.pair(&[&idle]);
    e.r.dm.remove_pairing(&admin(), "root", "idle").unwrap();
    assert!(e.r.dm.kube_pending().is_empty() && e.r.dm.kube_namespaces().is_empty());
    let k = pkey("laptop", "cd");
    e.pair(&[&k]);
    e.open_ns(&k);
    e.r.dm.remove_pairing(&admin(), "root", "laptop").unwrap();
    let id = e.r.dm.kube_pending()[0].id;
    e.r.dm.kube_decide(&admin(), "root", id, false).unwrap();
    e.r.dm.kube_sweep(&e.cl, &|_, _| {});
    assert!(e.cl.st.borrow().ns.contains_key("dev-laptop"), "a refused deletion deletes nothing");
    assert!(e.r.dm.kube_namespace_of("laptop").unwrap().retiring, "and the namespace stays locked against use");
    assert_eq!(e.call(&k, "get", &["job"], None).status, 409);
}

#[test]
fn the_sweep_only_ever_deletes_a_retiring_developer_namespace_of_the_record() {
    let e = env("sweep");
    e.cl.st.borrow_mut().ns.insert("kube-system".into(), json!({ "metadata": { "name": "kube-system" } }));
    // a forged approved card for a namespace that is not a developer namespace of the record
    let forged = json!({ "next": 1, "approvals": [{ "id": 1, "kind": "delete_ns", "computer": "x", "key": "ab", "subject": "kube-system", "text": "t", "at": 1, "status": "approved", "by": "root" }], "namespaces": [] });
    std::fs::create_dir_all(e.r.dm.dir()).unwrap();
    std::fs::write(e.r.dm.dir().join("kubeappr.json"), forged.to_string()).unwrap();
    e.r.dm.kube_sweep(&e.cl, &|_, _| {});
    assert!(e.cl.st.borrow().ns.contains_key("kube-system"));
    assert!(e.cl.calls().iter().all(|c| !c.starts_with("delete")), "{:?}", e.cl.calls());
    // a record that is not retiring is not deleted either
    let live = json!({ "next": 2, "approvals": [{ "id": 2, "kind": "delete_ns", "computer": "laptop", "key": "ab", "subject": "dev-laptop", "text": "t", "at": 1, "status": "approved", "by": "root" }], "namespaces": [{ "computer": "laptop", "ns": "dev-laptop", "key": "ab", "created": 1, "retiring": false }] });
    std::fs::write(e.r.dm.dir().join("kubeappr.json"), live.to_string()).unwrap();
    e.cl.st.borrow_mut().ns.insert("dev-laptop".into(), json!({ "metadata": { "name": "dev-laptop" } }));
    e.r.dm.kube_sweep(&e.cl, &|_, _| {});
    assert!(e.cl.st.borrow().ns.contains_key("dev-laptop"));
}

// ------------------------------------------------------------------------------------------------ the chat tools

#[test]
fn the_chat_tools_grant_the_scope_answer_requests_and_say_the_state_with_administrators_only() {
    use super::kubetools as kt;
    let e = env("tools");
    let k = key("laptop", "root", &[Scope::Install]);
    e.pair(&[&k]);
    let audit = |_: &str, _: &str| {};
    // the tools exist and the switches ask
    let defs = kt::defs();
    assert_eq!(defs.len(), 3);
    assert!(defs.iter().any(|d| d.spec.name == kt::STATUS && d.risk == crate::agent::Risk::Safe));
    assert!(defs.iter().filter(|d| d.spec.name != kt::STATUS).all(|d| d.risk == crate::agent::Risk::Ask));
    assert!(kt::is_ours("kube_dev_scope") && kt::is_ours("kube_dev_decide") && kt::is_ours("kube_dev_status") && !kt::is_ours("devmode_pairings"));
    // a user account is refused (card and call), and nothing changes
    let user = Role::User.template();
    assert!(kt::refusal(&user, kt::SCOPE, &json!({ "computer": "laptop", "on": true })).unwrap().contains("administrator"));
    assert!(kt::refusal(&user, kt::DECIDE, &json!({ "id": 1, "allow": true })).is_some());
    assert!(kt::call(&e.r.dm, &user, "bob", &audit, kt::SCOPE, &json!({ "computer": "laptop", "on": true })).is_err());
    assert!(kt::status(&e.r.dm, &user).contains("Only an administrator"));
    assert!(!e.r.dm.keys()[0].has(Scope::KubeWrite));
    // an administrator grants it by chat; the card text says what it gives
    let args = json!({ "computer": "laptop", "on": true });
    assert!(kt::refusal(&admin(), kt::SCOPE, &args).is_none());
    assert!(kt::refusal(&admin(), kt::SCOPE, &json!({ "computer": "", "on": true })).is_some());
    assert!(kt::refusal(&admin(), kt::SCOPE, &json!({ "computer": "laptop" })).is_some());
    assert!(kt::preview(&e.r.dm, kt::SCOPE, &args).contains("dev-laptop") && kt::preview(&e.r.dm, kt::SCOPE, &args).contains("write-only"));
    assert!(kt::describe(kt::SCOPE, &args).contains("kube:write"));
    let said = kt::call(&e.r.dm, &admin(), "root", &audit, kt::SCOPE, &args).unwrap();
    assert!(said.contains("kube:write") && e.r.dm.keys()[0].has(Scope::KubeWrite));
    // status shows the scope and a waiting request with its number; deciding by chat releases the waiting command
    let k = e.r.dm.keys().remove(0);
    let o = e.call(&k, "get", &["job"], None);
    assert_eq!(jv(&o)["pending"], true);
    let st = kt::status(&e.r.dm, &admin());
    assert!(st.contains("laptop: kube:write ON") && st.contains("request 1:") && st.contains("dev-laptop"), "{st}");
    let id = e.r.dm.kube_pending()[0].id;
    assert!(kt::preview(&e.r.dm, kt::DECIDE, &json!({ "id": id, "allow": true })).starts_with("Approve"));
    assert!(kt::refusal(&admin(), kt::DECIDE, &json!({ "id": "x", "allow": true })).is_some());
    let said = kt::call(&e.r.dm, &admin(), "root", &audit, kt::DECIDE, &json!({ "id": id, "allow": true })).unwrap();
    assert!(said.starts_with("Approved"));
    assert_eq!(e.call(&k, "get", &["job"], None).status, 200);
    assert!(kt::call(&e.r.dm, &admin(), "root", &audit, kt::DECIDE, &json!({ "id": 99, "allow": true })).is_err());
    // and takes it away again
    kt::call(&e.r.dm, &admin(), "root", &audit, kt::SCOPE, &json!({ "computer": "laptop", "on": false })).unwrap();
    assert!(!e.r.dm.keys()[0].has(Scope::KubeWrite));
    assert!(kt::status(&e.r.dm, &admin()).contains("laptop: kube:write off; namespace dev-laptop"));
}

// ------------------------------------------------------------------------------------------------ the real kubectl adapter

struct FakeKubectl {
    seen: RefCell<Vec<Vec<String>>>,
    reply: RefCell<KubeOut>,
    files: RefCell<Vec<(String, String, u32)>>,
}

impl FakeKubectl {
    fn new() -> FakeKubectl {
        FakeKubectl { seen: RefCell::new(vec![]), reply: RefCell::new(KubeOut { code: Some(0), ..Default::default() }), files: RefCell::new(vec![]) }
    }
    fn last(&self) -> Vec<String> {
        self.seen.borrow().last().cloned().unwrap_or_default()
    }
}

impl Kubectl for FakeKubectl {
    fn installed(&self) -> bool {
        true
    }
    fn run(&self, argv: &[String]) -> KubeOut {
        use std::os::unix::fs::PermissionsExt;
        self.seen.borrow_mut().push(argv.to_vec());
        if let Some(p) = argv.iter().position(|a| a == "-f").and_then(|i| argv.get(i + 1)) {
            let mode = std::fs::metadata(p).map(|m| m.permissions().mode() & 0o777).unwrap_or(0);
            self.files.borrow_mut().push((p.clone(), std::fs::read_to_string(p).unwrap_or_default(), mode));
        }
        self.reply.borrow().clone()
    }
}

fn strs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("iyakki-kubereal-{}-{tag}", std::process::id()))
}

#[test]
fn the_kubectl_adapter_runs_every_namespace_call_as_the_namespaces_service_account_and_never_picks_a_kubeconfig() {
    let fk = FakeKubectl::new();
    let tmp = tmpdir("argv");
    let run = KubectlRunner { k: &fk, tmp: tmp.clone() };
    let sa = "--as=system:serviceaccount:dev-laptop:dev";
    let obj = serde_json::from_str::<Value>(&job("b")).unwrap();
    run.apply("dev-laptop", &[obj.clone()], false).unwrap();
    let a = fk.last();
    assert_eq!(strs(&a[..3]), [sa, "-n", "dev-laptop"]);
    assert!(a.contains(&"apply".to_string()) && a.contains(&"--server-side".to_string()), "no last-applied copy of a Secret: {a:?}");
    run.apply("dev-laptop", &[obj], true).unwrap();
    assert!(fk.last().contains(&"create".to_string()) && fk.last()[0] == sa);
    run.delete("dev-laptop", "Job", "b").unwrap();
    assert_eq!(strs(&fk.last()[..6]), [sa, "-n", "dev-laptop", "delete", "job", "b"]);
    run.get("dev-laptop", "Secret", Some("tok")).unwrap_err();
    assert_eq!(fk.last()[0], sa);
    assert!(fk.last().contains(&"secret".to_string()));
    run.logs("dev-laptop", "job/b", Some("build"), 50).unwrap();
    assert!(fk.last().contains(&"--tail=50".to_string()) && fk.last().contains(&"--container=build".to_string()) && fk.last()[0] == sa);
    run.wait("dev-laptop", "Job", "b", "condition=Complete", 300).unwrap();
    assert!(fk.last().contains(&"--timeout=15s".to_string()), "one call never waits past the device's own limit: {:?}", fk.last());
    assert!(fk.last().contains(&"--for=condition=Complete".to_string()));
    // the core's own identity is used only for the namespace and its guard rails
    run.apply_core(&kubedev::bootstrap("dev-laptop", "laptop", "ab")).unwrap();
    assert!(!fk.last().iter().any(|x| x.starts_with("--as")), "{:?}", fk.last());
    run.delete_namespace("dev-laptop").unwrap();
    assert_eq!(strs(&fk.last()[..3]), ["delete", "namespace", "dev-laptop"]);
    // no call carries a kubeconfig, a server or a token (the device's kubectl adds its own kubeconfig, root-only)
    for call in fk.seen.borrow().iter() {
        assert!(call.iter().all(|x| !x.contains("kubeconfig") && x != "--server" && !x.starts_with("--server=") && !x.starts_with("--token")), "{call:?}");
    }
    // manifests go through a private file that is gone after the call
    for (p, body, mode) in fk.files.borrow().iter() {
        assert_eq!(*mode, 0o600, "{p}");
        assert!(body.contains("\"kind\":\"List\""));
        assert!(!std::path::Path::new(p).exists(), "{p} was removed");
    }
    assert!(!fk.files.borrow().is_empty());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn the_kubectl_adapter_refuses_names_that_are_not_names_and_sorts_the_answers() {
    let fk = FakeKubectl::new();
    let run = KubectlRunner { k: &fk, tmp: tmpdir("names") };
    for bad in ["-x", "a b", "A", "", "a/b", "--all"] {
        assert!(run.delete("dev-laptop", "Job", bad).is_err() && run.get("dev-laptop", "Job", Some(bad)).is_err() && run.wait("dev-laptop", "Job", bad, "delete", 5).is_err(), "{bad:?}");
    }
    assert!(run.delete("kube-system/x", "Job", "b").is_err() && run.namespace("-A").is_err() && run.delete_namespace("--all").is_err());
    assert!(fk.seen.borrow().is_empty(), "no command was built for a bad name");
    let reply = |code: i32, err: &str| *fk.reply.borrow_mut() = KubeOut { code: Some(code), stderr: err.into(), ..Default::default() };
    reply(1, "Error from server (Forbidden): pods \"x\" is forbidden: exceeded quota: dev-quota, requested: pods=1, used: pods=20, limited: pods=20");
    assert!(matches!(run.apply("dev-laptop", &[], false), Err(KubeErr::Quota(m)) if m.contains("exceeded quota")), "quota wins over forbidden");
    reply(1, "Error from server (Forbidden): jobs.batch is forbidden: User \"system:serviceaccount:dev-laptop:dev\" cannot create resource");
    assert!(matches!(run.apply("dev-laptop", &[], false), Err(KubeErr::Forbidden(_))));
    reply(1, "Error from server (NotFound): namespaces \"dev-laptop\" not found");
    assert_eq!(run.namespace("dev-laptop"), Ok(None));
    assert!(matches!(run.get("dev-laptop", "Job", Some("x")), Err(KubeErr::NotFound(_))));
    reply(1, "error: timed out waiting for the condition on jobs/x");
    assert_eq!(run.wait("dev-laptop", "Job", "x", "condition=Complete", 5), Err(KubeErr::Timeout));
    *fk.reply.borrow_mut() = KubeOut { timed_out: true, ..Default::default() };
    assert_eq!(run.logs("dev-laptop", "pod/x", None, 5), Err(KubeErr::Timeout));
    *fk.reply.borrow_mut() = KubeOut { missing: true, ..Default::default() };
    assert_eq!(run.logs("dev-laptop", "pod/x", None, 5), Err(KubeErr::NoCluster));
    // a credential-looking line of an error never comes back
    reply(1, "error: token=abcdefghijklmnopqrstuvwxyz0123456789ABCDEF leaked");
    let e = run.logs("dev-laptop", "pod/x", None, 5).unwrap_err();
    assert!(!e.text().contains("abcdefghijklmnopqrstuvwxyz0123456789"), "{}", e.text());
    assert_eq!([KubeErr::Quota(String::new()).status(), KubeErr::Forbidden(String::new()).status(), KubeErr::NotFound(String::new()).status(), KubeErr::Timeout.status(), KubeErr::NoCluster.status(), KubeErr::Other(String::new()).status()], [429, 403, 404, 504, 503, 502]);
}

// ------------------------------------------------------------------------------------------------ the command line

struct FakeSource {
    stdin: String,
    files: BTreeMap<String, String>,
    reads: RefCell<Vec<String>>,
}

impl ManifestSource for FakeSource {
    fn read_stdin(&self) -> Result<String, String> {
        self.reads.borrow_mut().push("-".into());
        Ok(self.stdin.clone())
    }
    fn read_file(&self, path: &str) -> Result<String, String> {
        self.reads.borrow_mut().push(path.into());
        self.files.get(path).cloned().ok_or_else(|| format!("{path}: no such file"))
    }
}

fn args(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_string).collect()
}

#[test]
fn the_command_line_never_reads_a_path_with_dots_or_an_address_and_only_the_text_goes_to_the_device() {
    let src = FakeSource { stdin: job("from-stdin"), files: BTreeMap::from([("job.json".to_string(), job("from-file")), ("sub/dir/job.json".to_string(), job("nested"))]), reads: RefCell::new(vec![]) };
    for bad in ["../../etc/passwd", "a/../b", "..", "/etc/../shadow", "..\\x", "http://evil/x", "file:///etc/passwd", "", "a\0b"] {
        let r = cli_kubew::request(&args(&format!("apply -f {bad}")), &src);
        if bad.is_empty() {
            assert!(r.is_err());
            continue;
        }
        let r = cli_kubew::request(&["apply".into(), "-f".into(), bad.into()], &src);
        assert!(r.is_err(), "{bad:?} must be refused, got {r:?}");
    }
    assert!(src.reads.borrow().is_empty(), "a refused path is never read: {:?}", src.reads.borrow());
    // the good ones: the request holds the TEXT and no file name
    let v = cli_kubew::request(&args("apply -f job.json"), &src).unwrap();
    assert_eq!(v["verb"], "apply");
    assert!(v["manifest"].as_str().unwrap().contains("from-file") && v["args"] == json!([]) && !v.to_string().contains("job.json"));
    let v = cli_kubew::request(&args("create -f -"), &src).unwrap();
    assert!(v["manifest"].as_str().unwrap().contains("from-stdin"));
    assert!(cli_kubew::request(&args("apply --filename=sub/dir/job.json"), &src).unwrap()["manifest"].as_str().unwrap().contains("nested"));
    assert!(cli_kubew::request(&args("apply -f=job.json"), &src).is_ok());
    assert!(cli_kubew::request(&args("apply -f a -f b"), &src).unwrap_err().contains("one -f"));
    assert!(cli_kubew::request(&args("apply -f"), &src).unwrap_err().contains("needs a file name"));
    assert!(cli_kubew::request(&args("apply -f missing.json"), &src).unwrap_err().contains("no such file"));
    // `mine` is only a prefix of the command line; it is not sent
    let v = cli_kubew::request(&args("mine get jobs -o name"), &src).unwrap();
    assert_eq!(v, json!({ "verb": "get", "args": ["jobs", "-o", "name"] }));
    assert!(cli_kubew::request(&[], &src).is_err());
    // which commands go to the namespace and which stay the read-only look
    assert!(cli_kubew::is_own(&args("apply -f x")) && cli_kubew::is_own(&args("mine get pods")) && cli_kubew::is_own(&args("reveal tok")));
    assert!(!cli_kubew::is_own(&args("get pods -A")) && !cli_kubew::is_own(&args("logs x")) && !cli_kubew::is_own(&args("describe pod x")));
    assert!(cli_kubew::USAGE.contains("kube:write") && cli_kubew::safe_path("job.yaml").is_ok() && cli_kubew::safe_path("/abs/job.yaml").is_ok());
}

#[test]
fn yaml_becomes_json_before_it_is_sent_and_a_yaml_it_cannot_read_is_refused_with_the_advice_to_give_json() {
    let yaml = "apiVersion: batch/v1\nkind: Job\nmetadata:\n  name: build\nspec:\n  template:\n    spec:\n      restartPolicy: Never\n      containers:\n      - name: c\n        image: rust:1.90\n---\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: src\ndata:\n  a: b\n";
    let j = cli_kubew::to_json(yaml).unwrap();
    let docs: Vec<Value> = serde_json::from_str(&j).unwrap();
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[0]["spec"]["template"]["spec"]["containers"][0]["image"], "rust:1.90");
    // and what the converter made is what the device checks: this one passes the check
    let c = kubecheck::check("dev-laptop", &j).unwrap();
    assert_eq!(c.names, ["Job/build", "ConfigMap/src"]);
    // JSON passes through; a hostPath hidden in flow style is still seen by the device's structured check
    assert!(cli_kubew::to_json("{\"kind\":\"Pod\"}").is_ok() && cli_kubew::to_json("{broken").unwrap_err().contains("JSON"));
    let sneaky = "apiVersion: v1\nkind: Pod\nmetadata: {name: p}\nspec: {containers: [{name: c, image: x}], volumes: [{name: r, hostPath: {path: /}}]}\n";
    match cli_kubew::to_json(sneaky) {
        Err(e) => assert!(e.contains("JSON")),
        Ok(j) => assert!(kubecheck::check("dev-laptop", &j).is_err(), "the device refuses what the converter let through"),
    }
    let block = "kind: ConfigMap\nmetadata:\n  name: x\ndata:\n  a: |\n    text\n";
    assert!(cli_kubew::to_json(block).unwrap_err().contains("give the manifest as JSON"));
}

#[test]
fn a_waiting_request_is_repeated_until_the_person_answers_and_gives_up_after_two_minutes() {
    let calls = RefCell::new(0u32);
    let slept = RefCell::new(vec![]);
    let said = RefCell::new(vec![]);
    let call = |_: &Value| -> Result<Value, String> {
        *calls.borrow_mut() += 1;
        Ok(if *calls.borrow() < 3 { json!({ "pending": true, "id": 1, "text": "Waiting for approval on the device's screen: x" }) } else { json!({ "text": "job/b created\n", "code": 0, "truncated": true }) })
    };
    cli_kubew::drive(&json!({}), &call, &|s| slept.borrow_mut().push(s), &mut |l| said.borrow_mut().push(l.to_string())).unwrap();
    assert_eq!(*calls.borrow(), 3);
    assert_eq!(*slept.borrow(), [3, 3]);
    assert_eq!(said.borrow().iter().filter(|l| l.contains("Waiting")).count(), 1, "said once, not every time");
    assert!(said.borrow().iter().any(|l| l == "job/b created") && said.borrow().iter().any(|l| l.contains("cut")));
    // nobody answers
    let n = RefCell::new(0u32);
    let forever = |_: &Value| -> Result<Value, String> {
        *n.borrow_mut() += 1;
        Ok(json!({ "pending": true, "text": "w" }))
    };
    let e = cli_kubew::drive(&json!({}), &forever, &|_| {}, &mut |_| {}).unwrap_err();
    assert!(e.contains("two minutes") && *n.borrow() == cli_kubew::POLL_MAX);
    assert_eq!(cli_kubew::POLL_MAX as u64 * cli_kubew::POLL_EVERY_SECS, 120);
    // a refusal of the device is the error; a non-zero code too
    let refused = |_: &Value| -> Result<Value, String> { Err("this computer does not hold the kube:write scope".into()) };
    assert!(cli_kubew::drive(&json!({}), &refused, &|_| {}, &mut |_| {}).unwrap_err().contains("kube:write"));
    let bad = |_: &Value| -> Result<Value, String> { Ok(json!({ "text": "x", "code": 2 })) };
    assert!(cli_kubew::drive(&json!({}), &bad, &|_| {}, &mut |_| {}).is_err());
}

#[test]
fn the_read_only_kube_command_and_its_secret_block_are_unchanged() {
    // the old read-only plan still refuses every write verb by name and Secrets
    for v in ["apply", "create", "delete", "run", "wait"] {
        assert!(super::kube::plan(&args(&format!("{v} x"))).unwrap_err().contains("read-only"), "{v}");
    }
    assert!(super::kube::plan(&args("get secrets -A")).unwrap_err().contains("Secrets"));
    // and the new route is a different one with a different scope
    assert_eq!(api::scope_of("POST", "/v1/dev/kube"), Some(Some(Scope::Kube)));
    let _ = KubeAsk::Approved;
}

// ------------------------------------------------------------------------------------------------ the namespace approval on the DEV card

fn card_key(name: &str) -> DevKey {
    key(name, "root", &[Scope::KubeWrite, Scope::Shell])
}

#[test]
fn a_waiting_namespace_approval_shows_on_the_dev_card_as_kind_kube_and_the_card_approves_it_without_opening_a_shell() {
    let e = env("card-approve");
    let k = card_key("laptop");
    e.pair(&[&k]);
    let _ = e.call(&k, "apply", &[], Some(&job("b1")));
    let list = e.r.dm.shell_pending();
    assert_eq!(list.len(), 1, "{list:?}");
    assert!(list[0].kind == "kube.create" && list[0].computer == "laptop" && list[0].why.contains("dev-laptop"), "{:?}", list[0]);
    // the card's Approve (the same call as for a shell request)
    let g = e.r.dm.shell_approve(&admin(), "admin", "laptop", 0).unwrap();
    assert_eq!(g.kind, "kube.create");
    assert!(e.r.dm.kube_pending().is_empty() && e.r.dm.shell_pending().is_empty());
    // the namespace is made by the next call, one approval
    let o = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(e.cl.has("dev-laptop", "Job", "b1"));
    // and NO shell session was opened by it: a shell request still has to wait for its own card
    assert_eq!(e.r.dm.shell_request(&k, false, 0, "test").unwrap(), ShellStatus::Pending);
    assert!(e.log_text().contains("devmode.kube.approve"));
}

#[test]
fn the_card_denies_a_namespace_approval_and_the_shell_state_of_the_computer_is_left_alone() {
    let e = env("card-deny");
    let k = card_key("laptop");
    e.pair(&[&k]);
    let _ = e.call(&k, "apply", &[], Some(&job("b1")));
    e.r.dm.shell_deny(&admin(), "admin", "laptop").unwrap();
    assert!(e.r.dm.kube_pending().is_empty());
    let o = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(o.status, 403, "{}", text(&o));
    assert_eq!(e.cl.changes(), 0);
    // the computer was NOT marked as refused for shell access: its shell request is simply pending
    assert_eq!(e.r.dm.shell_request(&k, false, 0, "test").unwrap(), ShellStatus::Pending);
    assert!(e.log_text().contains("devmode.kube.deny"));
}

#[test]
fn an_older_shell_request_gets_the_decision_first_and_the_namespace_approval_keeps_waiting() {
    let e = env("card-order");
    let k = card_key("laptop");
    e.pair(&[&k]);
    assert_eq!(e.r.dm.shell_request(&k, false, 0, "test").unwrap(), ShellStatus::Pending);
    e.r.clock.fetch_add(5, std::sync::atomic::Ordering::SeqCst);
    let _ = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(e.r.dm.shell_pending().len(), 2);
    // the card shows the oldest, the shell request: Approve answers THAT one
    let g = e.r.dm.shell_approve(&admin(), "admin", "laptop", 0).unwrap();
    assert_eq!(g.kind, "shell");
    assert_eq!(e.r.dm.kube_pending().len(), 1, "the namespace approval still waits");
    // next, the namespace approval is the oldest: Deny answers it
    e.r.dm.shell_deny(&admin(), "admin", "laptop").unwrap();
    assert!(e.r.dm.kube_pending().is_empty());
}

#[test]
fn only_an_administrator_answers_a_namespace_approval_from_the_card() {
    let e = env("card-user");
    let k = card_key("laptop");
    e.pair(&[&k]);
    let _ = e.call(&k, "apply", &[], Some(&job("b1")));
    let user = Role::User.template();
    assert!(e.r.dm.shell_approve(&user, "bob", "laptop", 0).is_err());
    assert!(e.r.dm.shell_deny(&user, "bob", "laptop").is_err());
    assert_eq!(e.r.dm.kube_pending().len(), 1, "a user's answer changed nothing");
}

// ------------------------------------------------------------------------------------------------ the trusted dev computer and the namespace

fn trust(e: &Env, name: &str, level: super::trusted::TrustLevel) {
    e.r.dm.trusted_on(&admin(), "admin", name, level, super::trusted::TrustFor::Kept).unwrap();
}

#[test]
fn a_trusted_dev_computer_gets_its_namespace_without_a_card_and_the_audit_says_why() {
    use super::trusted::TrustLevel;
    let e = env("trusted-ns");
    let k = card_key("laptop");
    e.pair(&[&k]);
    trust(&e, "laptop", TrustLevel::Everything);
    let o = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(e.cl.has("dev-laptop", "Job", "b1"));
    assert!(e.r.dm.kube_pending().is_empty() && e.r.dm.shell_pending().is_empty(), "no card was filed");
    let log = e.log_text();
    assert!(log.contains("devmode.kube.approve") && log.contains("trusted"), "{log}");
}

#[test]
fn the_trusted_switch_never_reads_a_secret_back_and_a_computer_that_is_not_trusted_still_gets_a_card() {
    use super::trusted::TrustLevel;
    // trusted: the namespace needs no card, but reading a Secret's value still does
    let e = env("trusted-reveal");
    let k = card_key("laptop");
    e.pair(&[&k]);
    trust(&e, "laptop", TrustLevel::Everything);
    e.call(&k, "apply", &[], Some(&secret("tok", "p4ss-w0rd-xyz")));
    let o = e.call(&k, "reveal", &["tok"], None);
    assert_eq!(jv(&o)["pending"], true, "{}", text(&o));
    assert_eq!(e.r.dm.kube_pending().len(), 1);
    assert_eq!(e.r.dm.kube_pending()[0].kind, "reveal");
    // not trusted: the first use still files the card
    let e2 = env("untrusted-ns");
    let k2 = card_key("laptop");
    e2.pair(&[&k2]);
    let o = e2.call(&k2, "apply", &[], Some(&job("b1")));
    assert_eq!(jv(&o)["pending"], true);
    assert_eq!(e2.cl.changes(), 0);
}

#[test]
fn the_patches_only_level_of_the_trusted_switch_does_not_cover_the_namespace() {
    use super::trusted::TrustLevel;
    let e = env("patches-level");
    let k = card_key("laptop");
    e.pair(&[&k]);
    trust(&e, "laptop", TrustLevel::Patches);
    let o = e.call(&k, "apply", &[], Some(&job("b1")));
    assert_eq!(jv(&o)["pending"], true, "the Patches level covers patches only");
    assert_eq!(e.cl.changes(), 0);
}

#[test]
fn a_cluster_error_with_no_text_never_becomes_an_empty_answer() {
    let e = KubeErr::Other(String::new());
    assert!(!e.text().trim().is_empty() && e.text().contains("no text"), "{}", e.text());
    assert!(!KubeErr::Other("  \n".into()).text().trim().is_empty());
    assert_eq!(KubeErr::Other("boom".into()).text(), "boom");
    assert_eq!(e.status(), 502);
}

#[test]
fn a_kubectl_failure_keeps_its_words_from_stdout_and_says_its_exit_when_it_printed_nothing() {
    let fk = FakeKubectl::new();
    let tmp = tmpdir("noerr");
    let run = KubectlRunner { k: &fk, tmp: tmp.clone() };
    let obj = serde_json::from_str::<Value>(&job("b")).unwrap();
    // the words on stdout
    *fk.reply.borrow_mut() = KubeOut { code: Some(1), stdout: "the server said no".into(), stderr: String::new(), ..Default::default() };
    let e = run.apply("dev-laptop", &[obj.clone()], false).unwrap_err();
    assert!(e.text().contains("the server said no"), "{}", e.text());
    // nothing at all: the exit code
    *fk.reply.borrow_mut() = KubeOut { code: Some(1), ..Default::default() };
    let e = run.apply("dev-laptop", &[obj.clone()], false).unwrap_err();
    assert!(e.text().contains("exit code 1") && e.text().contains("nothing"), "{}", e.text());
    // killed by a signal
    *fk.reply.borrow_mut() = KubeOut { code: None, ..Default::default() };
    let e = run.apply("dev-laptop", &[obj], false).unwrap_err();
    assert!(e.text().contains("signal"), "{}", e.text());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn a_lost_exit_status_with_a_complete_answer_and_no_error_text_is_an_answer_not_a_failure() {
    // KI-3908: the core is process 1 and reaps children, so a finished kubectl can have no exit code; its output is complete
    let fk = FakeKubectl::new();
    let tmp = tmpdir("lost");
    let run = KubectlRunner { k: &fk, tmp: tmp.clone() };
    *fk.reply.borrow_mut() = KubeOut { code: None, status_lost: true, stdout: r#"{"metadata":{"name":"dev-x"}}"#.into(), ..Default::default() };
    let got = run.namespace("dev-x").expect("an answer with a lost status is read").expect("the namespace is there");
    assert_eq!(got["metadata"]["name"], "dev-x");
    // an error text still says it did not work, whatever the status
    *fk.reply.borrow_mut() = KubeOut { code: None, status_lost: true, stderr: "Error from server (Forbidden)".into(), ..Default::default() };
    assert!(run.namespace("dev-x").is_err());
    // a lost status with a timeout is still a timeout
    *fk.reply.borrow_mut() = KubeOut { code: None, status_lost: true, timed_out: true, ..Default::default() };
    assert!(run.namespace("dev-x").is_err());
    let _ = std::fs::remove_dir_all(&tmp);
}

// ------------------------------------------------------------------------------------------------ kube load (F-K8S-36)

fn tar_with(name: &str, data: &[u8]) -> Vec<u8> {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..108].copy_from_slice(b"0000644\0");
    h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    h[156] = b'0';
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|c| *c as u32).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let mut t = h.to_vec();
    t.extend_from_slice(data);
    t.resize(t.len().div_ceil(512) * 512 + 1024, 0);
    t
}

#[test]
fn load_checks_the_request_before_the_cluster_is_asked_and_unpacks_into_the_volume_folder() {
    let e = env("load");
    let k = wkey("mach");
    e.open_ns(&k);
    let before = e.cl.calls().len();
    // refusals: no file, a file outside the places a developer computer may read, no claim name, a bad uid, a bad claim name
    for (args, word) in [
        (vec!["src"], "needs --tar"),
        (vec!["src", "--tar", "/etc/shadow"], "shadow"),
        (vec!["--tar", "/tmp/iyakki-dev/x.tar"], "load PVC-NAME"),
        (vec!["src", "--tar", "/tmp/iyakki-dev/x.tar", "--uid", "0"], "--uid"),
        (vec!["Src_1", "--tar", "/tmp/iyakki-dev/x.tar"], "lowercase"),
        (vec!["src", "--tar", "/tmp/iyakki-dev/x.tar", "--to", "../a"], "folder name"),
    ] {
        let o = e.call(&k, "load", &args, None);
        assert!(o.status >= 400, "{args:?}: {}", text(&o));
        assert!(text(&o).contains(word), "{args:?}: {}", text(&o));
    }
    assert!(e.cl.calls()[before..].iter().all(|c| !c.starts_with("pvc_dir")), "a refused request never asks the cluster for a volume");
    // success: the tar is in the device's scratch folder, the volume folder is a plain folder
    let dev_tmp = std::path::Path::new(super::files::DEV_TMP);
    std::fs::create_dir_all(dev_tmp).unwrap();
    let tar = dev_tmp.join(format!("load-{}.tar", std::process::id()));
    std::fs::write(&tar, tar_with("a/b.rs", b"fn x() {}")).unwrap();
    let vol = std::env::temp_dir().join(format!("iyakki-kubew-vol-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vol);
    std::fs::create_dir_all(&vol).unwrap();
    // the claim has no volume yet
    let o = e.call(&k, "load", &["src", "--tar", tar.to_str().unwrap()], None);
    assert!(o.status >= 400, "{}", text(&o));
    assert!(text(&o).contains("no volume yet"), "{}", text(&o));
    *e.cl.vol.borrow_mut() = Some(vol.clone());
    let o = e.call(&k, "load", &["src", "--tar", tar.to_str().unwrap(), "--to", "work"], None);
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(text(&o).contains("loaded into src/work: 1 files"), "{}", text(&o));
    assert_eq!(std::fs::read_to_string(vol.join("work/a/b.rs")).unwrap(), "fn x() {}");
    assert!(e.log_text().contains("load in dev-mach: src/work"), "{}", e.log_text());
    // a tar that is not a tar is refused and leaves nothing in the volume
    std::fs::write(&tar, vec![b'q'; 1500]).unwrap();
    let o = e.call(&k, "load", &["src", "--tar", tar.to_str().unwrap(), "--to", "bad"], None);
    assert_eq!(o.status, 422, "{}", text(&o));
    assert!(!vol.join("bad").exists());
    let _ = std::fs::remove_file(&tar);
}

#[test]
fn load_is_part_of_the_own_namespace_command_line_and_the_usage_names_it() {
    assert!(cli_kubew::is_own(&["load".to_string(), "src".to_string()]));
    assert!(cli_kubew::USAGE.contains("kube load PVC --tar FILE"));
    let r = cli_kubew::request(&["load".into(), "src".into(), "--tar".into(), "/tmp/iyakki-dev/x.tar".into()], &FakeSource { stdin: String::new(), files: BTreeMap::new(), reads: RefCell::new(vec![]) }).unwrap();
    assert_eq!(r["verb"], "load");
    assert_eq!(r["args"], json!(["src", "--tar", "/tmp/iyakki-dev/x.tar"]));
    assert!(r.get("manifest").is_none(), "a tar is never read by the command line: it is a file on the device");
}

// ------------------------------------------------------------------------------------------------ kube pull (F-K8S-38)

#[test]
fn pull_checks_the_request_before_the_cluster_is_asked_and_packs_the_volume_folder_into_the_sandbox() {
    let e = env("pull");
    let k = wkey("mach");
    e.open_ns(&k);
    let before = e.cl.calls().len();
    // refusals: no folder, no file, a file outside the places a developer computer may write, no claim name, a bad claim name,
    // a folder that climbs or is absolute
    for (args, word) in [
        (vec!["src", "--to", "/tmp/iyakki-dev/x.tar"], "needs --from"),
        (vec!["src", "--from", "out"], "needs --to"),
        (vec!["--from", "out", "--to", "/tmp/iyakki-dev/x.tar"], "pull PVC-NAME"),
        (vec!["Src_1", "--from", "out", "--to", "/tmp/iyakki-dev/x.tar"], "lowercase"),
        (vec!["src", "--from", "../etc", "--to", "/tmp/iyakki-dev/x.tar"], ".."),
        (vec!["src", "--from", "/etc", "--to", "/tmp/iyakki-dev/x.tar"], "absolute"),
        (vec!["src", "--from", "out", "--to", "/etc/cron.d/x"], "outside"),
        (vec!["src", "--from", "out", "--to", "/tmp/iyakki-dev/x.tar", "--uid", "5"], "--uid"),
    ] {
        let o = e.call(&k, "pull", &args, None);
        assert!(o.status >= 400, "{args:?}: {}", text(&o));
        assert!(text(&o).contains(word), "{args:?}: {}", text(&o));
    }
    assert!(e.cl.calls()[before..].iter().all(|c| !c.starts_with("pvc_dir")), "a refused request never asks the cluster for a volume");
    // success: a result folder in the volume, the tar lands in the device's scratch folder
    let dev_tmp = std::path::Path::new(super::files::DEV_TMP);
    std::fs::create_dir_all(dev_tmp).unwrap();
    let out = dev_tmp.join(format!("pull-{}.tar", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let vol = std::env::temp_dir().join(format!("iyakki-kubew-pullvol-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vol);
    std::fs::create_dir_all(vol.join("out/tiles")).unwrap();
    std::fs::write(vol.join("out/tiles/app.wasm"), b"\0asm").unwrap();
    // the claim has no volume yet
    let o = e.call(&k, "pull", &["src", "--from", "out", "--to", out.to_str().unwrap()], None);
    assert!(o.status >= 400 && text(&o).contains("no volume yet"), "{}", text(&o));
    assert!(!out.exists());
    *e.cl.vol.borrow_mut() = Some(vol.clone());
    let o = e.call(&k, "pull", &["src", "--from", "out", "--to", out.to_str().unwrap()], None);
    assert_eq!(o.status, 200, "{}", text(&o));
    assert!(text(&o).contains("packed src/out") && text(&o).contains("1 files") && text(&o).contains("dev files pull"), "{}", text(&o));
    assert_eq!(jv(&o)["files"], 1);
    let d = std::env::temp_dir().join(format!("iyakki-kubew-pullback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    super::kubeload::extract(&mut std::fs::File::open(&out).unwrap(), &d, None).unwrap();
    assert_eq!(std::fs::read(d.join("tiles/app.wasm")).unwrap(), b"\0asm");
    assert!(e.log_text().contains("pull in dev-mach: src/out"), "{}", e.log_text());
    // a folder that is not there is a refusal with words and the cluster's volume is left alone
    let o = e.call(&k, "pull", &["src", "--from", "nothing", "--to", out.to_str().unwrap()], None);
    assert_eq!(o.status, 422, "{}", text(&o));
    assert!(text(&o).contains("no folder"), "{}", text(&o));
    // a computer without kube:write never gets here (the scope is checked first, as for every kube verb)
    let _ = std::fs::remove_file(&out);
}

#[test]
fn pull_is_part_of_the_own_namespace_command_line_and_the_usage_names_it() {
    assert!(cli_kubew::is_own(&["pull".to_string(), "src".to_string()]));
    assert!(cli_kubew::USAGE.contains("kube pull PVC --from FOLDER --to FILE"));
    let r = cli_kubew::request(&["pull".into(), "src".into(), "--from".into(), "out".into(), "--to".into(), "/tmp/iyakki-dev/x.tar".into()], &FakeSource { stdin: String::new(), files: BTreeMap::new(), reads: RefCell::new(vec![]) }).unwrap();
    assert_eq!(r["verb"], "pull");
    assert_eq!(r["args"], json!(["src", "--from", "out", "--to", "/tmp/iyakki-dev/x.tar"]));
}

// ------------------------------------------------------------------------------------------------ the cards name what is asked, and the timer (F-K8S-35)

#[test]
fn each_namespace_card_says_what_it_asks_make_reveal_or_delete_and_the_answer_carries_the_same_kind() {
    let e = env("card-kinds");
    let k = card_key("laptop");
    e.pair(&[&k]);
    // make
    let _ = e.call(&k, "apply", &[], Some(&job("b1")));
    let l = e.r.dm.shell_pending();
    assert_eq!((l[0].kind.as_str(), l.len()), ("kube.create", 1), "{l:?}");
    assert_eq!(e.r.dm.shell_approve(&admin(), "admin", "laptop", 0).unwrap().kind, "kube.create");
    assert_eq!(e.call(&k, "apply", &[], Some(&job("b1"))).status, 200);
    // reveal
    let _ = e.call(&k, "apply", &[], Some(&secret("tok", "v")));
    let _ = e.call(&k, "reveal", &["tok"], None);
    let l = e.r.dm.shell_pending();
    assert_eq!(l[0].kind, "kube.reveal", "{l:?}");
    assert!(l[0].why.contains("tok"), "the card names the Secret: {}", l[0].why);
    assert_eq!(e.r.dm.shell_approve(&admin(), "admin", "laptop", 0).unwrap().kind, "kube.reveal");
    // delete (the computer was unpaired: the card is of the unpaired computer's name)
    e.r.dm.remove_pairing(&admin(), "root", "laptop").unwrap();
    let l = e.r.dm.shell_pending();
    assert!(l.iter().any(|r| r.kind == "kube.delete" && r.why.contains("dev-laptop")), "{l:?}");
    assert!(iyakki_shared::devmode::grants::is_kube_kind("kube") && iyakki_shared::devmode::grants::is_kube_kind("kube.delete") && !iyakki_shared::devmode::grants::is_kube_kind("shell"));
}

#[test]
fn the_sweep_timer_runs_an_approved_deletion_by_itself_and_waits_between_tries() {
    use super::kubeappr::SweepTimer;
    let e = env("timer");
    let k = pkey("laptop", "ab");
    e.pair(&[&k]);
    e.open_ns(&k);
    let mut t = SweepTimer::default();
    let aud = |a: &str, d: &str| e.audit.borrow_mut().push(format!("{a} {d}"));
    // nothing approved: the timer does nothing and never asks the cluster
    let before = e.cl.calls().len();
    assert!(!e.r.dm.kube_sweep_tick(&mut t, &e.cl, &aud));
    assert_eq!(e.cl.calls().len(), before);
    e.r.dm.remove_pairing(&admin(), "root", "laptop").unwrap();
    assert_eq!(e.r.dm.kube_sweep_due(), 0, "a card that waits is not due");
    assert!(!e.r.dm.kube_sweep_tick(&mut t, &e.cl, &aud));
    let id = e.r.dm.kube_pending()[0].id;
    e.r.dm.kube_decide(&admin(), "root", id, true).unwrap();
    assert_eq!(e.r.dm.kube_sweep_due(), 1);
    // a cluster that refuses: tried once, not again before the gap, then again
    e.cl.fail_delete_ns.set(true);
    assert!(e.r.dm.kube_sweep_tick(&mut t, &e.cl, &aud));
    let tries = |e: &Env| e.cl.calls().iter().filter(|c| c.starts_with("delete namespace")).count();
    assert_eq!(tries(&e), 1);
    assert!(!e.r.dm.kube_sweep_tick(&mut t, &e.cl, &aud), "too early");
    e.r.clock.fetch_add(30, std::sync::atomic::Ordering::SeqCst);
    assert!(!e.r.dm.kube_sweep_tick(&mut t, &e.cl, &aud), "after a failure the wait is a minute");
    e.r.clock.fetch_add(40, std::sync::atomic::Ordering::SeqCst);
    e.cl.fail_delete_ns.set(false);
    assert!(e.r.dm.kube_sweep_tick(&mut t, &e.cl, &aud));
    assert!(e.cl.st.borrow().ns.is_empty(), "the namespace is gone without any command from the computer");
    assert_eq!(e.r.dm.kube_sweep_due(), 0);
    assert!(e.log_text().contains("dev-laptop deleted"), "{}", e.log_text());
    // no cluster installed here: nothing is tried, the approval stays
}

// ------------------------------------------------------------------------------------------------ the kubectl prompt of the K8S tile (F-K8S-33)

use super::kubeprompt::{self, Prompt, Step};

impl Env {
    fn prompt<'a>(&'a self, policy: &'a iyakki_sec::policy::Policy, user: &'a str, audit: &'a dyn Fn(&str, &str)) -> Prompt<'a> {
        Prompt { dm: &self.r.dm, runner: &self.cl, policy, user, audit }
    }
}

fn p_run(e: &Env, ns: &str, line: &str, manifest: &str, allow: bool) -> Step {
    let aud = |a: &str, d: &str| e.audit.borrow_mut().push(format!("{a} {d}"));
    let pol = admin();
    e.prompt(&pol, "root", &aud).run(ns, line, manifest, allow)
}

fn p_answer(e: &Env, user: &str, id: u64, allow: bool) -> Step {
    let aud = |a: &str, d: &str| e.audit.borrow_mut().push(format!("{a} {d}"));
    let pol = admin();
    e.prompt(&pol, user, &aud).answer(id, allow)
}

fn refused_with(s: &Step, word: &str) {
    match s {
        Step::Refused(t) => assert!(t.contains(word), "{t}"),
        other => panic!("expected a refusal with {word:?}, got {other:?}"),
    }
}

/// A namespace made for the paired computer `mach` (the record the prompt trusts) with one Job in it.
fn prompt_env(tag: &str) -> Env {
    let e = env(tag);
    let k = wkey("mach");
    e.pair(&[&k]);
    e.open_ns(&k);
    e.call(&k, "apply", &[], Some(&job("b1")));
    e
}

#[test]
fn the_prompt_reads_at_once_and_a_secret_shows_names_and_sizes_never_a_value() {
    let e = prompt_env("prompt-read");
    let k = wkey("mach");
    e.call(&k, "apply", &[], Some(&secret("tok", "hunter2-value")));
    let before = e.cl.changes();
    match p_run(&e, "", "get job", "", false) {
        Step::Done { text, truncated } => assert!(text.contains("job/b1") && !truncated, "{text}"),
        o => panic!("{o:?}"),
    }
    match p_run(&e, "", "kubectl logs job/b1 --tail 5", "", false) {
        Step::Done { text, .. } => assert!(text.contains("compiling"), "{text}"),
        o => panic!("{o:?}"),
    }
    match p_run(&e, "dev-mach", "get secret", "", false) {
        Step::Done { text, .. } => assert!(text.contains("tok") && !text.contains("hunter2"), "{text}"),
        o => panic!("{o:?}"),
    }
    refused_with(&p_run(&e, "", "get secret tok -o json", "", false), "never shown");
    assert_eq!(e.cl.changes(), before, "a read changes nothing");
    let log = e.log_text();
    assert!(log.contains("devmode.kube.prompt") && log.contains("dev-mach: get job: ok"), "{log}");
    assert!(!log.contains("hunter2"), "no value in any log");
}

#[test]
fn a_change_needs_allow_changes_then_a_card_that_names_the_command_and_runs_only_after_a_yes() {
    let e = prompt_env("prompt-change");
    // the switch is off: refused with words, nothing asked
    refused_with(&p_run(&e, "", "delete job b1", "", false), "Allow changes");
    assert!(e.cl.has("dev-mach", "Job", "b1"));
    // the switch is on: a card names the exact command and the namespace; nothing ran yet
    let Step::Ask { id, words } = p_run(&e, "", "delete job b1", "", true) else { panic!("an approval was expected") };
    assert!(words.contains("kubectl delete job b1") && words.contains("dev-mach"), "{words}");
    assert!(e.cl.has("dev-mach", "Job", "b1"));
    // another person's answer, a wrong number: nothing runs
    refused_with(&p_answer(&e, "bob", id, true), "no command waits");
    refused_with(&p_answer(&e, "root", id + 99, true), "no command waits");
    assert!(e.cl.has("dev-mach", "Job", "b1"));
    // No: nothing changed
    refused_with(&p_answer(&e, "root", id, false), "nothing was changed");
    assert!(e.cl.has("dev-mach", "Job", "b1"));
    refused_with(&p_answer(&e, "root", id, true), "no command waits");
    // Yes: it runs once
    let Step::Ask { id, .. } = p_run(&e, "", "delete job b1", "", true) else { panic!() };
    match p_answer(&e, "root", id, true) {
        Step::Done { text, .. } => assert!(text.contains("deleted"), "{text}"),
        o => panic!("{o:?}"),
    }
    assert!(!e.cl.has("dev-mach", "Job", "b1"));
    refused_with(&p_answer(&e, "root", id, true), "no command waits");
    let log = e.log_text();
    assert!(log.contains("waits for the person's answer") && log.contains("refused by the person") && log.contains("dev-mach: delete job b1: ok"), "{log}");
}

#[test]
fn a_waiting_card_times_out_and_is_not_run_late() {
    let e = prompt_env("prompt-late");
    let Step::Ask { id, .. } = p_run(&e, "", "delete job b1", "", true) else { panic!() };
    e.r.clock.fetch_add(kubeprompt::ASK_SECS + 1, std::sync::atomic::Ordering::SeqCst);
    refused_with(&p_answer(&e, "root", id, true), "timed out");
    assert!(e.cl.has("dev-mach", "Job", "b1"));
}

#[test]
fn run_and_apply_are_checked_before_anyone_is_asked_and_a_manifest_is_converted_from_yaml() {
    let e = prompt_env("prompt-apply");
    // a manifest that the namespace rules refuse is refused up front, no card
    let bad = pod_with(json!({ "hostNetwork": true }));
    refused_with(&p_run(&e, "", "apply -f x.json", &bad, true), "hostNetwork");
    refused_with(&p_run(&e, "", "apply", "", true), "needs a manifest");
    // YAML goes in and out
    let yaml = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: cfg\ndata:\n  a: b\n";
    let Step::Ask { id, words } = p_run(&e, "", "apply -f cfg.yaml", yaml, true) else { panic!() };
    assert!(words.contains("ConfigMap/cfg") || words.contains("configmap"), "{words}");
    assert!(!e.cl.has("dev-mach", "ConfigMap", "cfg"));
    p_answer(&e, "root", id, true);
    assert!(e.cl.has("dev-mach", "ConfigMap", "cfg"));
    // run
    let Step::Ask { id, words } = p_run(&e, "", "run t1 --image busybox:1 -- echo hi", "", true) else { panic!() };
    assert!(words.contains("run t1 --image busybox:1"), "{words}");
    p_answer(&e, "root", id, true);
    assert!(e.cl.has("dev-mach", "Pod", "t1"));
}

#[test]
fn other_namespaces_secrets_flags_and_verbs_are_refused_before_the_cluster_is_asked() {
    let e = prompt_env("prompt-block");
    let before = e.cl.calls().len();
    for (line, word) in [
        ("get secret -n kube-system", "not a developer namespace"),
        ("get secrets --namespace=default", "not a developer namespace"),
        ("get secret -A", "-A is refused"),
        ("get pods -f x.yaml", "-f"),
        ("get pods --kubeconfig /etc/rancher/k3s/k3s.yaml", "kubeconfig"),
        ("get pods --as system:admin", "--as"),
        ("exec b1 -- sh", "not available here"),
        ("describe pod x", "not available here"),
        ("port-forward x 80", "not available here"),
        ("get node", "get shows"),
        ("", "type a command"),
        ("get\u{7}pods", "one line"),
    ] {
        refused_with(&p_run(&e, "", line, "", true), word);
    }
    // a namespace of the cluster that is not in the record is not selectable, even when the tile names it
    refused_with(&p_run(&e, "kube-system", "get pods", "", true), "not a developer namespace");
    assert!(e.cl.calls()[before..].iter().all(|c| !c.starts_with("get") && !c.starts_with("apply") && !c.starts_with("delete")), "{:?}", &e.cl.calls()[before..]);
    // an ordinary account may not use it at all
    let aud = |_: &str, _: &str| {};
    let user = Role::User.template();
    refused_with(&e.prompt(&user, "bob", &aud).run("", "get job", "", false), "administrator");
    assert!(e.log_text().contains("refused"), "refusals are audited too");
}

#[test]
fn the_namespace_is_the_only_one_or_named_and_a_namespace_waiting_for_deletion_is_not_offered() {
    let e = env("prompt-pick");
    refused_with(&p_run(&e, "", "get job", "", false), "no developer namespace exists yet");
    let a = pkey("alpha", "ab");
    let b = pkey("beta", "cd");
    e.pair(&[&a, &b]);
    e.open_ns(&a);
    e.open_ns(&b);
    assert_eq!(kubeprompt::namespaces(&e.r.dm), vec!["dev-alpha".to_string(), "dev-beta".to_string()]);
    refused_with(&p_run(&e, "", "get job", "", false), "name the namespace");
    assert!(matches!(p_run(&e, "", "get job -n dev-beta", "", false), Step::Done { .. }));
    assert!(matches!(p_run(&e, "dev-alpha", "get job", "", false), Step::Done { .. }));
    // beta is unpaired: its namespace waits for its deletion and is no longer offered
    e.r.dm.remove_pairing(&admin(), "root", "beta").unwrap();
    assert_eq!(kubeprompt::namespaces(&e.r.dm), vec!["dev-alpha".to_string()]);
    refused_with(&p_run(&e, "dev-beta", "get job", "", false), "not a developer namespace");
    assert!(matches!(p_run(&e, "", "get job", "", false), Step::Done { .. }), "alpha is the only one left");
}

// ------------------------------------------------------------------------------------------------ the chat tools of the prompt and the volume shares

mod chat {
    use super::*;
    use crate::agent::{Risk, Tools};
    use crate::devmode::kubeprompttools::{Cluster, KubePromptTools, READ, RUN, SHARE_START, SHARE_STATUS, SHARE_STOP};
    use std::sync::{Arc, Mutex};

    struct Nothing;
    impl Tools for Nothing {
        fn defs(&self) -> Vec<crate::agent::ToolDef> {
            Vec::new()
        }
        fn call(&self, name: &str, _: &Value) -> Result<String, String> {
            Err(format!("inner {name}"))
        }
        fn describe(&self, name: &str, _: &Value) -> String {
            format!("inner {name}")
        }
    }

    struct Held(Mutex<FakeCluster>, std::path::PathBuf);
    impl Cluster for Held {
        fn with_runner(&self, f: &mut dyn FnMut(&dyn KubeRunner)) {
            let g = self.0.lock().unwrap();
            f(&*g)
        }
        fn data_dir(&self) -> std::path::PathBuf {
            self.1.clone()
        }
    }

    fn tools(e: &Env, cluster: Arc<Held>, role: Role) -> (KubePromptTools, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l2 = log.clone();
        (KubePromptTools::new(Arc::new(Nothing), super::DevMode::open(e.r.dm.dir().parent().unwrap()), cluster, role.template(), "root", Arc::new(move |a, d| l2.lock().unwrap().push(format!("{a} {d}")))), log)
    }

    fn held(e: &Env) -> Arc<Held> {
        let h = Held(Mutex::new(FakeCluster::new()), e.r.dm.dir().parent().unwrap().to_path_buf());
        // the namespace of the record, with a Job in it
        let k = wkey("mach");
        e.pair(&[&k]);
        e.open_ns(&k);
        e.call(&k, "apply", &[], Some(&job("b1")));
        let cl = h.0.lock().unwrap();
        *cl.st.borrow_mut() = Cl { ns: e.cl.st.borrow().ns.clone(), objs: e.cl.st.borrow().objs.clone(), calls: vec![] };
        drop(cl);
        Arc::new(h)
    }

    #[test]
    fn the_tools_are_offered_with_the_right_risks_and_a_user_account_gets_nothing_through() {
        let e = env("tools-defs");
        let h = held(&e);
        let (t, _) = tools(&e, h.clone(), Role::Admin);
        let risk = |n: &str| t.defs().into_iter().find(|d| d.spec.name == n).map(|d| d.risk).unwrap_or_else(|| panic!("{n} missing"));
        assert!(matches!(risk(READ), Risk::Safe) && matches!(risk(SHARE_STATUS), Risk::Safe) && matches!(risk(SHARE_STOP), Risk::Safe));
        assert!(matches!(risk(RUN), Risk::Ask) && matches!(risk(SHARE_START), Risk::Ask));
        assert!(t.grant_blocker(RUN, &json!({})).is_some() && t.grant_blocker(SHARE_START, &json!({})).is_some(), "a standing grant never covers them");
        let (u, _) = tools(&e, h, Role::User);
        for n in [READ, RUN, SHARE_STATUS, SHARE_START, SHARE_STOP] {
            assert!(u.refusal(n, &json!({ "command": "get job", "claim": "src", "folder": "out", "id": "x" })).is_some_and(|r| r.contains("administrator")), "{n}");
        }
        assert_eq!(t.call("other", &json!({})), Err("inner other".into()), "other tools pass through");
    }

    #[test]
    fn k8s_read_reads_and_refuses_a_change_while_k8s_run_runs_it_after_its_card_and_both_are_audited() {
        let e = env("tools-run");
        let h = held(&e);
        let (t, log) = tools(&e, h.clone(), Role::Admin);
        let out = t.call(READ, &json!({ "command": "get job" })).unwrap();
        assert!(out.contains("job/b1"), "{out}");
        let err = t.call(READ, &json!({ "command": "delete job b1" })).unwrap_err();
        assert!(err.contains("k8s_run"), "{err}");
        assert!(h.0.lock().unwrap().has("dev-mach", "Job", "b1"));
        // the card of k8s_run names the command and the namespace
        let args = json!({ "command": "delete job b1" });
        assert!(t.describe(RUN, &args).contains("kubectl delete job b1"));
        let pv = t.preview(RUN, &args).unwrap();
        assert!(pv.contains("dev-mach") && pv.contains("delete job b1") && pv.contains("audit"), "{pv}");
        let out = t.call(RUN, &args).unwrap();
        assert!(out.contains("deleted"), "{out}");
        assert!(!h.0.lock().unwrap().has("dev-mach", "Job", "b1"));
        // everything of the prompt's rules applies here too
        let err = t.call(RUN, &json!({ "command": "get secret -n kube-system" })).unwrap_err();
        assert!(err.contains("not a developer namespace"), "{err}");
        assert!(t.call(RUN, &json!({})).is_err() && t.refusal(RUN, &json!({})).is_some());
        let l = e.r.dm.activity(100).iter().map(|a| a.detail.clone()).collect::<Vec<_>>().join("\n");
        assert!(l.contains("dev-mach: delete job b1: ok") && l.contains("refused"), "{l}");
        let _ = log;
    }

    #[test]
    fn the_volume_share_tools_start_after_a_card_list_and_stop_and_say_why_when_they_refuse() {
        let e = env("tools-share");
        let h = held(&e);
        let vol = std::env::temp_dir().join(format!("iyakki-kubew-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vol);
        std::fs::create_dir_all(vol.join("out")).unwrap();
        std::fs::write(vol.join("out/app.wasm"), b"\0asm").unwrap();
        let (t, log) = tools(&e, h.clone(), Role::Admin);
        assert_eq!(t.call(SHARE_STATUS, &json!({})).unwrap(), "No volume folder is shared.");
        let args = json!({ "claim": "src", "folder": "out", "this_machine_only": true, "hours": 2 });
        assert_eq!(t.describe(SHARE_START, &args), "Share dev-mach/src/out read-only");
        let pv = t.preview(SHARE_START, &args).unwrap();
        assert!(pv.contains("READ-ONLY") && pv.contains("127.0.0.1") && pv.contains("2 hour"), "{pv}");
        // the claim has no volume yet: said in words
        let err = t.call(SHARE_START, &args).unwrap_err();
        assert!(err.contains("no volume yet"), "{err}");
        *h.0.lock().unwrap().vol.borrow_mut() = Some(vol.clone());
        let out = t.call(SHARE_START, &args).unwrap();
        assert!(out.contains("Sharing dev-mach/src/out read-only") && out.contains("http://127.0.0.1:"), "{out}");
        let status = t.call(SHARE_STATUS, &json!({})).unwrap();
        assert!(status.contains("dev-mach/src/out read-only (this machine)"), "{status}");
        let id = status.split(':').next().unwrap().to_string();
        assert!(t.call(SHARE_STOP, &json!({ "id": id })).unwrap().contains("off"));
        assert!(t.call(SHARE_STOP, &json!({ "id": id })).unwrap_err().contains("no such share"));
        assert_eq!(t.call(SHARE_STATUS, &json!({})).unwrap(), "No volume folder is shared.");
        let l = log.lock().unwrap().join("\n");
        assert!(l.contains("devmode.kube.share") && l.contains("started dev-mach/src/out") && l.contains("stopped"), "{l}");
        assert!(t.refusal(SHARE_START, &json!({ "claim": "src" })).is_some(), "a folder is needed");
        let _ = std::fs::remove_dir_all(&vol);
    }
}

// ---- KI-6470: the namespace's fence is read back, and an egress-less policy is detected, repaired or refused

fn only_ingress(e: &Env) {
    let mut st = e.cl.st.borrow_mut();
    let o = st.objs.get_mut(&("dev-laptop".to_string(), "NetworkPolicy".to_string(), "dev-default-deny".to_string())).unwrap();
    o["spec"]["policyTypes"] = json!(["Ingress"]);
}

#[test]
fn the_policy_as_the_core_applies_it_lists_ingress_and_egress_and_egress_reaches_only_dns_the_namespace_and_the_public_internet() {
    let e = env("fence-types");
    e.open_ns(&wkey("laptop"));
    let net = e.cl.obj("dev-laptop", "NetworkPolicy", "dev-default-deny");
    let types: Vec<&str> = net["spec"]["policyTypes"].as_array().unwrap().iter().filter_map(|t| t.as_str()).collect();
    assert!(types.contains(&"Ingress") && types.contains(&"Egress"), "{types:?}");
    assert_eq!(kubedev::default_deny_problem(&net), None);
    // the three allowed destinations, no other
    let peers = net["spec"]["egress"][0]["to"].as_array().unwrap();
    assert_eq!(peers.len(), 3, "DNS, the internet outside the private ranges, the namespace");
}

#[test]
fn a_policy_read_back_with_only_ingress_or_with_a_wide_egress_rule_is_called_wrong() {
    let ok = kubedev::default_deny_object("dev-x");
    assert_eq!(kubedev::default_deny_problem(&ok), None);
    let mut a = ok.clone();
    a["spec"]["policyTypes"] = json!(["Ingress"]);
    assert!(kubedev::default_deny_problem(&a).unwrap().contains("Egress"));
    let mut b = ok.clone();
    b["spec"]["egress"] = json!([{ "to": [{ "ipBlock": { "cidr": "0.0.0.0/0" } }] }]);
    assert!(kubedev::default_deny_problem(&b).is_some(), "the internet rule without the private exceptions");
    let mut c = ok.clone();
    c["spec"]["egress"] = json!([{}]);
    assert!(kubedev::default_deny_problem(&c).is_some(), "an empty rule allows everything");
    let mut d = ok.clone();
    d["spec"]["egress"] = json!([{ "to": [{ "ipBlock": { "cidr": "192.168.68.0/24" } }] }]);
    assert!(kubedev::default_deny_problem(&d).is_some(), "the home network");
    assert!(kubedev::default_deny_problem(&Value::Null).is_some(), "missing");
}

#[test]
fn a_namespace_whose_live_policy_has_only_ingress_is_repaired_on_the_next_call_and_the_repair_is_logged() {
    let e = env("fence-repair");
    let k = wkey("laptop");
    e.open_ns(&k);
    only_ingress(&e);
    let o = e.call(&k, "get", &["job"], None);
    assert_eq!(o.status, 200, "{}", text(&o));
    assert_eq!(kubedev::default_deny_problem(&e.cl.obj("dev-laptop", "NetworkPolicy", "dev-default-deny")), None, "egress is enforced again");
    assert!(e.log_text().contains("repaired"), "{}", e.log_text());
}

#[test]
fn a_policy_that_cannot_be_repaired_refuses_the_call_with_a_plain_message_and_runs_nothing() {
    let e = env("fence-refuse");
    let k = wkey("laptop");
    e.open_ns(&k);
    only_ingress(&e);
    e.cl.freeze_netpol.set(true);
    let before = e.cl.calls().iter().filter(|c| c.starts_with("apply ns=")).count();
    let o = e.call(&k, "apply", &[], Some(&json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "c" }, "data": {} }).to_string()));
    assert!(o.status >= 400, "{}", text(&o));
    assert!(text(&o).contains("Egress"), "{}", text(&o));
    assert_eq!(e.cl.calls().iter().filter(|c| c.starts_with("apply ns=")).count(), before, "nothing was applied as the namespace");
}

#[test]
fn a_fresh_namespace_is_read_back_after_it_is_made() {
    let e = env("fence-fresh");
    e.open_ns(&wkey("laptop"));
    assert!(e.cl.calls().iter().any(|c| c == "core get NetworkPolicy dev-default-deny"));
}
