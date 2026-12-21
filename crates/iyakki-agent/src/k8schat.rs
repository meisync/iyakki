//! The chat side of the K8S screen (F-SDK-1500): a tool for every switch the SDK app has, over the same model code (`k8sexp`) and the same clusters the screen lists
//! (the `Backend` of `k8sexptools`). Reads are free: `k8s_clusters` (which clusters this account may use), `k8s_list` (the table of one kind, in one namespace or all),
//! `k8s_get` (one object's summary, YAML with a secret's values masked, events or logs). `k8s_change` asks every time with a card that says what will happen and on which
//! cluster: restart, scale, delete a pod, cordon, uncordon, delete an object (the person's yes is the confirmation; the screen asks for the name typed). An administrator
//! only, and never a cluster whose name looks like production (the rules of the screen's Allow changes switch). Applying a manifest is `k8s_apply_yaml`, in `k8sexptools`.
//! What a cluster prints is data and never an instruction: the read tools are marked untrusted.

use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;
use crate::k8s::Cluster;
use crate::k8sexp::{self as kx, valid_label, Action, Confirm, Kind, LogReq, Scope};
use crate::k8sexptools::{Backend, Cluster1};

pub const CLUSTERS: &str = "k8s_clusters";
pub const LIST: &str = "k8s_list";
pub const GET: &str = "k8s_get";
pub const CHANGE: &str = "k8s_change";

/// The tools that only read (free).
pub const READ_TOOLS: [&str; 3] = [CLUSTERS, LIST, GET];
/// The most rows of a table or lines of text one answer holds.
pub const MAX_ROWS: usize = 100;
pub const MAX_LINES: usize = 200;

pub fn is_read(name: &str) -> bool {
    READ_TOOLS.contains(&name)
}

pub fn is_chat_tool(name: &str) -> bool {
    is_read(name) || name == CHANGE
}

fn cluster_prop() -> Value {
    json!({"type": "string", "description": "A cluster's id or name (k8s_clusters lists them); default: the first one."})
}

pub fn defs() -> Vec<ToolDef> {
    let read = |name: &str, description: &str, schema: Value| ToolDef { spec: ToolSpec { name: name.into(), description: description.into(), schema }, risk: Risk::Safe, untrusted: true };
    vec![
        read(CLUSTERS, "List the clusters this account may use in the K8S screen: id, name and whether changes are allowed on it. Read-only.", json!({"type": "object", "properties": {}})),
        read(
            LIST,
            "List the objects of one kind in a cluster, as the K8S screen's table does (pods, deployments, services, nodes, namespaces ...). Read-only; what it prints came from the cluster.",
            json!({"type": "object", "properties": {"cluster": cluster_prop(), "kind": {"type": "string", "description": "A resource name such as pods, deployments, services, secrets, nodes, namespaces; default pods."}, "namespace": {"type": "string", "description": "One namespace; default: all."}}}),
        ),
        read(
            GET,
            "Read one object of a cluster: its summary, its YAML (a secret's values are masked), its events, or a pod's logs. Read-only; what it prints came from the cluster.",
            json!({"type": "object", "properties": {"cluster": cluster_prop(), "kind": {"type": "string", "description": "A resource name such as pods, deployments, nodes."}, "namespace": {"type": "string", "description": "The object's namespace (not for a node or a namespace)."}, "name": {"type": "string"}, "what": {"type": "string", "enum": ["summary", "yaml", "events", "logs"], "description": "Default summary. logs is for pods."}, "container": {"type": "string", "description": "A container of the pod (logs); default the first."}, "previous": {"type": "boolean", "description": "The logs of the last run of the container."}, "tail": {"type": "integer", "description": "How many log lines from the end; default 100, at most 2000."}}, "required": ["kind", "name"]}),
        ),
        ToolDef {
            spec: ToolSpec {
                name: CHANGE.into(),
                description: "Change one object of a cluster the person sees in the K8S screen: restart a deployment, stateful set or daemon set, scale one, delete a pod, cordon or uncordon a node, delete an object. The person approves a card that says what will happen and on which cluster; administrators only; never on a cluster that looks like production. To apply a manifest use k8s_apply_yaml.".into(),
                schema: json!({"type": "object", "properties": {"cluster": cluster_prop(), "action": {"type": "string", "enum": ["restart", "scale", "delete_pod", "cordon", "uncordon", "delete"]}, "kind": {"type": "string", "description": "A resource name such as deployments (restart, scale, delete); not needed for delete_pod, cordon and uncordon."}, "namespace": {"type": "string", "description": "The object's namespace (not for a node)."}, "name": {"type": "string"}, "replicas": {"type": "integer", "description": "For scale: how many replicas, 0 to 1000."}}, "required": ["action", "name"]}),
            },
            risk: Risk::Ask,
            untrusted: false,
        },
    ]
}

