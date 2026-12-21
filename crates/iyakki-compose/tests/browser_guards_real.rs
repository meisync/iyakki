//! F-SDK-63: the embedded browser of the split cores must use the account's host policy and the audit log. `embedbrowser::Embedded` has the hooks
//! (`set_policy`, `set_audit`) but no program called them, so on a device every host the known-bad list let through was allowed for every account and
//! the `browser.embed.*` lines went to the program log, not the audit log; and a person's views stayed open after the sign-out
//! (`end_sessions_of` had no caller). Real accounts (an administrator with every host, a user with one allowed host), the real transport to a
//! loopback page server, the cores built by the functions the core program calls.
//! WHAT/WHY/HOW TO REMOVE: tests `AgentCore::with_browser_guards` and the sign-out hook; delete together with them.
#![cfg(unix)]

use std::sync::{Arc, Mutex};

use iyakki_core_api::browsersession::{BrowserError, Navigate, OpenSpec, Refusal};
use iyakki_core_api::Core;
use iyakki_sec::policy::{PolicyOverride, Role};

struct Host;
impl iyakki_agent::HostApi for Host {
    fn detect_env(&self) -> String {
        "test".into()
    }
    fn net_status(&self) -> String {
        "none".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
}

struct Lines(Arc<Mutex<Vec<String>>>);
impl iyakki_core_api::AuditSink for Lines {
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push(format!("{user} {event} {detail}"));
    }
}

struct World {
    dir: std::path::PathBuf,
    served: Arc<dyn Core>,
    assistant: Arc<iyakki_agent::corehandle::AgentCore>,
    services: Arc<iyakki_agent::services::Services>,
    lines: Arc<Mutex<Vec<String>>>,
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn world(tag: &str) -> World {
    use iyakki_shell::shell::{ShellEnv, ShellPaths};
    let d = iyakki_agent::testdir::short("iyakki-brguard", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("data")).unwrap();
    iyakki_compose::wire();
    let paths = ShellPaths { users: d.join("users.json").display().to_string(), audit: d.join("audit.log").display().to_string(), ai_conf: d.join("ai.conf").display().to_string(), data: d.join("data").display().to_string(), hwcheck: false, headless: true };
    let env: ShellEnv = ShellEnv::from_paths(&paths, Arc::new(Host)).expect("the environment");
    env.store.lock().unwrap().create_first_admin("admin", "test-password-1").unwrap();
    {
        let mut u = env.store.lock().unwrap();
        let admin = u.authenticate("admin", "test-password-1").unwrap();
        u.create_user(&admin, "una", "una-password-12", Role::User).unwrap();
        u.set_overrides(&admin, "una", PolicyOverride { net_hosts: Some(vec!["allowed.example".into()]), ..PolicyOverride::default() }).unwrap();
    }
    let accounts = env.store.clone();
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(move |u: &str| accounts.lock().ok().and_then(|s| s.get(u).map(|r| r.policy())));
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let services = iyakki_compose::real_services(&env.services);
    let served = iyakki_compose::rpc::served_core_audited(services.clone(), env.store.clone(), Arc::new(Lines(lines.clone())));
    let (assistant, _host) = iyakki_compose::embedded_assistant_core(&env, policy_of, Arc::new(Lines(lines.clone())));
    World { dir: d, served, assistant, services, lines }
}

fn page_server(body: &'static str) -> u16 {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { break };
            let mut got = Vec::new();
            let mut buf = [0u8; 1024];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got.extend_from_slice(&buf[..n]),
                }
            }
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    port
}

fn loaded_title(core: &dyn Core, user: &str, id: iyakki_core_api::browsersession::SessionId) -> String {
    iyakki_testkit::wait::wait_until(std::time::Duration::from_secs(15), || !core.browser().state(user, "sample", id).unwrap().loading);
    core.browser().state(user, "sample", id).unwrap().title
}

#[test]
fn the_account_host_policy_decides_what_an_embedded_view_may_open_and_the_audit_log_gets_the_lines() {
    let w = world("policy");
    let port = page_server("<html><head><title>Guarded</title></head><body><h1>Hello</h1></body></html>");
    let url = format!("http://127.0.0.1:{port}/");
    for (name, core) in [("the served core", &*w.served), ("the assistant's core", &*w.assistant as &dyn Core)] {
        let b = core.browser();
        // an administrator's account allows every host: the page loads
        let id = b.open("admin", "sample", &OpenSpec::new(320.0, 240.0)).unwrap();
        b.navigate("admin", "sample", id, &Navigate::Url(url.clone())).unwrap();
        assert_eq!(loaded_title(core, "admin", id), "Guarded", "{name}");
        // una's account allows one other host only: the core refuses before anything is sent
        let uid = b.open("una", "sample", &OpenSpec::new(320.0, 240.0)).unwrap();
        let e = b.navigate("una", "sample", uid, &Navigate::Url(url.clone())).unwrap_err();
        assert_eq!(e, BrowserError::Refused(Refusal::Policy { host: "127.0.0.1".into() }), "{name}: the account's host policy must be asked");
        b.close("admin", "sample", id);
        b.close("una", "sample", uid);
    }
    let lines = w.lines.lock().unwrap().clone();
    assert!(lines.iter().any(|l| l.starts_with("admin browser.embed.open sample: session")), "the open is in the audit log: {lines:?}");
    assert!(lines.iter().any(|l| l == "admin browser.embed.navigate sample: 127.0.0.1"), "the navigation is in the audit log by host only: {lines:?}");
    assert!(lines.iter().any(|l| l == "una browser.embed.refused sample: policy 127.0.0.1"), "the refusal is in the audit log: {lines:?}");
    assert!(!lines.iter().any(|l| l.contains(&port.to_string())), "no port or path in an audit line: {lines:?}");
}

#[test]
fn a_persons_embedded_views_end_at_the_sign_out_and_another_persons_stay() {
    let w = world("signout");
    let b = w.served.browser();
    let mine = b.open("admin", "sample", &OpenSpec::new(320.0, 240.0)).unwrap();
    let hers = b.open("una", "sample", &OpenSpec::new(320.0, 240.0)).unwrap();
    assert_eq!((b.open_views("admin"), b.open_views("una")), (1, 1));
    w.services.on_logout("admin", true);
    assert_eq!(b.state("admin", "sample", mine).err(), Some(BrowserError::NoSuchSession), "the views of the person who signed out are gone");
    assert_eq!((b.open_views("admin"), b.open_views("una")), (0, 1));
    assert!(b.state("una", "sample", hers).is_ok(), "another person's view is untouched");
}
