//! The Browser's custom request headers over the real UI socket (KI-1097 `browser_headers`): the facade answered the quiet default, so the Custom headers
//! page had no store and the screen's transport never added a header. Here the core serves `CoreBrowserHeaders`: the real accounts (`ann`, `bob`), the real
//! personal vaults (opened by `on_login`), the real rule files, the real audit sink, the real UI socket and a REAL local HTTP server (127.0.0.1) that records
//! the request lines and headers it gets. The program's end is `RemoteAgentApi::browser_headers()`, what the page and the screen's transport call.
//! Rules checked: the value is typed once and kept in the account's vault and never comes back, the screen's own vault object and path are not used, the
//! core sends only requests an enabled rule of the account matches, another account's rules do not apply, the audit names headers and never a value.
//! Linux only: the UI socket reads the peer's credentials (SO_PEERCRED), which macOS does not give, so the server drops every connection there.
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::header_vault::rules_path_for;
use iyakki_agent_api::{AgentFacetsB1, AuditApi, HeaderValues};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::browserheaders::HeaderRule;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use iyakki_web::{Request, Url};
use serde_json::{json, Value};

const SECRET: &str = "secret-token-VALUE-1";

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

#[derive(Default)]
struct Notes(Mutex<Vec<(String, String, String)>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
}
impl Notes {
    fn everything(&self) -> String {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect::<Vec<_>>().join("\n")
    }
}

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

/// The screen's own vault object: the core must never use it (counts every call).
#[derive(Default)]
struct ScreenVault(AtomicUsize);
impl HeaderValues for ScreenVault {
    fn get(&self, _id: &str) -> Result<Option<String>, String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Some("the-screens-value".into()))
    }
    fn set(&self, _id: &str, _value: &str) -> Result<(), String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn delete(&self, _id: &str) -> Result<(), String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// A real HTTP server on this computer: answers every request with a short page and keeps the text of what it was sent.