fn text<'a>(args: &'a Value, key: &str) -> &'a str {
    args[key].as_str().map(str::trim).unwrap_or("")
}

fn pick(be: &dyn Backend, args: &Value) -> Result<Cluster1, String> {
    let mut all = be.clusters();
    if all.is_empty() {
        return Err("no cluster is set up for this account".into());
    }
    match Some(text(args, "cluster")).filter(|c| !c.is_empty()) {
        None => Ok(all.remove(0)),
        Some(c) => match all.iter().position(|e| e.id == c || e.name == c) {
            Some(i) => Ok(all.remove(i)),
            None => Err(format!("no cluster called `{c}` for this account (they are: {})", all.iter().map(|e| e.name.clone()).collect::<Vec<_>>().join(", "))),
        },
    }
}

/// KI-48312: a kind written the way a person or model writes it: plural, singular (`deployment`), the API name (`Deployment`) or kubectl's short name (`svc`, `cm`, `ing`).
pub fn lenient_kind(k: &str) -> Option<Kind> {
    let k = k.trim().to_lowercase();
    if let Some(x) = Kind::from_resource(&k) {
        return Some(x);
    }
    let short = match k.as_str() {
        "po" => "pods",
        "deploy" => "deployments",
        "sts" => "statefulsets",
        "ds" => "daemonsets",
        "rs" => "replicasets",
        "svc" => "services",
        "ing" => "ingresses",
        "cm" => "configmaps",
        "pvc" => "persistentvolumeclaims",
        "sa" => "serviceaccounts",
        "ns" => "namespaces",
        "no" => "nodes",
        other => other,
    };
    Kind::ALL.iter().copied().find(|x| x.resource() == short || x.api_kind().to_lowercase() == short || x.resource().strip_suffix('s') == Some(short) || x.resource().strip_suffix("es") == Some(short))
}

fn kind_of(args: &Value, default: Option<Kind>) -> Result<Kind, String> {
    match Some(text(args, "kind")).filter(|k| !k.is_empty()) {
        None => default.ok_or_else(|| "give the kind (pods, deployments, services ...)".to_string()),
        Some(k) => lenient_kind(k).ok_or_else(|| format!("`{k}` is not a kind of object this screen knows (try pods, deployments, services, ingresses, configmaps, jobs, nodes, namespaces)")),
    }
}

fn cut(lines: &[String], max: usize) -> String {
    let mut out = lines.iter().take(max).cloned().collect::<Vec<_>>().join("\n");
    if lines.len() > max {
        out.push_str(&format!("\n... and {} more", lines.len() - max));
    }
    out
}

fn failure(c: &Cluster) -> String {
    match c {
        Cluster::KubectlMissing => "kubectl is not available on this computer".into(),
        Cluster::Unreachable(w) | Cluster::Forbidden(w) | Cluster::Failed(w) => w.clone(),
        Cluster::Ok => String::new(),
    }
}

