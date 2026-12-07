//! The chat tools of the second K8S slice (row F-SDK-1122): free reads of the forwards that run, of the objects related to one and of the instances of a custom resource
//! definition; asking tools to start and stop a forward, to show a secret's values on the screen and to open a shell in a pod; and a free step that hides the values again.
//! Each tool calls the function the screen's control calls, so a card, a refusal and an audit line are the screen's own. A secret's values are never read out to the
//! assistant: the tool answers that they are on the screen. The older tools (`k8s_clusters`, `k8s_list`, `k8s_get`, `k8s_change`, `k8s_apply_yaml`) are the core's.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::k8s::{FwdAsk, Load, ObjKey, Tab};
use iyakki_ui_sdk::toolargs::Args;

use super::{K8sApp, Page};

/// F-SDK-2100: the arguments of the two cloud tools.
const CLOUD_ARGS: &str = "{\"type\":\"object\",\"properties\":{\"tenant\":{\"type\":\"string\"},\"image\":{\"type\":\"string\"},\"vault\":{\"type\":\"string\"},\"vault_url\":{\"type\":\"string\"},\"push_to\":{\"type\":\"string\"},\"routes\":{\"type\":\"string\"}},\"required\":[\"tenant\"]}";

/// The most lines one tool answer lists; the answer says how many more there are.
const MOST_ROWS: usize = 60;

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let obj = "{\"type\":\"object\",\"properties\":{\"kind\":{\"type\":\"string\"},\"namespace\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"}},\"required\":[\"kind\",\"name\"]}";
    vec![
        ToolSpec::new("k8s_forwards", "List the port-forwards that run (id, local port, namespace, target, remote port)", none, false),
        ToolSpec::new(
            "k8s_forward_start",
            "Start a port-forward from this computer to a pod, service or deployment of the chosen cluster (kind pod, svc or deployment; name; remote port; optional local port; namespace, the chosen one by default)",
            "{\"type\":\"object\",\"properties\":{\"kind\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"remote\":{\"type\":\"integer\"},\"local\":{\"type\":\"integer\"},\"namespace\":{\"type\":\"string\"}},\"required\":[\"kind\",\"name\",\"remote\"]}",
            true,
        ),
        ToolSpec::new("k8s_forward_stop", "Stop a port-forward (id from k8s_forwards)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"integer\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("k8s_related", "List the objects related to one (kind as the resource name such as pods, namespace, name): owner, the pods behind a service, the node it runs on", obj, false),
        ToolSpec::new("k8s_instances", "List the instances of a custom resource definition (name of the definition, such as widgets.example.org)", "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"}},\"required\":[\"name\"]}", false),
        ToolSpec::new("k8s_secret_reveal", "Show the values of a secret on the screen (namespace, name). The values are not read out to the assistant", "{\"type\":\"object\",\"properties\":{\"namespace\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"}},\"required\":[\"namespace\",\"name\"]}", true),
        ToolSpec::new("k8s_yaml_fold", "Fold the YAML of the open object on the screen: levels 0 (every line) to 3; blocks deeper than that become one line with their line count", "{\"type\":\"object\",\"properties\":{\"levels\":{\"type\":\"integer\"}},\"required\":[\"levels\"]}", false),
        ToolSpec::new("k8s_secret_hide", "Hide the values of the secret that is shown on the screen", none, false),
        ToolSpec::new("k8s_clusters", "List the clusters this person may use, the chosen one marked with *; with none, says what to do", none, false),
        ToolSpec::new("k8s_cluster_switch", "Switch the screen to another cluster (cluster: its name or key, from k8s_clusters); the person is asked first", "{\"type\":\"object\",\"properties\":{\"cluster\":{\"type\":\"string\"}},\"required\":[\"cluster\"]}", true),
        ToolSpec::new("k8s_use_in_ide", "Hand the chosen cluster to the AI IDE as the cluster it works on (the person is asked; administrators only; recorded in the audit log)", none, true),
        ToolSpec::new("k8s_cloud_preview", "Say what Launch cloud mode would apply on the chosen cluster and what blocks it (tenant; optional image, vault none or remote or own, vault_url for a remote vault, push_to host:port/repo:tag, routes: one `host service port [https cert [vault]]` each, separated by a semicolon or a new line). Nothing is sent to the cluster", CLOUD_ARGS, false),
        ToolSpec::new("k8s_cloud_launch", "Launch cloud mode on the chosen cluster: the same checks as the preview, then the launch (the person is asked; administrators only; behind the cluster's Allow changes switch)", CLOUD_ARGS, true),
        ToolSpec::new("k8s_shell_open", "Open a shell inside a pod on the screen (namespace, pod, optional container); the person is asked again before it starts and types in it themselves", "{\"type\":\"object\",\"properties\":{\"namespace\":{\"type\":\"string\"},\"pod\":{\"type\":\"string\"},\"container\":{\"type\":\"string\"}},\"required\":[\"namespace\",\"pod\"]}", true),
    ]
}

