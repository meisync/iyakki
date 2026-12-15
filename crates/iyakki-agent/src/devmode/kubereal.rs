//! The real [`KubeRunner`]: the device's managed `kubectl` (the core's own kubeconfig, root-only, never sent anywhere), with every
//! call for a namespace made as that namespace's service account (`--as=system:serviceaccount:<ns>:dev`), so the cluster itself
//! enforces the Role even if a check of the core were wrong. Objects are applied server-side, so no copy of a Secret's values is
//! kept in a `last-applied-configuration` annotation. Manifests go through a private temporary file that is removed at once.
//!
//! Not yet run against a real cluster (F-K8S-34); the argument lists are tested.

use std::path::PathBuf;

use serde_json::{json, Value};

use super::kube::{KubeOut, Kubectl};
use super::kubedev::{dns_label, KubeErr, KubeRunner, SERVICE_ACCOUNT};

/// One `kubectl` call lasts 20 s (the device's cap), so a `wait` is done in slices of at most this.
pub const WAIT_SLICE: u32 = 15;

pub struct KubectlRunner<'a> {
    pub k: &'a dyn Kubectl,
    /// A private folder for the manifest files.
    pub tmp: PathBuf,
}

/// `--as=system:serviceaccount:NS:dev`
pub fn as_arg(ns: &str) -> String {
    format!("--as=system:serviceaccount:{ns}:{SERVICE_ACCOUNT}")
}

fn classify(o: KubeOut) -> Result<String, KubeErr> {
    if o.missing {
        return Err(KubeErr::NoCluster);
    }
    if o.timed_out {
        return Err(KubeErr::Timeout);
    }
    // a lost status is not a failure by itself (the core, as process 1, reaps children): the output is complete and kubectl printed no error (KI-3908: every
    // read of the cluster as the core, and so every `kube load`, was refused with the object itself as the "error")
    if o.code == Some(0) || (o.status_lost && o.stderr.trim().is_empty()) {
        return Ok(o.stdout);
    }
    // kubectl may put its words on stdout, or say nothing at all: never lose them, and say what the exit was
    let said = if o.stderr.trim().is_empty() { o.stdout.trim() } else { o.stderr.trim() };
    let mut msg: String = super::debug::scrub(said).chars().take(300).collect();
    if msg.trim().is_empty() {
        msg = format!("kubectl ended with {} and printed nothing", o.code.map_or("a signal".to_string(), |c| format!("exit code {c}")));
    }
    let low = msg.to_ascii_lowercase();
    Err(if low.contains("timed out waiting") {
        KubeErr::Timeout
    } else if low.contains("exceeded quota") || low.contains("exceeds the maximum") && low.contains("limitrange") {
        KubeErr::Quota(msg)
    } else if low.contains("notfound") || low.contains("not found") {
        KubeErr::NotFound(msg)
    } else if low.contains("forbidden") {
        KubeErr::Forbidden(msg)
    } else {
        // the exit status is part of an unclassified answer: kubectl's words alone (KI-3908: the object itself came back with a non-zero exit) do not say why
        let exit = o.code.map_or("ended by a signal".to_string(), |c| format!("exit code {c}"));
        KubeErr::Other(format!("{msg} [kubectl {exit}; stderr {} bytes, stdout {} bytes]", o.stderr.len(), o.stdout.len()))
    })
}

impl KubectlRunner<'_> {
    fn run(&self, args: Vec<String>) -> Result<String, KubeErr> {
        // an unclassified error says which call it came from (`get persistentvolumeclaim src`), never its flags or the identity
        let what: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with('-')).take(3).collect();
        classify(self.k.run(&args)).map_err(|e| match e {
            KubeErr::Other(m) => KubeErr::Other(format!("kubectl {}: {m}", what.join(" "))),
            other => other,
        })
    }

    fn with_file(&self, objects: &[Value], f: &dyn Fn(&str) -> Vec<String>) -> Result<String, KubeErr> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.tmp).map_err(|e| KubeErr::Other(format!("no room for the manifest: {e}")))?;
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = self.tmp.join(format!("m{}-{}.json", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let list = json!({ "apiVersion": "v1", "kind": "List", "items": objects });
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .and_then(|mut h| h.write_all(list.to_string().as_bytes()))
            .map_err(|e| KubeErr::Other(format!("no room for the manifest: {e}")))?;
        let r = self.run(f(&path.display().to_string()));
        let _ = std::fs::remove_file(&path);
        r
    }
}

