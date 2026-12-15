//! The route of `iyakki dev kube apply|create|delete|run|wait|logs|get|reveal` (scope `kube:write`, F-K8S-32): everything a paired
//! computer may do on the device's cluster, inside the namespace the CORE derives from its name.
//!
//! The request is `{ "verb", "args", "manifest" }`. The scope is checked before this runs ([`super::api::handle`]). Then:
//! the arguments are checked against a short list per verb (a namespace other than the computer's own, `-A`, `-f`, a kubeconfig,
//! `--as` and every flag not on the list are refused), the manifest is checked and rewritten ([`super::kubecheck`]), the namespace is
//! made on first use after ONE approval on the device screen ([`super::kubeappr`]), and the call runs as the namespace's service
//! account. Secrets are write-only: `get` shows names and sizes; `reveal` asks on the screen every time. Every call, refused or not,
//! leaves a line (who, what, namespace, result) in the activity log and the audit log; no line holds a value of a Secret.

use serde_json::{json, Value};

use super::api::{Ctx, Out};
use super::kubeappr::KubeAsk;
use super::kubecheck;
use super::kubeload;
use super::kubepull;
use super::kubedev::{self, canonical_kind, namespace_for, KubeErr, KubeRunner};

const MAX_ARGS: usize = 24;
const MAX_ARG_LEN: usize = 200;
pub(super) const MAX_TAIL: u32 = 2000;
pub(super) const MAX_WAIT: u32 = 300;
/// The longest value `reveal` hands back for one key.
const MAX_VALUE: usize = 16 * 1024;

const VERBS: [&str; 10] = ["apply", "create", "delete", "run", "wait", "logs", "get", "reveal", "load", "pull"];

pub(super) struct Parsed {
    pub(super) pos: Vec<String>,
    pub(super) flags: Vec<(String, String)>,
    /// What follows `--` (only `run` takes it).
    pub(super) rest: Vec<String>,
}

impl Parsed {
    pub(super) fn flag(&self, f: &str) -> Option<&str> {
        self.flags.iter().find(|(k, _)| k == f).map(|(_, v)| v.as_str())
    }
}

/// Flags that take a value, per verb; `-n/--namespace` is allowed everywhere (and must be the computer's own).
fn value_flags(verb: &str) -> &'static [&'static str] {
    match verb {
        "run" => &["--image"],
        "wait" => &["--for", "--timeout"],
        "logs" => &["--container", "--tail"],
        "get" => &["--output"],
        "load" => &["--tar", "--to", "--uid"],
        "pull" => &["--from", "--to"],
        _ => &[],
    }
}

pub(super) fn parse_args(verb: &str, args: &[String], own_ns: &str) -> Result<Parsed, String> {
    if args.len() > MAX_ARGS {
        return Err(format!("at most {MAX_ARGS} arguments"));
    }
    for a in args {
        if a.len() > MAX_ARG_LEN || a.chars().any(|c| c.is_control()) {
            return Err(format!("an argument is 1 to {MAX_ARG_LEN} characters without control characters"));
        }
    }
    let mut p = Parsed { pos: vec![], flags: vec![], rest: vec![] };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--" {
            if verb != "run" {
                return Err("-- is only for `run`".into());
            }
            p.rest = it.by_ref().cloned().collect();
            break;
        }
        if !a.starts_with('-') || a == "-" {
            p.pos.push(a.clone());
            continue;
        }
        let (name, inline) = match a.split_once('=').filter(|_| a.starts_with("--")) {
            Some((k, v)) => (k.to_string(), Some(v.to_string())),
            None => (a.clone(), None),
        };
        let long = match name.as_str() {
            "-n" => "--namespace",
            "-c" => "--container",
            "-o" => "--output",
            other => other,
        }
        .to_string();
        match long.as_str() {
            "--all-namespaces" | "-A" => return Err(format!("-A is refused: you work in {own_ns} only")),
            "-f" | "--filename" | "-k" | "--kustomize" | "-R" | "--recursive" => return Err("-f is handled by the command line (it sends the manifest's text); a file name is never read on the device".into()),
            "--kubeconfig" | "--server" | "-s" | "--token" | "--as" | "--as-group" | "--context" | "--cluster" | "--user" | "--raw" | "--certificate-authority" | "--client-certificate" | "--client-key" | "--insecure-skip-tls-verify" => {
                return Err(format!("{long} is refused: the device chooses the cluster and the identity"));
            }
            _ => {}
        }
        if long == "--namespace" || value_flags(verb).contains(&long.as_str()) {
            let v = match inline {
                Some(v) => v,
                None => it.next().cloned().ok_or_else(|| format!("{name} needs a value"))?,
            };
            if long == "--namespace" && v != own_ns {
                let shown: String = v.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(63).collect();
                return Err(format!("the namespace {shown:?} is refused: your namespace is {own_ns} and the device does not take another one from the request"));
            }
            p.flags.push((long, v));
        } else {
            return Err(format!("{long} is not an allowed flag for {verb}"));
        }
    }
    Ok(p)
}

