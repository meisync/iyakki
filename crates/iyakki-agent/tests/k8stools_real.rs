//! The assistant's cluster tools (`iyakki-agent::k8stools`) against a REAL k3s (F-K8S-02, F-K8S-27): the real `kubectl` runner, the real API
//! server, a throw-away workspace namespace of this test (labelled managed by IYAKKI by the tool itself, removed by the tool's own
//! `k8s_teardown` and, if the test dies first, by a guard). Ignored by default: it needs a k3s on this machine and its kubeconfig.
//!
//!   IYAKKI_TEST_KUBECONFIG=/etc/rancher/k3s/k3s.yaml cargo test -p iyakki-agent --test k8stools_real -- --ignored --nocapture
//!
//! Nothing outside the test's own namespace is created, changed or deleted. Skipped (and said so) when the cluster does not answer.

use iyakki_agent::devcluster::{ClusterProfile, Source};
use iyakki_agent::k8stools::K8sTools;
use iyakki_agent::wsexec::System;
use serde_json::json;
use std::process::Command;
use std::sync::{Arc, Mutex};

fn kubectl(cfg: &str, args: &[&str]) -> (bool, String) {
    let o = Command::new("kubectl").arg("--kubeconfig") // flaky-ok: the test is ignored, skips without a cluster and touches only its own namespace
        .arg(cfg).args(args).output().expect("kubectl");
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// The images this test made in the local Docker (the copy in the registry is the test's own repository, named after the test).
struct Images(String);
impl Drop for Images {
    fn drop(&mut self) {
        let _ = Command::new("docker").args(["rmi", "-f", &format!("localhost/{}:t1", self.0), &format!("localhost:5000/{}:t1", self.0)]).output();
    }
}

struct Guard(String, String);
impl Drop for Guard {
    fn drop(&mut self) {
        // only this test's own namespace
        let _ = kubectl(&self.0, &["delete", "namespace", &self.1, "--wait=false", "--ignore-not-found"]);
    }
}

#[test]
#[ignore = "needs a real k3s: IYAKKI_TEST_KUBECONFIG"]
fn the_cluster_tools_deploy_read_restart_delete_and_remove_all_on_a_real_k3s() {
    let Ok(cfg) = std::env::var("IYAKKI_TEST_KUBECONFIG") else {
        eprintln!("skipped: set IYAKKI_TEST_KUBECONFIG to a k3s kubeconfig");
        return;
    };
    let (ok, v) = kubectl(&cfg, &["version", "-o", "json"]);
    if !ok {
        eprintln!("skipped: the cluster does not answer: {}", v.lines().next().unwrap_or(""));
        return;
    }
    let ws = format!("p3real{}", std::process::id());
    let ns = format!("{ws}-dev");
    let _guard = Guard(cfg.clone(), ns.clone());
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("k8stools-real-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let profile = ClusterProfile { name: "k3s".into(), kubeconfig: cfg.clone(), context: "default".into(), server: "https://127.0.0.1:6443".into(), source: Source::K3s, exists: true, readable: true, tested: true, reachable: true, k3s: true, local: true, version: String::new(), can_i: String::new(), problem: String::new(), fix: String::new() };
    let audited = Arc::new(Mutex::new(Vec::<String>::new()));
    let a2 = audited.clone();
    let t = K8sTools::new(Arc::new(System), profile, &ns, &ws, &root, Arc::new(move |a, d| a2.lock().unwrap().push(format!("k8s.{a} {d}"))));

    // 1. the namespace does not exist yet; status says so and that the cluster answered
    let s = t.call("k8s_status", &json!({})).unwrap();
    assert!(s.contains("reachable: yes") && s.contains("does not exist yet"), "{s}");

    // 1b. build a real image with the engine this machine has (Docker here), push it to the cluster's local registry, and use that name
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("Dockerfile"), "FROM docker.io/library/registry:2\nCOPY hello.txt /hello.txt\n").unwrap();
    std::fs::write(app.join("hello.txt"), format!("built by the deploy tool of {ws}\n")).unwrap();
    let image = format!("{ws}-web");
    let b = t.call("deploy_build", &json!({"dir": "app", "image": image, "tag": "t1"})).unwrap();
    assert!(b.contains(&format!("Built localhost/{image}:t1")), "{b}");
    let l = t.call("deploy_load", &json!({"image": format!("localhost/{image}:t1")})).unwrap();
    assert!(l.contains(&format!("Use image: localhost:5000/{image}:t1")), "{l}");
    let _imgs = Images(image.clone());

    // 2. the first approved apply makes the namespace, labels it as IYAKKI's own and applies a Deployment and a Service
    let yaml = format!("apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: 1\n  selector:\n    matchLabels:\n      app: web\n  template:\n    metadata:\n      labels:\n        app: web\n    spec:\n      containers:\n      - name: web\n        image: localhost:5000/{image}:t1\n        ports:\n        - containerPort: 5000\n        resources:\n          limits:\n            cpu: 200m\n            memory: 128Mi\n---\napiVersion: v1\nkind: Service\nmetadata:\n  name: web\nspec:\n  selector:\n    app: web\n  ports:\n  - port: 5000\n");
    let a = t.call("k8s_apply", &json!({"yaml": yaml})).unwrap();
    assert!(a.contains("created namespace") && a.contains("labelled as managed by IYAKKI") && a.contains("deployment.apps/web created"), "{a}");
    let (ok, labels) = kubectl(&cfg, &["get", "namespace", &ns, "-o", "jsonpath={.metadata.labels}"]);
    assert!(ok && labels.contains("iyakki") && labels.contains(&ws), "the namespace carries IYAKKI's labels: {labels}");

    // 3. the rollout completes and deploy_status says how the service is reached: inside the cluster only
    let st = t.call("deploy_status", &json!({"name": "web"})).unwrap();
    assert!(st.contains("rollout of web: complete") && st.contains("Deployment web") && st.contains("1/1 ready") && st.contains("cluster-internal address"), "{st}");
    let (ok, pods) = kubectl(&cfg, &["get", "pods", "-n", &ns, "-o", "name"]);
    assert!(ok, "{pods}");
    let pod = pods.lines().next().unwrap().trim().trim_start_matches("pod/").to_string();

    // 4. reads: the table, the pod's own log line, a second apply of the same text changes nothing
    let g = t.call("k8s_get", &json!({"kind": "deployments"})).unwrap();
    assert!(g.contains("web") && g.contains("1/1"), "{g}");
    let log = t.call("k8s_logs", &json!({"pod": pod})).unwrap();
    assert!(log.contains("listening on"), "the registry's own start line: {log}");
    let (ok, hello) = kubectl(&cfg, &["exec", &pod, "-n", &ns, "--", "cat", "/hello.txt"]);
    assert!(ok && hello.contains(&format!("built by the deploy tool of {ws}")), "the pod runs the image that was built and pushed: {hello}");
    let again = t.call("k8s_apply", &json!({"yaml": yaml})).unwrap();
    assert!(again.contains("unchanged"), "{again}");

    // 5. confinement: a Secret's value is never printed, another namespace is refused, a namespace cannot be deleted
    kubectl(&cfg, &["create", "secret", "generic", "keep", "-n", &ns, "--from-literal=token=s3cr3t-value-123"]);
    let sec = t.call("k8s_get", &json!({"kind": "secrets"})).unwrap();
    assert!(sec.contains("keep") && !sec.contains("s3cr3t-value-123"), "{sec}");
    assert!(t.call("k8s_describe", &json!({"kind": "secret", "name": "keep"})).is_err(), "describe of a Secret is refused");
    let other = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: x\n  namespace: kube-system\ndata:\n  a: b\n";
    let e = t.call("k8s_apply", &json!({"yaml": other})).unwrap_err();
    assert!(e.contains("not applied") || e.contains("namespace"), "{e}");
    let (_, found) = kubectl(&cfg, &["get", "configmap", "x", "-n", "kube-system", "--ignore-not-found", "-o", "name"]);
    assert!(found.trim().is_empty(), "nothing reached kube-system: {found}");
    assert!(t.call("k8s_delete", &json!({"kind": "namespaces", "name": "default"})).is_err());

    // 6. a rollout restart replaces the pod; the old pod name is gone and the new one is ready
    let r = t.call("k8s_rollout_restart", &json!({"name": "web"})).unwrap();
    assert!(r.contains("restarted"), "{r}");
    let st = t.call("deploy_status", &json!({"name": "web"})).unwrap();
    assert!(st.contains("rollout of web: complete"), "{st}");
    let (_, now) = kubectl(&cfg, &["get", "pods", "-n", &ns, "-o", "name"]);
    assert!(!now.contains(&pod) || now.lines().count() > 1, "a new pod: {now}");

    // 7. one object at a time can be deleted
    let d = t.call("k8s_delete", &json!({"kind": "services", "name": "web"})).unwrap();
    assert!(d.contains("deleted"), "{d}");
    let (_, svc) = kubectl(&cfg, &["get", "service", "web", "-n", &ns, "--ignore-not-found", "-o", "name"]);
    assert!(svc.trim().is_empty(), "{svc}");

    // 8. Remove all: wrong confirmation changes nothing, the typed name removes the namespace and everything in it
    assert!(t.call("k8s_teardown", &json!({"confirm": "nope"})).is_err());
    let (ok, _) = kubectl(&cfg, &["get", "namespace", &ns]);
    assert!(ok, "still there after a wrong confirmation");
    let td = t.call("k8s_teardown", &json!({"confirm": ns})).unwrap();
    assert!(!td.is_empty());
    let (_, gone) = kubectl(&cfg, &["get", "namespace", &ns, "--ignore-not-found", "-o", "name"]);
    assert!(gone.trim().is_empty(), "the namespace is gone: {gone}");

    // every call was audited by its tool name
    let log = audited.lock().unwrap().join("\n");
    for tool in ["k8s_apply", "k8s_logs", "k8s_rollout_restart", "k8s_delete", "k8s_teardown", "deploy_status", "k8s_get"] {
        assert!(log.lines().any(|l| l.starts_with(&format!("k8s.{tool} ")) && l.contains(":ok ")), "{tool} is in the audit as done: {log}");
    }
    for refused in ["k8s_describe", "k8s_apply", "k8s_delete", "k8s_teardown"] {
        assert!(log.lines().any(|l| l.starts_with(&format!("k8s.{refused} ")) && l.contains(":failed ")), "the refused {refused} is in the audit as failed: {log}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
