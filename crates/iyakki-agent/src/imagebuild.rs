//! An on-device image builder (F-LINAPP-15; docs/BUILD-YOUR-OWN-IMAGE-APP.md). The IYAKKI image ships no buildah, podman or docker, so a
//! build runs as a JOB IN THE DEV CLUSTER: the workspace folder is packed into a ConfigMap, a builder image runs `buildah bud` and
//! `buildah push` to the in-cluster registry, the job prints the digest, and the result is an image app file (`<data>/image-apps/<id>.json`)
//! pinned by that digest. Nothing here talks to a cluster by itself: [`build`] takes a [`Kube`] runner and the tests give a fake one.
//!
//! * The builder image is NOT chosen here: it must be pinned by digest and given by the caller (the owner picks and tests one, KI-851).
//! * What leaves the folder: files that look like secrets (`.env*`, keys, `id_*`), `.git`, `node_modules` and `target` are left out and
//!   reported; a link is never followed; the whole context is at most [`MAX_CONTEXT`] bytes (a ConfigMap holds under 1 MiB).
//! * The job has no service-account token, a wall-clock limit, resource limits and removes itself; the objects are deleted after the build
//!   whatever happened. Building asks the person first (the chat tool), because it pulls base images from the internet and runs their commands.

use std::path::Path;

use serde_json::{json, Value};

use crate::k8s::Kube;
use crate::ocipush::tar_entry;

pub const NAMESPACE: &str = "iyakki-build";
/// What one build context may weigh (uncompressed tar). It travels in parts of [`PART_BYTES`], one ConfigMap each.
pub const MAX_CONTEXT: usize = 6 * 1024 * 1024;
/// One part of the context: its base64 form stays well under the 1 MiB object limit of a ConfigMap. The objects are applied server-side,
/// so no last-applied annotation copies the data (that annotation is limited to 256 KiB: the HP refused the RealTimeChat build on
/// 2026-12-19 when the client-side apply put it there).
pub const PART_BYTES: usize = 512 * 1024;
/// Where the build pod pushes: the registry's own Service (`localhost` inside the pod is the pod itself); nodes pull the loopback address.
pub const PUSH_REGISTRY: &str = "registry.iyakki-registry.svc.cluster.local:5000";
pub const MAX_FILES: usize = 400;
/// The line the job prints with the image digest.
pub const DIGEST_MARK: &str = "IYAKKI-DIGEST=";

#[derive(Clone, Debug)]
pub struct BuildSpec {
    /// The repository name in the registry (`my-notes`): lower-case letters, digits, `-`, `_`, `.`.
    pub repo: String,
    pub tag: String,
    /// The Containerfile or Dockerfile inside the folder.
    pub dockerfile: String,
    /// The builder image, pinned by digest (`quay.io/buildah/stable@sha256:...`).
    pub builder_image: String,
    /// The in-cluster registry (`localhost:30500`).
    pub registry: String,
}

/// The folder as one tar.
#[derive(Debug)]
pub struct Context {
    pub tar: Vec<u8>,
    pub files: usize,
    pub bytes: usize,
    /// Left out, with the reason in the name's neighbour: `.env (looks like a secret)`.
    pub skipped: Vec<String>,
}

fn skip_reason(rel: &str, name: &str) -> Option<&'static str> {
    let l = name.to_ascii_lowercase();
    if matches!(l.as_str(), ".git" | "node_modules" | "target" | ".iyakki" | "__pycache__") {
        return Some("not part of a build");
    }
    if l == ".env" || l.starts_with(".env.") || l.ends_with(".pem") || l.ends_with(".key") || l.starts_with("id_rsa") || l.starts_with("id_ed25519") || l == ".netrc" || l.ends_with(".p12") || rel.contains("/.ssh/") {
        return Some("looks like a secret");
    }
    None
}

