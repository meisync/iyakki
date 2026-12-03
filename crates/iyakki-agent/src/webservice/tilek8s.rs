//! The `k8s` domain of the browser tile host (F-SDK-4800): what the K8S tile (`iyakki-app-k8s`, the wire is written in its `core_port.rs`) asks of the core, answered over the SDK's
//! `K8sPort`: the clusters the person may see and the choice, the kinds, the namespaces, the table of the chosen kind and one object's Summary, YAML, Events, Logs, Related and
//! Instances. The answers are the plain data of `iyakki_ui_sdk::k8s`, so the host side is the same trait the shell's port implements and a made-up cluster (`MemK8s`) can stand in for
//! the machine in a test. Only reads are served: the changes, the forwards, the shell in a pod and the secret's values are not calls a tile may make (the port's own sentence says so).
//!
//! A machine that has no real cluster port (the default of [`super::deps::Extras::tile_domain`]) refuses each call in words and the tile says so on its page.

use super::tiledomain::{args, lock, text, TileDomain};
use iyakki_ui_sdk::k8s::{ClusterState, Detail, Feed, Health, K8sPort, Load, LogAsk, ObjKey, Tab};
use serde_json::{json, Value};
use std::sync::Mutex;

fn failed(e: String) -> String {
    json!({ "error": e }).to_string()
}

fn done(r: Result<(), String>) -> String {
    match r {
        Ok(()) => json!({}).to_string(),
        Err(e) => failed(e),
    }
}

fn state_json(s: &ClusterState) -> Value {
    match s {
        ClusterState::Running => json!({ "k": "running" }),
        ClusterState::Starting(w) => json!({ "k": "starting", "why": w }),
        ClusterState::Stopped => json!({ "k": "stopped" }),
        ClusterState::NotSet => json!({ "k": "not_set" }),
        ClusterState::Failed(w) => json!({ "k": "failed", "why": w }),
        ClusterState::Unknown => json!({ "k": "unknown" }),
    }
}

fn health_word(h: Health) -> &'static str {
    match h {
        Health::Good => "good",
        Health::Warn => "warn",
        Health::Bad => "bad",
        Health::Idle => "idle",
    }
}

fn feed_json(f: &Feed) -> Value {
    match f {
        Feed::Loading => json!({ "k": "loading" }),
        Feed::Ready => json!({ "k": "ready" }),
        Feed::Stale(w) => json!({ "k": "stale", "why": w }),
        Feed::Failed(w) => json!({ "k": "failed", "why": w }),
    }
}

fn load_json<T>(l: &Load<T>, f: impl Fn(&T) -> Value) -> Value {
    match l {
        Load::Idle => json!({ "k": "idle" }),
        Load::Loading => json!({ "k": "loading" }),
        Load::Failed(w) => json!({ "k": "failed", "why": w }),
        Load::Ready(v) => json!({ "k": "ready", "v": f(v) }),
    }
}

fn tab_of(w: &str) -> Tab {
    match w {
        "yaml" => Tab::Yaml,
        "events" => Tab::Events,
        "logs" => Tab::Logs,
        "related" => Tab::Related,
        "instances" => Tab::Instances,
        _ => Tab::Summary,
    }
}

fn detail_json(d: &Detail) -> Value {
    json!({
        "summary": load_json(&d.summary, |v| json!(v.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>())),
        "yaml": load_json(&d.yaml, |v| json!(v)),
        "events": load_json(&d.events, |v| json!(v.iter().map(|e| json!({ "kind": e.kind, "reason": e.reason, "message": e.message, "age": e.age, "count": e.count })).collect::<Vec<_>>())),
        "logs": load_json(&d.logs, |v| json!(v)),
        "containers": d.containers,
        "related": load_json(&d.related, |v| json!(v.iter().map(|r| json!({ "relation": r.relation, "kind": r.kind, "namespace": r.namespace, "name": r.name, "note": r.note })).collect::<Vec<_>>())),
        "instances": load_json(&d.instances, |i| json!({ "crd": i.crd, "rows": i.rows.iter().map(|r| json!({ "name": r.name, "namespace": r.namespace, "age": r.age, "status": r.status })).collect::<Vec<_>>(), "total": i.total })),
        "revealed": d.revealed,
    })
}