fn cut(mut v: Vec<String>) -> String {
    let more = v.len().saturating_sub(MOST_ROWS);
    v.truncate(MOST_ROWS);
    if more > 0 {
        v.push(format!("and {more} more"));
    }
    v.join("\n")
}

impl K8sApp {
    /// What the screen said last, as the answer of a tool; a refusal is the `Err`.
    fn said(&self) -> Result<String, String> {
        match &self.status {
            Some((t, true)) => Ok(t.clone()),
            Some((t, false)) => Err(t.clone()),
            None => Ok("Done.".into()),
        }
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's control uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let s = |k: &str| args.str(k).unwrap_or("").trim().to_string();
        self.status = None;
        match tool {
            "k8s_forwards" => {
                self.open_forwards();
                if self.fwds.is_empty() {
                    return Ok("No forward runs.".into());
                }
                Ok(cut(self.fwds.iter().map(|f| format!("#{}: 127.0.0.1:{} -> {}/{}:{}", f.id, f.local, f.namespace, f.target, f.remote)).collect()))
            }
            "k8s_forward_start" => {
                let port = |k: &str| args.uint(k).map(|n| u16::try_from(n).ok().filter(|p| *p != 0).ok_or_else(|| format!("{n} is not a port (1 to 65535)"))).transpose();
                let kind = match s("kind").to_ascii_lowercase().as_str() {
                    "pod" | "pods" => "pod",
                    "svc" | "service" | "services" => "svc",
                    "deployment" | "deployments" | "deploy" => "deployment",
                    _ => return Err("The kind is pod, svc or deployment.".into()),
                };
                let name = s("name");
                if name.is_empty() {
                    return Err("Name the object to forward to.".into());
                }
                let remote = port("remote")?.ok_or("Give the port on the object (remote).")?;
                let local = port("local")?;
                let namespace = if s("namespace").is_empty() { self.scope.clone() } else { s("namespace") };
                if namespace.is_empty() {
                    return Err("Give the namespace: a forward goes to one namespace.".into());
                }
                self.start_forward(&FwdAsk { namespace, kind: kind.into(), name, remote, local });
                self.said()
            }
            "k8s_forward_stop" => {
                let id = args.uint("id").and_then(|n| u32::try_from(n).ok()).ok_or("Give the id of the forward (k8s_forwards lists them).")?;
                self.read_forwards();
                if !self.fwds.iter().any(|f| f.id == id) {
                    return Err(format!("No forward #{id} runs."));
                }
                self.stop_now(id);
                self.said()
            }
            "k8s_related" => {
                let key = ObjKey { kind: s("kind"), ns: s("namespace"), name: s("name") };
                self.open(key);
                self.choose_tab(Tab::Related);
                match &self.detail.related {
                    Load::Ready(r) if r.is_empty() => Ok("Nothing is related to this object.".into()),
                    Load::Ready(r) => Ok(cut(r.iter().map(|x| format!("{}: {} {}{}{}", x.relation, x.kind, if x.namespace.is_empty() { String::new() } else { format!("{}/", x.namespace) }, x.name, if x.note.is_empty() { String::new() } else { format!(" ({})", x.note) })).collect())),
                    Load::Failed(e) => Err(e.clone()),
                    _ => Err("Still reading: ask again in a moment.".into()),
                }
            }
            "k8s_instances" => {
                let key = ObjKey { kind: super::CRD_KIND.into(), ns: String::new(), name: s("name") };
                self.open(key);
                self.choose_tab(Tab::Instances);
                match &self.detail.instances {
                    Load::Ready(i) if i.rows.is_empty() => Ok("This definition has no instances.".into()),
                    Load::Ready(i) => {
                        let mut v: Vec<String> = i.rows.iter().map(|r| format!("{}{} {} {}", if r.namespace.is_empty() { String::new() } else { format!("{}/", r.namespace) }, r.name, r.status, r.age)).collect();
                        if i.total > i.rows.len() {
                            v.insert(0, format!("{} of {} instances are listed", i.rows.len(), i.total));
                        }
                        Ok(cut(v))
                    }
                    Load::Failed(e) => Err(e.clone()),
                    _ => Err("Still reading: ask again in a moment.".into()),
                }
            }
            "k8s_secret_reveal" => {
                let key = ObjKey { kind: "secrets".into(), ns: s("namespace"), name: s("name") };
                self.open(key.clone());
                self.reveal_now(&key);
                self.said().map(|_| format!("The values of {}/{} are shown on the screen; they are not read out here.", key.ns, key.name))
            }
            "k8s_yaml_fold" => {
                let n = args.uint("levels").ok_or("Say how many levels to fold, 0 to 3.")?;
                if n > u64::from(super::yamlfold::MAX_FOLD) {
                    return Err(format!("Fold at most {} levels.", super::yamlfold::MAX_FOLD));
                }
                self.set_fold(n as u8);
                Ok(format!("The YAML is {}.", super::yamlfold::label(self.fold_level()).to_lowercase()))
            }
            "k8s_secret_hide" => {
                if !self.detail.revealed {
                    return Ok("No secret is shown.".into());
                }
                self.reveal_toggle();
                self.said()
            }
            "k8s_clusters" => {
                self.clusters = self.port.clusters();
                if self.clusters.is_empty() {
                    return Ok(super::NO_CLUSTER.into());
                }
                Ok(cut(self
                    .clusters
                    .iter()
                    .map(|c| {
                        let mark = if c.current { "*" } else { " " };
                        if c.state.label().is_empty() { format!("{mark} {}", c.label) } else { format!("{mark} {} - {}", c.label, c.state.label()) }
                    })
                    .collect()))
            }
            "k8s_cluster_switch" => {
                let want = s("cluster");
                if want.is_empty() {
                    return Err("Name the cluster to switch to (k8s_clusters lists them).".into());
                }
                self.clusters = self.port.clusters();
                let key = self
                    .clusters
                    .iter()
                    .find(|c| c.key == want || c.label.eq_ignore_ascii_case(&want))
                    .map(|c| c.key.clone())
                    .ok_or_else(|| format!("There is no cluster {want}."))?;
                // the switcher's own function does the switch and its words; the screen goes back where it was on a refusal
                let was = self.page;
                self.page = Page::Clusters;
                self.picked(&key);
                if self.page == Page::Clusters {
                    self.page = was;
                }
                self.said()
            }
            "k8s_use_in_ide" => {
                let key = self.current().map(|c| c.key.clone()).ok_or("Choose a cluster first.")?;
                self.port.use_in_ide(&key)
            }
            "k8s_cloud_preview" | "k8s_cloud_launch" => {
                let vault = match s("vault").as_str() {
                    "" | "none" => 0,
                    "remote" => 1,
                    "own" => 2,
                    _ => return Err("The vault is none, remote or own.".into()),
                };
                let image = if s("image").is_empty() { self.port.cloud_default_image() } else { s("image") };
                let mut spec = self.cloud_spec_of(&s("tenant"), &image, vault, &s("vault_url"), &s("push_to"));
                spec.routes = iyakki_ui_sdk::k8s::parse_cloud_routes(&args.str("routes").unwrap_or("").replace(';', "\n"))?;
                let plan = self.port.cloud_preview(&spec)?;
                if tool == "k8s_cloud_preview" {
                    let mut out = plan.lines.join("\n");
                    if !plan.blockers.is_empty() {
                        out.push_str(&format!("\nBlocked: {}", plan.blockers.join(" ")));
                    }
                    return Ok(out);
                }
                if let Some(b) = plan.blockers.first() {
                    return Err(b.clone());
                }
                self.cloud_go(&spec);
                self.said()
            }
            "k8s_shell_open" => {
                let key = ObjKey { kind: "pods".into(), ns: s("namespace"), name: s("pod") };
                self.open(key);
                if !s("container").is_empty() {
                    self.ask.container = s("container");
                }
                self.open_shell();
                if self.page == Page::Shell {
                    Ok("The shell is open on the screen; the person is asked before it starts and types in it themselves.".into())
                } else {
                    self.said()
                }
            }
            other => Err(format!("{other} is not a tool of this app.")),
        }
    }
}
