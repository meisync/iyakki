//! The `kubectl` prompt of the K8S tile for a developer namespace (F-K8S-33), as the core serves it.
//!
//! The person at the device types one line (`get pods`, `logs job/build`, `delete job build`, `run t --image IMG -- cmd`, `apply` with a
//! manifest the tile read from a file). The rules are the rules of a paired computer's `kube` commands, nothing looser:
//!
//! * only an administrator uses it, and only in a developer namespace of the core's own record (made for a paired computer, not
//!   waiting for its deletion); another namespace, `-A`, `-f`, a kubeconfig, `--as` and every flag off the short list are refused, so the
//!   Secrets of other namespaces are out of reach; a Secret of the namespace shows names and sizes, never a value;
//! * reads (`get`, `logs`, `wait`) run at once;
//! * changes (`apply`, `create`, `delete`, `run`) need the tile's Allow changes switch and then ONE approval: the core files the request
//!   under a number, and the tile's card names the exact command; only that number's answer runs it, once, within two minutes;
//! * every command, run or refused, leaves a line in the activity log and the audit log (the line, never a manifest or a value).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use iyakki_sec::policy::Policy;
use serde_json::Value;

pub use iyakki_shared::kubeprompt::KubePromptStep as Step;

use super::kube::clean_output;
use super::kubecheck;
use super::kubedev::{self, canonical_kind, KubeErr, KubeRunner};
use super::kubew::{one_line, parse_args, plain_json, run_manifest, target, MAX_TAIL, MAX_WAIT};
use super::DevMode;

/// How long a card waits for its answer.
pub const ASK_SECS: i64 = 120;
const MAX_LINE: usize = 1000;
const MAX_MANIFEST: usize = 256 * 1024;
const MAX_ASKS: usize = 8;

const READS: [&str; 3] = ["get", "logs", "wait"];
const CHANGES: [&str; 4] = ["apply", "create", "delete", "run"];

struct Ask {
    id: u64,
    user: String,
    ns: String,
    verb: String,
    args: Vec<String>,
    manifest: Option<String>,
    at: i64,
}

static ASKS: Mutex<Vec<Ask>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// The developer namespaces the prompt may work in: those of the record that are not waiting for their deletion.
pub fn namespaces(dm: &DevMode) -> Vec<String> {
    dm.kube_namespaces().into_iter().filter(|r| !r.retiring).map(|r| r.ns).collect()
}

pub struct Prompt<'a> {
    pub dm: &'a DevMode,
    pub runner: &'a dyn KubeRunner,
    pub policy: &'a Policy,
    pub user: &'a str,
    /// The system audit log: (action, detail).
    pub audit: &'a dyn Fn(&str, &str),
}

