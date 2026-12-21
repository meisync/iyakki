//! F-SDK-2102 against a real cluster, for the forward tools: the K8S app's chat tools `k8s_forward_start`, `k8s_forwards` and `k8s_forward_stop` (`iyakki-app-k8s`)
//! over a port whose forwards are the core's real ones (`iyakki_core_local::LocalPortForwards`, a real `kubectl port-forward` child) and a REAL k3s: a throwaway
//! namespace holds one unprivileged nginx pod (the image already on the node, never pulled), the tool forwards a local port to it, a real HTTP request goes through the
//! forward, and stopping the forward closes the port. The namespace is made and deleted by the test (nothing else is touched). The cluster screens of the app (table, detail,
//! related, instances) and the tools for a secret and a shell in a pod are NOT part of this run: they stay on the in-memory port (`MemK8s`).
//! Skips (and says so) where there is no kubectl, no readable kubeconfig or no reachable cluster; the kubeconfig is `KUBECONFIG` or `/etc/rancher/k3s/k3s.yaml`.

use iyakki_app_k8s::K8sApp;
use iyakki_core_api::portforward::{Request, Target};
use iyakki_core_local::LocalPortForwards;
use iyakki_ui_sdk::k8s::*;
use std::io::{Read, Write};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// The in-memory port for everything but the forwards, which are the real ones.
struct RealForwards {
    mem: MemK8s,
    real: Arc<LocalPortForwards>,
    kubeconfig: String,
}

impl K8sPort for RealForwards {
    fn clusters(&mut self) -> Vec<ClusterRow> {
        self.mem.clusters()
    }
    fn select_cluster(&mut self, key: &str) -> Result<(), String> {
        self.mem.select_cluster(key)
    }
    fn start_cluster(&mut self) -> Result<(), String> {
        self.mem.start_cluster()
    }
    fn kinds(&mut self) -> Vec<KindRow> {
        self.mem.kinds()
    }
    fn namespaces(&mut self) -> Namespaces {
        self.mem.namespaces()
    }
    fn view(&mut self) -> (String, String) {
        self.mem.view()
    }
    fn set_view(&mut self, namespace: &str, kind: &str) {
        self.mem.set_view(namespace, kind)
    }
    fn table(&mut self) -> ResTable {
        self.mem.table()
    }
    fn refresh(&mut self) {
        self.mem.refresh()
    }
    fn detail(&mut self, key: &ObjKey, tab: Tab, logs: &LogAsk) -> Detail {
        self.mem.detail(key, tab, logs)
    }
    fn forwards(&mut self) -> Vec<FwdRow> {
        use iyakki_core_api::portforward::PortForwards;
        self.real.list().iter().map(|i| FwdRow { id: i.id, namespace: i.namespace.clone(), target: i.target.clone(), remote: i.remote, local: i.local }).collect()
    }
    fn start_forward(&mut self, ask: &FwdAsk) -> Result<FwdRow, String> {
        use iyakki_core_api::portforward::PortForwards;
        let kind = Target::parse(&ask.kind).ok_or("the kind is pod, svc or deployment")?;
        let r = Request { kubeconfig: self.kubeconfig.clone(), context: String::new(), namespace: ask.namespace.clone(), kind, name: ask.name.clone(), remote: ask.remote, local: ask.local };
        self.real.start(&r).map(|i| FwdRow { id: i.id, namespace: i.namespace, target: i.target, remote: i.remote, local: i.local })
    }
    fn stop_forward(&mut self, id: u32) -> bool {
        use iyakki_core_api::portforward::PortForwards;
        self.real.stop(id)
    }
}

