//! The `k8s` domain of the browser tile host (F-SDK-4800): what the K8S tile (`iyakki-app-k8s`, the wire is written in its `core_port.rs`) asks of the core, answered over the SDK's
//! `K8sPort`: the clusters the person may see and the choice, the kinds, the namespaces, the table of the chosen kind and one object's Summary, YAML, Events, Logs, Related and
//! Instances. The answers are the plain data of `iyakki_ui_sdk::k8s`, so the host side is the same trait the shell's port implements and a made-up cluster (`MemK8s`) can stand in for
//! the machine in a test. The changes (the Allow changes switch, the card of a change, the run after the yes and how it goes; restart, scale, delete, cordon, apply ...) are served with the port's own checks and an audit line by kind; the forwards, the shell in a pod, the cloud launch and the secret's values are not calls a tile may make.
//!
//! A machine that has no real cluster port (the default of [`super::deps::Extras::tile_domain`]) refuses each call in words and the tile says so on its page.

use super::tiledomain::{args, lock, text, TileDomain};
use iyakki_ui_sdk::k8s::{Change, ClusterState, Detail, Feed, Health, K8sPort, Load, LogAsk, ObjKey, RunState, Tab};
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
        // F-SDK-4800 (lane N3): the changes. The person's yes is the card the app shows (`plan_change` is a read: nothing is sent to the cluster). `run_change` plans the
        // change again on the port first, so a call that skipped the card still meets the cluster's Allow changes switch and the typed name of a delete, and each of those
        // refusals is the port's own sentence. The audit line names the kind of change (`restart`, `scale`, `delete`, `apply` ...), never the object, a namespace, a file
        // path or a number. Not served and not to be: the secret's values, the port-forwards, the shell in a pod and the cloud launch.
        "allow" => {
            let al = port.allow();
            json!({ "on": al.on, "blocked": al.blocked }).to_string()
        }
        "set_allow" => {
            let on = a.get("on").and_then(Value::as_bool).unwrap_or(false);
            let r = port.set_allow(on);
            if r.is_ok() {
                audit("k8s.allow", if on { "on" } else { "off" });
            }
            done(r)
        }
        "plan_change" => {
            let (key, change) = match change_of(&a) {
                Ok(x) => x,
                Err(e) => return Ok(failed(e)),
            };
            match port.plan_change(&key, &change) {
                Ok(c) => json!({ "card": { "title": c.title, "warning": c.warning, "type_name": c.type_name, "replicas": c.replicas, "yes": c.yes, "danger": c.danger, "cluster": c.cluster } }).to_string(),
                Err(e) => failed(e),
            }
        }
        "run_change" => {
            let (key, change) = match change_of(&a) {
                Ok(x) => x,
                Err(e) => return Ok(failed(e)),
            };
            // the card again: Allow changes, the object and the file are checked now, with the port's own sentence
            if let Err(e) = port.plan_change(&key, &change) {
                return Ok(failed(e));
            }
            let r = port.run_change(&key, &change, &text(&a, "typed").chars().take(253).collect::<String>());
            if r.is_ok() {
                audit("k8s.change", change.id());
            }
            done(r)
        }
        "run_state" => match port.run_state() {
            RunState::Idle => json!({ "k": "idle" }).to_string(),
            RunState::Running { title, lines } => json!({ "k": "running", "title": title, "lines": lines.iter().rev().take(200).rev().collect::<Vec<_>>() }).to_string(),
            RunState::Done { title, result, lines } => json!({ "k": "done", "title": title, "ok": result.is_ok(), "text": result.unwrap_or_else(|e| e), "lines": lines.iter().rev().take(200).rev().collect::<Vec<_>>() }).to_string(),
        },
        _ => return Err("unknown method".into()),
    })
}