fn walk(base: &Path, rel: &str, out: &mut Vec<(String, std::path::PathBuf)>, skipped: &mut Vec<String>) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(base.join(rel)).map_err(|e| format!("{}: {e}", base.join(rel).display()))?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let r = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if let Some(why) = skip_reason(&r, &name) {
            skipped.push(format!("{r} ({why})"));
            continue;
        }
        let t = e.file_type().map_err(|e| e.to_string())?;
        if t.is_dir() {
            walk(base, &r, out, skipped)?;
        } else if t.is_file() {
            out.push((r, e.path()));
        } else {
            skipped.push(format!("{r} (a link or special file)"));
        }
    }
    Ok(())
}

/// Pack the folder. Refused when it is too big, has too many files, holds a name the archive cannot carry, or has no `dockerfile`.
pub fn package_context(dir: &Path, dockerfile: &str) -> Result<Context, String> {
    if dockerfile.is_empty() || dockerfile.starts_with('/') || dockerfile.split('/').any(|p| p == ".." || p.is_empty()) {
        return Err("the Dockerfile name is a path inside the folder".into());
    }
    let (mut files, mut skipped) = (vec![], vec![]);
    walk(dir, "", &mut files, &mut skipped)?;
    if !files.iter().any(|(r, _)| r == dockerfile) {
        return Err(format!("the folder has no {dockerfile}"));
    }
    if files.len() > MAX_FILES {
        return Err(format!("{} files: a build context holds at most {MAX_FILES} (put the rest in .dockerignore-style folders such as node_modules, which are left out)", files.len()));
    }
    let mut tar = Vec::new();
    let mut bytes = 0usize;
    for (rel, p) in &files {
        if rel.len() > 99 {
            return Err(format!("the path {rel} is longer than 99 characters"));
        }
        let data = std::fs::read(p).map_err(|e| format!("{rel}: {e}"))?;
        bytes += data.len();
        if bytes > MAX_CONTEXT {
            return Err(format!("the files add up to more than {} KB: a build context here is at most that (images that need more are built elsewhere)", MAX_CONTEXT / 1024));
        }
        tar.extend_from_slice(&tar_entry(rel, 0o644, &data));
    }
    tar.extend_from_slice(&[0u8; 1024]);
    Ok(Context { tar, files: files.len(), bytes, skipped })
}

fn name_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 63 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')) && !s.starts_with(['-', '_', '.'])
}

fn tag_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 63 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) && !s.starts_with(['-', '.'])
}

pub fn validate(spec: &BuildSpec) -> Result<(), String> {
    if !name_ok(&spec.repo) {
        return Err("the image name is lower-case letters, digits, - _ and .".into());
    }
    if !tag_ok(&spec.tag) {
        return Err("the tag is letters, digits, - _ and .".into());
    }
    crate::imageapps::validate_image_ref(&spec.builder_image).map_err(|e| format!("the builder image: {e}"))?;
    if !spec.builder_image.contains("@sha256:") || spec.builder_image.contains("@sha256:0000000000000000000000000000000000000000000000000000000000000000") {
        return Err("the builder image is not pinned by a real digest".into());
    }
    let (host, port) = spec.registry.rsplit_once(':').ok_or("the registry is host:port")?;
    if !(host == "localhost" || host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')) || port.parse::<u16>().is_err() {
        return Err("the registry is host:port".into());
    }
    if spec.dockerfile.contains(|c: char| c.is_whitespace() || c == '\'' || c == '"' || c == '$' || c == '`' || c == ';') {
        return Err("the Dockerfile name has a character a shell would read".into());
    }
    Ok(())
}