/// Run one call of the tile on a port; the text is the JSON `CoreK8s` decodes.
pub fn call_on(port: &mut dyn K8sPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "clusters" => json!({ "clusters": port.clusters().iter().map(|c| json!({ "key": c.key, "label": c.label, "phrase": c.phrase, "state": state_json(&c.state), "current": c.current })).collect::<Vec<_>>() }).to_string(),
        "select_cluster" => {
            let r = port.select_cluster(text(&a, "key"));
            if r.is_ok() {
                // the key is the person's own cluster name: the audit line names the call only
                audit("k8s.select", "cluster");
            }
            done(r)
        }
        "start_cluster" => {
            let r = port.start_cluster();
            if r.is_ok() {
                audit("k8s.start", "cluster");
            }
            done(r)
        }
        "kinds" => json!({ "kinds": port.kinds().iter().map(|k| json!({ "id": k.id, "label": k.label, "namespaced": k.namespaced })).collect::<Vec<_>>() }).to_string(),
        "namespaces" => {
            let n = port.namespaces();
            json!({ "rows": n.rows.iter().map(|r| json!({ "name": r.name, "phase": r.phase, "pods": r.pods, "failing": r.failing })).collect::<Vec<_>>(), "pods_known": n.pods_known }).to_string()
        }
        "view" => {
            let (namespace, kind) = port.view();
            json!({ "namespace": namespace, "kind": kind }).to_string()
        }
        "set_view" => {
            port.set_view(text(&a, "namespace"), text(&a, "kind"));
            json!({}).to_string()
        }
        "table" => {
            let t = port.table();
            json!({
                "kind": t.kind,
                "columns": t.columns.iter().map(|c| json!({ "title": c.title, "weight": c.weight, "prio": c.prio })).collect::<Vec<_>>(),
                "rows": t.rows.iter().map(|r| json!({ "name": r.name, "ns": r.ns, "cells": r.cells, "health": health_word(r.health), "warn": r.warn })).collect::<Vec<_>>(),
                "count_line": t.count_line,
                "feed": feed_json(&t.feed),
            })
            .to_string()
        }
        "refresh" => {
            port.refresh();
            json!({}).to_string()
        }
        "detail" => {
            let k = a.get("key").cloned().unwrap_or(Value::Null);
            let key = ObjKey { kind: text(&k, "kind").to_string(), ns: text(&k, "ns").to_string(), name: text(&k, "name").to_string() };
            if key.kind.is_empty() || key.name.is_empty() || key.name.len() > 253 || key.kind.len() > 64 || key.ns.len() > 253 {
                return Ok(failed("name the object: a kind and a name".into()));
            }
            let l = a.get("logs").cloned().unwrap_or(Value::Null);
            let tail = l.get("tail").and_then(Value::as_u64).unwrap_or(LogAsk::TAILS[0] as u64);
            let ask = LogAsk { container: text(&l, "container").chars().take(253).collect(), previous: l.get("previous").and_then(Value::as_bool).unwrap_or(false), tail: (tail as usize).clamp(1, *LogAsk::TAILS.last().unwrap_or(&2000)) };
            detail_json(&port.detail(&key, tab_of(text(&a, "tab")), &ask)).to_string()
        }
        _ => return Err("unknown method".into()),
    })
}

/// One person's K8S domain over a port.
pub struct K8sDomain(Mutex<Box<dyn K8sPort + Send>>);

impl K8sDomain {
    pub fn new(port: Box<dyn K8sPort + Send>) -> K8sDomain {
        K8sDomain(Mutex::new(port))
    }
}

impl TileDomain for K8sDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::k8s::MemK8s;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn the_clusters_kinds_namespaces_table_and_an_objects_parts_leave_in_the_wire_the_tile_reads() {
        let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut m = MemK8s::demo();
        let c = j(call_on(&mut m, &audit, "clusters", "{}"));
        let cl = c["clusters"].as_array().unwrap();
        assert!(!cl.is_empty() && cl.iter().all(|x| x["state"]["k"].is_string() && x["key"].is_string()), "{c}");
        let k = j(call_on(&mut m, &audit, "kinds", "{}"));
        assert!(k["kinds"].as_array().unwrap().iter().any(|x| x["id"] == "pods"), "{k}");
        let n = j(call_on(&mut m, &audit, "namespaces", "{}"));
        assert!(n["rows"].is_array() && n["pods_known"].is_boolean(), "{n}");
        assert!(j(call_on(&mut m, &audit, "view", "{}"))["kind"].is_string());
        assert_eq!(j(call_on(&mut m, &audit, "set_view", r#"{"namespace":"","kind":"pods"}"#)), json!({}));
        let t = j(call_on(&mut m, &audit, "table", "{}"));
        for key in ["kind", "columns", "rows", "count_line", "feed"] {
            assert!(t.get(key).is_some(), "{key} in {t}");
        }
        let row = &t["rows"][0];
        for key in ["name", "ns", "cells", "health", "warn"] {
            assert!(row.get(key).is_some(), "{key} in {row}");
        }
        let (ns, name) = (row["ns"].as_str().unwrap(), row["name"].as_str().unwrap());
        let ask = json!({ "key": { "kind": "pods", "ns": ns, "name": name }, "tab": "summary", "logs": { "container": "", "previous": false, "tail": 100 } }).to_string();
        let d = j(call_on(&mut m, &audit, "detail", &ask));
        for key in ["summary", "yaml", "events", "logs", "related", "instances", "containers", "revealed"] {
            assert!(d.get(key).is_some(), "{key} in {d}");
        }
        assert!(d["summary"]["k"].is_string());
        call_on(&mut m, &audit, "refresh", "{}").unwrap();
        assert!(j(call_on(&mut m, &audit, "detail", r#"{"key":{"kind":"","ns":"","name":""}}"#))["error"].is_string(), "an object with no name is refused in words");
        // a change is not a call a tile may make
        for method in ["run_change", "plan_change", "set_allow", "reveal", "start_forward", "terminal"] {
            assert!(call_on(&mut m, &audit, method, "{}").is_err(), "{method}");
        }
        assert!(call_on(&mut m, &audit, "table", "not json").is_err());
        assert!(lines.lock().unwrap().iter().all(|l| !l.contains(name)), "no object name in an audit line");
    }

    #[test]
    fn a_cluster_is_chosen_and_started_with_one_audit_line_each_that_names_no_cluster() {
        let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut m = MemK8s::demo();
        let key = j(call_on(&mut m, &audit, "clusters", "{}"))["clusters"][0]["key"].as_str().unwrap().to_string();
        assert_eq!(j(call_on(&mut m, &audit, "select_cluster", &json!({ "key": key }).to_string())), json!({}));
        assert!(j(call_on(&mut m, &audit, "select_cluster", r#"{"key":"no-such-cluster"}"#))["error"].is_string());
        let _ = call_on(&mut m, &audit, "start_cluster", "{}");
        let l = lines.lock().unwrap();
        assert_eq!(l.iter().filter(|x| x.starts_with("k8s.select|")).count(), 1, "{l:?}");
        assert!(l.iter().all(|x| !x.contains(&key)), "{l:?}");
    }
}
