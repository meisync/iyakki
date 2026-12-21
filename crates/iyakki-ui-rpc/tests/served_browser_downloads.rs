//! The waiting file cards of the embedded browser over a real loopback socket (F-SDK-9997b): the REAL browser engine (`iyakki-core-browser`)
//! loads a download link from a real loopback web server, the core serves `CoreBrowser` through the real host with the login binding on, and
//! the UI side asks `waiting_prompts` and answers through `RemoteBrowser`. Another account sees nothing of it and cannot answer it, also when
//! a hostile program sends the call straight on the wire.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::AccountsApi;
use iyakki_core_api::browsersession::{BrowserSessions, Navigate, OpenSpec, PromptKind};
use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::Core;
use iyakki_core_browser::{BrowserHost, LocalBrowserSessions};
use iyakki_sec::policy::Role;
use iyakki_shared::store_catalog::Fetch as StoreFetch;
use iyakki_testkit::wait_for_state;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope as WireScope, Transport};
use iyakki_ui_rpc::{remote_browser, serve_core_browser, Host, Obj, RemoteAny, Rpc};
use iyakki_web::fetch::{Fetch, Response};
use iyakki_web::url::Url;
use serde_json::{json, Value};

/// The page source: a real HTTP/1.0 client over a plain socket (the device's is the agent's TLS one).
struct Plain;
impl Fetch for Plain {
    fn get(&self, url: &Url) -> Result<Response, String> {
        let mut s = TcpStream::connect((url.host.as_str(), url.port.unwrap_or(80))).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        write!(s, "GET {} HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n\r\n", url.request_target(), url.host).map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        let at = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no header")?;
        let head = String::from_utf8_lossy(&raw[..at]).to_string();
        let mut lines = head.lines();
        let status: u16 = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|c| c.parse().ok()).ok_or("bad status")?;
        let mut r = Response { status, body: raw[at + 4..].to_vec(), ..Response::default() };
        for l in lines {
            if let Some((k, v)) = l.split_once(':') {
                if k.eq_ignore_ascii_case("content-type") {
                    r.content_type = v.trim().into();
                }
            }
        }
        Ok(r)
    }
}

/// The web server of the test: a zip file at any path, until dropped.
struct Site {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Site {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
fn site() -> Site {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let port = l.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || {
        while !s2.load(Ordering::Relaxed) {
            match l.accept() {
                Ok((mut s, _)) => {
                    s.set_nonblocking(false).ok();
                    s.set_read_timeout(Some(Duration::from_secs(2))).ok();
                    let mut got = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                        match s.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => got.extend_from_slice(&buf[..n]),
                        }
                    }
                    let body = [0x50u8, 0x4b, 3, 4, 0, 0, 0, 0];
                    let _ = write!(s, "HTTP/1.0 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\n\r\n", body.len());
                    let _ = s.write_all(&body);
                }
                Err(_) => std::thread::sleep(Duration::from_millis(2)), // flaky-ok: idle back-off of a non-blocking accept loop; the stop flag ends it, nothing waits on this pause
            }
        }
    }));
    Site { port, stop, thread }
}

/// What the core does for the browser: the real transport, files saved only in a list (the person's yes decides).
struct CoreHost {
    saved: Mutex<Vec<String>>,
}
impl BrowserHost for CoreHost {
    fn fetch(&self, _user: &str) -> Arc<dyn Fetch> {
        Arc::new(Plain)
    }
    fn save_download(&self, _user: &str, _app: &str, url: &str) -> Result<String, String> {
        self.saved.lock().unwrap().push(url.to_string());
        Ok("Saved to your downloads.".into())
    }
}

/// A core whose only facet is the real embedded browser.
struct BrowserCore(LocalBrowserSessions, iyakki_core_fake::FakeCore);
impl Core for BrowserCore {
    fn mixer(&self) -> &dyn iyakki_core_api::Mixer {
        self.1.mixer()
    }
    fn app_status(&self) -> &dyn iyakki_core_api::AppStatuses {
        self.1.app_status()
    }
    fn browser(&self) -> &dyn BrowserSessions {
        &self.0
    }
}

struct Table;
impl StoreFetch for Table {
    fn get(&self, _: &str, _: usize) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    data: std::path::PathBuf,
    audit: Arc<Mutex<Vec<String>>>,
    host: Arc<CoreHost>,
    core: Arc<BrowserCore>,
}
impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

