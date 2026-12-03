//! The `mesh` domain of the browser tile host (F-SDK-2201): what the MESH tile (`iyakki-app-mesh`, its wire is written in `core_port.rs` there) asks of the
//! core, answered over the same pieces the shell's port uses: the saved Consul address (the core's `mesh` config), the account's host policy, the Consul client
//! carrying the vault token and the core's quick upstream, and the audit line. The tile never sees a token or an address policy it did not type.
//!
//! The pieces are behind [`MeshHost`] so this file is tested with a scripted host; `real.rs` builds the real one from the services. A machine without one
//! ([`NoMesh`], the default) refuses every call in words.

use iyakki_shared::consul::{self, Consul, Health};
use serde_json::{json, Value};

/// The vault name of the Consul ACL token (the same name the usual MESH screen stores it under).
pub const TOKEN_NAME: &str = "consul-token";

/// What the domain needs of the machine, for one signed-in person.
pub trait MeshHost: Send + Sync {
    /// The saved Consul address; empty until an administrator sets it.
    fn address(&self) -> String;
    /// The account may change the connection (administrators).
    fn can_configure(&self) -> bool;
    /// The account's host policy lets it reach `host`.
    fn allows_host(&self, host: &str) -> bool;
    /// A token is kept in the system vault.
    fn has_token(&self) -> bool;
    /// Keep the token in the system vault (never echoed back).
    fn store_token(&self, token: &str) -> Result<(), String>;
    /// Save the address as the machine's `mesh` config.
    fn save_address(&self, address: &str) -> Result<(), String>;
    /// A Consul client for `address` with the vault token when there is one.
    fn client(&self, address: &str) -> Result<Consul, String>;
}

/// A machine that has no Consul connection to offer.
pub struct NoMesh;

const NONE: &str = "this machine does not serve the Mesh page";

impl MeshHost for NoMesh {
    fn address(&self) -> String {
        String::new()
    }
    fn can_configure(&self) -> bool {
        false
    }
    fn allows_host(&self, _host: &str) -> bool {
        false
    }
    fn has_token(&self) -> bool {
        false
    }
    fn store_token(&self, _token: &str) -> Result<(), String> {
        Err(NONE.into())
    }
    fn save_address(&self, _address: &str) -> Result<(), String> {
        Err(NONE.into())
    }
    fn client(&self, _address: &str) -> Result<Consul, String> {
        Err(NONE.into())
    }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// `{"ok": data}` or `{"err": "..."}`: the shape the tile's `result` reads.
fn wrap<T>(r: Result<T, String>, f: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(d) => json!({ "ok": f(d) }),
        Err(e) => json!({ "err": e }),
    }
}