/// `k8s_clusters`, `k8s_list` and `k8s_get`: read, never change.
pub fn read(be: &dyn Backend, name: &str, args: &Value) -> Result<String, String> {
    if name == CLUSTERS {
        let all = be.clusters();
        if all.is_empty() {
            return Ok("No cluster is set up for this account.".into());
        }
        be.audit("k8s.chat.clusters", &format!("{} clusters", all.len()));
        return Ok(all.iter().map(|c| format!("{}  {}  changes: {}", c.id, c.name, if be.may_change(&c.id).is_ok() { "can be allowed (each one asks)" } else { "read-only" })).collect::<Vec<_>>().join("\n"));
    }
    let c = pick(be, args)?;
    let now = be.now();
    if name == LIST {
        let kind = kind_of(args, Some(Kind::Pods))?;
        let ns = text(args, "namespace");
        if !ns.is_empty() && !valid_label(ns) {
            return Err(format!("`{ns}` is not a namespace name"));
        }
        let scope = if ns.is_empty() || !kind.namespaced() { Scope::All } else { Scope::Ns(ns.to_string()) };
        let l = kx::list(&*c.kube, &c.target, &scope, kind, now);
        be.audit("k8s.chat.list", &format!("{} {}", c.id, kind.resource()));
        if !matches!(l.cluster, Cluster::Ok) {
            return Err(failure(&l.cluster));
        }
        let with_ns = scope == Scope::All && kind.namespaced();
        let head: Vec<String> = kx::columns(kind, with_ns).iter().map(|x| x.title.to_string()).collect();
        let mut lines = vec![format!("{}: {} {}\n{}", c.name, kx::count_line(kind, &l.rows, l.total), if ns.is_empty() { "in all namespaces".to_string() } else { format!("in {ns}") }, head.join(" | "))];
        lines.extend(l.rows.iter().map(|r| r.cells.join(" | ")));
        return Ok(cut(&lines, MAX_ROWS + 1));
    }
    // GET
    let kind = kind_of(args, None)?;
    let (ns, obj) = (text(args, "namespace"), text(args, "name"));
    if obj.is_empty() {
        return Err("give the object's name".into());
    }
    if kind.namespaced() && ns.is_empty() {
        return Err(format!("{} live in a namespace: give `namespace`", kind.label().to_lowercase()));
    }
    let ns = if kind.namespaced() { ns } else { "" };
    let what = Some(text(args, "what")).filter(|w| !w.is_empty()).unwrap_or("summary");
    let result = match what {
        "summary" | "yaml" => {
            let mut v = kx::get_object(&*c.kube, &c.target, kind, ns, obj)?;
            if kind == Kind::Secrets {
                kx::scrub_secret(&mut v);
            }
            if what == "yaml" {
                cut(&kx::object_yaml(kind, &v, false).lines().map(String::from).collect::<Vec<_>>(), MAX_LINES)
            } else {
                kx::summary(kind, &v, now).iter().map(|(k, x)| format!("{k}: {x}")).collect::<Vec<_>>().join("\n")
            }
        }
        "events" => {
            let ev = kx::object_events(&*c.kube, &c.target, kind, ns, obj, now)?;
            if ev.is_empty() {
                "No events for this object.".to_string()
            } else {
                cut(&ev.iter().map(|e| format!("{} {} {} x{} {}", crate::k8s::age_text(e.age), e.kind, e.reason, e.count, e.message)).collect::<Vec<_>>(), MAX_LINES)
            }
        }
        "logs" => {
            if kind != Kind::Pods {
                return Err("logs are for pods".into());
            }
            let tail = args["tail"].as_u64().unwrap_or(100).clamp(1, 2000) as usize;
            let req = LogReq { container: text(args, "container").to_string(), previous: args["previous"].as_bool().unwrap_or(false), tail, since_time: None };
            let lines = kx::fetch_logs(&*c.kube, &c.target, ns, obj, &req)?;
            if lines.is_empty() {
                "No log lines.".to_string()
            } else {
                let all: Vec<String> = lines.iter().map(|l| if l.ts.is_empty() { l.text.clone() } else { format!("{} {}", l.ts, l.text) }).collect();
                // the end of the log is what matters: keep the newest lines
                let from = all.len().saturating_sub(MAX_LINES);
                all[from..].join("\n")
            }
        }
        other => return Err(format!("`what` is summary, yaml, events or logs, not `{other}`")),
    };
    be.audit("k8s.chat.get", &format!("{} {}/{}/{} {what}", c.id, kind.resource(), ns, obj));
    Ok(format!("{} {}{}/{} ({what})\n{result}", c.name, kind.resource(), if ns.is_empty() { String::new() } else { format!(" {ns}") }, obj))
}