/// `job/NAME` or `job NAME` into (kind, name).
pub(super) fn target(pos: &[String], what: &str) -> Result<(&'static str, String), String> {
    let (k, n) = match pos {
        [one] if one.contains('/') => {
            let (k, n) = one.split_once('/').unwrap_or_default();
            (k.to_string(), n.to_string())
        }
        [k, n] => (k.clone(), n.clone()),
        _ => return Err(format!("{what} what? e.g. iyakki dev kube {what} job NAME")),
    };
    let kind = canonical_kind(&k).ok_or_else(|| format!("{:?} is not a kind of a developer namespace (job, deployment, pod, configmap, pvc, secret)", k.chars().filter(|c| c.is_ascii_alphanumeric()).take(30).collect::<String>()))?;
    if !kubedev::dns_label(&n) {
        return Err("a name is lowercase letters, digits and -, 1 to 63 characters".into());
    }
    Ok((kind, n))
}

fn ok(text: String, extra: Value) -> Out {
    let mut v = json!({ "text": text, "code": 0 });
    if let (Some(m), Some(e)) = (v.as_object_mut(), extra.as_object()) {
        m.extend(e.clone());
    }
    Out::json(200, &v)
}

/// The refusal of a request: activity log and audit log, never a value.
fn refused(cx: &Ctx, action: &str, ns: &str, verb: &str, why: &str, status: u16) -> Out {
    let why: String = super::debug::scrub(why).chars().take(300).collect();
    cx.log(action, &format!("refused {verb} in {ns}: {why}"), false);
    (cx.audit)(&format!("devmode.{}.refused", action.trim_start_matches("dev.")), &format!("{} {verb} {ns}: {}", cx.key.name, why.chars().take(120).collect::<String>()));
    Out::err(status, &why)
}

fn failed(cx: &Ctx, action: &str, ns: &str, verb: &str, e: &KubeErr) -> Out {
    refused(cx, action, ns, verb, &e.text(), e.status())
}

fn pending(cx: &Ctx, action: &str, id: u64, what: &str) -> Out {
    cx.log(action, &format!("waiting for the approval of request {id}: {what}"), true);
    Out::json(200, &json!({ "pending": true, "id": id, "text": format!("Waiting for approval on the device's screen: {what}") }))
}

/// Read the namespace's fence back and make it right (KI-6470): a policy that is missing or lacks Egress (an older core, or a change on
/// the way) is applied again from the core's own object, then read again; if it is still wrong the call is refused with the reason. Never
/// silent: a repair is logged.
fn check_fence(cx: &Ctx, runner: &dyn KubeRunner, action: &str, ns: &str, verb: &str) -> Result<(), Out> {
    let read = |why: &str| -> Result<Option<String>, Out> {
        match runner.core_get(ns, "NetworkPolicy", kubedev::DEFAULT_DENY) {
            Ok(live) => Ok(kubedev::default_deny_problem(&live.unwrap_or(Value::Null))),
            Err(e) => Err(refused(cx, action, ns, verb, &format!("the namespace's network fence could not be checked ({why}): {}", e.text()), e.status())),
        }
    };
    let Some(problem) = read("read")? else { return Ok(()) };
    cx.log(action, &format!("{ns}: {problem}; applying the policy again"), false);
    if let Err(e) = runner.apply_core(&[kubedev::default_deny_object(ns)]) {
        return Err(refused(cx, action, ns, verb, &format!("{problem}, and applying it again failed: {}", e.text()), e.status()));
    }
    if let Some(still) = read("after the repair")? {
        return Err(refused(cx, action, ns, verb, &format!("{still}; nothing was run in the namespace"), 500));
    }
    cx.did(action, &format!("namespace {ns}: the default-deny policy was wrong ({problem}) and is repaired"));
    Ok(())
}