struct Server {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

fn server() -> Server {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let keep = seen.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let mut buf = vec![0u8; 16384];
            let mut n = 0;
            loop {
                let k = s.read(&mut buf[n..]).unwrap_or(0);
                if k == 0 {
                    break;
                }
                n += k;
                if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            keep.lock().unwrap().push(String::from_utf8_lossy(&buf[..n]).to_string());
            let body = "hello-from-server";
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    Server { port, seen }
}

struct Machine {
    notes: Arc<Notes>,
    svc: Arc<Services>,
    sock: PathBuf,
    dir: PathBuf,
    _on: UiServer,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-bh", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    svc.on_login("bob", "bobpass12345", false);
    svc.on_login("ann", "annpass12345", true);
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, svc, sock, dir: d, _on: on }
}

fn signed_in(path: &Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

const ANN: (&str, &str) = ("ann", "annpass12345");
const BOB: (&str, &str) = ("bob", "bobpass12345");

fn rule(srv: &Server) -> HeaderRule {
    let _ = srv;
    HeaderRule { name: "Staging token".into(), domains: "127.0.0.1".into(), header: "X-Test-Token".into(), enabled: true, ..HeaderRule::default() }
}

fn url(srv: &Server, host: &str, path: &str) -> Url {
    Url::parse(&format!("http://{host}:{}{path}", srv.port)).unwrap()
}

#[test]
fn the_value_is_typed_once_kept_in_the_accounts_vault_and_never_comes_back() {
    let m = machine("value");
    let srv = server();
    let api = RemoteAgentApi::new(signed_in(&m.sock, BOB.0, BOB.1));
    let screen = Arc::new(ScreenVault::default());
    let store = api.browser_headers().open(Path::new("/the/screens/rules.json"), screen.clone());
    let saved = store.add(rule(&srv), SECRET).expect("the rule is saved");
    assert_eq!(saved.header, "X-Test-Token");
    assert_eq!(store.list(), vec![saved.clone()]);
    // the core's vault holds the value; the rule file the core wrote holds none; the screen's own vault object and path were never used
    assert_eq!(&*m.svc.user_get("bob", &format!("webhdr.{}", saved.id)).unwrap(), SECRET);
    let file = std::fs::read_to_string(rules_path_for(m.svc.dir(), "bob")).unwrap();
    assert!(file.contains("X-Test-Token") && !file.contains(SECRET), "the rule file holds the value: {file}");
    assert_eq!(screen.0.load(Ordering::SeqCst), 0, "the core used the screen's vault object");
    assert!(!Path::new("/the/screens/rules.json").exists());
    // no call of the object answers the value: the list is rules, the names call is names, and the pairs call is not served
    let rpc = signed_in(&m.sock, BOB.0, BOB.1);
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_browser_headers", json!([])).unwrap();
    let list: Value = rpc.call("CoreBrowserHeaders", id, "list", json!([])).unwrap();
    let names: Value = rpc.call("CoreBrowserHeaders", id, "names_for", json!([url(&srv, "127.0.0.1", "/a").to_string()])).unwrap();
    assert!(!list.to_string().contains(SECRET) && !names.to_string().contains(SECRET), "{list} {names}");
    assert_eq!(names, json!(["Staging token"]));
    for call in ["headers_for", "values", "get", "compile", "provider"] {
        let e = rpc.call::<Value>("CoreBrowserHeaders", id, call, json!([url(&srv, "127.0.0.1", "/a").to_string()])).expect_err(call);
        assert!(e.contains("has no call"), "{call}: {e}");
    }
}

#[test]
fn a_request_a_rule_matches_is_sent_by_the_core_with_the_header_and_the_screen_never_holds_the_value() {
    let m = machine("send");
    let srv = server();
    let api = RemoteAgentApi::new(signed_in(&m.sock, BOB.0, BOB.1));
    api.browser_headers().open(Path::new("/x"), Arc::new(ScreenVault::default())).add(rule(&srv), SECRET).unwrap();
    // the screen's own provider holds nothing: the header is not built there
    assert!((api.browser_headers().provider())(&url(&srv, "127.0.0.1", "/a")).is_empty());
    let sent = api.browser_headers().send_headed(&Request::get(&url(&srv, "127.0.0.1", "/api/items?id=7"))).expect("a rule matches: the core sends it").expect("the answer");
    assert_eq!(sent.status, 200);
    assert_eq!(String::from_utf8_lossy(&sent.body), "hello-from-server");
    let seen = srv.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(seen[0].starts_with("GET /api/items?id=7 "), "{}", seen[0]);
    assert!(seen[0].to_ascii_lowercase().contains(&format!("x-test-token: {}", SECRET.to_ascii_lowercase())), "the server did not get the header: {}", seen[0]);
    // the names of what applies are shown, never the value
    assert_eq!(api.browser_headers().active_here(&url(&srv, "127.0.0.1", "/a")), vec!["Staging token".to_string()]);
}

#[test]
fn a_request_no_rule_matches_is_left_to_the_screen_and_the_core_sends_nothing() {
    let m = machine("unmatched");
    let srv = server();
    let api = RemoteAgentApi::new(signed_in(&m.sock, BOB.0, BOB.1));
    api.browser_headers().open(Path::new("/x"), Arc::new(ScreenVault::default())).add(rule(&srv), SECRET).unwrap();
    // another host name for the same computer, and an https address: neither is in the rule
    assert!(api.browser_headers().send_headed(&Request::get(&url(&srv, "localhost", "/a"))).is_none());
    assert!(api.browser_headers().send_headed(&Request::get(&Url::parse("https://other.example.test/").unwrap())).is_none());
    // the raw call is no open fetch either: not matched, nothing sent, no method but GET, HEAD and POST
    let rpc = signed_in(&m.sock, BOB.0, BOB.1);
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_browser_headers", json!([])).unwrap();
    let wire = |u: String, method: &str| json!([{"url": u, "method": method, "body": "", "content_type": "", "cookie": "", "referer": "", "priority": 0, "if_none_match": "", "if_modified_since": "", "range": ""}]);
    let r: Value = rpc.call("CoreBrowserHeaders", id, "send", wire(url(&srv, "localhost", "/a").to_string(), "GET")).unwrap();
    assert_eq!(r["matched"], json!(false), "{r}");
    let e = rpc.call::<Value>("CoreBrowserHeaders", id, "send", wire(url(&srv, "127.0.0.1", "/a").to_string(), "DELETE")).expect_err("a DELETE was sent");
    assert!(e.contains("only GET, HEAD and POST"), "{e}");
    assert!(srv.seen.lock().unwrap().is_empty(), "the core sent a request no rule matches: {:?}", srv.seen.lock().unwrap());
}

#[test]
fn another_accounts_rules_do_not_apply_and_a_disabled_rule_adds_no_header() {
    let m = machine("accounts");
    let srv = server();
    let bob = RemoteAgentApi::new(signed_in(&m.sock, BOB.0, BOB.1));
    let saved = bob.browser_headers().open(Path::new("/x"), Arc::new(ScreenVault::default())).add(rule(&srv), SECRET).unwrap();
    // ann has no rule: her request to the same address is not matched, nothing goes out, and she sees no rule of bob's
    let ann = RemoteAgentApi::new(signed_in(&m.sock, ANN.0, ANN.1));
    assert!(ann.browser_headers().open(Path::new("/x"), Arc::new(ScreenVault::default())).list().is_empty());
    assert!(ann.browser_headers().send_headed(&Request::get(&url(&srv, "127.0.0.1", "/a"))).is_none());
    assert!(ann.browser_headers().active_here(&url(&srv, "127.0.0.1", "/a")).is_empty());
    // bob turns his rule off: the next request is the screen's own, with no header
    bob.browser_headers().open(Path::new("/x"), Arc::new(ScreenVault::default())).set_enabled(&saved.id, false).unwrap();
    assert!(bob.browser_headers().send_headed(&Request::get(&url(&srv, "127.0.0.1", "/a"))).is_none());
    assert!(srv.seen.lock().unwrap().is_empty(), "{:?}", srv.seen.lock().unwrap());
}

#[test]
fn nobody_signed_in_gets_no_rules_and_no_request_is_sent_for_them() {
    let m = machine("nobody");
    let srv = server();
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_browser_headers", json!([])).unwrap();
    for (call, args) in [("list", json!([])), ("any_enabled", json!([])), ("activate", json!([])), ("names_for", json!(["http://127.0.0.1:1/"]))] {
        let e = rpc.call::<Value>("CoreBrowserHeaders", id, call, args).expect_err(call);
        assert!(e.contains("sign in"), "{call}: {e}");
    }
    assert!(srv.seen.lock().unwrap().is_empty());
}

#[test]
fn the_audit_names_the_header_and_never_the_value_or_the_address() {
    let m = machine("audit");
    let srv = server();
    let api = RemoteAgentApi::new(signed_in(&m.sock, BOB.0, BOB.1));
    let store = api.browser_headers().open(Path::new("/x"), Arc::new(ScreenVault::default()));
    let saved = store.add(rule(&srv), SECRET).unwrap();
    api.browser_headers().send_headed(&Request::get(&url(&srv, "127.0.0.1", "/secret-path"))).expect("sent").expect("answer");
    store.delete(&saved.id).unwrap();
    let all = m.notes.everything();
    for word in ["browserheaders.add", "browserheaders.send", "browserheaders.delete", "X-Test-Token", "Staging token"] {
        assert!(all.contains(word), "no {word} in the audit: {all}");
    }
    assert!(!all.contains(SECRET) && !all.contains("secret-path") && !all.contains("127.0.0.1"), "the audit holds a value or an address: {all}");
    assert!(m.svc.user_get("bob", &format!("webhdr.{}", saved.id)).is_err(), "the deleted rule's value is still in the vault");
}