fn kubectl(cfg: &str, args: &[&str], stdin: Option<&str>) -> (bool, String) {
    let mut c = Command::new("kubectl"); // flaky-ok: only the tests that skip without a reachable cluster call this, and only in a namespace of their own
    c.arg(format!("--kubeconfig={cfg}")).args(args).stdin(if stdin.is_some() { std::process::Stdio::piped() } else { std::process::Stdio::null() }).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = match c.spawn() {
        Ok(c) => c,
        Err(e) => return (false, e.to_string()),
    };
    if let Some(s) = stdin {
        child.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    let o = child.wait_with_output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// Deletes the namespace the test made, whatever happens.
struct Namespace {
    cfg: String,
    name: String,
}

impl Drop for Namespace {
    fn drop(&mut self) {
        let _ = kubectl(&self.cfg, &["delete", "namespace", &self.name, "--wait=false"], None);
    }
}

fn http_get(port: u16) -> Result<String, String> {
    let mut s = std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_secs(2)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(b"GET / HTTP/1.0\r\nHost: x\r\n\r\n").map_err(|e| e.to_string())?;
    let mut out = String::new();
    s.read_to_string(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

#[test]
fn the_forward_tools_of_the_k8s_app_open_a_real_port_to_a_real_pod_and_stopping_closes_it() {
    if !iyakki_testkit::require_or_skip("kubectl", Command::new("kubectl").arg("version").arg("--client").output().map(|o| o.status.success()).unwrap_or(false)) {
        return;
    }
    let cfg = std::env::var("KUBECONFIG").ok().filter(|p| std::fs::metadata(p).is_ok()).unwrap_or_else(|| "/etc/rancher/k3s/k3s.yaml".into());
    let reach = kubectl(&cfg, &["get", "nodes"], None);
    if !iyakki_testkit::require_or_skip("a reachable cluster (kubeconfig readable)", reach.0) {
        return;
    }
    let name = format!("iyakki-lane-fwd-{}", std::process::id());
    let ns = Namespace { cfg: cfg.clone(), name: name.clone() };
    let manifest = format!(
        "apiVersion: v1\nkind: Namespace\nmetadata:\n  name: {name}\n---\napiVersion: v1\nkind: Pod\nmetadata:\n  name: web\n  namespace: {name}\nspec:\n  automountServiceAccountToken: false\n  containers:\n  - name: web\n    image: nginx:latest\n    imagePullPolicy: IfNotPresent\n    ports:\n    - containerPort: 80\n    securityContext:\n      privileged: false\n      allowPrivilegeEscalation: false\n"
    );
    let made = kubectl(&cfg, &["apply", "-f", "-"], Some(&manifest));
    assert!(made.0, "{}", made.1);
    let ready = kubectl(&cfg, &["wait", "--for=condition=Ready", "pod/web", "-n", &name, "--timeout=90s"], None);
    assert!(ready.0, "the pod did not become ready: {}", ready.1);

    let mem = MemK8s::demo();
    let mut app = K8sApp::new(Box::new(RealForwards { mem, real: Arc::new(LocalPortForwards::new()), kubeconfig: cfg.clone() }));
    assert_eq!(app.run_tool("k8s_forwards", "{}").unwrap(), "No forward runs.");
    let args = format!("{{\"kind\":\"pod\",\"name\":\"web\",\"remote\":80,\"namespace\":\"{name}\"}}");
    let said = app.run_tool("k8s_forward_start", &args).unwrap();
    assert!(said.contains("Forwarding #1 127.0.0.1:"), "{said}");
    let listed = app.run_tool("k8s_forwards", "{}").unwrap();
    assert!(listed.starts_with("#1: 127.0.0.1:") && listed.ends_with(&format!("-> {name}/pod/web:80")), "{listed}");
    let port: u16 = listed.trim_start_matches("#1: 127.0.0.1:").split(' ').next().unwrap().parse().unwrap();
    assert!(port >= 1024);

    // a real HTTP request goes through the forward to the real nginx in the pod
    let page = iyakki_testkit::wait_for_state(Duration::from_secs(30), || match http_get(port) {
        Ok(p) if p.contains("200 OK") => Ok(p),
        other => Err(format!("no answer through the forward: {other:?}")),
    });
    assert!(page.contains("Welcome to nginx"), "{page}");

    // a pod that does not exist is refused by the real kubectl and nothing is listed for it
    let bad = format!("{{\"kind\":\"pod\",\"name\":\"nope\",\"remote\":80,\"namespace\":\"{name}\"}}");
    assert!(app.run_tool("k8s_forward_start", &bad).is_err());
    assert_eq!(app.run_tool("k8s_forwards", "{}").unwrap().lines().count(), 1);

    assert_eq!(app.run_tool("k8s_forward_stop", "{\"id\":1}").unwrap(), "Stopped #1.");
    assert_eq!(app.run_tool("k8s_forwards", "{}").unwrap(), "No forward runs.");
    iyakki_testkit::wait_for_state(Duration::from_secs(10), || if http_get(port).is_ok() { Err("the port still answers after the stop".to_string()) } else { Ok(()) });
    drop(ns);
}