/// Make sure the computer's namespace exists and is its own. `Err` is the answer to send.
fn ensure(cx: &Ctx, runner: &dyn KubeRunner, action: &str, ns: &str, verb: &str) -> Result<(), Out> {
    let key = kubedev::key_id(&cx.key.key);
    let rec = cx.dm.kube_namespace_of(&cx.key.name);
    if rec.as_ref().is_some_and(|r| r.retiring) {
        return Err(refused(cx, action, ns, verb, "the namespace of an earlier pairing of this name is waiting to be deleted; try again after the person has approved that on the device", 409));
    }
    match runner.namespace(ns) {
        Err(e) => Err(failed(cx, action, ns, verb, &e)),
        Ok(Some(obj)) => {
            if obj["status"]["phase"] == "Terminating" {
                return Err(refused(cx, action, ns, verb, "the namespace is being removed: try again in a minute", 409));
            }
            if !kubedev::made_for(&obj, &cx.key.name, &key) {
                return Err(refused(cx, action, ns, verb, "a namespace of that name exists but was not made for this pairing: it is not used", 403));
            }
            if rec.is_none() {
                let _ = cx.dm.kube_note_created(cx.key, ns);
            }
            check_fence(cx, runner, action, ns, verb)
        }
        Ok(None) => {
            let text = format!(
                "{} wants its own namespace {ns} on this device's cluster: quota 8 CPU and 10 GiB of memory for pods, restricted pods, no access to other namespaces, nothing from the home network",
                cx.key.name
            );
            match cx.dm.kube_ask(cx.key, "create_ns", ns, &text) {
                Err(e) => Err(refused(cx, action, ns, verb, &e, 429)),
                Ok(KubeAsk::Pending(id)) => Err(pending(cx, action, id, &format!("{} asks for its namespace {ns}", cx.key.name))),
                Ok(KubeAsk::Denied) => Err(refused(cx, action, ns, verb, "the person at the device refused to make the namespace", 403)),
                Ok(KubeAsk::Approved) => {
                    let objs = kubedev::bootstrap(ns, &cx.key.name, &key);
                    if let Err(e) = runner.apply_core(&objs) {
                        return Err(failed(cx, action, ns, verb, &e));
                    }
                    let _ = cx.dm.kube_note_created(cx.key, ns);
                    cx.did(action, &format!("namespace {ns} made for {} after approval", cx.key.name));
                    check_fence(cx, runner, action, ns, verb)
                }
            }
        }
    }
}

/// A pod for `run`: restricted, never restarted, the command after `--`.
pub(super) fn run_manifest(name: &str, image: &str, cmd: &[String]) -> String {
    let mut c = json!({ "name": name, "image": image });
    if !cmd.is_empty() {
        c["command"] = json!(cmd);
    }
    json!({ "apiVersion": "v1", "kind": "Pod", "metadata": { "name": name, "labels": { "run": name } }, "spec": { "restartPolicy": "Never", "containers": [c] } }).to_string()
}

pub(super) fn one_line(item: &Value, kind: &str) -> String {
    let name = item["metadata"]["name"].as_str().unwrap_or("?");
    match kind {
        "Secret" => kubedev::secret_line(item),
        "Pod" => format!("pod/{name}  {}  restarts {}", item["status"]["phase"].as_str().unwrap_or("?"), item["status"]["containerStatuses"].as_array().map_or(0, |c| c.iter().map(|x| x["restartCount"].as_u64().unwrap_or(0)).sum::<u64>())),
        "Job" => format!("job/{name}  succeeded {} failed {} active {}", item["status"]["succeeded"].as_u64().unwrap_or(0), item["status"]["failed"].as_u64().unwrap_or(0), item["status"]["active"].as_u64().unwrap_or(0)),
        "Deployment" => format!("deployment/{name}  ready {}/{}", item["status"]["readyReplicas"].as_u64().unwrap_or(0), item["spec"]["replicas"].as_u64().unwrap_or(1)),
        "PersistentVolumeClaim" => format!("persistentvolumeclaim/{name}  {}  {}", item["status"]["phase"].as_str().unwrap_or("?"), item["status"]["capacity"]["storage"].as_str().unwrap_or("-")),
        _ => {
            let keys: Vec<&str> = item["data"].as_object().into_iter().flat_map(|m| m.keys().map(String::as_str)).collect();
            format!("configmap/{name}  keys: {}", if keys.is_empty() { "none".to_string() } else { keys.join(", ") })
        }
    }
}

