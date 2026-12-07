//! The core's check of a developer computer's manifest (F-K8S-32), run on the DEVICE before anything reaches the cluster.
//!
//! The wire form is JSON (the command line turns YAML into JSON first; a YAML the converter cannot read is refused there, and
//! whatever arrives here is parsed by one JSON parser, so what is checked is exactly what is applied). The check is on the parsed
//! structure, not on lines:
//!
//! * only `Pod`, `ConfigMap`, `Secret`, `PersistentVolumeClaim` (API `v1`), `Job` (`batch/v1`) and `Deployment` (`apps/v1`); every other
//!   kind (Namespace, ClusterRole, ClusterRoleBinding, NetworkPolicy, Service, ...) is refused by name;
//! * `metadata.namespace` is set to the computer's namespace; any other value is refused;
//! * refused wherever they appear in an object: `hostPath`, `hostNetwork`, `hostPID`, `hostIPC`, `privileged`, `hostPort`, `nodeName`,
//!   `tolerations`, `affinity`, `priorityClassName`, `runtimeClassName`, `schedulerName`, `seLinuxOptions`, `windowsOptions`,
//!   `sysctls`, `procMount`, `ephemeralContainers`, `ownerReferences`, `finalizers`, `runAsUser: 0`, `runAsNonRoot: false`,
//!   an `Unconfined` seccomp profile, capabilities beyond `NET_BIND_SERVICE`, a service account other than the default one;
//! * volumes only `emptyDir`, `configMap`, `secret`, `persistentVolumeClaim`, `downwardAPI`;
//! * every container (and init container) needs a name and an image;
//! * rewritten to the `restricted` profile when absent: `automountServiceAccountToken: false`, pod `runAsNonRoot: true`, seccomp
//!   `RuntimeDefault`, container `allowPrivilegeEscalation: false` and `capabilities.drop: [ALL]`; each change is listed;
//! * Secret types only `Opaque`, `kubernetes.io/dockerconfigjson`, `basic-auth`, `ssh-auth`, `tls` (no service-account tokens).
//!
//! No message repeats a value of the manifest (a Secret's data never appears in an answer or in the audit log).

use serde_json::{json, Value};

use super::kubedev::{dns_label, KINDS};

/// The most bytes of a manifest and the most objects in it.
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_OBJECTS: usize = 40;

/// What passed: the objects to apply (rewritten), `Kind/name` of each, and what was changed for the person.
#[derive(Clone, Debug, Default)]
pub struct Checked {
    pub objects: Vec<Value>,
    pub names: Vec<String>,
    pub notes: Vec<String>,
}

/// Keys that are refused wherever they appear (the value does not matter).
const NEVER: [&str; 17] = [
    "hostPath", "hostPort", "nodeName", "tolerations", "affinity", "priorityClassName", "runtimeClassName", "schedulerName", "seLinuxOptions", "windowsOptions", "sysctls", "procMount", "ephemeralContainers", "ownerReferences", "finalizers", "hostUsers",
    "externalIPs",
];
/// Keys that must be absent or `false`.
const FALSE_ONLY: [&str; 5] = ["hostNetwork", "hostPID", "hostIPC", "privileged", "allowPrivilegeEscalation"];
const SECRET_TYPES: [&str; 5] = ["Opaque", "kubernetes.io/dockerconfigjson", "kubernetes.io/basic-auth", "kubernetes.io/ssh-auth", "kubernetes.io/tls"];
const VOLUME_KINDS: [&str; 5] = ["emptyDir", "configMap", "secret", "persistentVolumeClaim", "downwardAPI"];

/// An object name: DNS-1123 label (lowercase letters, digits, `-`), up to 63 characters.
fn name_ok(s: &str) -> bool {
    dns_label(s)
}

fn kinds_text() -> &'static str {
    "Job, Deployment, Pod, ConfigMap, PersistentVolumeClaim and Secret"
}

/// Parse the wire manifest into the list of objects (one object, an array, or a `List`).
pub fn parse(text: &str) -> Result<Vec<Value>, String> {
    if text.len() > MAX_BYTES {
        return Err(format!("the manifest is at most {} KiB", MAX_BYTES / 1024));
    }
    if text.trim().is_empty() {
        return Err("the manifest is empty".into());
    }
    let v: Value = serde_json::from_str(text).map_err(|e| format!("the manifest is not JSON ({}): the command line converts YAML; give it simple block YAML or JSON", e.classify_text()))?;
    let mut out = Vec::new();
    match v {
        Value::Array(a) => out.extend(a),
        Value::Object(ref o) if o.get("kind").and_then(Value::as_str) == Some("List") => {
            if let Some(items) = o.get("items").and_then(Value::as_array) {
                out.extend(items.iter().cloned());
            }
        }
        Value::Object(_) => out.push(v),
        _ => return Err("the manifest is an object, a list of objects or a List".into()),
    }
    if out.is_empty() {
        return Err("the manifest holds no object".into());
    }
    if out.len() > MAX_OBJECTS {
        return Err(format!("at most {MAX_OBJECTS} objects in one manifest"));
    }
    Ok(out)
}

