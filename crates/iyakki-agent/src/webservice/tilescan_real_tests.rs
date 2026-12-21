//! Test 70, lane w2-1 (2026-12-16), F-SDK-2800: the SDK network scan port `ServicesScan` over the REAL scanner of the core (`LocalOs` -> `LocalNetScan` -> `iyakki-netscan`, real
//! TCP connects and HTTP probes), the REAL account policy, REAL `Services` on a temp folder, and a model server (Ollama look-alike) listening on the loopback of this machine.
//! Not covered: a scan of a real subnet with other machines, a real Ollama, the screen.
//! To remove: delete this file and its `mod` line.

use std::io::{Read, Write};
use std::sync::Arc;

use iyakki_sec::policy::Role;
use iyakki_ui_sdk::scan::{Event, Kind, ScanPort};

use super::tilescan::{OsFor, ServicesScan};
use crate::services::Services;

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// A server that says what Ollama says: its home page, version and model list. Returns its port.
fn loopback_ollama() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = text.split(' ').nth(1).unwrap_or("/").to_string();
                let (ctype, body) = match path.as_str() {
                    "/" => ("text/plain", "Ollama is running"),
                    "/api/version" => ("application/json", r#"{"version":"0.5.7"}"#),
                    "/api/tags" => ("application/json", r#"{"models":[{"name":"qwen3:8b"},{"name":"llama3.2:3b"}]}"#),
                    _ => ("text/plain", "not found"),
                };
                let status = if body == "not found" { "404 Not Found" } else { "200 OK" };
                let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    port
}

#[test]
fn the_scan_port_finds_a_model_server_on_this_machine_through_the_real_scanner_and_adds_it_to_the_real_settings() {
    let d = crate::testdir::outside_project("w21scan", "a");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let os_for: OsFor = Arc::new(|_app: &str, _user: &str| -> Arc<dyn iyakki_core_api::Os> { Arc::new(iyakki_core_local::LocalOs::system()) });
    let audit_lines: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let al = audit_lines.clone();
    let mut port = ServicesScan::new(svc.clone(), Some(&os_for), "admin", Role::Admin.template(), Arc::new(move |a: &str, s: &str| al.lock().unwrap().push(format!("{a} {s}"))));
    let model_port = loopback_ollama();

    let targets = port.parse_targets("127.0.0.1").unwrap();
    assert_eq!(targets.len(), 1);
    port.scan_start(targets, Some(vec![model_port])).unwrap();
    let mut found = None;
    let mut finished = false;
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
        for e in port.scan_poll() {
            match e {
                Event::Host(h) => found = Some(h),
                Event::Finished { cancelled, .. } => {
                    assert!(!cancelled);
                    finished = true;
                }
                _ => {}
            }
        }
        if finished { Ok(()) } else { Err("the scan is still running".to_string()) }
    });
    let host = found.expect("the scan found no host on this machine");
    assert_eq!(host.ip, std::net::Ipv4Addr::LOCALHOST);
    let s = host.services.iter().find(|s| s.port == model_port).expect("the model server was not found");
    assert_eq!(s.kind, Kind::Ollama, "{s:?}");
    assert!(s.models.iter().any(|m| m == "qwen3:8b"), "{s:?}");

    // an administrator adds the found server: the real settings now hold the provider
    let address = format!("http://127.0.0.1:{model_port}");
    let msg = port.add_model_server("127.0.0.1".parse().unwrap(), s, "ollama-here", &address, "qwen3:8b", "");
    assert!(msg.is_ok(), "{msg:?}");
    let have = svc.settings.lock().unwrap().get().providers.iter().any(|p| p.id == "ollama-here" && p.base_url.as_deref() == Some(address.as_str()));
    assert!(have, "the provider is in the saved settings");

    // a person who is not an administrator cannot add one (the same real settings)
    let mut guest = ServicesScan::new(svc.clone(), Some(&os_for), "gus", Role::Guest.template(), Arc::new(|_: &str, _: &str| {}));
    assert!(!guest.admin());
    assert!(guest.add_model_server("127.0.0.1".parse().unwrap(), s, "ollama-guest", &address, "qwen3:8b", "").is_err());
    assert!(!svc.settings.lock().unwrap().get().providers.iter().any(|p| p.id == "ollama-guest"));
    // a core with no scanner says so in words instead of starting nothing
    let mut none = ServicesScan::new(svc.clone(), None, "admin", Role::Admin.template(), Arc::new(|_: &str, _: &str| {}));
    assert!(none.scan_start(vec!["127.0.0.1".parse().unwrap()], None).is_err());
    let _ = std::fs::remove_dir_all(&d);
}