/// What `get -o json` may show: no managed fields, no last-applied copy of the object.
pub(super) fn plain_json(v: &Value) -> Value {
    let mut v = v.clone();
    fn strip(x: &mut Value) {
        if let Some(m) = x.as_object_mut() {
            if let Some(md) = m.get_mut("metadata").and_then(Value::as_object_mut) {
                md.remove("managedFields");
                if let Some(a) = md.get_mut("annotations").and_then(Value::as_object_mut) {
                    a.remove("kubectl.kubernetes.io/last-applied-configuration");
                }
            }
            if let Some(items) = m.get_mut("items").and_then(Value::as_array_mut) {
                items.iter_mut().for_each(strip);
            }
        }
    }
    strip(&mut v);
    v
}

pub fn route(cx: &Ctx, action: &str, body: &[u8]) -> Out {
    let Ok(req) = serde_json::from_slice::<Value>(body) else { return Out::err(400, "bad request") };
    let verb = req["verb"].as_str().unwrap_or("").to_string();
    let args: Vec<String> = req["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let manifest = req["manifest"].as_str().map(str::to_string);
    // the namespace is the computer's own, from its name: nothing in the request can change it
    let ns = match namespace_for(&cx.key.name) {
        Ok(n) => n,
        Err(e) => return refused(cx, action, "-", &verb, &e, 403),
    };
    if !VERBS.contains(&verb.as_str()) {
        return refused(cx, action, &ns, "?", "kube verbs here: apply, create, delete, run, wait, logs, get and reveal", 403);
    }
    let Some(runner) = cx.kubew else { return Out::err(503, "the cluster is not available here") };
    runner_sweep(cx, runner);
    let p = match parse_args(&verb, &args, &ns) {
        Ok(p) => p,
        Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
    };
    // check everything that can be checked before the cluster is touched or a person is asked
    enum Job {
        Apply { objs: Vec<Value>, names: Vec<String>, notes: Vec<String>, create_only: bool },
        Delete { items: Vec<(String, String)> },
        Wait { kind: &'static str, name: String, cond: String, secs: u32 },
        Logs { target: String, container: Option<String>, tail: u32 },
        Get { kind: &'static str, name: Option<String>, out: String },
        Reveal { name: String },
        Load { pvc: String, tar: std::path::PathBuf, to: String, uid: u32 },
        Pull { pvc: String, from: String, out: std::path::PathBuf },
    }
    let job = match verb.as_str() {
        "apply" | "create" => {
            if !p.pos.is_empty() {
                return refused(cx, action, &ns, &verb, &format!("{verb} takes the manifest with -f FILE or -f -, no names"), 403);
            }
            let Some(m) = manifest.as_deref() else { return refused(cx, action, &ns, &verb, &format!("{verb} needs a manifest: -f FILE or -f -"), 403) };
            match kubecheck::check(&ns, m) {
                Ok(c) => Job::Apply { objs: c.objects, names: c.names, notes: c.notes, create_only: verb == "create" },
                Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
            }
        }
        "run" => {
            let [name] = p.pos.as_slice() else { return refused(cx, action, &ns, &verb, "run NAME --image IMAGE [-- COMMAND...]", 403) };
            let Some(image) = p.flag("--image") else { return refused(cx, action, &ns, &verb, "run needs --image IMAGE: a spec without an image is refused", 403) };
            if p.rest.len() > 16 {
                return refused(cx, action, &ns, &verb, "at most 16 words of command", 403);
            }
            match kubecheck::check(&ns, &run_manifest(name, image, &p.rest)) {
                Ok(c) => Job::Apply { objs: c.objects, names: c.names, notes: c.notes, create_only: true },
                Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
            }
        }
        "delete" => match manifest.as_deref() {
            Some(m) if p.pos.is_empty() => match kubecheck::check(&ns, m) {
                Ok(c) => Job::Delete { items: c.names.iter().filter_map(|n| n.split_once('/').map(|(k, n)| (k.to_string(), n.to_string()))).collect() },
                Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
            },
            _ => match target(&p.pos, "delete") {
                Ok((k, n)) => Job::Delete { items: vec![(k.to_string(), n)] },
                Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
            },
        },
        "wait" => match target(&p.pos, "wait") {
            Ok((kind, name)) => {
                let cond = p.flag("--for").unwrap_or("condition=Complete").to_string();
                let word = cond.strip_prefix("condition=").unwrap_or("");
                if !(cond == "delete" || (!word.is_empty() && word.len() <= 30 && word.chars().all(|c| c.is_ascii_alphanumeric()))) {
                    return refused(cx, action, &ns, &verb, "--for is condition=NAME (Complete, Ready, Available...) or delete", 403);
                }
                let secs = p.flag("--timeout").map(|t| t.trim_end_matches('s')).unwrap_or("60").parse::<u32>().unwrap_or(0);
                if secs == 0 || secs > MAX_WAIT {
                    return refused(cx, action, &ns, &verb, &format!("--timeout is 1 to {MAX_WAIT} seconds (a wait never hangs)"), 403);
                }
                Job::Wait { kind, name, cond, secs }
            }
            Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
        },
        "logs" => {
            let [t] = p.pos.as_slice() else { return refused(cx, action, &ns, &verb, "logs POD or logs job/NAME [-c CONTAINER] [--tail N]", 403) };
            let target = if t.contains('/') {
                match target(std::slice::from_ref(t), "logs") {
                    Ok((k, n)) if matches!(k, "Pod" | "Job" | "Deployment") => format!("{}/{n}", k.to_ascii_lowercase()),
                    Ok(_) => return refused(cx, action, &ns, &verb, "logs of a pod, a job or a deployment", 403),
                    Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
                }
            } else if kubedev::dns_label(t) {
                format!("pod/{t}")
            } else {
                return refused(cx, action, &ns, &verb, "a name is lowercase letters, digits and -, 1 to 63 characters", 403);
            };
            let tail = p.flag("--tail").map_or(Some(200), |t| t.parse::<u32>().ok().filter(|n| *n <= MAX_TAIL));
            let Some(tail) = tail else { return refused(cx, action, &ns, &verb, &format!("--tail is 0 to {MAX_TAIL}"), 403) };
            let container = p.flag("--container").map(str::to_string);
            if container.as_deref().is_some_and(|c| !kubedev::dns_label(c)) {
                return refused(cx, action, &ns, &verb, "a container name is lowercase letters, digits and -", 403);
            }
            Job::Logs { target, container, tail }
        }
        "get" => {
            let Some(first) = p.pos.first() else { return refused(cx, action, &ns, &verb, "get what? job, deployment, pod, configmap, pvc or secret", 403) };
            // `get secret NAME` and `get secret/NAME`
            let (word, inline) = match first.split_once('/') {
                Some((k, n)) => (k, Some(n.to_string())),
                None => (first.as_str(), None),
            };
            let Some(kind) = canonical_kind(word) else { return refused(cx, action, &ns, &verb, "get shows jobs, deployments, pods, configmaps, pvcs and secrets of your namespace", 403) };
            let name = inline.or_else(|| p.pos.get(1).cloned());
            if p.pos.len() > 2 || (p.pos.len() == 2 && first.contains('/')) || name.as_deref().is_some_and(|n| !kubedev::dns_label(n)) {
                return refused(cx, action, &ns, &verb, "get KIND [NAME]", 403);
            }
            let out = p.flag("--output").unwrap_or("").to_string();
            if !matches!(out.as_str(), "" | "wide" | "name" | "json") {
                return refused(cx, action, &ns, &verb, "-o is wide, name or json", 403);
            }
            if kind == "Secret" && out == "json" {
                return refused(cx, action, &ns, &verb, "the values of a Secret are never shown by get (names and sizes only): `reveal NAME` asks on the device's screen", 403);
            }
            Job::Get { kind, name, out }
        }
        "load" => {
            let [pvc] = p.pos.as_slice() else { return refused(cx, action, &ns, &verb, "load PVC-NAME --tar FILE [--to FOLDER] [--uid N]: FILE is a .tar already pushed to the device with `iyakki dev files push`", 403) };
            if !kubedev::dns_label(pvc) {
                return refused(cx, action, &ns, &verb, "a name is lowercase letters, digits and -", 403);
            }
            let Some(tarp) = p.flag("--tar") else { return refused(cx, action, &ns, &verb, "load needs --tar FILE (a .tar on the device, from `iyakki dev files push`)", 403) };
            let tar = match cx.sandbox().resolve(tarp, false) {
                Ok(t) => t,
                Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
            };
            let uid = p.flag("--uid").map_or(Some(10001), |u| u.parse::<u32>().ok().filter(|u| (1000..65536).contains(u)));
            let Some(uid) = uid else { return refused(cx, action, &ns, &verb, "--uid is a number from 1000 to 65535 (the user the pod runs as)", 403) };
            let to = p.flag("--to").unwrap_or("src").to_string();
            if !kubeload::valid_sub(&to) {
                return refused(cx, action, &ns, &verb, "--to is a folder name in the volume: letters, digits, - _ . (not starting with a dot)", 403);
            }
            Job::Load { pvc: pvc.clone(), tar, to, uid }
        }
        "pull" => {
            let [pvc] = p.pos.as_slice() else { return refused(cx, action, &ns, &verb, "pull PVC-NAME --from FOLDER --to FILE: FILE is a .tar in this computer's folder on the device, fetched afterwards with `iyakki dev files pull`", 403) };
            if !kubedev::dns_label(pvc) {
                return refused(cx, action, &ns, &verb, "a name is lowercase letters, digits and -", 403);
            }
            let Some(from) = p.flag("--from") else { return refused(cx, action, &ns, &verb, "pull needs --from FOLDER (a folder of the volume, like out/tiles)", 403) };
            let Some(to) = p.flag("--to") else { return refused(cx, action, &ns, &verb, "pull needs --to FILE (a .tar on the device, then `iyakki dev files pull` brings it here)", 403) };
            if let Err(e) = kubepull::check_from(from) {
                return refused(cx, action, &ns, &verb, &e, 403);
            }
            let out = match cx.sandbox().resolve(to, true) {
                Ok(t) => t,
                Err(e) => return refused(cx, action, &ns, &verb, &e, 403),
            };
            Job::Pull { pvc: pvc.clone(), from: from.to_string(), out }
        }
        _ => {
            let [name] = p.pos.as_slice() else { return refused(cx, action, &ns, &verb, "reveal SECRET-NAME", 403) };
            if !kubedev::dns_label(name) {
                return refused(cx, action, &ns, &verb, "a name is lowercase letters, digits and -", 403);
            }
            Job::Reveal { name: name.clone() }
        }
    };
    if !runner.installed() {
        return failed(cx, action, &ns, &verb, &KubeErr::NoCluster);
    }
    if let Err(o) = ensure(cx, runner, action, &ns, &verb) {
        return o;
    }
    match job {
        Job::Apply { objs, names, notes, create_only } => match runner.apply(&ns, &objs, create_only) {
            Ok(lines) => {
                cx.did(action, &format!("{verb} in {ns}: {} ({} objects): ok", names.join(", "), names.len()));
                let mut text = lines.join("\n");
                for n in notes {
                    text.push_str(&format!("\nchanged: {n}"));
                }
                ok(text, json!({}))
            }
            Err(e) => failed(cx, action, &ns, &verb, &e),
        },
        Job::Delete { items } => {
            let mut lines = Vec::new();
            for (k, n) in &items {
                match runner.delete(&ns, k, n) {
                    Ok(l) => lines.push(l),
                    Err(e) => return failed(cx, action, &ns, &verb, &e),
                }
            }
            cx.did(action, &format!("delete in {ns}: {}: ok", items.iter().map(|(k, n)| format!("{k}/{n}")).collect::<Vec<_>>().join(", ")));
            ok(lines.join("\n"), json!({}))
        }
        Job::Wait { kind, name, cond, secs } => match runner.wait(&ns, kind, &name, &cond, secs) {
            Ok(t) => {
                cx.did(action, &format!("wait in {ns}: {kind}/{name} {cond}: ok"));
                ok(t, json!({}))
            }
            Err(e) => failed(cx, action, &ns, &verb, &e),
        },
        Job::Logs { target, container, tail } => match runner.logs(&ns, &target, container.as_deref(), tail) {
            Ok(t) => {
                let (text, cut) = super::kube::clean_output(&t);
                cx.did(action, &format!("logs in {ns}: {target}: ok"));
                ok(text, json!({ "truncated": cut }))
            }
            Err(e) => failed(cx, action, &ns, &verb, &e),
        },
        Job::Get { kind, name, out } => match runner.get(&ns, kind, name.as_deref()) {
            Ok(v) => {
                let items: Vec<Value> = if name.is_some() { vec![v.clone()] } else { v["items"].as_array().cloned().unwrap_or_default() };
                let text = match out.as_str() {
                    "json" => serde_json::to_string_pretty(&plain_json(&v)).unwrap_or_default(),
                    "name" => items.iter().map(|i| format!("{}/{}", kind.to_ascii_lowercase(), i["metadata"]["name"].as_str().unwrap_or("?"))).collect::<Vec<_>>().join("\n"),
                    _ => items.iter().map(|i| one_line(i, kind)).collect::<Vec<_>>().join("\n"),
                };
                let (text, cut) = super::kube::clean_output(&text);
                cx.did(action, &format!("get in {ns}: {} {}: {} shown", kind.to_ascii_lowercase(), name.as_deref().unwrap_or("*"), items.len()));
                ok(text, json!({ "truncated": cut }))
            }
            Err(e) => failed(cx, action, &ns, &verb, &e),
        },
        Job::Load { pvc, tar, to, uid } => {
            let dir = match runner.pvc_dir(&ns, &pvc) {
                Ok(d) => d,
                Err(e) => return failed(cx, action, &ns, &verb, &e),
            };
            // a device's core is root and hands the tree to the pod's user; a test run is not root and cannot
            let owner = if unsafe { libc::geteuid() } == 0 { Some((uid, uid)) } else { None };
            match kubeload::load_into(&dir, &to, &tar, owner) {
                Ok(st) => {
                    cx.did(action, &format!("load in {ns}: {pvc}/{to}: {}", st.text()));
                    ok(format!("loaded into {pvc}/{to}: {}", st.text()), json!({ "files": st.files, "bytes": st.bytes }))
                }
                Err(e) => refused(cx, action, &ns, &verb, &e, 422),
            }
        }
        Job::Pull { pvc, from, out } => {
            let dir = match runner.pvc_dir(&ns, &pvc) {
                Ok(d) => d,
                Err(e) => return failed(cx, action, &ns, &verb, &e),
            };
            match kubepull::pack(&dir, &from, &out) {
                Ok(st) => {
                    cx.did(action, &format!("pull in {ns}: {pvc}/{from}: {}", st.text()));
                    let shown = out.to_string_lossy().into_owned();
                    ok(format!("packed {pvc}/{from} into {shown}: {}\nfetch it with: iyakki dev files pull {shown} LOCAL-FILE", st.text()), json!({ "files": st.files, "bytes": st.bytes, "path": shown }))
                }
                Err(e) => refused(cx, action, &ns, &verb, &e, 422),
            }
        }
        Job::Reveal { name } => {
            let subject = format!("{ns}/{name}");
            let text = format!("{} wants to READ the values of the Secret {name} in {ns} back to its computer", cx.key.name);
            match cx.dm.kube_ask(cx.key, "reveal", &subject, &text) {
                Err(e) => refused(cx, action, &ns, &verb, &e, 429),
                Ok(KubeAsk::Pending(id)) => pending(cx, action, id, &format!("{} asks to read the Secret {name}", cx.key.name)),
                Ok(KubeAsk::Denied) => refused(cx, action, &ns, &verb, "the person at the device refused to reveal the Secret", 403),
                Ok(KubeAsk::Approved) => match runner.get(&ns, "Secret", Some(&name)) {
                    Ok(v) => {
                        let mut lines = Vec::new();
                        for (k, x) in v["data"].as_object().into_iter().flatten() {
                            let bytes = x.as_str().and_then(kubedev::b64_decode).unwrap_or_default();
                            let shown = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_VALUE)]).to_string();
                            lines.push(format!("{k}={shown}"));
                        }
                        cx.did(action, &format!("reveal in {ns}: secret/{name} ({} keys) approved on the device", lines.len()));
                        ok(lines.join("\n"), json!({}))
                    }
                    Err(e) => failed(cx, action, &ns, &verb, &e),
                },
            }
        }
    }
}

fn runner_sweep(cx: &Ctx, runner: &dyn KubeRunner) {
    if runner.installed() {
        cx.dm.kube_sweep(runner, cx.audit);
    }
}
