//! `kube:write` (F-K8S-32): a paired developer computer works on the device's k3s ONLY inside a namespace of its own,
//! `dev-<computer name>`. This file holds the namespace rules and what the core puts in a new namespace; the manifest check is
//! [`super::kubecheck`], the approvals are [`super::kubeappr`], the route is [`super::kubew`], and the real `kubectl` adapter is
//! [`super::kubereal`].
//!
//! The core decides, the client never does: the namespace comes from the paired computer's name (never from the request), a
//! request that names another one is refused, every object is checked (and rewritten to the restricted profile) before it is
//! applied, and the cluster calls run as a service account whose Role is bound to that namespace only. The developer computer
//! never holds a kubeconfig.
//!
//! What a new namespace carries ([`bootstrap`]): the pod security level `restricted`, a `ResourceQuota`, a `LimitRange`, a
//! default-deny `NetworkPolicy` (one egress rule for the internet, the cluster DNS and the namespace itself; ingress only from the
//! namespace itself), a service account `dev` and a `Role` + `RoleBinding` limited to the namespace (no `pods/exec`, no
//! cluster-scoped kind, no other namespace).

use serde_json::{json, Value};

/// Every namespace of a developer computer starts with this.
pub const PREFIX: &str = "dev-";
/// A namespace name is at most 63 characters (a DNS label), so a computer name is at most 59.
pub const MAX_NS: usize = 63;
/// The service account the namespace's Role is bound to.
pub const SERVICE_ACCOUNT: &str = "dev";

/// A DNS-1123 label: lowercase letters, digits and `-`, starting and ending with a letter or digit, 1 to 63 characters.
pub fn dns_label(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b.len() <= MAX_NS && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-') && b[0] != b'-' && b[b.len() - 1] != b'-'
}

/// The namespace of a paired computer, or why it cannot have one. Identity mapping on purpose: two computers can never end up in
/// the same namespace (no lower-casing, no replacing of characters), and nothing from a request is involved.
pub fn namespace_for(computer: &str) -> Result<String, String> {
    let ns = format!("{PREFIX}{computer}");
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if !edge(computer.chars().next()) || !edge(computer.chars().last()) || !dns_label(&ns) {
        return Err(format!("the computer's name {:?} cannot make a namespace: it needs 1 to {} lowercase letters, digits or - (starting and ending with a letter or digit); pair again under such a name", computer.chars().take(40).collect::<String>(), MAX_NS - PREFIX.len()));
    }
    Ok(ns)
}

/// Does this computer own that namespace?
pub fn owns(computer: &str, ns: &str) -> bool {
    namespace_for(computer).is_ok_and(|n| n == ns)
}

/// What kubectl or the cluster answered, sorted into what the caller must say plainly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KubeErr {
    /// No cluster on this device, or its program is missing.
    NoCluster,
    /// The namespace quota is used up: refused at once, never a hang.
    Quota(String),
    Forbidden(String),
    NotFound(String),
    Timeout,
    Other(String),
}

impl KubeErr {
    pub fn text(&self) -> String {
        match self {
            KubeErr::NoCluster => "no dev cluster is installed on this device (Settings, Linux / dev cluster)".into(),
            KubeErr::Quota(m) => format!("the quota of your namespace is used up, so nothing more can be created until something is deleted: {m}"),
            KubeErr::Forbidden(m) => format!("the cluster refused it: {m}"),
            KubeErr::NotFound(m) => format!("not found in your namespace: {m}"),
            KubeErr::Timeout => "the cluster did not answer in time".into(),
            // kubectl can fail with no text at all (the cluster is still starting after a restart): never answer an empty line
            KubeErr::Other(m) if m.trim().is_empty() => "the cluster answered with an error and no text (it may still be starting after a restart: try again in a minute)".into(),
            KubeErr::Other(m) => m.clone(),
        }
    }

    /// The HTTP status of the answer.
    pub fn status(&self) -> u16 {
        match self {
            KubeErr::NoCluster => 503,
            KubeErr::Quota(_) => 429,
            KubeErr::Forbidden(_) => 403,
            KubeErr::NotFound(_) => 404,
            KubeErr::Timeout => 504,
            KubeErr::Other(_) => 502,
        }
    }
}

