//! Test 70, lane s70-0 (2026-12-16): SDK apps over the REAL core services, a REAL HTTP client and a REAL loopback socket. The server on the other end of a socket is a stand-in written
//! in the test (there is no cluster on the test machine); everything between the app and the socket is the product's own code.
//! Not covered: a real Consul cluster, a real ACL, a real network between two machines.
//! To remove: delete this file and its `mod` line.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use super::tests::{cx_with_admin_store, services_in, temp_dir};
use super::AppCx;

type Seen = Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>;

/// A Consul on a loopback socket: the status, catalog, health and key/value calls MESH makes. Every request is kept as (request line, headers).
fn loopback_consul() -> (String, Seen, Arc<Mutex<BTreeMap<String, String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Seen = Arc::default();
    let kv: Arc<Mutex<BTreeMap<String, String>>> = Arc::default();
    kv.lock().unwrap().insert("app/color".into(), "blue".into());
    let (s2, kv2) = (seen.clone(), kv.clone());
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let (s3, kv3) = (s2.clone(), kv2.clone());
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head_end, len) = loop {
                    let n = c.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                        break (i + 4, head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0));
                    }
                };
                while buf.len() < head_end + len {
                    let n = c.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let text = String::from_utf8_lossy(&buf).to_string();
                let mut lines = text.lines();
                let line = lines.next().unwrap_or("").to_string();
                let headers: Vec<(String, String)> = lines.take_while(|l| !l.is_empty()).filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
                let body = String::from_utf8_lossy(&buf[head_end..head_end + len.min(buf.len() - head_end)]).to_string();
                s3.lock().unwrap().push((line.clone(), headers));
                let mut parts = line.split(' ');
                let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                let path = target.split('?').next().unwrap_or("");
                let (status, out) = match (method, path) {
                    ("GET", "/v1/agent/self") => (200, r#"{"Config":{"Version":"1.19.0","Datacenter":"dc1"}}"#.to_string()),
                    ("GET", "/v1/status/leader") => (200, "\"10.0.0.1:8300\"".into()),
                    ("GET", "/v1/status/peers") => (200, r#"["10.0.0.1:8300"]"#.into()),
                    ("GET", "/v1/catalog/services") => (200, r#"{"web":["v1"],"api":[]}"#.into()),
                    ("GET", "/v1/health/service/web") => (200, r#"[{"Node":{"Node":"n1","Address":"10.0.0.5"},"Service":{"Address":"","Port":80},"Checks":[{"Name":"http","Status":"critical","Output":"connection refused"}]}]"#.into()),
                    ("GET", "/v1/catalog/nodes") => (200, r#"[{"Node":"n1","Address":"10.0.0.5"}]"#.into()),
                    ("GET", "/v1/kv/") => (200, r#"["app/","motd"]"#.into()),
                    ("GET", p) if p.starts_with("/v1/kv/") => match kv3.lock().unwrap().get(&p[7..]) {
                        Some(v) => (200, v.clone()),
                        None => (404, String::new()),
                    },
                    ("PUT", p) if p.starts_with("/v1/kv/") => {
                        kv3.lock().unwrap().insert(p[7..].to_string(), body);
                        (200, "true".into())
                    }
                    ("DELETE", p) if p.starts_with("/v1/kv/") => {
                        kv3.lock().unwrap().remove(&p[7..]);
                        (200, "true".into())
                    }
                    _ => (404, String::new()),
                };
                let reason = if status == 200 { "OK" } else { "Not Found" };
                let _ = write!(c, "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), seen, kv)
}

fn cx_with_real_net(tag: &str) -> AppCx {
    let mut cx = cx_with_admin_store(tag);
    let d = temp_dir(&format!("{tag}-svc"));
    let up: Arc<dyn iyakki_proxy::Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
    cx.services = services_in(&d, up);
    // the saved address is kept by the core, and the core's Consul request reads it from the same services folder: both are over these services
    cx.core = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)).with_policies(Arc::new(iyakki_chatrun::apps::StorePolicies(cx.store.clone()))));
    cx.services.on_login("root", "rootpass12", true);
    cx
}

/// The tool again until its answer is in (a cluster can be slow: the tool says so and the assistant asks again), within the budget of the testkit.
fn tool(app: &mut iyakki_app_mesh::MeshApp, name: &str, args: &str) -> Result<String, String> {
    let mut last = Err("never asked".to_string());
    let _ = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
        last = app.run_tool(name, args);
        match &last {
            Err(e) if e.contains("Still loading") => Err(format!("{name}: still loading")),
            _ => Ok(()),
        }
    });
    last
}

/// F-SDK-1000 (Test 70, 2026-12-16): the MESH chat tools over the shell's real port, the real Consul client of the core, the real HTTP client and a real loopback socket: the reads say
/// what the server answered, a put and a delete change the server's key/value store, the ACL token typed in setup reaches the server only in its header and never an audit line,
/// and the host the account may not reach is refused before any request leaves.
#[test]
fn the_mesh_tools_read_and_change_a_consul_through_the_real_client_and_a_real_socket() {
    let (url, seen, kv) = loopback_consul();
    let cx = cx_with_real_net("s70-mesh");
    let mut port = super::mesh_sdk::CoreMeshPort::new(&cx);
    use iyakki_ui_sdk::mesh::MeshPort as _;
    assert_eq!(port.save_connection(&url, "s3cret-acl-token").unwrap(), url);
    let mut app = iyakki_app_mesh::MeshApp::new(Box::new(super::mesh_sdk::CoreMeshPort::new(&cx)));
    let mut st = String::new();
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
        st = app.run_tool("mesh_status", "{}").unwrap();
        if st.contains("dc1") { Ok(()) } else { Err(format!("the cluster has not answered yet: {st}")) }
    });
    assert!(st.contains(&url) && st.contains("an ACL token is kept in the vault") && st.contains("1.19.0") && st.contains("10.0.0.1:8300"), "{st}");
    assert!(!st.contains("s3cret"), "{st}");
    let sv = tool(&mut app, "mesh_services", "{}").unwrap();
    assert!(sv.contains("web: v1") && sv.contains("api: no tags"), "{sv}");
    let inst = tool(&mut app, "mesh_instances", r#"{"name":"web"}"#).unwrap();
    assert!(inst.contains("n1") && inst.to_lowercase().contains("critical") || inst.contains("http"), "{inst}");
    assert!(tool(&mut app, "mesh_nodes", "{}").unwrap().contains("n1: 10.0.0.5"));
    assert_eq!(tool(&mut app, "mesh_keys", "{}").unwrap(), "app/\nmotd");
    assert_eq!(tool(&mut app, "mesh_value", r#"{"key":"app/color"}"#).unwrap(), "blue");
    assert!(tool(&mut app, "mesh_test", "{}").unwrap().starts_with("Connected: dc1"));
    // a change reaches the server's own store
    tool(&mut app, "mesh_key_put", r#"{"key":"app/size","value":"big"}"#).unwrap();
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if kv.lock().unwrap().get("app/size").map(String::as_str) == Some("big") { Ok(()) } else { Err("not stored yet".to_string()) });
    tool(&mut app, "mesh_key_delete", r#"{"key":"app/size"}"#).unwrap();
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if kv.lock().unwrap().contains_key("app/size") { Err("not deleted yet".to_string()) } else { Ok(()) });
    // the token went in the header of the requests and nowhere else
    let s = seen.lock().unwrap().clone();
    assert!(s.len() >= 8, "the server was asked: {s:?}");
    assert!(s.iter().all(|(_, h)| h.iter().any(|(k, v)| k == "x-consul-token" && v == "s3cret-acl-token")), "every request carries the token in its header");
    assert!(s.iter().all(|(l, _)| !l.contains("s3cret")), "never in an address");
    let log = std::fs::read_to_string(cx.audit.path_buf()).unwrap();
    for what in ["mesh.kv.get", "mesh.kv.put", "mesh.kv.delete", "mesh.config"] {
        assert!(log.contains(what), "{what} in {log}");
    }
    assert!(!log.contains("s3cret"), "no token in the audit log: {log}");
    // an account that may not reach the host is refused before a request leaves
    let before = seen.lock().unwrap().len();
    let mut narrow = cx.clone();
    narrow.session.policy.net_hosts = vec!["other.example.org".into()];
    let mut app2 = iyakki_app_mesh::MeshApp::new(Box::new(super::mesh_sdk::CoreMeshPort::new(&narrow)));
    let e = app2.run_tool("mesh_services", "{}").unwrap_err();
    assert!(e.contains("may not reach"), "{e}");
    assert_eq!(seen.lock().unwrap().len(), before, "nothing was sent");
}