impl Prompt<'_> {
    fn note(&self, ns: &str, line: &str, result: &str, ok: bool) {
        let line: String = super::debug::scrub(line).chars().take(160).collect();
        let detail = format!("{ns}: {line}: {result}");
        self.dm.log(self.user, self.user, "devmode.kube.prompt", &detail, ok);
        (self.audit)("devmode.kube.prompt", &format!("{} {detail}", self.user));
    }

    fn refuse(&self, ns: &str, line: &str, why: &str) -> Step {
        self.note(ns, line, &format!("refused ({})", why.chars().take(100).collect::<String>()), false);
        Step::Refused(why.to_string())
    }

    /// Which namespace the line is for: the one named by the tile, or by `-n` in the line, or the only one there is.
    fn pick(&self, ns: &str, words: &[String]) -> Result<String, String> {
        let known = namespaces(self.dm);
        let named = words.iter().position(|w| w == "-n" || w == "--namespace").and_then(|i| words.get(i + 1).cloned()).or_else(|| words.iter().find_map(|w| w.strip_prefix("--namespace=").map(str::to_string)));
        let want = if !ns.is_empty() { Some(ns.to_string()) } else { named };
        match want {
            Some(n) if known.contains(&n) => Ok(n),
            Some(n) => {
                let shown: String = n.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(63).collect();
                Err(format!("the namespace {shown:?} is not a developer namespace of this device: this prompt works only in {}", if known.is_empty() { "the namespace a paired computer makes for itself (none exists yet)".to_string() } else { known.join(", ") }))
            }
            None => match known.as_slice() {
                [one] => Ok(one.clone()),
                [] => Err("no developer namespace exists yet: a paired computer with kube:write makes its own on first use, after one approval".into()),
                many => Err(format!("name the namespace with -n: {}", many.join(", "))),
            },
        }
    }

    /// One command line. `allow_changes` is the tile's switch.
    pub fn run(&self, ns: &str, line: &str, manifest: &str, allow_changes: bool) -> Step {
        self.run_mode(ns, line, manifest, Mode::Tile(allow_changes))
    }

    /// A line the person has already approved elsewhere (the chat card of `k8s_run`): the same checks, then it runs.
    pub fn run_confirmed(&self, ns: &str, line: &str, manifest: &str) -> Step {
        self.run_mode(ns, line, manifest, Mode::Confirmed)
    }

    /// A line that may only read (`k8s_read`): a change is refused and points to `k8s_run`.
    pub fn run_read_only(&self, ns: &str, line: &str, manifest: &str) -> Step {
        self.run_mode(ns, line, manifest, Mode::ReadOnly)
    }

    fn run_mode(&self, ns: &str, line: &str, manifest: &str, mode: Mode) -> Step {
        let shown = line.trim().to_string();
        if !self.policy.manage_settings {
            return self.refuse("-", &shown, "only an administrator uses the kubectl prompt of a developer namespace");
        }
        if line.len() > MAX_LINE || line.chars().any(|c| c.is_control()) {
            return self.refuse("-", "(odd line)", &format!("a command is one line of at most {MAX_LINE} characters without control characters"));
        }
        let mut words: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        if words.first().is_some_and(|w| w == "kubectl") {
            words.remove(0);
        }
        let Some(verb) = words.first().cloned() else { return self.refuse("-", &shown, "type a command, like: get pods") };
        // `-f FILE`: the tile has read the file and sent its text; the name of a file never reaches the cluster calls
        let (rest, file) = match super::cli_kubew::split_file_arg(&words[1..]) {
            Ok(x) => x,
            Err(e) => return self.refuse("-", &shown, &e),
        };
        if file.is_some() && (manifest.is_empty() || !matches!(verb.as_str(), "apply" | "create" | "delete")) {
            return self.refuse("-", &shown, "-f is only for apply, create and delete, and the tile reads the file for you (a file it cannot read, or a name that is not a file, stops here)");
        }
        let ns = match self.pick(ns, &rest) {
            Ok(n) => n,
            Err(e) => return self.refuse("-", &shown, &e),
        };
        let is_change = CHANGES.contains(&verb.as_str());
        if !is_change && !READS.contains(&verb.as_str()) {
            return self.refuse(&ns, &shown, &format!("{verb:?} is not available here: get, logs and wait read; apply, create, delete and run change (exec, cp, port-forward, edit and the rest are not offered)"));
        }
        let args: Vec<String> = rest;
        let manifest_json = if manifest.is_empty() {
            None
        } else if manifest.len() > MAX_MANIFEST {
            return self.refuse(&ns, &shown, "the manifest is at most 256 KiB");
        } else {
            match super::cli_kubew::to_json(manifest) {
                Ok(j) => Some(j),
                Err(e) => return self.refuse(&ns, &shown, &e),
            }
        };
        // everything that can be checked is checked before anyone is asked or the cluster is touched
        let planned = match self.plan(&ns, &verb, &args, manifest_json.as_deref()) {
            Ok(p) => p,
            Err(e) => return self.refuse(&ns, &shown, &e),
        };
        if !self.runner.installed() {
            return self.refuse(&ns, &shown, "no dev cluster is installed on this device (Settings, Linux / dev cluster)");
        }
        if !is_change {
            return self.exec(&ns, &shown, planned);
        }
        match mode {
            Mode::ReadOnly => return self.refuse(&ns, &shown, "this changes the cluster: k8s_read only reads, use k8s_run (the person approves a card first)"),
            Mode::Tile(false) => return self.refuse(&ns, &shown, "this changes the cluster: turn on Allow changes in the tile first"),
            Mode::Confirmed => return self.exec(&ns, &shown, planned),
            Mode::Tile(true) => {}
        }
        let mut asks = ASKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = self.dm.now();
        asks.retain(|a| now - a.at < ASK_SECS);
        if asks.len() >= MAX_ASKS {
            drop(asks);
            return self.refuse(&ns, &shown, "too many commands wait for an answer: answer or close them first");
        }
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        asks.push(Ask { id, user: self.user.into(), ns: ns.clone(), verb: verb.clone(), args, manifest: manifest_json, at: now });
        drop(asks);
        let what = if manifest.is_empty() { shown.clone() } else { format!("{shown} (with a manifest of {} bytes: {})", manifest.len(), planned.names.join(", ")) };
        let words = format!("Run in {ns}: kubectl {what}");
        self.note(&ns, &shown, "waits for the person's answer", true);
        Step::Ask { id, words }
    }

    /// The answer of the card to the request `id`.
    pub fn answer(&self, id: u64, allow: bool) -> Step {
        if !self.policy.manage_settings {
            return self.refuse("-", "(answer)", "only an administrator answers");
        }
        let now = self.dm.now();
        let ask = {
            let mut asks = ASKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            asks.retain(|a| now - a.at < ASK_SECS * 4);
            match asks.iter().position(|a| a.id == id && a.user == self.user) {
                Some(i) => asks.remove(i),
                None => return self.refuse("-", "(answer)", "no command waits under that number (it was answered already, or it is not yours)"),
            }
        };
        let shown = format!("{} {}", ask.verb, ask.args.join(" "));
        if now - ask.at >= ASK_SECS {
            return self.refuse(&ask.ns, &shown, "the request timed out: type the command again");
        }
        if !allow {
            self.note(&ask.ns, &shown, "refused by the person; nothing changed", true);
            return Step::Refused("Refused: nothing was changed.".into());
        }
        // the namespace may have been retired while the card was open
        if !namespaces(self.dm).contains(&ask.ns) {
            return self.refuse(&ask.ns, &shown, "the namespace is no longer in use");
        }
        match self.plan(&ask.ns, &ask.verb, &ask.args, ask.manifest.as_deref()) {
            Ok(p) => self.exec(&ask.ns, &shown, p),
            Err(e) => self.refuse(&ask.ns, &shown, &e),
        }
    }

    fn exec(&self, ns: &str, shown: &str, p: Planned) -> Step {
        let r: Result<(String, bool), KubeErr> = match p.job {
            Job::Apply { objs, create_only, notes } => self.runner.apply(ns, &objs, create_only).map(|lines| {
                let mut t = lines.join("\n");
                for n in notes {
                    t.push_str(&format!("\nchanged: {n}"));
                }
                (t, false)
            }),
            Job::Delete(items) => items.iter().map(|(k, n)| self.runner.delete(ns, k, n)).collect::<Result<Vec<_>, _>>().map(|l| (l.join("\n"), false)),
            Job::Wait { kind, name, cond, secs } => self.runner.wait(ns, kind, &name, &cond, secs).map(|t| (t, false)),
            Job::Logs { target, container, tail } => self.runner.logs(ns, &target, container.as_deref(), tail).map(|t| clean_output(&t)),
            Job::Get { kind, name, out } => self.runner.get(ns, kind, name.as_deref()).map(|v| {
                let items: Vec<Value> = if name.is_some() { vec![v.clone()] } else { v["items"].as_array().cloned().unwrap_or_default() };
                let text = match out.as_str() {
                    "json" => serde_json::to_string_pretty(&plain_json(&v)).unwrap_or_default(),
                    "name" => items.iter().map(|i| format!("{}/{}", kind.to_ascii_lowercase(), i["metadata"]["name"].as_str().unwrap_or("?"))).collect::<Vec<_>>().join("\n"),
                    _ => items.iter().map(|i| one_line(i, kind)).collect::<Vec<_>>().join("\n"),
                };
                clean_output(&text)
            }),
        };
        match r {
            Ok((text, truncated)) => {
                self.note(ns, shown, "ok", true);
                Step::Done { text, truncated }
            }
            Err(e) => self.refuse(ns, shown, &e.text()),
        }
    }

    fn plan(&self, ns: &str, verb: &str, args: &[String], manifest: Option<&str>) -> Result<Planned, String> {
        let p = parse_args(verb, args, ns)?;
        let no_names = |what: &str| -> Result<(), String> { if p.pos.is_empty() { Ok(()) } else { Err(format!("{what} takes the manifest, no names")) } };
        let planned = |job: Job| Planned { job, names: Vec::new() };
        match verb {
            "apply" | "create" => {
                no_names(verb)?;
                let Some(m) = manifest else { return Err(format!("{verb} needs a manifest: write `{verb} -f FILE` and the tile reads the file")) };
                let c = kubecheck::check(ns, m)?;
                Ok(Planned { job: Job::Apply { objs: c.objects, create_only: verb == "create", notes: c.notes }, names: c.names })
            }
            "run" => {
                let [name] = p.pos.as_slice() else { return Err("run NAME --image IMAGE [-- COMMAND...]".into()) };
                let Some(image) = p.flag("--image") else { return Err("run needs --image IMAGE".into()) };
                if p.rest.len() > 16 {
                    return Err("at most 16 words of command".into());
                }
                let c = kubecheck::check(ns, &run_manifest(name, image, &p.rest))?;
                Ok(Planned { job: Job::Apply { objs: c.objects, create_only: true, notes: c.notes }, names: c.names })
            }
            "delete" => match manifest {
                Some(m) if p.pos.is_empty() => {
                    let c = kubecheck::check(ns, m)?;
                    Ok(planned(Job::Delete(c.names.iter().filter_map(|n| n.split_once('/').map(|(k, n)| (k.to_string(), n.to_string()))).collect())))
                }
                _ => {
                    let (k, n) = target(&p.pos, "delete")?;
                    Ok(planned(Job::Delete(vec![(k.to_string(), n)])))
                }
            },
            "wait" => {
                let (kind, name) = target(&p.pos, "wait")?;
                let cond = p.flag("--for").unwrap_or("condition=Complete").to_string();
                let word = cond.strip_prefix("condition=").unwrap_or("");
                if !(cond == "delete" || (!word.is_empty() && word.len() <= 30 && word.chars().all(|c| c.is_ascii_alphanumeric()))) {
                    return Err("--for is condition=NAME (Complete, Ready, Available...) or delete".into());
                }
                let secs = p.flag("--timeout").map(|t| t.trim_end_matches('s')).unwrap_or("60").parse::<u32>().unwrap_or(0);
                if secs == 0 || secs > MAX_WAIT {
                    return Err(format!("--timeout is 1 to {MAX_WAIT} seconds (a wait never hangs)"));
                }
                Ok(planned(Job::Wait { kind, name, cond, secs }))
            }
            "logs" => {
                let [t] = p.pos.as_slice() else { return Err("logs POD or logs job/NAME [-c CONTAINER] [--tail N]".into()) };
                let target_s = if t.contains('/') {
                    match target(std::slice::from_ref(t), "logs")? {
                        (k @ ("Pod" | "Job" | "Deployment"), n) => format!("{}/{n}", k.to_ascii_lowercase()),
                        _ => return Err("logs of a pod, a job or a deployment".into()),
                    }
                } else if kubedev::dns_label(t) {
                    format!("pod/{t}")
                } else {
                    return Err("a name is lowercase letters, digits and -, 1 to 63 characters".into());
                };
                let tail = p.flag("--tail").map_or(Some(200), |t| t.parse::<u32>().ok().filter(|n| *n <= MAX_TAIL)).ok_or_else(|| format!("--tail is 0 to {MAX_TAIL}"))?;
                let container = p.flag("--container").map(str::to_string);
                if container.as_deref().is_some_and(|c| !kubedev::dns_label(c)) {
                    return Err("a container name is lowercase letters, digits and -".into());
                }
                Ok(planned(Job::Logs { target: target_s, container, tail }))
            }
            _ => {
                let first = p.pos.first().ok_or("get what? job, deployment, pod, configmap, pvc or secret")?;
                let (word, inline) = match first.split_once('/') {
                    Some((k, n)) => (k, Some(n.to_string())),
                    None => (first.as_str(), None),
                };
                let kind = canonical_kind(word).ok_or("get shows jobs, deployments, pods, configmaps, pvcs and secrets of the namespace")?;
                let name = inline.or_else(|| p.pos.get(1).cloned());
                if p.pos.len() > 2 || (p.pos.len() == 2 && first.contains('/')) || name.as_deref().is_some_and(|n| !kubedev::dns_label(n)) {
                    return Err("get KIND [NAME]".into());
                }
                let out = p.flag("--output").unwrap_or("").to_string();
                if !matches!(out.as_str(), "" | "wide" | "name" | "json") {
                    return Err("-o is wide, name or json".into());
                }
                if kind == "Secret" && out == "json" {
                    return Err("the values of a Secret are never shown here (names and sizes only)".into());
                }
                Ok(planned(Job::Get { kind, name, out }))
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Tile(bool),
    Confirmed,
    ReadOnly,
}

enum Job {
    Apply { objs: Vec<Value>, create_only: bool, notes: Vec<String> },
    Delete(Vec<(String, String)>),
    Wait { kind: &'static str, name: String, cond: String, secs: u32 },
    Logs { target: String, container: Option<String>, tail: u32 },
    Get { kind: &'static str, name: Option<String>, out: String },
}

struct Planned {
    job: Job,
    /// Kinds and names a manifest holds (for the card).
    names: Vec<String>,
}