trait ErrText {
    fn classify_text(&self) -> &'static str;
}
impl ErrText for serde_json::Error {
    fn classify_text(&self) -> &'static str {
        match self.classify() {
            serde_json::error::Category::Eof => "it ends too early",
            serde_json::error::Category::Syntax => "syntax error",
            serde_json::error::Category::Data => "wrong shape",
            serde_json::error::Category::Io => "unreadable",
        }
    }
}

/// Check and rewrite a manifest for the namespace `ns`.
pub fn check(ns: &str, text: &str) -> Result<Checked, String> {
    let objects = parse(text)?;
    let mut done = Checked::default();
    for mut o in objects {
        let label = check_object(ns, &mut o, &mut done.notes)?;
        done.names.push(label);
        done.objects.push(o);
    }
    Ok(done)
}

fn check_object(ns: &str, o: &mut Value, notes: &mut Vec<String>) -> Result<String, String> {
    let Some(map) = o.as_object() else { return Err("every object in the manifest is a map with kind, apiVersion, metadata and a body".into()) };
    let kind = map.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
    if kind.is_empty() {
        return Err("an object has no kind".into());
    }
    let Some((_, api)) = KINDS.iter().find(|(k, _)| *k == kind) else {
        let shown: String = kind.chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect();
        let extra = if is_cluster_wide(&kind) { " Cluster-wide kinds are never allowed." } else { "" };
        return Err(format!("{shown} is not allowed in a developer namespace: only {} are.{extra}", kinds_text()));
    };
    let api_given = map.get("apiVersion").and_then(Value::as_str).unwrap_or("");
    if api_given != *api {
        return Err(format!("{kind} must have apiVersion {api}"));
    }
    let name = o["metadata"]["name"].as_str().unwrap_or("").to_string();
    if !name_ok(&name) {
        return Err(format!("a {kind} needs metadata.name: lowercase letters, digits and -, 1 to 63 characters (generateName is not used)"));
    }
    match &o["metadata"]["namespace"] {
        Value::Null => {}
        Value::String(s) if s == ns => {}
        Value::String(s) => {
            let shown: String = s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(63).collect();
            return Err(format!("{kind}/{name} names the namespace {shown:?}: your objects live in {ns} only"));
        }
        _ => return Err(format!("{kind}/{name}: metadata.namespace must be text")),
    }
    o["metadata"]["namespace"] = json!(ns);
    scan(o, &format!("{kind}/{name}"), matches!(kind.as_str(), "ConfigMap" | "Secret"))?;
    match kind.as_str() {
        "Secret" => {
            let ty = o["type"].as_str().unwrap_or("Opaque");
            if !SECRET_TYPES.contains(&ty) {
                return Err(format!("Secret/{name}: this type of Secret is not allowed (Opaque, dockerconfigjson, basic-auth, ssh-auth or tls)"));
            }
        }
        "Pod" => pod_spec(&format!("Pod/{name}"), o.pointer_mut("/spec"), notes)?,
        "Job" | "Deployment" => pod_spec(&format!("{kind}/{name}"), o.pointer_mut("/spec/template/spec"), notes)?,
        _ => {}
    }
    Ok(format!("{kind}/{name}"))
}

fn is_cluster_wide(kind: &str) -> bool {
    kind.starts_with("Cluster") || matches!(kind, "Namespace" | "Node" | "PersistentVolume" | "StorageClass" | "CustomResourceDefinition" | "PriorityClass" | "RuntimeClass" | "IngressClass")
}

