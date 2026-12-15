//! The builder pod's Job and its run plan (F-K8S-36): the pure part of "build a Rust project on a developer namespace".
//!
//! A developer namespace is held to the restricted pod level and may not mount a host folder, so the build Job reads its source
//! from a volume claim (`kube load`, F-K8S-37), runs as the pod's own user 10001 with no privilege, and keeps its target folder in
//! the same claim. Nothing here touches a cluster: [`job`] makes the object, [`plan`] orders the steps a runner takes
//! (apply, wait, logs, then ALWAYS remove the Job, and the claim when the copy is not kept). Odd input is refused in words.

use serde_json::{json, Value};

use super::kubedev::dns_label;

/// The pod's own user and group (the user `kube load` hands the tree to).
pub const POD_USER: u32 = 10001;
const MAX_ARGS: usize = 64;
const MAX_ARG_LEN: usize = 4096;
const MAX_SECS: u32 = 86_400;

#[derive(Debug, Clone)]
pub struct BuildSpec {
    pub name: String,
    pub pvc: String,
    /// The image, pinned by digest (`name@sha256:<64 hex>`).
    pub image: String,
    /// The program and its arguments; no shell is involved.
    pub command: Vec<String>,
    pub cpu: String,
    pub memory: String,
    pub timeout_secs: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Apply(Value),
    Wait { kind: String, name: String, condition: String, timeout_secs: u32 },
    Logs { target: String },
    Delete { kind: String, name: String },
}

fn pinned(image: &str) -> bool {
    match image.rsplit_once("@sha256:") {
        Some((name, hex)) => !name.is_empty() && !name.contains(char::is_whitespace) && hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        None => false,
    }
}

fn cpu_ok(s: &str) -> bool {
    let t = s.strip_suffix('m').unwrap_or(s);
    !t.is_empty() && t.len() <= 6 && t.bytes().all(|b| b.is_ascii_digit()) && t != "0"
}

fn memory_ok(s: &str) -> bool {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let unit = &s[digits..];
    digits > 0 && digits <= 6 && ["Mi", "Gi", "Ti", "M", "G"].contains(&unit)
}

pub fn validate(s: &BuildSpec) -> Result<(), String> {
    if !dns_label(&s.name) {
        return Err(format!("the Job name {:?} is not a plain lower-case name (letters, digits, dashes)", s.name.chars().take(40).collect::<String>()));
    }
    if !dns_label(&s.pvc) {
        return Err(format!("the claim name {:?} is not a plain lower-case name", s.pvc.chars().take(40).collect::<String>()));
    }
    if !pinned(&s.image) {
        return Err("the build image must be pinned by digest (name@sha256:, 64 hex digits); a tag can change under the build".into());
    }
    if s.command.is_empty() || s.command.len() > MAX_ARGS {
        return Err(format!("the command needs 1 to {MAX_ARGS} words"));
    }
    if s.command.iter().any(|w| w.is_empty() || w.len() > MAX_ARG_LEN || w.contains('\0')) {
        return Err("a command word is empty, too long or holds a NUL".into());
    }
    if !cpu_ok(&s.cpu) {
        return Err(format!("the cpu limit {:?} is not a number of cores or millicores", s.cpu.chars().take(20).collect::<String>()));
    }
    if !memory_ok(&s.memory) {
        return Err(format!("the memory limit {:?} is not like 8Gi or 512Mi", s.memory.chars().take(20).collect::<String>()));
    }
    if s.timeout_secs == 0 || s.timeout_secs > MAX_SECS {
        return Err(format!("the time limit must be 1 to {MAX_SECS} seconds"));
    }
    Ok(())
}

/// The build Job for the restricted level.
pub fn job(s: &BuildSpec) -> Result<Value, String> {
    validate(s)?;
    Ok(json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {"name": s.name, "labels": {"iyakki/role": "builder"}},
        "spec": {
            "backoffLimit": 0,
            "activeDeadlineSeconds": s.timeout_secs,
            "template": {
                "metadata": {"labels": {"iyakki/role": "builder"}},
                "spec": {
                    "restartPolicy": "Never",
                    "securityContext": {
                        "runAsNonRoot": true, "runAsUser": POD_USER, "runAsGroup": POD_USER, "fsGroup": POD_USER,
                        "seccompProfile": {"type": "RuntimeDefault"}
                    },
                    "containers": [{
                        "name": "build",
                        "image": s.image,
                        "command": s.command,
                        "workingDir": "/work",
                        "env": [{"name": "CARGO_TARGET_DIR", "value": "/work/target"}, {"name": "CARGO_HOME", "value": "/work/.cargo"}],
                        "securityContext": {"allowPrivilegeEscalation": false, "capabilities": {"drop": ["ALL"]}},
                        "resources": {"requests": {"cpu": s.cpu, "memory": s.memory}, "limits": {"cpu": s.cpu, "memory": s.memory}},
                        "volumeMounts": [{"name": "work", "mountPath": "/work"}]
                    }],
                    "volumes": [{"name": "work", "persistentVolumeClaim": {"claimName": s.pvc}}]
                }
            }
        }
    }))
}

/// The steps in order. The Job is removed last-but-one and the claim last (only when `keep_cache` is false), so a runner that
/// fails on the wait still runs the removals.
pub fn plan(s: &BuildSpec, keep_cache: bool) -> Result<Vec<Step>, String> {
    let j = job(s)?;
    let mut p = vec![
        Step::Apply(j),
        Step::Wait { kind: "job".into(), name: s.name.clone(), condition: "complete".into(), timeout_secs: s.timeout_secs },
        Step::Logs { target: format!("job/{}", s.name) },
        Step::Delete { kind: "Job".into(), name: s.name.clone() },
    ];
    if !keep_cache {
        p.push(Step::Delete { kind: "PersistentVolumeClaim".into(), name: s.pvc.clone() });
    }
    Ok(p)
}
