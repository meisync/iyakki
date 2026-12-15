//! The core-backed MESH port of the WASM tile (F-SDK-913): the app's [`MeshPort`] over the tile's one door, `call("mesh", method, json)`. The host checks the manifest's
//! capability (`mesh`) before a call reaches the core; the core does the HTTP request, the vault token, the host policy and the audit line, so the tile never sees
//! an address policy or a token it did not type. The browser tile host answers it (`tilemesh.rs` in `iyakki-agent`, F-SDK-2201);
//! a host that does not know the domain refuses each call and the port says so in words.
//!
//! The wire, one JSON object each way:
//!
//! * `address` → `{"address": "http://consul.local:8500"}`; `can_configure`, `has_token` → `{"yes": true}`;
//! * `save_connection` `{"address", "token"}` → `{"address": "<cleaned>"}` or `{"error": "...", "field": "address"}` (anything else in `field`: another refusal);
//! * `ask` `{"kind": "cluster"|"services"|"nodes"|"instances"|"keys"|"value"|"put"|"delete", "name"?, "key"?, "value"?}` → `{"error": "..."}` (a refusal before anything
//!   was sent) or `{"answer": {"kind", "name"?, "ok": data | "err": "..."}}`, which [`MeshPort::answers`] hands the app once;
//! * `audit` `{"action", "subject"}`.

use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::mesh::{host_of, Ask, Check, ClusterInfo, Health, Instance, Loaded, MeshPort, NodeInfo, SaveError, ServiceInfo};
use serde_json::{json, Value};

use iyakki_sdk_tile::kit::Source;

/// The door refused or did not answer.
const UNAVAILABLE: &str = "The core did not answer the Mesh call.";

pub struct CoreMesh<S: Source> {
    door: Shared<S>,
    queue: Vec<Loaded>,
}