/// Refuse the dangerous keys anywhere in the object.
fn scan(v: &Value, what: &str, top: bool) -> Result<(), String> {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                // the data of a ConfigMap or Secret is only data: its key names mean nothing to the cluster
                if top && matches!(k.as_str(), "data" | "binaryData" | "stringData") {
                    continue;
                }
                if NEVER.contains(&k.as_str()) {
                    return Err(format!("{what}: {k} is not allowed in a developer namespace"));
                }
                if FALSE_ONLY.contains(&k.as_str()) && *x != Value::Bool(false) {
                    return Err(format!("{what}: {k} must be false or left out"));
                }
                match k.as_str() {
                    "runAsUser" | "runAsGroup" if x.as_i64() == Some(0) => return Err(format!("{what}: {k}: 0 (root) is not allowed")),
                    "runAsNonRoot" if *x != Value::Bool(true) => return Err(format!("{what}: runAsNonRoot must be true or left out")),
                    "serviceAccountName" | "serviceAccount" if !matches!(x.as_str(), Some("default")) => return Err(format!("{what}: {k} must be default or left out")),
                    "seccompProfile" if !matches!(x["type"].as_str(), Some("RuntimeDefault" | "Localhost")) => return Err(format!("{what}: the seccomp profile must be RuntimeDefault")),
                    "capabilities" => {
                        let bad = x["add"].as_array().into_iter().flatten().any(|c| c.as_str() != Some("NET_BIND_SERVICE")) || (!x["add"].is_null() && !x["add"].is_array());
                        if bad {
                            return Err(format!("{what}: capabilities beyond NET_BIND_SERVICE are not allowed (the restricted profile)"));
                        }
                    }
                    "volumes" => {
                        // look inside first, so a hostPath is named as such
                        scan(x, what, false)?;
                        for vol in x.as_array().into_iter().flatten() {
                            let extra: Vec<&String> = vol.as_object().into_iter().flat_map(|m| m.keys()).filter(|k| *k != "name" && !VOLUME_KINDS.contains(&k.as_str())).collect();
                            if !extra.is_empty() {
                                return Err(format!("{what}: this kind of volume is not allowed (emptyDir, configMap, secret, persistentVolumeClaim, downwardAPI)"));
                            }
                        }
                    }
                    _ => {}
                }
                scan(x, what, false)?;
            }
            Ok(())
        }
        Value::Array(a) => a.iter().try_for_each(|x| scan(x, what, false)),
        _ => Ok(()),
    }
}

/// Containers need an image; the restricted profile is filled in where it is missing.
fn pod_spec(what: &str, spec: Option<&mut Value>, notes: &mut Vec<String>) -> Result<(), String> {
    let Some(spec) = spec.filter(|s| s.is_object()) else { return Err(format!("{what} has no pod spec (containers with an image)")) };
    let mut count = 0;
    for list in ["containers", "initContainers"] {
        let Some(items) = spec.get_mut(list) else { continue };
        let Some(items) = items.as_array_mut() else { return Err(format!("{what}: {list} must be a list")) };
        for c in items {
            let cname = c["name"].as_str().unwrap_or("").to_string();
            if !name_ok(&cname) {
                return Err(format!("{what}: every container needs a name (lowercase letters, digits, -)"));
            }
            let image = c["image"].as_str().unwrap_or("");
            if image.is_empty() || image.starts_with('-') || image.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
                return Err(format!("{what}: container {cname} has no usable image"));
            }
            if list == "containers" {
                count += 1;
            }
            if !c["securityContext"].is_object() {
                c["securityContext"] = json!({});
            }
            let sc = &mut c["securityContext"];
            if sc.get("allowPrivilegeEscalation").is_none() {
                sc["allowPrivilegeEscalation"] = json!(false);
                notes.push(format!("{what}/{cname}: allowPrivilegeEscalation set to false"));
            }
            let drops_all = sc["capabilities"]["drop"].as_array().is_some_and(|d| d.iter().any(|x| x == "ALL"));
            if !drops_all {
                if !sc["capabilities"].is_object() {
                    sc["capabilities"] = json!({});
                }
                sc["capabilities"]["drop"] = json!(["ALL"]);
                notes.push(format!("{what}/{cname}: capabilities drop ALL added"));
            }
        }
    }
    if count == 0 {
        return Err(format!("{what} has no container: a pod spec needs at least one container with an image"));
    }
    if spec.get("automountServiceAccountToken") != Some(&Value::Bool(false)) {
        spec["automountServiceAccountToken"] = json!(false);
        notes.push(format!("{what}: automountServiceAccountToken set to false (the pod gets no cluster token)"));
    }
    if !spec["securityContext"].is_object() {
        spec["securityContext"] = json!({});
    }
    let psc = &mut spec["securityContext"];
    if psc.get("runAsNonRoot").is_none() {
        psc["runAsNonRoot"] = json!(true);
        notes.push(format!("{what}: runAsNonRoot set to true (give the image a non-root user with runAsUser)"));
    }
    if psc.get("seccompProfile").is_none() {
        psc["seccompProfile"] = json!({ "type": "RuntimeDefault" });
        notes.push(format!("{what}: seccompProfile RuntimeDefault added"));
    }
    Ok(())
}