/// What one cluster call may be: the core's own identity (only to make or remove a developer namespace, with objects the core made
/// itself) or the service account of one namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    Core,
    Namespace(String),
}

/// The device's way to talk to its cluster for developer namespaces. The real one is [`super::kubereal::KubectlRunner`]; tests use
/// an in-memory cluster. Every method that takes a namespace runs as that namespace's service account.
pub trait KubeRunner {
    fn installed(&self) -> bool;
    /// The Namespace object (labels, phase), if it exists.
    fn namespace(&self, ns: &str) -> Result<Option<Value>, KubeErr>;
    /// Apply objects the CORE made (a namespace and its guard rails). Never called with client data.
    fn apply_core(&self, objects: &[Value]) -> Result<(), KubeErr>;
    fn delete_namespace(&self, ns: &str) -> Result<(), KubeErr>;
    /// Apply checked objects as the namespace's service account; `create_only` fails when one exists. Answers `Kind/name` lines.
    fn apply(&self, ns: &str, objects: &[Value], create_only: bool) -> Result<Vec<String>, KubeErr>;
    fn delete(&self, ns: &str, kind: &str, name: &str) -> Result<String, KubeErr>;
    /// One object (`name` given) or a List of the kind.
    fn get(&self, ns: &str, kind: &str, name: Option<&str>) -> Result<Value, KubeErr>;
    fn logs(&self, ns: &str, target: &str, container: Option<&str>, tail: u32) -> Result<String, KubeErr>;
    fn wait(&self, ns: &str, kind: &str, name: &str, condition: &str, timeout_secs: u32) -> Result<String, KubeErr>;
    /// The folder on the device that backs a volume claim of the namespace (for `kube load`, F-K8S-36). Refused while a pod
    /// mounts the claim, while the claim is not bound, and for a volume that is not a plain folder under the cluster's storage.
    fn pvc_dir(&self, ns: &str, pvc: &str) -> Result<std::path::PathBuf, KubeErr>;
    /// The same folder for READING (a read-only share, F-SHARE-15): refused only while a pod can WRITE the claim (a pod that mounts it
    /// read-only, in the volume or in every container, does not count).
    fn pvc_dir_ro(&self, ns: &str, pvc: &str) -> Result<std::path::PathBuf, KubeErr>;
    /// One object of the namespace read as the CORE (the namespace's service account may not read NetworkPolicies): `None` when it is
    /// not there. Used to read the fence back (KI-6470). A runner that cannot do this says so; it never answers "fine".
    fn core_get(&self, _ns: &str, _kind: &str, _name: &str) -> Result<Option<Value>, KubeErr> {
        Err(KubeErr::Other("this cluster runner cannot read the namespace's fence back".into()))
    }
}

/// The name of the policy that fences a developer namespace.
pub const DEFAULT_DENY: &str = "dev-default-deny";

/// The private ranges the internet rule must keep out.
const PRIVATE_RANGES: [&str; 5] = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16", "100.64.0.0/10"];