/// The ConfigMap with the context and the Job that builds it. `id` is a short unique word of this build (lower-case letters and digits).
pub fn manifests(spec: &BuildSpec, ctx: &Context, id: &str) -> Result<String, String> {
    validate(spec)?;
    if id.is_empty() || id.len() > 24 || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return Err("a build id is lower-case letters and digits".into());
    }
    let target = format!("{}/{}:{}", spec.registry, spec.repo, spec.tag);
    // the loopback registry of the node is reached from the pod through its Service; any other registry as given
    let push = match spec.registry.strip_prefix("localhost:").or_else(|| spec.registry.strip_prefix("127.0.0.1:")) {
        Some(_) => format!("{PUSH_REGISTRY}/{}:{}", spec.repo, spec.tag),
        None => target.clone(),
    };
    // every value that reaches the shell passed `validate`; the script itself is fixed text
    let script = format!(
        "set -eu; mkdir -p /work && cd /work && cat /ctx/part-* > /tmp/context.tar && tar -xf /tmp/context.tar && rm -f /tmp/context.tar && buildah --storage-driver vfs bud --isolation chroot -f '{df}' -t '{target}' . && buildah --storage-driver vfs push --tls-verify=false --digestfile /tmp/digest '{target}' 'docker://{push}' && echo {mark}$(cat /tmp/digest)",
        df = spec.dockerfile,
        mark = DIGEST_MARK
    );
    let parts: Vec<&[u8]> = if ctx.tar.is_empty() { vec![&[][..]] } else { ctx.tar.chunks(PART_BYTES).collect() };
    let cms: Vec<Value> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            json!({
                "apiVersion": "v1", "kind": "ConfigMap",
                "metadata": {"name": format!("build-{id}-ctx-{i}"), "namespace": NAMESPACE, "labels": {"app.kubernetes.io/managed-by": "iyakki", "iyakki.dev/build": id}},
                "binaryData": {format!("part-{i:03}"): crate::story::base64_encode(p)}
            })
        })
        .collect();
    let sources: Vec<Value> = (0..cms.len()).map(|i| json!({"configMap": {"name": format!("build-{id}-ctx-{i}")}})).collect();
    let job = json!({
        "apiVersion": "batch/v1", "kind": "Job",
        "metadata": {"name": format!("build-{id}"), "namespace": NAMESPACE, "labels": {"app.kubernetes.io/managed-by": "iyakki", "iyakki.dev/build": id}},
        "spec": {
            "backoffLimit": 0, "activeDeadlineSeconds": 900, "ttlSecondsAfterFinished": 300,
            "template": {
                "metadata": {"labels": {"iyakki.dev/build": id}},
                "spec": {
                    "restartPolicy": "Never", "automountServiceAccountToken": false,
                    "containers": [{
                        "name": "builder", "image": spec.builder_image, "command": ["sh", "-c", script],
                        "securityContext": {"allowPrivilegeEscalation": false, "capabilities": {"drop": ["ALL"], "add": ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETUID", "SETGID", "SETFCAP", "KILL"]}},
                        "resources": {"requests": {"cpu": "200m", "memory": "256Mi"}, "limits": {"cpu": "2", "memory": "2Gi", "ephemeral-storage": "4Gi"}},
                        "volumeMounts": [{"name": "ctx", "mountPath": "/ctx", "readOnly": true}]
                    }],
                    "volumes": [{"name": "ctx", "projected": {"sources": sources}}]
                }
            }
        }
    });
    let ns = json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": NAMESPACE, "labels": {"app.kubernetes.io/managed-by": "iyakki"}}});
    let mut all = vec![ns];
    all.extend(cms);
    all.push(job);
    Ok(all.iter().map(|v| serde_json::to_string_pretty(v).unwrap_or_default()).collect::<Vec<_>>().join("\n---\n"))
}

/// What the person and the model read after a build: the image app, and the pinned image name a cluster manifest uses.
pub fn built_sentence(title: &str, built: &Built) -> String {
    format!("Built {title}: {img}. It is now in Linux apps -> Image apps (Run starts it there). To run it in the cluster instead, put image: {img} in the Deployment of a manifest and apply it with k8s_apply (imagePullPolicy IfNotPresent); the nodes pull it from this computer's registry.", img = built.image)
}

/// The digest the job printed (`IYAKKI-DIGEST=sha256:<64 hex>`).
pub fn digest_from_log(log: &str) -> Option<String> {
    log.lines().filter_map(|l| l.trim().strip_prefix(DIGEST_MARK)).map(str::trim).find(|d| d.strip_prefix("sha256:").is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))).map(str::to_string)
}