fn guard(name: &str) -> Result<(), KubeErr> {
    if dns_label(name) { Ok(()) } else { Err(KubeErr::Other("a name is lowercase letters, digits and -".into())) }
}

impl KubeRunner for KubectlRunner<'_> {
    fn installed(&self) -> bool {
        self.k.installed()
    }

    fn namespace(&self, ns: &str) -> Result<Option<Value>, KubeErr> {
        guard(ns)?;
        match self.run(vec!["get".into(), "namespace".into(), ns.into(), "-o".into(), "json".into()]) {
            Ok(t) => serde_json::from_str(&t).map(Some).map_err(|_| KubeErr::Other("the cluster's answer could not be read".into())),
            Err(KubeErr::NotFound(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn apply_core(&self, objects: &[Value]) -> Result<(), KubeErr> {
        self.with_file(objects, &|p| vec!["apply".into(), "--server-side".into(), "--force-conflicts".into(), "--field-manager=iyakki-core".into(), "-f".into(), p.into()]).map(|_| ())
    }

    fn core_get(&self, ns: &str, kind: &str, name: &str) -> Result<Option<Value>, KubeErr> {
        guard(ns)?;
        guard(name)?;
        match self.run(vec!["-n".into(), ns.into(), "get".into(), kind.to_ascii_lowercase(), name.into(), "-o".into(), "json".into()]) {
            Ok(t) => serde_json::from_str(&t).map(Some).map_err(|_| KubeErr::Other("the cluster's answer could not be read".into())),
            Err(KubeErr::NotFound(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn delete_namespace(&self, ns: &str) -> Result<(), KubeErr> {
        guard(ns)?;
        self.run(vec!["delete".into(), "namespace".into(), ns.into(), "--wait=false".into(), "--ignore-not-found".into()]).map(|_| ())
    }

    fn apply(&self, ns: &str, objects: &[Value], create_only: bool) -> Result<Vec<String>, KubeErr> {
        guard(ns)?;
        let ns = ns.to_string();
        let out = self.with_file(objects, &|p| {
            let mut a = vec![as_arg(&ns), "-n".into(), ns.clone()];
            if create_only {
                a.extend(["create".into(), "-f".into(), p.into(), "-o".into(), "name".into()]);
            } else {
                a.extend(["apply".into(), "--server-side".into(), "--force-conflicts".into(), "--field-manager=iyakki-dev".into(), "-f".into(), p.into(), "-o".into(), "name".into()]);
            }
            a
        })?;
        Ok(out.lines().map(str::to_string).collect())
    }

    fn delete(&self, ns: &str, kind: &str, name: &str) -> Result<String, KubeErr> {
        guard(ns)?;
        guard(name)?;
        self.run(vec![as_arg(ns), "-n".into(), ns.into(), "delete".into(), kind.to_ascii_lowercase(), name.into(), "--wait=false".into(), "-o".into(), "name".into()]).map(|t| t.trim().to_string())
    }

    fn get(&self, ns: &str, kind: &str, name: Option<&str>) -> Result<Value, KubeErr> {
        guard(ns)?;
        let mut a = vec![as_arg(ns), "-n".into(), ns.into(), "get".into(), kind.to_ascii_lowercase()];
        if let Some(n) = name {
            guard(n)?;
            a.push(n.into());
        }
        a.extend(["-o".into(), "json".into()]);
        let t = self.run(a)?;
        serde_json::from_str(&t).map_err(|_| KubeErr::Other("the cluster's answer could not be read".into()))
    }

    fn logs(&self, ns: &str, target: &str, container: Option<&str>, tail: u32) -> Result<String, KubeErr> {
        guard(ns)?;
        let mut a = vec![as_arg(ns), "-n".into(), ns.into(), "logs".into(), target.into(), format!("--tail={tail}"), format!("--limit-bytes={}", super::kube::MAX_OUT - 4096)];
        if let Some(c) = container {
            guard(c)?;
            a.push(format!("--container={c}"));
        }
        self.run(a)
    }

    fn wait(&self, ns: &str, kind: &str, name: &str, condition: &str, timeout_secs: u32) -> Result<String, KubeErr> {
        guard(ns)?;
        guard(name)?;
        let slice = timeout_secs.clamp(1, WAIT_SLICE);
        self.run(vec![as_arg(ns), "-n".into(), ns.into(), "wait".into(), format!("{}/{name}", kind.to_ascii_lowercase()), format!("--for={condition}"), format!("--timeout={slice}s")]).map(|t| t.trim().to_string())
    }

    fn pvc_dir(&self, ns: &str, pvc: &str) -> Result<PathBuf, KubeErr> {
        self.volume_dir(ns, pvc, false)
    }

    fn pvc_dir_ro(&self, ns: &str, pvc: &str) -> Result<PathBuf, KubeErr> {
        self.volume_dir(ns, pvc, true)
    }
}

/// Does this pod mount the claim so that it can write? (`readOnly` on the volume, or on every mount of it, makes it read-only.)
fn writes_claim(pod: &Value, pvc: &str) -> bool {
    let vols: Vec<&str> = pod["spec"]["volumes"].as_array().into_iter().flatten().filter(|v| v["persistentVolumeClaim"]["claimName"] == pvc && v["persistentVolumeClaim"]["readOnly"] != true).filter_map(|v| v["name"].as_str()).collect();
    ["containers", "initContainers", "ephemeralContainers"].iter().any(|k| {
        pod["spec"][k].as_array().into_iter().flatten().any(|c| c["volumeMounts"].as_array().into_iter().flatten().any(|m| m["readOnly"] != true && m["name"].as_str().is_some_and(|n| vols.contains(&n))))
    })
}

impl KubectlRunner<'_> {
    fn volume_dir(&self, ns: &str, pvc: &str, readers_ok: bool) -> Result<PathBuf, KubeErr> {
        guard(ns)?;
        guard(pvc)?;
        let claim = self.get(ns, "PersistentVolumeClaim", Some(pvc))?;
        let Some(vol) = claim["spec"]["volumeName"].as_str().filter(|v| dns_label(v)) else {
            return Err(KubeErr::Other("the claim has no volume yet (the cluster makes it when a pod first mounts the claim): run a pod that mounts it, delete that pod, then load".into()));
        };
        for pod in self.get(ns, "Pod", None)?["items"].as_array().into_iter().flatten() {
            let done = matches!(pod["status"]["phase"].as_str(), Some("Succeeded") | Some("Failed")) && pod["metadata"]["deletionTimestamp"].is_null();
            let mounts = pod["spec"]["volumes"].as_array().into_iter().flatten().any(|v| v["persistentVolumeClaim"]["claimName"] == pvc);
            if mounts && !done && readers_ok {
                if writes_claim(pod, pvc) {
                    return Err(KubeErr::Other(format!("the pod {} can write the claim {pvc}: a share is read-only and runs only while no pod writes the volume (it starts again when you ask once that pod is gone)", pod["metadata"]["name"].as_str().unwrap_or("?"))));
                }
            } else if mounts && !done {
                return Err(KubeErr::Other(format!("the pod {} still mounts the claim {pvc}: delete it first (a load never runs under a pod that can write to the folder)", pod["metadata"]["name"].as_str().unwrap_or("?"))));
            }
        }
        // the volume itself is cluster-wide: read as the core, and only after the claim named it
        let pv: Value = serde_json::from_str(&self.run(vec!["get".into(), "pv".into(), vol.into(), "-o".into(), "json".into()])?).map_err(|_| KubeErr::Other("the cluster's answer could not be read".into()))?;
        if pv["spec"]["claimRef"]["namespace"] != ns || pv["spec"]["claimRef"]["name"] != pvc {
            return Err(KubeErr::Forbidden("that volume belongs to another claim".into()));
        }
        let path = pv["spec"]["local"]["path"].as_str().or_else(|| pv["spec"]["hostPath"]["path"].as_str()).unwrap_or("");
        // the stock k3s folder and the one this device's cluster uses; the volume must also come from the local-path provisioner
        // and the storage folder of the compressed build volume (F-SDK-7413), which the core points the cluster's local-path storage at once it is made
        let compressed = format!("{}/{}/", iyakki_buildvol::MOUNT, iyakki_buildvol::STORAGE_DIR);
        const STORAGE: [&str; 2] = ["/var/lib/rancher/k3s/storage/", "/var/lib/iyakki/k3s-dev/data/storage/"];
        let by_local_path = pv["metadata"]["annotations"]["pv.kubernetes.io/provisioned-by"] == "rancher.io/local-path";
        if !by_local_path || !(STORAGE.iter().any(|s| path.starts_with(s)) || path.starts_with(compressed.as_str())) || path.split('/').any(|p| p == ".." || p == ".") || path.contains('\0') {
            return Err(KubeErr::Other("the volume is not a plain folder under the cluster's own storage (the local-path class): it cannot be loaded".into()));
        }
        Ok(PathBuf::from(path))
    }
}