/// Is this policy, as the cluster holds it, the fence? `None` when it is; otherwise a plain sentence. KI-6470: a live policy whose
/// `policyTypes` lacks `Egress` lists its egress rules but the cluster does not enforce them, so the pod reaches the home network.
/// Egress may go to exactly three places: the cluster DNS, the namespace itself, and the internet outside the private ranges.
pub fn default_deny_problem(live: &Value) -> Option<String> {
    if live.is_null() {
        return Some("the namespace's default-deny policy is missing".into());
    }
    let types: Vec<&str> = live["spec"]["policyTypes"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    for t in ["Ingress", "Egress"] {
        if !types.contains(&t) {
            return Some(format!("the namespace's default-deny policy does not list {t} in policyTypes, so its {} rules are not enforced", t.to_lowercase()));
        }
    }
    let Some(rules) = live["spec"]["egress"].as_array().filter(|r| !r.is_empty()) else {
        return Some("the namespace's default-deny policy has no egress rule (DNS and the internet would be closed)".into());
    };
    for r in rules {
        if r.get("to").and_then(Value::as_array).is_none_or(|t| t.is_empty()) {
            return Some("the namespace's default-deny policy has an egress rule that allows every destination".into());
        }
    }
    for peer in rules.iter().flat_map(|r| r["to"].as_array().cloned().unwrap_or_default()) {
        let internet = peer["ipBlock"]["cidr"] == "0.0.0.0/0" && PRIVATE_RANGES.iter().all(|c| peer["ipBlock"]["except"].as_array().is_some_and(|e| e.iter().any(|x| x == c)));
        let dns = peer["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"] == "kube-system" && peer["podSelector"]["matchLabels"]["k8s-app"] == "kube-dns";
        let own = peer.as_object().is_some_and(|o| o.len() == 1) && peer["podSelector"] == json!({});
        if !(internet || dns || own) {
            return Some(format!("the namespace's default-deny policy allows egress to {}, which is not the cluster DNS, the namespace or the public internet", peer.to_string().chars().take(120).collect::<String>()));
        }
    }
    None
}

/// The fence of a namespace, as the core makes it (the policy of [`bootstrap`]).
pub fn default_deny_object(ns: &str) -> Value {
    bootstrap(ns, "", "").into_iter().find(|o| o["metadata"]["name"] == DEFAULT_DENY).unwrap_or(Value::Null)
}

/// The quota every developer namespace gets (one build Job of the pilot fits on a 16 CPU, 16 GB device and leaves about 5 GB and 4 CPUs for the system, the core and the model services).
pub fn quota_hard() -> Value {
    json!({
        "requests.cpu": "8", "requests.memory": "8Gi", "limits.cpu": "12", "limits.memory": "10Gi",
        "pods": "20", "persistentvolumeclaims": "6", "requests.storage": "100Gi",
        "count/jobs.batch": "40", "count/deployments.apps": "10", "count/secrets": "30", "count/configmaps": "30"
    })
}

/// The Namespace and everything that fences it in, made by the core (never by the client). `key_id` ties the namespace to the
/// pairing that made it, so a computer that pairs again under the same name never inherits an old namespace.
pub fn bootstrap(ns: &str, computer: &str, key_id: &str) -> Vec<Value> {
    let meta = |kind: &str, api: &str, name: &str| json!({ "apiVersion": api, "kind": kind, "metadata": { "name": name, "namespace": ns, "labels": { "iyakki.dev/managed": "true" } } });
    let mut quota = meta("ResourceQuota", "v1", "dev-quota");
    quota["spec"] = json!({ "hard": quota_hard() });
    let mut limits = meta("LimitRange", "v1", "dev-limits");
    limits["spec"] = json!({ "limits": [{
        "type": "Container",
        "default": { "cpu": "1", "memory": "1Gi" },
        "defaultRequest": { "cpu": "100m", "memory": "128Mi" },
        "max": { "cpu": "12", "memory": "10Gi" }
    }] });
    // one egress rule: the public internet (never the private ranges of this network or the cluster), the cluster DNS and the
    // namespace itself; ingress only from the namespace itself
    let mut net = meta("NetworkPolicy", "networking.k8s.io/v1", DEFAULT_DENY);
    // a toolbox pod (label `iyakki.dev/toolbox`, D-TOOLBOX-MAP-1) is left out: it has its own deny-all policy that the core applies with it
    net["spec"] = json!({
        "podSelector": { "matchExpressions": [{ "key": "iyakki.dev/toolbox", "operator": "DoesNotExist" }] },
        "policyTypes": ["Ingress", "Egress"],
        "ingress": [{ "from": [{ "podSelector": {} }] }],
        "egress": [{ "to": [
            { "ipBlock": { "cidr": "0.0.0.0/0", "except": ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16", "100.64.0.0/10"] } },
            { "namespaceSelector": { "matchLabels": { "kubernetes.io/metadata.name": "kube-system" } }, "podSelector": { "matchLabels": { "k8s-app": "kube-dns" } } },
            { "podSelector": {} }
        ] }]
    });
    let mut sa = meta("ServiceAccount", "v1", SERVICE_ACCOUNT);
    sa["automountServiceAccountToken"] = json!(false);
    let mut role = meta("Role", "rbac.authorization.k8s.io/v1", "dev-role");
    role["rules"] = json!([
        { "apiGroups": [""], "resources": ["pods", "configmaps", "secrets", "persistentvolumeclaims"], "verbs": ["get", "list", "watch", "create", "update", "patch", "delete"] },
        { "apiGroups": [""], "resources": ["pods/log", "events", "resourcequotas"], "verbs": ["get", "list", "watch"] },
        { "apiGroups": ["batch"], "resources": ["jobs"], "verbs": ["get", "list", "watch", "create", "update", "patch", "delete"] },
        { "apiGroups": ["apps"], "resources": ["deployments"], "verbs": ["get", "list", "watch", "create", "update", "patch", "delete"] }
    ]);
    let mut bind = meta("RoleBinding", "rbac.authorization.k8s.io/v1", "dev-binding");
    bind["subjects"] = json!([{ "kind": "ServiceAccount", "name": SERVICE_ACCOUNT, "namespace": ns }]);
    bind["roleRef"] = json!({ "apiGroup": "rbac.authorization.k8s.io", "kind": "Role", "name": "dev-role" });
    let namespace = json!({ "apiVersion": "v1", "kind": "Namespace", "metadata": { "name": ns, "labels": {
        "pod-security.kubernetes.io/enforce": "restricted",
        "pod-security.kubernetes.io/enforce-version": "latest",
        "iyakki.dev/managed": "true",
        "iyakki.dev/computer": computer,
        "iyakki.dev/key": key_id
    } } });
    vec![namespace, quota, limits, net, sa, role, bind]
}

/// Is a Namespace object one that the core made for this very pairing?
pub fn made_for(obj: &Value, computer: &str, key_id: &str) -> bool {
    let l = &obj["metadata"]["labels"];
    l["iyakki.dev/managed"] == "true" && l["iyakki.dev/computer"] == computer && l["iyakki.dev/key"] == key_id
}

/// The first 16 hex characters of the computer's key: what ties a namespace to one pairing.
pub fn key_id(key_hex: &str) -> String {
    key_hex.chars().filter(char::is_ascii_hexdigit).take(16).collect()
}

/// The kinds a developer namespace may hold, with the API version each must have.
pub const KINDS: [(&str, &str); 6] = [("Pod", "v1"), ("ConfigMap", "v1"), ("Secret", "v1"), ("PersistentVolumeClaim", "v1"), ("Job", "batch/v1"), ("Deployment", "apps/v1")];

/// `jobs`, `job`, `po`, `cm`, `pvc`, `deploy/...`: the canonical kind, or None.
pub fn canonical_kind(word: &str) -> Option<&'static str> {
    Some(match word.to_ascii_lowercase().as_str() {
        "pod" | "pods" | "po" => "Pod",
        "configmap" | "configmaps" | "cm" => "ConfigMap",
        "secret" | "secrets" => "Secret",
        "persistentvolumeclaim" | "persistentvolumeclaims" | "pvc" => "PersistentVolumeClaim",
        "job" | "jobs" => "Job",
        "deployment" | "deployments" | "deploy" => "Deployment",
        _ => return None,
    })
}

/// The decoded size in bytes of a base64 value, without decoding it.
pub fn b64_len(s: &str) -> usize {
    let t = s.trim_end_matches('=');
    t.len() * 3 / 4
}

/// Decode base64 (standard alphabet); `None` when it is not valid.
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'\n' | b'\r' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// A Secret as the client may see it: its name, type and the NAMES and SIZES of its keys. Never a value.
pub fn secret_line(item: &Value) -> String {
    let name = item["metadata"]["name"].as_str().unwrap_or("?");
    let ty = item["type"].as_str().unwrap_or("Opaque");
    let mut keys: Vec<String> = Vec::new();
    for (k, v) in item["data"].as_object().into_iter().flatten() {
        keys.push(format!("{k} ({} bytes)", v.as_str().map_or(0, b64_len)));
    }
    for (k, v) in item["stringData"].as_object().into_iter().flatten() {
        keys.push(format!("{k} ({} bytes)", v.as_str().map_or(0, str::len)));
    }
    format!("secret/{name}  {ty}  {}", if keys.is_empty() { "no keys".to_string() } else { keys.join(", ") })
}