fn machine(tag: &str) -> Machine {
    let data = std::env::temp_dir().join(format!("iyakki-served-bdl-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    let audit_fn: iyakki_shared::gitkeys::AuditFn = Arc::new(move |what, detail| sink.lock().unwrap().push(format!("{what} {detail}")));
    let host = Arc::new(CoreHost { saved: Mutex::new(Vec::new()) });
    let core = Arc::new(BrowserCore(LocalBrowserSessions::new(host.clone()), iyakki_core_fake::FakeCore::new()));
    let c: Arc<dyn Core> = core.clone();
    let rpc_host = Host::new().with_root(Obj::AccountsApi(accounts.clone())).with_root(serve_core_browser(c, audit_fn.clone()));
    let rpc_host = Arc::new(rpc_host.with_store_side(Arc::new(Table), audit_fn, accounts, None, data.clone()).with_login_binding());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(rpc_host), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[WireScope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, data, audit, host, core }
}

fn signed_in(m: &Machine, who: &str) -> Rpc {
    let r = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    let a = match r.root("AccountsApi") {
        Some(RemoteAny::AccountsApi(a)) => a,
        _ => panic!("the trait is generated"),
    };
    a.authenticate(who, &format!("pw-{who}-1234")).unwrap();
    r
}

fn raw_call(c: &mut Connection, method: &str, args: Value) -> Result<Value, String> {
    c.call("rpc.call", json!({"obj": 0, "iface": "CoreBrowser", "method": method, "args": args})).map_err(|e| e.message)
}

const BUDGET: Duration = Duration::from_secs(30);

#[test]
fn a_waiting_file_card_is_listed_and_answered_through_the_socket_and_the_core_saves_only_on_the_yes() {
    let web = site();
    let m = machine("a");
    let ann = remote_browser(&signed_in(&m, "ann"), 0);
    let id = ann.open("ann", "demo", &OpenSpec::new(360.0, 300.0)).unwrap();
    assert!(ann.waiting_prompts("ann").is_empty(), "nothing waits before a page loads");
    ann.navigate("ann", "demo", id, &Navigate::Url(format!("http://127.0.0.1:{}/f.zip", web.port))).unwrap();
    let w = wait_for_state(BUDGET, || {
        let w = ann.waiting_prompts("ann");
        if w.is_empty() { Err("no file card yet".to_string()) } else { Ok(w) }
    });
    assert_eq!(w.len(), 1);
    assert_eq!((w[0].app.as_str(), w[0].session), ("demo", id));
    assert_eq!(w[0].prompt.kind, PromptKind::Download);
    assert!(w[0].prompt.text.contains("f.zip"), "{}", w[0].prompt.text);
    assert!(m.host.saved.lock().unwrap().is_empty(), "nothing is saved before the person answers");
    // a no: the card goes, nothing is saved
    ann.answer_prompt("ann", "demo", id, w[0].prompt.id, false).unwrap();
    assert!(ann.waiting_prompts("ann").is_empty());
    assert!(m.host.saved.lock().unwrap().is_empty());
    // a yes on the next card: the core saves, the audit names the answer
    ann.navigate("ann", "demo", id, &Navigate::Url(format!("http://127.0.0.1:{}/g.zip", web.port))).unwrap();
    let w2 = wait_for_state(BUDGET, || {
        let w = ann.waiting_prompts("ann");
        if w.is_empty() { Err("no second card yet".to_string()) } else { Ok(w) }
    });
    ann.answer_prompt("ann", "demo", id, w2[0].prompt.id, true).unwrap();
    wait_for_state(BUDGET, || if m.host.saved.lock().unwrap().len() == 1 { Ok(()) } else { Err("not saved yet".to_string()) });
    assert!(m.host.saved.lock().unwrap()[0].ends_with("/g.zip"));
    assert!(ann.waiting_prompts("ann").is_empty());
    let a = m.audit.lock().unwrap().join("\n");
    assert!(a.contains("browser.prompt ann demo") && a.contains("yes via the UI program"), "{a}");
    ann.close("ann", "demo", id);
    m.core.0.close("ann", "demo", id);
}

#[test]
fn another_account_neither_sees_nor_answers_the_waiting_card_also_straight_on_the_wire() {
    let web = site();
    let m = machine("b");
    let ann = remote_browser(&signed_in(&m, "ann"), 0);
    let id = ann.open("ann", "demo", &OpenSpec::new(360.0, 300.0)).unwrap();
    ann.navigate("ann", "demo", id, &Navigate::Url(format!("http://127.0.0.1:{}/f.zip", web.port))).unwrap();
    let w = wait_for_state(BUDGET, || {
        let w = ann.waiting_prompts("ann");
        if w.is_empty() { Err("no file card yet".to_string()) } else { Ok(w) }
    });
    let gus_rpc = signed_in(&m, "gus");
    let gus = remote_browser(&gus_rpc, 0);
    assert!(gus.waiting_prompts("ann").is_empty(), "gus asking for ann's cards gets nothing");
    assert!(gus.answer_prompt("ann", "demo", id, w[0].prompt.id, true).is_err(), "gus cannot answer ann's card");
    let mut hostile = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    // nobody signed in on this connection
    let nobody = raw_call(&mut hostile, "waiting_prompts", json!(["ann"]));
    assert!(nobody.is_err() || nobody.as_ref().unwrap().as_array().is_some_and(|a| a.is_empty()), "{nobody:?}");
    assert!(raw_call(&mut hostile, "answer_prompt", json!(["ann", "demo", id, w[0].prompt.id, true])).is_err());
    assert!(m.host.saved.lock().unwrap().is_empty(), "no answer of another account saved anything");
    assert_eq!(ann.waiting_prompts("ann").len(), 1, "ann's card is still waiting");
    m.core.0.close("ann", "demo", id);
}