impl<S: Source> CoreMesh<S> {
    pub fn new(door: Shared<S>) -> CoreMesh<S> {
        CoreMesh { door, queue: Vec::new() }
    }
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn list(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn health(v: &Value) -> Health {
    match v.as_str() {
        Some("passing") => Health::Passing,
        Some("warning") => Health::Warning,
        _ => Health::Critical,
    }
}

fn result<T>(v: &Value, ok: impl FnOnce(&Value) -> T) -> Result<T, String> {
    match v.get("err").and_then(Value::as_str) {
        Some(e) => Err(e.to_string()),
        None => Ok(ok(v.get("ok").unwrap_or(&Value::Null))),
    }
}

/// An answer of the core as the app's [`Loaded`]; `None` for a shape this port does not know.
fn loaded(a: &Value) -> Option<Loaded> {
    let name = text(a, "name");
    Some(match a.get("kind")?.as_str()? {
        "cluster" => Loaded::Cluster(result(a, |d| ClusterInfo { leader: text(d, "leader"), peers: list(d, "peers").iter().filter_map(|p| p.as_str().map(str::to_string)).collect(), version: text(d, "version"), datacenter: text(d, "datacenter") })),
        "services" => Loaded::Services(result(a, |d| d.as_array().map(|x| x.iter().map(|s| ServiceInfo { name: text(s, "name"), tags: list(s, "tags").iter().filter_map(|t| t.as_str().map(str::to_string)).collect() }).collect()).unwrap_or_default())),
        "nodes" => Loaded::Nodes(result(a, |d| d.as_array().map(|x| x.iter().map(|n| NodeInfo { name: text(n, "name"), address: text(n, "address") }).collect()).unwrap_or_default())),
        "instances" => Loaded::Instances(
            name,
            result(a, |d| {
                d.as_array()
                    .map(|x| {
                        x.iter()
                            .map(|i| Instance {
                                node: text(i, "node"),
                                address: text(i, "address"),
                                port: i.get("port").and_then(Value::as_u64).unwrap_or(0).min(u16::MAX as u64) as u16,
                                status: health(i.get("status").unwrap_or(&Value::Null)),
                                checks: list(i, "checks").iter().map(|c| Check { name: text(c, "name"), status: health(c.get("status").unwrap_or(&Value::Null)), output: text(c, "output") }).collect(),
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            }),
        ),
        "keys" => Loaded::Keys(name, result(a, |d| d.as_array().map(|x| x.iter().filter_map(|k| k.as_str().map(str::to_string)).collect()).unwrap_or_default())),
        "value" => Loaded::Value(name, result(a, |d| d.as_str().map(str::to_string))),
        "changed" => Loaded::Changed(name, result(a, |_| ())),
        _ => return None,
    })
}

fn request(a: &Ask) -> Value {
    match a {
        Ask::Cluster => json!({ "kind": "cluster" }),
        Ask::Services => json!({ "kind": "services" }),
        Ask::Nodes => json!({ "kind": "nodes" }),
        Ask::Instances(n) => json!({ "kind": "instances", "name": n }),
        Ask::Keys(p) => json!({ "kind": "keys", "key": p }),
        Ask::Value(k) => json!({ "kind": "value", "key": k }),
        Ask::Put(k, v) => json!({ "kind": "put", "key": k, "value": v }),
        Ask::Delete(k) => json!({ "kind": "delete", "key": k }),
    }
}

impl<S: Source> MeshPort for CoreMesh<S> {
    fn address(&mut self) -> String {
        self.door.call("mesh", "address", &json!({})).map(|v| text(&v, "address")).unwrap_or_default()
    }

    fn can_configure(&mut self) -> bool {
        matches!(self.door.call("mesh", "can_configure", &json!({})), Ok(v) if v.get("yes").and_then(Value::as_bool) == Some(true))
    }

    fn has_token(&mut self) -> bool {
        matches!(self.door.call("mesh", "has_token", &json!({})), Ok(v) if v.get("yes").and_then(Value::as_bool) == Some(true))
    }

    fn host_of(&mut self, address: &str) -> String {
        host_of(address)
    }

    fn save_connection(&mut self, address: &str, token: &str) -> Result<String, SaveError> {
        let v = self.door.call("mesh", "save_connection", &json!({ "address": address, "token": token })).map_err(|_| SaveError::Other(UNAVAILABLE.into()))?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) if v.get("field").and_then(Value::as_str) == Some("address") => Err(SaveError::Address(e.to_string())),
            Some(e) => Err(SaveError::Other(e.to_string())),
            None => Ok(text(&v, "address")),
        }
    }

    fn ask(&mut self, ask: Ask) -> Result<(), String> {
        let v = self.door.call("mesh", "ask", &request(&ask)).map_err(|_| UNAVAILABLE.to_string())?;
        if let Some(e) = v.get("error").and_then(Value::as_str) {
            return Err(e.to_string());
        }
        if let Some(l) = v.get("answer").and_then(loaded) {
            self.queue.push(l);
        }
        Ok(())
    }

    fn answers(&mut self) -> Vec<Loaded> {
        std::mem::take(&mut self.queue)
    }

    fn audit(&mut self, action: &str, subject: &str) {
        let _ = self.door.call("mesh", "audit", &json!({ "action": action, "subject": subject }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A door that answers from a script and keeps what it was asked.
    struct Script(Rc<RefCell<Vec<String>>>, fn(&str, &str, &Value) -> Result<Value, String>);

    impl Source for Script {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.0.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            (self.1)(domain, method, &a).map(|v| v.to_string())
        }
    }

    fn port(f: fn(&str, &str, &Value) -> Result<Value, String>) -> (CoreMesh<Script>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (CoreMesh::new(Shared::new(Script(log.clone(), f))), log)
    }

    #[test]
    fn every_request_is_encoded_for_the_core_and_every_answer_is_decoded_into_what_the_app_waits_for() {
        let (mut p, log) = port(|_, m, a| {
            Ok(match (m, a["kind"].as_str().unwrap_or("")) {
                ("ask", "cluster") => json!({ "answer": { "kind": "cluster", "ok": { "leader": "l", "peers": ["a", "b"], "version": "1.18", "datacenter": "dc1" } } }),
                ("ask", "services") => json!({ "answer": { "kind": "services", "ok": [{ "name": "web", "tags": ["v1"] }] } }),
                ("ask", "instances") => json!({ "answer": { "kind": "instances", "name": "web", "ok": [{ "node": "n1", "address": "10.0.0.5", "port": 80, "status": "warning", "checks": [{ "name": "http", "status": "critical", "output": "refused" }] }] } }),
                ("ask", "nodes") => json!({ "answer": { "kind": "nodes", "err": "no leader" } }),
                ("ask", "keys") => json!({ "answer": { "kind": "keys", "name": "app/", "ok": ["app/a", "app/b"] } }),
                ("ask", "value") => json!({ "answer": { "kind": "value", "name": "app/a", "ok": "blue" } }),
                ("ask", "put") => json!({ "answer": { "kind": "changed", "name": "Saved app/a", "ok": true } }),
                ("ask", "delete") => json!({ "error": "Deleting is not allowed for this account." }),
                _ => json!({}),
            })
        });
        for a in [Ask::Cluster, Ask::Services, Ask::Instances("web".into()), Ask::Nodes, Ask::Keys("app/".into()), Ask::Value("app/a".into()), Ask::Put("app/a".into(), "blue".into())] {
            p.ask(a).unwrap();
        }
        assert_eq!(p.ask(Ask::Delete("app/a".into())).unwrap_err(), "Deleting is not allowed for this account.");
        let got = p.answers();
        assert_eq!(got.len(), 7);
        assert_eq!(got[0], Loaded::Cluster(Ok(ClusterInfo { leader: "l".into(), peers: vec!["a".into(), "b".into()], version: "1.18".into(), datacenter: "dc1".into() })));
        assert_eq!(got[1], Loaded::Services(Ok(vec![ServiceInfo { name: "web".into(), tags: vec!["v1".into()] }])));
        match &got[2] {
            Loaded::Instances(n, Ok(v)) => {
                assert_eq!((n.as_str(), v[0].port, v[0].status, v[0].checks[0].status, v[0].checks[0].output.as_str()), ("web", 80, Health::Warning, Health::Critical, "refused"));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(got[3], Loaded::Nodes(Err("no leader".into())));
        assert_eq!(got[4], Loaded::Keys("app/".into(), Ok(vec!["app/a".into(), "app/b".into()])));
        assert_eq!(got[5], Loaded::Value("app/a".into(), Ok(Some("blue".into()))));
        assert_eq!(got[6], Loaded::Changed("Saved app/a".into(), Ok(())));
        assert!(p.answers().is_empty(), "each answer is handed over once");
        let l = log.borrow();
        assert!(l[0].contains("\"kind\":\"cluster\"") && l[2].contains("\"name\":\"web\"") && l[4].contains("\"key\":\"app/\"") && l[6].contains("\"value\":\"blue\""), "{l:?}");
    }

    #[test]
    fn the_connection_is_read_saved_and_refused_in_words_and_a_closed_door_is_said_so() {
        let (mut p, log) = port(|_, m, a| match m {
            "address" => Ok(json!({ "address": "http://consul.local:8500" })),
            "can_configure" => Ok(json!({ "yes": true })),
            "has_token" => Ok(json!({ "yes": false })),
            "save_connection" if a["address"] == "bad" => Ok(json!({ "error": "That is not an address.", "field": "address" })),
            "save_connection" if a["address"] == "blocked" => Ok(json!({ "error": "The account may not reach that host." })),
            "save_connection" => Ok(json!({ "address": "http://consul.local:8500" })),
            _ => Ok(json!({})),
        });
        assert_eq!((p.address().as_str(), p.can_configure(), p.has_token()), ("http://consul.local:8500", true, false));
        assert_eq!(p.host_of("http://consul.local:8500/x"), "consul.local");
        assert_eq!(p.save_connection("bad", "t").unwrap_err(), SaveError::Address("That is not an address.".into()));
        assert_eq!(p.save_connection("blocked", "t").unwrap_err(), SaveError::Other("The account may not reach that host.".into()));
        assert_eq!(p.save_connection("ok", "").unwrap(), "http://consul.local:8500");
        p.audit("mesh.test", "consul.local");
        assert!(log.borrow().last().unwrap().contains("mesh.audit") && log.borrow().last().unwrap().contains("consul.local"));
        // a host that does not know the domain refuses every call
        let (mut closed, _) = port(|_, _, _| Err("unknown domain".into()));
        assert_eq!(closed.address(), "");
        assert!(!closed.can_configure() && !closed.has_token());
        assert_eq!(closed.ask(Ask::Services).unwrap_err(), UNAVAILABLE);
        assert_eq!(closed.save_connection("x", "").unwrap_err(), SaveError::Other(UNAVAILABLE.into()));
    }
}
