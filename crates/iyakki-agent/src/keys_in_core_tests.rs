//! KI-25200: an action that needs a key runs in the core, which holds the unlocked vault. The program of the split UI has none
//! (D-SPLIT-03-SECRETS), so it never reads the key: it names the vault reference and the core reads it. Each facet here is tried with the vault
//! locked (words that say locked), signed in without the key (words that say not stored) and with the key (it works; the key is only ever in the request).

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use iyakki_agent_api::ServicesHandle;

use crate::services::Services;

/// Answers every request like a service that wants `x-key`/`Authorization`/`api-key` and keeps the header lines it was sent.
#[derive(Default)]
struct Seen(Mutex<Vec<Vec<(String, String)>>>);
impl iyakki_proxy::Upstream for Seen {
    fn request(&self, _: &str, _: &str, h: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        self.0.lock().unwrap().push(h.to_vec());
        Ok(iyakki_proxy::UpstreamResponse { status: 200, body: br#"{"result":{"status":"green"},"data":[]}"#.to_vec() })
    }
}

fn open(tag: &str, up: Arc<dyn iyakki_proxy::Upstream>) -> (Arc<Services>, std::path::PathBuf) {
    let d = crate::testdir::short("iyakki-keys-core", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    (Services::open(&d.join("svc"), up.clone(), up).unwrap(), d)
}

#[test]
fn the_rag_backend_test_reads_the_credential_in_the_core_and_says_locked_or_not_stored() {
    const KEY: &str = "qdrant-KEY-0123456789";
    let up = Arc::new(Seen::default());
    let (svc, d) = open("rag", up.clone());
    let b = iyakki_shared::rag_ext::ExternalRag::Qdrant { id: "q".into(), url: "http://qdrant.lan:6333".into(), collection: "docs".into(), key_ref: Some("vault:rag-q-key".into()) };
    let e = svc.rag_backend_test(b.clone()).unwrap_err();
    assert!(e.contains("locked") && !e.contains(KEY), "locked, not a vague 'credential unavailable': {e}");
    svc.on_login("root", "rootpass12", true);
    let e = svc.rag_backend_test(b.clone()).unwrap_err();
    assert!(e.contains("is stored") || e.contains("not found") || e.contains("not available"), "{e}");
    assert!(up.0.lock().unwrap().is_empty(), "nothing is sent without the credential");
    svc.system_set("rag-q-key", KEY).unwrap();
    svc.rag_backend_test(b).unwrap();
    assert!(up.0.lock().unwrap().iter().all(|h| h.iter().any(|(k, v)| k == "api-key" && v == KEY)), "the key is in the request header only");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_consul_request_gets_its_token_from_the_core_vault_and_only_for_the_saved_address() {
    const TOKEN: &str = "ACL-TOKEN-0123456789";
    let up = Arc::new(Seen::default());
    let (svc, d) = open("consul", up.clone());
    std::fs::write(svc.dir().join("mesh.json"), r#"{"address":"http://consul.lan:8500"}"#).unwrap();
    let e = svc.consul_request("GET", "http://consul.lan:8500/v1/agent/self", &[], b"").unwrap_err();
    assert!(e.contains("locked") && !e.contains("ACL token"), "a locked vault is not 'Consul needs an ACL token': {e}");
    svc.on_login("root", "rootpass12", true);
    svc.system_set("consul-token", TOKEN).unwrap();
    assert_eq!(svc.consul_request("GET", "http://consul.lan:8500/v1/agent/self", &[], b"").unwrap().0, 200);
    assert_eq!(up.0.lock().unwrap()[0].iter().find(|(k, _)| k == "X-Consul-Token").map(|(_, v)| v.as_str()), Some(TOKEN));
    assert!(svc.consul_request("GET", "http://elsewhere.example:8500/v1/agent/self", &[], b"").is_err(), "the token goes only to the saved address");
    assert_eq!(up.0.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(d);
}

/// A tiny OpenAI-style server: it keeps the `Authorization` line of every request and lists one model.
fn model_server(seen: Arc<Mutex<Vec<String>>>) -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().flatten().take(4) {
            let mut s = s;
            let mut buf = vec![0u8; 8192];
            let n = s.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            if let Some(a) = text.lines().find(|l| l.to_ascii_lowercase().starts_with("authorization:")) {
                seen.lock().unwrap().push(a.to_string());
            }
            let body = if text.starts_with("GET /v1/models") { r#"{"data":[{"id":"tiny"}]}"#.to_string() } else { "data: [DONE]\n\n".to_string() };
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    port
}

#[test]
fn the_model_host_test_reads_the_hosts_key_in_the_core_and_says_locked_when_the_vault_is() {
    const KEY: &str = "host-KEY-0123456789";
    let (svc, d) = open("host", Arc::new(Seen::default()));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let port = model_server(seen.clone());
    let host = iyakki_shared::modelhost::Host { id: "mac-test".into(), nickname: "test".into(), preset: iyakki_shared::modelhost::Preset::Pc, address: "127.0.0.1".into(), port, in_cluster: false, public_ok: false };
    iyakki_shared::modelhost::Hosts::new(svc.dir()).upsert(host).unwrap();
    assert!(svc.modelhost_test("nobody").unwrap_err().contains("No model host"));
    let e = svc.modelhost_test("mac-test").unwrap_err();
    assert!(e.contains("locked") && !e.contains(KEY), "{e}");
    assert!(seen.lock().unwrap().is_empty(), "nothing is sent while the vault is locked");
    svc.on_login("root", "rootpass12", true);
    svc.system_set("mac-test-key", KEY).unwrap();
    let r = svc.modelhost_test("mac-test").unwrap();
    assert_eq!(r.models, vec!["tiny".to_string()]);
    assert!(seen.lock().unwrap().iter().all(|a| a.contains(KEY)) && !seen.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(d);
}