/// What a finished build gives back.
#[derive(Debug, PartialEq, Eq)]
pub struct Built {
    /// `localhost:30500/my-notes:1@sha256:...`, ready for the `image` field of an image app.
    pub image: String,
    pub digest: String,
}

/// Run one build: apply, wait, read the log, clean up (always). `sleep` is how the caller waits between two looks (a test passes a no-op);
/// `max_looks` bounds the waiting.
pub fn build(kube: &dyn Kube, spec: &BuildSpec, ctx: &Context, id: &str, apply_file: &Path, max_looks: u32, sleep: &dyn Fn()) -> Result<Built, String> {
    let text = manifests(spec, ctx, id)?;
    iyakki_schema::write_atomic(apply_file, text.as_bytes(), 0o600)?;
    let args = |a: &[&str]| -> Vec<String> { a.iter().map(|s| s.to_string()).collect() };
    let clean = || {
        let _ = std::fs::remove_file(apply_file);
        kube.run(&args(&["-n", NAMESPACE, "delete", "job", &format!("build-{id}"), "--ignore-not-found", "--wait=false"]));
        kube.run(&args(&["-n", NAMESPACE, "delete", "configmap", "-l", &format!("iyakki.dev/build={id}"), "--ignore-not-found"]));
    };
    let applied = kube.run(&args(&["apply", "--server-side", "--force-conflicts", "--field-manager=iyakki-build", "-f", &apply_file.display().to_string()]));
    if !applied.ok() {
        clean();
        return Err(format!("the cluster refused the build: {}", applied.combined().lines().last().unwrap_or("no answer").trim()));
    }
    let job = format!("job/build-{id}");
    let mut state = String::new();
    for _ in 0..max_looks.max(1) {
        let o = kube.run(&args(&["-n", NAMESPACE, "get", &job, "-o", "jsonpath={.status.succeeded},{.status.failed}"]));
        state = o.stdout.trim().to_string();
        if state.starts_with('1') || state.ends_with('1') {
            break;
        }
        sleep();
    }
    let log = kube.run(&args(&["-n", NAMESPACE, "logs", &job, "--tail=200"])).combined();
    clean();
    if state.starts_with('1') {
        return match digest_from_log(&log) {
            Some(d) => Ok(Built { image: format!("{}/{}:{}@{}", spec.registry, spec.repo, spec.tag, d), digest: d }),
            None => Err("the build finished but printed no image digest".into()),
        };
    }
    if state.ends_with('1') {
        let (summary, _, _) = iyakki_lint::dockerlint::build_failure_summary(&log);
        return Err(format!("the build failed: {}", if summary.is_empty() { log.lines().last().unwrap_or("no message").trim().to_string() } else { summary }));
    }
    Err("the build did not finish in time; the objects were removed".into())
}

/// The image app file for a built image (checked by the image apps reader: pinned digest, licence, ports).
pub fn image_app_json(id: &str, title: &str, built: &Built, port: u16, licence: &str) -> Result<String, String> {
    let v: Value = json!({"id": id, "name": title, "description": format!("Built on this computer from your folder ({}).", &built.digest[..19]), "kind": "container", "image": built.image, "command": [], "args": [], "ports": [{"name": "http", "port": port}], "env": [], "volumes": [], "licence": licence, "run_as_user": 10001, "memory_mb": 256, "cpu_milli": 500});
    let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    crate::imageapps::parse(&text)?;
    Ok(text + "\n")
}

#[cfg(test)]
#[path = "imagebuild_tests.rs"]
mod tests;