/// The object and the change of a `plan_change` or `run_change` call: `{"key": {"kind", "ns", "name"}, "change": {"id", "replicas", "path"}}`. An object with no name
/// and a change the host does not know are refused in words; a path is cut at 4096 characters and a number of replicas is clamped to what a person can type.
fn change_of(a: &Value) -> Result<(ObjKey, Change), String> {
    let k = a.get("key").cloned().unwrap_or(Value::Null);
    let key = ObjKey { kind: text(&k, "kind").to_string(), ns: text(&k, "ns").to_string(), name: text(&k, "name").to_string() };
    if key.kind.len() > 64 || key.ns.len() > 253 || key.name.len() > 253 || (key.name.is_empty() && !matches!(text(a.get("change").unwrap_or(&Value::Null), "id"), "apply")) {
        return Err("name the object: a kind and a name".into());
    }
    let c = a.get("change").cloned().unwrap_or(Value::Null);
    let change = match text(&c, "id") {
        "restart" => Change::Restart,
        "scale" => Change::Scale(c.get("replicas").and_then(Value::as_u64).unwrap_or(0).min(10_000) as u32),
        "delete_pod" => Change::DeletePod,
        "cordon" => Change::Cordon,
        "uncordon" => Change::Uncordon,
        "delete" => Change::Delete,
        "apply" => Change::Apply(text(&c, "path").chars().take(4096).collect()),
        _ => return Err("That change is not one this screen makes.".into()),
    };
    Ok((key, change))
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
        // the changes are served since F-SDK-4800 (lane N3, tested below); the secret's values, the forwards and the shell in a pod are still not calls a tile may make
        for method in ["reveal", "start_forward", "terminal"] {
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

    /// A door that runs the host's `call_on` over a made-up cluster and writes the audit lines down (F-SDK-4800, the changes).
    struct ChangeDoor {
        port: MemK8s,
        audit: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }
    impl iyakki_sdk_tile::kit::Source for ChangeDoor {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            assert_eq!(domain, "k8s");
            let log = self.audit.clone();
            call_on(&mut self.port, &move |a: &str, d: &str| log.lock().unwrap().push(format!("{a} {d}")), method, json)
        }
    }

    /// F-SDK-4800 (lane N3, test first): the changes travel over the tile wire with the same questions the app asks: the Allow changes switch, the card of a change
    /// (`plan_change`, nothing is sent), the run after the yes (`run_change`, with the typed name of a delete) and how it goes (`run_state`). Both ends against each
    /// other (`CoreK8s` over `call_on` over `MemK8s`). A change the cluster switch does not allow, or a delete without its typed name, is the port's sentence and
    /// nothing runs; the audit line names the kind of change only (`k8s.change restart`), never the object, a namespace, a path or a number. To remove: this test, the
    /// arms `allow` to `run_state` in `call_on` and the same methods in `iyakki-app-k8s::core_port`.
    #[test]
    fn the_changes_travel_over_the_wire_with_their_cards_and_every_run_is_audited_by_kind_only() {
        use iyakki_app_k8s::core_port::CoreK8s;
        use iyakki_sdk_tile::ports::Shared;
        use iyakki_ui_sdk::k8s::{Change, RunState};
        use std::sync::{Arc, Mutex};
        let mem = MemK8s::demo();
        mem.add_file("/home/p/app.yaml", "kind: Deployment\n");
        let audit = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut p = CoreK8s::new(Shared::new(ChangeDoor { port: mem.clone(), audit: audit.clone() }));
        let web = ObjKey { kind: "deployments".into(), ns: "default".into(), name: "web".into() };
        // the switch is off at first; a card and a run are refused in words until the person turns it on
        assert!(!p.allow().on);
        assert!(p.plan_change(&web, &Change::Restart).unwrap_err().contains("Allow changes"));
        assert!(p.run_change(&web, &Change::Restart, "").is_err());
        assert!(mem.asked().iter().all(|a| !a.contains("restart")), "nothing ran: {:?}", mem.asked());
        p.set_allow(true).unwrap();
        assert!(p.allow().on);
        // the cards: a restart asks plainly, a delete asks for the name, a scale offers the number now
        let c = p.plan_change(&web, &Change::Restart).unwrap();
        assert!(c.title.contains("Restart") && c.yes == "Restart" && c.type_name.is_none() && !c.danger, "{c:?}");
        let c = p.plan_change(&web, &Change::Delete).unwrap();
        assert!(c.type_name.as_deref() == Some("web") && c.danger, "{c:?}");
        assert_eq!(p.plan_change(&web, &Change::Scale(5)).unwrap().replicas, Some(2));
        assert!(p.plan_change(&web, &Change::Apply("/home/p/missing.yaml".into())).is_err());
        // a run after the yes; how it goes
        p.run_change(&web, &Change::Restart, "").unwrap();
        assert!(matches!(p.run_state(), RunState::Done { result: Ok(_), .. }), "{:?}", p.run_state());
        p.run_change(&web, &Change::Scale(3), "").unwrap();
        p.run_change(&web, &Change::Apply("/home/p/app.yaml".into()), "").unwrap();
        let asked = mem.asked();
        assert!(asked.iter().any(|a| a == "restart deployments/default/web") && asked.iter().any(|a| a == "scale deployments/default/web 3") && asked.iter().any(|a| a == "apply /home/p/app.yaml"), "{asked:?}");
        // a delete needs the name typed: without it nothing runs
        let e = p.run_change(&web, &Change::Delete, "wrong").unwrap_err();
        assert!(e.contains("Type the name"), "{e}");
        assert!(mem.asked().iter().all(|a| !a.starts_with("delete")));
        p.run_change(&web, &Change::Delete, "web").unwrap();
        assert!(mem.asked().iter().any(|a| a == "delete deployments/default/web"));
        // a change that fails says why; one that takes a while is Running first
        mem.fail_next("forbidden by the cluster");
        p.run_change(&web, &Change::Restart, "").unwrap();
        assert!(matches!(p.run_state(), RunState::Done { result: Err(ref w), .. } if w.contains("forbidden")), "{:?}", p.run_state());
        mem.set_run_slow(2);
        p.run_change(&web, &Change::Restart, "").unwrap();
        assert!(matches!(p.run_state(), RunState::Running { .. }), "{:?}", p.run_state());
        // the switch off again, and an object with no name is refused before the port
        p.set_allow(false).unwrap();
        assert!(p.run_change(&web, &Change::Restart, "").is_err());
        let nameless = ObjKey { kind: "deployments".into(), ns: "default".into(), name: String::new() };
        assert!(p.plan_change(&nameless, &Change::Restart).is_err());
        // a person who is not an administrator cannot turn the switch on: the port's sentence
        mem.set_admin(false);
        assert!(p.set_allow(true).unwrap_err().contains("administrators"));
        // the audit: the kind of change, never the object, the namespace, the file or the number
        let lines = audit.lock().unwrap().clone();
        for want in ["k8s.allow on", "k8s.change restart", "k8s.change scale", "k8s.change apply", "k8s.change delete", "k8s.allow off"] {
            assert!(lines.iter().any(|l| l == want), "missing `{want}` in {lines:?}");
        }
        assert_eq!(lines.iter().filter(|l| *l == "k8s.change delete").count(), 1, "a refused delete is not a started change: {lines:?}");
        for l in &lines {
            assert!(!l.contains("web") && !l.contains("default") && !l.contains("app.yaml") && !l.contains('3'), "nothing of the object in the audit: {l}");
        }
    }

    /// F-SDK-4800 (lane N3, test first): the parity the row asks for. The same scripted cluster is drawn by the app over the in-process port (the old tile) and over
    /// the wire (`CoreK8s` over `call_on`): the table, the open object's Summary and the card of a delete say the same words. To remove: this test.
    #[test]
    fn the_app_over_the_wire_draws_the_same_words_as_over_the_in_process_port_for_one_scripted_cluster() {
        use iyakki_app_k8s::core_port::CoreK8s;
        use iyakki_app_k8s::K8sApp;
        use iyakki_sdk_tile::ports::Shared;
        use iyakki_ui_sdk::app::UiApp;
        use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
        use iyakki_ui_sdk::event::{UiEvent, UiKey};
        use iyakki_ui_sdk::host::Host;
        use iyakki_ui_sdk::look::Look;
        let words = |app: K8sApp| {
            let mut h = Host::new(app, Look::default(), Arrangement::single(1280, 900), Box::new(MemDock::knowing(&[iyakki_app_k8s::ID])), Box::new(MemWallpaper::default()));
            // beats let the table and the parts of an object load; Enter opens the first row, Esc goes back
            let mut shots: Vec<Vec<String>> = Vec::new();
            let mut now = 0u64;
            for step in 0..3 {
                for _ in 0..4 {
                    now += 600;
                    h.tick(now);
                }
                shots.push(h.record().texts().into_iter().map(String::from).collect());
                match step {
                    0 => {
                        h.event(&UiEvent::Key(UiKey::Enter));
                    }
                    _ => {
                        h.event(&UiEvent::Key(UiKey::Char('d')));
                    }
                }
            }
            shots
        };
        let direct = words(K8sApp::new(Box::new(MemK8s::demo())));
        let audit = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let wire = words(K8sApp::new(Box::new(CoreK8s::new(Shared::new(ChangeDoor { port: MemK8s::demo(), audit })))));
        assert!(direct[0].iter().any(|t| t.contains("web-6d8f9c7b5-abcde")), "the scripted cluster is drawn: {:?}", direct[0]);
        assert_eq!(direct, wire, "the same words on every screen of the script");
    }
}
