//! The core-backed K8S port of the WASM tile (row F-SDK-4800): the app's [`K8sPort`] over the tile's one door, `call("k8s", method, json)`. The host checks the manifest's
//! capability (`k8s`) before a call reaches the core; the core decides which clusters the person may see, runs every read against the chosen cluster with the person's own
//! rights and writes the audit lines. The reads: the clusters, the kinds, the namespaces, the table and an object's Summary, YAML, Events, Logs, Related and
//! Instances. The changes (F-SDK-4800, lane N3: `allow`, `set_allow`, `plan_change`, `run_change`, `run_state`; a change is `{"key": {"kind", "ns", "name"}, "change": {"id",
//! "replicas", "path"}, "typed"}`, a card is `{"title", "warning", "type_name", "replicas", "yes", "danger", "cluster"}`, a run is `{"k": "idle" | "running" | "done", "title",
//! "ok", "text", "lines"}`) are on the wire with the app's own card in front; the port-forwards, the shell in a pod, the cloud launch and the secret's values are not part of
//! it: each stays the port's own default sentence. A host that does not know the domain refuses each call and the app shows the sentence.
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}`):
//!
//! * `clusters` → `{"clusters": [{"key", "label", "phrase", "state": {"k": "running" | "starting" | "stopped" | "not_set" | "failed" | "unknown", "why"}, "current"}]}`;
//!   `select_cluster` `{"key"}` and `start_cluster` → `{}`; `kinds` → `{"kinds": [{"id", "label", "namespaced"}]}`;
//! * `namespaces` → `{"rows": [{"name", "phase", "pods", "failing"}], "pods_known"}`; `view` → `{"namespace", "kind"}`; `set_view` `{"namespace", "kind"}`; `refresh`;
//! * `table` → `{"kind", "columns": [{"title", "weight", "prio"}], "rows": [{"name", "ns", "cells", "health": "good" | "warn" | "bad" | "idle", "warn"}], "count_line",
//!   "feed": {"k": "loading" | "ready" | "stale" | "failed", "why"}}`;
//! * `detail` `{"key": {"kind", "ns", "name"}, "tab": "summary" | "yaml" | "events" | "logs" | "related" | "instances", "logs": {"container", "previous", "tail"}}` →
//!   `{"summary", "yaml", "events", "logs", "related", "instances", "containers", "revealed"}` where each part is `{"k": "idle" | "loading" | "ready" | "failed", "v", "why"}`
//!   (summary: `[[label, value]]`, yaml and logs: `[line]`, events: `[{"kind", "reason", "message", "age", "count"}]`, related: `[{"relation", "kind", "namespace", "name",
//!   "note"}]`, instances: `{"crd", "rows": [{"name", "namespace", "age", "status"}], "total"}`).

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::k8s::{Allow, Change, ChangeCard, RunState, ClusterRow, ClusterState, ColSpec, Detail, EventLine, Feed, Health, InstRow, Instances, K8sPort, KindRow, Load, LogAsk, Namespaces, NsRow, ObjKey, RelRow, ResRow, ResTable, Tab};
use serde_json::{json, Value};

/// What a call that no core answered says.
const GONE: &str = "Clusters are not available here.";

pub struct CoreK8s<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreK8s<S> {
    pub fn new(door: Shared<S>) -> CoreK8s<S> {
        CoreK8s { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("k8s", method, &args).map_err(|e| if e.trim().is_empty() { GONE.to_string() } else { e })?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
}

fn rows<T>(v: Option<&Value>, f: impl Fn(&Value) -> T) -> Vec<T> {
    v.and_then(Value::as_array).map(|a| a.iter().map(f).collect()).unwrap_or_default()
}

fn state_of(v: Option<&Value>) -> ClusterState {
    let why = v.map(|x| s(x, "why")).unwrap_or_default();
    match v.and_then(|x| x.get("k")).and_then(Value::as_str).unwrap_or("") {
        "running" => ClusterState::Running,
        "starting" => ClusterState::Starting(why),
        "stopped" => ClusterState::Stopped,
        "not_set" => ClusterState::NotSet,
        "failed" => ClusterState::Failed(why),
        _ => ClusterState::Unknown,
    }
}

fn health_of(w: &str) -> Health {
    match w {
        "good" => Health::Good,
        "warn" => Health::Warn,
        "bad" => Health::Bad,
        _ => Health::Idle,
    }
}

fn feed_of(v: Option<&Value>) -> Feed {
    let why = v.map(|x| s(x, "why")).unwrap_or_default();
    match v.and_then(|x| x.get("k")).and_then(Value::as_str).unwrap_or("") {
        "ready" => Feed::Ready,
        "stale" => Feed::Stale(why),
        "failed" => Feed::Failed(why),
        _ => Feed::Loading,
    }
}

/// A part of an object's detail: `{"k", "v", "why"}`.
fn load_of<T>(v: Option<&Value>, f: impl Fn(&Value) -> T) -> Load<T> {
    let Some(v) = v else { return Load::Idle };
    match v.get("k").and_then(Value::as_str).unwrap_or("") {
        "loading" => Load::Loading,
        "failed" => Load::Failed(s(v, "why")),
        "ready" => Load::Ready(f(v.get("v").unwrap_or(&Value::Null))),
        _ => Load::Idle,
    }
}

pub fn tab_word(t: Tab) -> &'static str {
    match t {
        Tab::Summary => "summary",
        Tab::Yaml => "yaml",
        Tab::Events => "events",
        Tab::Logs => "logs",
        Tab::Related => "related",
        Tab::Instances => "instances",
    }
}

impl<S: Source> K8sPort for CoreK8s<S> {
    fn clusters(&mut self) -> Vec<ClusterRow> {
        let Ok(v) = self.call("clusters", json!({})) else { return Vec::new() };
        rows(v.get("clusters"), |c| ClusterRow { key: s(c, "key"), label: s(c, "label"), phrase: s(c, "phrase"), state: state_of(c.get("state")), current: c.get("current").and_then(Value::as_bool).unwrap_or(false) })
    }

    fn select_cluster(&mut self, key: &str) -> Result<(), String> {
        self.call("select_cluster", json!({ "key": key })).map(|_| ())
    }

    fn start_cluster(&mut self) -> Result<(), String> {
        self.call("start_cluster", json!({})).map(|_| ())
    }

    fn kinds(&mut self) -> Vec<KindRow> {
        let Ok(v) = self.call("kinds", json!({})) else { return Vec::new() };
        rows(v.get("kinds"), |k| KindRow { id: s(k, "id"), label: s(k, "label"), namespaced: k.get("namespaced").and_then(Value::as_bool).unwrap_or(false) })
    }

    fn namespaces(&mut self) -> Namespaces {
        let Ok(v) = self.call("namespaces", json!({})) else { return Namespaces::default() };
        Namespaces {
            rows: rows(v.get("rows"), |r| NsRow { name: s(r, "name"), phase: s(r, "phase"), pods: r.get("pods").and_then(Value::as_u64).unwrap_or(0) as usize, failing: r.get("failing").and_then(Value::as_u64).unwrap_or(0) as usize }),
            pods_known: v.get("pods_known").and_then(Value::as_bool).unwrap_or(false),
        }
    }

    fn view(&mut self) -> (String, String) {
        match self.call("view", json!({})) {
            Ok(v) => (s(&v, "namespace"), s(&v, "kind")),
            Err(_) => (String::new(), String::new()),
        }
    }

    fn set_view(&mut self, namespace: &str, kind: &str) {
        let _ = self.call("set_view", json!({ "namespace": namespace, "kind": kind }));
    }

    fn table(&mut self) -> ResTable {
        match self.call("table", json!({})) {
            Ok(v) => ResTable {
                kind: s(&v, "kind"),
                columns: rows(v.get("columns"), |c| ColSpec { title: s(c, "title"), weight: c.get("weight").and_then(Value::as_f64).unwrap_or(1.0) as f32, prio: c.get("prio").and_then(Value::as_u64).unwrap_or(0) as u8 }),
                rows: rows(v.get("rows"), |r| ResRow { name: s(r, "name"), ns: s(r, "ns"), cells: strings(r.get("cells")), health: health_of(&s(r, "health")), warn: r.get("warn").and_then(Value::as_bool).unwrap_or(false) }),
                count_line: s(&v, "count_line"),
                feed: feed_of(v.get("feed")),
            },
            Err(e) => ResTable::empty("", Feed::Failed(e)),
        }
    }

    fn refresh(&mut self) {
        let _ = self.call("refresh", json!({}));
    }

    fn detail(&mut self, key: &ObjKey, tab: Tab, logs: &LogAsk) -> Detail {
        let args = json!({ "key": { "kind": key.kind, "ns": key.ns, "name": key.name }, "tab": tab_word(tab), "logs": { "container": logs.container, "previous": logs.previous, "tail": logs.tail } });
        match self.call("detail", args) {
            Ok(v) => Detail {
                summary: load_of(v.get("summary"), |x| rows(Some(x), |p| (p.get(0).and_then(Value::as_str).unwrap_or("").to_string(), p.get(1).and_then(Value::as_str).unwrap_or("").to_string()))),
                yaml: load_of(v.get("yaml"), |x| strings(Some(x))),
                events: load_of(v.get("events"), |x| {
                    rows(Some(x), |e| EventLine { kind: s(e, "kind"), reason: s(e, "reason"), message: s(e, "message"), age: s(e, "age"), count: e.get("count").and_then(Value::as_i64).unwrap_or(0) })
                }),
                logs: load_of(v.get("logs"), |x| strings(Some(x))),
                containers: strings(v.get("containers")),
                related: load_of(v.get("related"), |x| rows(Some(x), |r| RelRow { relation: s(r, "relation"), kind: s(r, "kind"), namespace: s(r, "namespace"), name: s(r, "name"), note: s(r, "note") })),
                instances: load_of(v.get("instances"), |x| Instances {
                    crd: s(x, "crd"),
                    rows: rows(x.get("rows"), |r| InstRow { name: s(r, "name"), namespace: s(r, "namespace"), age: s(r, "age"), status: s(r, "status") }),
                    total: x.get("total").and_then(Value::as_u64).unwrap_or(0) as usize,
                }),
                revealed: v.get("revealed").and_then(Value::as_bool).unwrap_or(false),
            },
            Err(e) => {
                let mut d = Detail::idle();
                d.summary = Load::Failed(e);
                d
            }
        }
    }

    // ---- F-SDK-4800 (lane N3): the changes. The app asks the person first (the card); the host plans again and checks the port's switch and the typed name.
    fn allow(&mut self) -> Allow {
        match self.call("allow", json!({})) {
            Ok(v) => Allow { on: v.get("on").and_then(Value::as_bool).unwrap_or(false), blocked: v.get("blocked").and_then(Value::as_str).map(String::from) },
            Err(e) => Allow { on: false, blocked: Some(e) },
        }
    }

    fn set_allow(&mut self, on: bool) -> Result<(), String> {
        self.call("set_allow", json!({ "on": on })).map(|_| ())
    }

    fn plan_change(&mut self, key: &ObjKey, change: &Change) -> Result<ChangeCard, String> {
        let v = self.call("plan_change", change_args(key, change, ""))?;
        let c = v.get("card").cloned().unwrap_or(Value::Null);
        Ok(ChangeCard {
            title: s(&c, "title"),
            warning: s(&c, "warning"),
            type_name: c.get("type_name").and_then(Value::as_str).map(String::from),
            replicas: c.get("replicas").and_then(Value::as_u64).map(|n| n as u32),
            yes: s(&c, "yes"),
            danger: c.get("danger").and_then(Value::as_bool).unwrap_or(false),
            cluster: s(&c, "cluster"),
        })
    }

    fn run_change(&mut self, key: &ObjKey, change: &Change, typed: &str) -> Result<(), String> {
        self.call("run_change", change_args(key, change, typed)).map(|_| ())
    }

    fn run_state(&mut self) -> RunState {
        match self.call("run_state", json!({})) {
            Ok(v) => match s(&v, "k").as_str() {
                "running" => RunState::Running { title: s(&v, "title"), lines: strings(v.get("lines")) },
                "done" => RunState::Done { title: s(&v, "title"), result: if v.get("ok").and_then(Value::as_bool).unwrap_or(false) { Ok(s(&v, "text")) } else { Err(s(&v, "text")) }, lines: strings(v.get("lines")) },
                _ => RunState::Idle,
            },
            Err(_) => RunState::Idle,
        }
    }
}

/// The arguments of `plan_change` and `run_change`: `{"key": {"kind", "ns", "name"}, "change": {"id", "replicas", "path"}, "typed"}`.
fn change_args(key: &ObjKey, change: &Change, typed: &str) -> Value {
    let (replicas, path) = match change {
        Change::Scale(n) => (*n, String::new()),
        Change::Apply(p) => (0, p.clone()),
        _ => (0, String::new()),
    };
    json!({ "key": { "kind": key.kind, "ns": key.ns, "name": key.name }, "change": { "id": change.id(), "replicas": replicas, "path": path }, "typed": typed })
}