/// `base` with the keys of `more` (an `ok` or an `err`) added.
fn with(mut base: Value, more: Value) -> Value {
    if let (Some(b), Some(m)) = (base.as_object_mut(), more.as_object()) {
        b.extend(m.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    base
}

fn health(h: Health) -> &'static str {
    h.label()
}

/// Answer one call of the tile; `audit(action, subject)` writes the audit line. The text is the JSON the tile decodes.
pub fn call(host: &dyn MeshHost, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a: Value = serde_json::from_str(json).map_err(|_| "the arguments are not JSON".to_string())?;
    let out = match method {
        "address" => json!({ "address": host.address() }),
        "can_configure" => json!({ "yes": host.can_configure() }),
        "has_token" => json!({ "yes": host.has_token() }),
        "save_connection" => {
            if !host.can_configure() {
                return Ok(json!({ "error": "Only an administrator can change the connection." }).to_string());
            }
            let addr = match consul::valid_address(s(&a, "address")) {
                Ok(x) => x,
                Err(e) => return Ok(json!({ "error": e, "field": "address" }).to_string()),
            };
            let token = s(&a, "token");
            if !token.is_empty() {
                if let Err(e) = host.store_token(token) {
                    return Ok(json!({ "error": format!("The token was not saved: {e}") }).to_string());
                }
            }
            if let Err(e) = host.save_address(&addr) {
                return Ok(json!({ "error": format!("Could not save: {e}") }).to_string());
            }
            audit("mesh.config", &consul::host_of(&addr));
            json!({ "address": addr })
        }
        "audit" => {
            // the action and the subject are short words the tile chose; the audit log never takes more than a line
            let clean = |t: &str| -> String { t.chars().filter(|c| !c.is_control()).take(120).collect() };
            audit(&clean(s(&a, "action")), &clean(s(&a, "subject")));
            json!({})
        }
        "ask" => ask(host, &a),
        _ => return Err("unknown method".into()),
    };
    Ok(out.to_string())
}

fn ask(host: &dyn MeshHost, a: &Value) -> Value {
    let address = host.address();
    if address.is_empty() {
        return json!({ "error": "No Consul address yet. An administrator sets it in Setup." });
    }
    let h = consul::host_of(&address);
    if !host.allows_host(&h) {
        return json!({ "error": format!("Your account may not reach {h}.") });
    }
    let c = match host.client(&address) {
        Ok(c) => c,
        Err(e) => return json!({ "error": e }),
    };
    let (name, key, value) = (s(a, "name"), s(a, "key"), s(a, "value"));
    let kind = s(a, "kind");
    let answer = match kind {
        "cluster" => with(json!({ "kind": kind }), wrap(c.cluster(), |c| json!({ "leader": c.leader, "peers": c.peers, "version": c.version, "datacenter": c.datacenter }))),
        "services" => with(json!({ "kind": kind }), wrap(c.services(), |v| json!(v.into_iter().map(|x| json!({ "name": x.name, "tags": x.tags })).collect::<Vec<_>>()))),
        "nodes" => with(json!({ "kind": kind }), wrap(c.nodes(), |v| json!(v.into_iter().map(|x| json!({ "name": x.name, "address": x.address })).collect::<Vec<_>>()))),
        "instances" => with(
            json!({ "kind": kind, "name": name }),
            wrap(c.instances(name), |v| {
                json!(v
                    .into_iter()
                    .map(|i| json!({
                        "node": i.node, "address": i.address, "port": i.port, "status": health(i.status),
                        "checks": i.checks.into_iter().map(|k| json!({ "name": k.name, "status": health(k.status), "output": k.output })).collect::<Vec<_>>(),
                    }))
                    .collect::<Vec<_>>())
            }),
        ),
        "keys" => with(json!({ "kind": kind, "name": key }), wrap(c.kv_list(key), |v| json!(v))),
        "value" => with(json!({ "kind": kind, "name": key }), wrap(c.kv_get(key), |v| json!(v))),
        "put" => with(json!({ "kind": "changed", "name": format!("Saved {key}") }), wrap(c.kv_put(key, value), |_| json!(true))),
        "delete" => with(json!({ "kind": "changed", "name": format!("Deleted {key}") }), wrap(c.kv_delete(key), |_| json!(true))),
        _ => return json!({ "error": "that is not something the Mesh page asks" }),
    };
    json!({ "answer": answer })
}

/// A scripted connection for the tests of this file and of the tile host: an administrator (or not), an address and a token kept in memory, and a fake
/// upstream that answers the few Consul paths the tests use and keeps what it was asked.
#[cfg(test)]
pub(crate) mod scripted {
    use super::*;
    use iyakki_proxy::{Upstream, UpstreamResponse};
    use std::sync::{Arc, Mutex};

    pub struct Fake {
        pub seen: Mutex<Vec<String>>,
    }
    impl Upstream for Fake {
        fn request(&self, m: &str, url: &str, h: &[(String, String)], _b: &[u8]) -> Result<UpstreamResponse, String> {
            self.seen.lock().unwrap().push(format!("{m} {url} token={}", h.iter().any(|(k, _)| k == "X-Consul-Token")));
            let body = if url.ends_with("/v1/catalog/services") { r#"{"web":["v1"],"db":[]}"# } else if url.contains("/v1/kv/app/a") && m == "GET" { "blue" } else { "true" };
            Ok(UpstreamResponse { status: 200, body: body.as_bytes().to_vec() })
        }
    }

    pub struct ScriptedMesh {
        pub admin: bool,
        pub addr: Mutex<String>,
        pub token: Mutex<Option<String>>,
        pub deny: bool,
        pub up: Arc<Fake>,
    }
    impl Default for ScriptedMesh {
        fn default() -> Self {
            ScriptedMesh::new(true, "")
        }
    }
    impl ScriptedMesh {
        pub fn new(admin: bool, addr: &str) -> ScriptedMesh {
            ScriptedMesh { admin, addr: Mutex::new(addr.into()), token: Mutex::new(None), deny: false, up: Arc::new(Fake { seen: Mutex::new(vec![]) }) }
        }
    }
    impl MeshHost for ScriptedMesh {
        fn address(&self) -> String {
            self.addr.lock().unwrap().clone()
        }
        fn can_configure(&self) -> bool {
            self.admin
        }
        fn allows_host(&self, _h: &str) -> bool {
            !self.deny
        }
        fn has_token(&self) -> bool {
            self.token.lock().unwrap().is_some()
        }
        fn store_token(&self, t: &str) -> Result<(), String> {
            *self.token.lock().unwrap() = Some(t.into());
            Ok(())
        }
        fn save_address(&self, a: &str) -> Result<(), String> {
            *self.addr.lock().unwrap() = a.into();
            Ok(())
        }
        fn client(&self, address: &str) -> Result<Consul, String> {
            Consul::new(address, self.token.lock().unwrap().clone(), self.up.clone())
        }
    }
}
#[cfg(test)]
pub(crate) use scripted::ScriptedMesh;

#[cfg(test)]
mod tests {
    use super::*;
    use super::scripted::ScriptedMesh as Host;
    use std::sync::{Arc, Mutex};

    fn host(admin: bool, addr: &str) -> Host {
        Host::new(admin, addr)
    }

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn the_connection_is_read_saved_by_an_administrator_only_and_the_token_is_never_echoed() {
        let audit = |_: &str, _: &str| {};
        let h = host(false, "");
        assert_eq!(j(call(&h, &audit, "can_configure", "{}"))["yes"], false);
        assert!(j(call(&h, &audit, "save_connection", r#"{"address":"http://consul.local:8500","token":"t"}"#))["error"].as_str().unwrap().contains("administrator"));
        assert!(h.token.lock().unwrap().is_none(), "nothing was kept for a person who may not configure");
        let h = host(true, "");
        let bad = j(call(&h, &audit, "save_connection", r#"{"address":"consul.local"}"#));
        assert_eq!(bad["field"], "address");
        let ok = j(call(&h, &audit, "save_connection", r#"{"address":"http://consul.local:8500/","token":"secret-token"}"#));
        assert_eq!(ok["address"], "http://consul.local:8500");
        assert!(!ok.to_string().contains("secret-token"), "the token is not in the answer");
        assert_eq!(j(call(&h, &audit, "address", "{}"))["address"], "http://consul.local:8500");
        assert_eq!(j(call(&h, &audit, "has_token", "{}"))["yes"], true);
    }

    #[test]
    fn a_question_is_refused_in_words_before_anything_is_sent_and_answered_in_the_wire_the_tile_reads() {
        let audit = |_: &str, _: &str| {};
        let none = host(true, "");
        assert!(j(call(&none, &audit, "ask", r#"{"kind":"services"}"#))["error"].as_str().unwrap().contains("No Consul address"));
        let mut denied = host(true, "http://consul.local:8500");
        denied.deny = true;
        assert!(j(call(&denied, &audit, "ask", r#"{"kind":"services"}"#))["error"].as_str().unwrap().contains("may not reach consul.local"));
        assert!(denied.up.seen.lock().unwrap().is_empty(), "nothing was sent");
        let h = host(true, "http://consul.local:8500");
        *h.token.lock().unwrap() = Some("t".into());
        let svc = j(call(&h, &audit, "ask", r#"{"kind":"services"}"#));
        assert_eq!(svc["answer"]["kind"], "services");
        let names: Vec<&str> = svc["answer"]["ok"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"web") && names.contains(&"db"), "{svc}");
        let v = j(call(&h, &audit, "ask", r#"{"kind":"value","key":"app/a"}"#));
        assert_eq!((v["answer"]["kind"].as_str(), v["answer"]["name"].as_str(), v["answer"]["ok"].as_str()), (Some("value"), Some("app/a"), Some("blue")));
        let put = j(call(&h, &audit, "ask", r#"{"kind":"put","key":"app/a","value":"x"}"#));
        assert_eq!((put["answer"]["kind"].as_str(), put["answer"]["name"].as_str(), put["answer"]["ok"].as_bool()), (Some("changed"), Some("Saved app/a"), Some(true)));
        assert!(h.up.seen.lock().unwrap().iter().all(|l| l.ends_with("token=true")), "the vault token travels in the header");
        assert!(j(call(&h, &audit, "ask", r#"{"kind":"shell"}"#))["error"].is_string());
    }

    #[test]
    fn the_audit_line_is_cleaned_a_machine_without_mesh_says_so_and_bad_input_is_refused() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let h = host(true, "http://consul.local:8500");
        call(&h, &audit, "audit", &json!({ "action": "mesh.open\nfake", "subject": "x".repeat(500) }).to_string()).unwrap();
        let l = lines.lock().unwrap();
        assert!(!l[0].contains('\n') && l[0].len() < 260, "{l:?}");
        assert!(j(call(&NoMesh, &audit, "ask", r#"{"kind":"services"}"#))["error"].as_str().unwrap().contains("No Consul address"));
        assert!(j(call(&NoMesh, &audit, "save_connection", r#"{"address":"http://a:1"}"#))["error"].as_str().unwrap().contains("administrator"));
        assert!(call(&h, &audit, "ask", "not json").is_err());
        assert!(call(&h, &audit, "nope", "{}").is_err());
    }
}