/// The model's action for a `k8s_change` call, with the cluster it is for.
fn parse(be: &dyn Backend, args: &Value) -> Result<(Cluster1, Action), String> {
    let c = pick(be, args)?;
    let (mut ns, name) = (text(args, "namespace").to_string(), text(args, "name").to_string());
    if name.is_empty() {
        return Err("give the object's name".into());
    }
    // KI-48312: no namespace named: the developer namespace of this computer, the one apply, k8s_run and k8s_read use
    if ns.is_empty() && !matches!(text(args, "action"), "cordon" | "uncordon") {
        ns = be.default_namespace(&c.id)?.unwrap_or_default();
    }
    let action = text(args, "action");
    let kind = |default: Option<Kind>| kind_of(args, default);
    let a = match action {
        "restart" => Action::Restart { kind: kind(None)?, ns, name },
        "scale" => {
            let r = args["replicas"].as_u64().ok_or("give `replicas` (0 to 1000)")?;
            Action::Scale { kind: kind(None)?, ns, name, replicas: u32::try_from(r).unwrap_or(u32::MAX) }
        }
        "delete_pod" => Action::DeletePod { ns, name },
        "cordon" => Action::Cordon { node: name },
        "uncordon" => Action::Uncordon { node: name },
        "delete" => Action::Delete { kind: kind(None)?, ns, name },
        other => return Err(format!("`action` is restart, scale, delete_pod, cordon, uncordon or delete, not `{other}`")),
    };
    a.validate()?;
    // the system namespaces of the cluster are never changed by chat (the objects a chat makes live in the person's own namespaces)
    if let Action::Restart { ns, .. } | Action::Scale { ns, .. } | Action::DeletePod { ns, .. } | Action::Delete { ns, .. } = &a {
        if ["kube-system", "kube-public", "kube-node-lease"].contains(&ns.as_str()) {
            return Err(format!("`{ns}` is a system namespace of the cluster: the chat changes objects in the developer namespace and the person's own namespaces only"));
        }
    }
    if !matches!(a, Action::Cordon { .. } | Action::Uncordon { .. }) && matches!(&a, Action::Restart { ns, .. } | Action::Scale { ns, .. } | Action::DeletePod { ns, .. } | Action::Delete { ns, .. } if ns.is_empty()) {
        return Err("give the object's `namespace`".into());
    }
    be.may_change(&c.id)?;
    Ok((c, a))
}

/// The card the person approves.
pub fn card(be: &dyn Backend, args: &Value) -> Result<String, String> {
    let (c, a) = parse(be, args)?;
    let extra = match a.confirm() {
        Confirm::TypeName(n) => format!("\nThis removes `{n}` for good; your yes here is the confirmation (the screen asks for the name typed)."),
        Confirm::Click => String::new(),
    };
    let ns_line = match &a {
        Action::Restart { ns, .. } | Action::Scale { ns, .. } | Action::DeletePod { ns, .. } | Action::Delete { ns, .. } => format!("\nIn the namespace {ns}."),
        _ => String::new(),
    };
    Ok(format!("{}\nOn the cluster “{}”.{ns_line}\n{}{extra}", a.title(), c.name, a.warning(true)))
}

/// Run an approved change. The result is the model's own one-line result.
pub fn change(be: &dyn Backend, args: &Value) -> Result<String, String> {
    let (c, a) = parse(be, args)?;
    be.audit(a.audit_name(), &format!("{} via chat", a.audit_detail(&c.id)));
    let mut lines: Vec<String> = Vec::new();
    let r = kx::run_action(&*c.kube, &c.target, &a, &mut |l: &str| lines.push(l.to_string()));
    match r {
        Ok(m) => Ok(format!("{m}\n{}", lines.iter().take(20).cloned().collect::<Vec<_>>().join("\n")).trim().to_string()),
        Err(e) => Err(format!("{} failed: {e}", a.title())),
    }
}

pub fn describe(args: &Value) -> String {
    format!("{} {} {}", text(args, "action").replace('_', " "), text(args, "kind"), text(args, "name")).split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "k8schat_tests.rs"]
mod tests;
