//! F-CORE-14 and F-CORE-30 over real parts: the session endpoint for clients served by the real gate (real accounts, real broker, real
//! device-key store, a real shell for the signed-in person) over a real local socket, and the one-time link spent by several real
//! processes at the same instant. The fake-screen tests are in `client.rs`; nothing here is a stand-in for the machine.
#![cfg(all(target_os = "linux", feature = "inprocess-shell"))]

use iyakki_agent::clientlink as link;
use iyakki_agent::iyakki_proxy::{Upstream, UpstreamResponse};
use iyakki_agent::HostApi;
use iyakki_core_api::client::{self as proto, ClientMsg, ErrorCode, ServerMsg};
use iyakki_link::sigscheme::DeviceKey;
use iyakki_remote::screen::ShellGate;
use iyakki_remote::server::{Config, Server};
use iyakki_sec::policy::{Policy, Role};
use iyakki_shell::accounts::{AuditLog, UserStore};
use iyakki_shell::shell::ShellEnv;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Offline;
impl Upstream for Offline {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct Host;
impl HostApi for Host {
    fn detect_env(&self) -> String {
        "test".into()
    }
    fn net_status(&self) -> String {
        "none".into()
    }
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
}

fn now() -> i64 {
    iyakki_agent::clock::now_unix() as i64
}

fn dir(tag: &str) -> PathBuf {
    // the shell of a signed-in person keeps files under `$HOME`: keep them in a temporary folder, set before any thread starts
    static HOME: std::sync::Once = std::sync::Once::new(); // flaky-ok: set once, before the first server thread
    HOME.call_once(|| std::env::set_var("HOME", std::env::temp_dir().join(format!("iyakki-clientreal-home-{}", std::process::id())))); // flaky-ok: set once, before the first server thread
    std::fs::create_dir_all(std::env::var("HOME").unwrap()).unwrap(); // home-ok: HOME was just set to a temp folder
    let d = std::env::temp_dir().join(format!("iyakki-clientreal-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Rig {
    srv: Server,
    data: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

fn rig(tag: &str, on: bool) -> Rig {
    let d = dir(tag);
    iyakki_compose::wire();
    let mut store = UserStore::open(&d.join("users.json")).unwrap();
    store.create_first_admin("ann", "annpass12345").unwrap();
    store.add_local("bob", "bobpass12345", Role::User).unwrap();
    let up: Arc<dyn Upstream> = Arc::new(Offline);
    let env = ShellEnv {
        store: iyakki_shell::accounts::UsersRef::of_store(&Arc::new(Mutex::new(store))),
        audit: Arc::new(AuditLog::new(&d.join("audit.log"))),
        host: Arc::new(Host),
        cfg: iyakki_agent::config::AiConfig::parse("").unwrap(),
        chat: Arc::new(iyakki_agent::chat::Unconfigured),
        mcp_servers: vec![],
        services: iyakki_agent::services::Services::open(&d.join("svc"), up.clone(), up).unwrap(),
        web: Arc::new(iyakki_web::fetch::NoNetwork),
        hostname: "iyakki-test".into(),
        data_volatile: false,
        hwcheck: false,
    };
    let data = d.join("data");
    std::fs::create_dir_all(&data).unwrap();
    if on {
        link::set_enabled(&data, true).unwrap();
    }
    let srv = Server::start(Config { addr: "127.0.0.1:0".into(), tls: None }, Arc::new(ShellGate::with_key_store(env, &data))).unwrap();
    Rig { srv, data }
}

fn masked(p: &[u8]) -> Vec<u8> {
    let mask = [7u8, 1, 4, 2];
    let mut f = vec![0x81];
    if p.len() < 126 {
        f.push(0x80 | p.len() as u8);
    } else {
        f.push(0x80 | 126);
        f.extend_from_slice(&(p.len() as u16).to_be_bytes());
    }
    f.extend_from_slice(&mask);
    f.extend(p.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

fn raw_http(addr: SocketAddr, raw: &str) -> (u16, String) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(raw.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).into_owned();
    (text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0), text)
}

fn upgrade_request(addr: SocketAddr, extra: &str) -> String {
    format!("GET /client/ws HTTP/1.1\r\nHost: {addr}\r\n{extra}Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n")
}

struct Client {
    s: TcpStream,
}

impl Client {
    fn open(addr: SocketAddr) -> Client {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(upgrade_request(addr, "").as_bytes()).unwrap();
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            s.read_exact(&mut b).unwrap();
            head.push(b[0]);
        }
        assert!(String::from_utf8_lossy(&head).starts_with("HTTP/1.1 101"));
        Client { s }
    }

    fn send(&mut self, m: &ClientMsg) {
        self.s.write_all(&masked(proto::encode_client(m).as_bytes())).unwrap();
    }

    /// The next text message within `wait` (binary frames are skipped); `None` on silence or a close.
    fn next_text(&mut self, wait: Duration) -> Option<ServerMsg> {
        let end = Instant::now() + wait;
        while Instant::now() < end {
            self.s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
            let mut h = [0u8; 2];
            if self.s.read_exact(&mut h).is_err() {
                continue;
            }
            self.s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let len = match h[1] & 0x7f {
                126 => {
                    let mut l = [0u8; 2];
                    self.s.read_exact(&mut l).ok()?;
                    u16::from_be_bytes(l) as usize
                }
                127 => {
                    let mut l = [0u8; 8];
                    self.s.read_exact(&mut l).ok()?;
                    u64::from_be_bytes(l) as usize
                }
                n => n as usize,
            };
            let mut p = vec![0u8; len];
            self.s.read_exact(&mut p).ok()?;
            match h[0] & 0x0f {
                1 => return Some(proto::decode_server(std::str::from_utf8(&p).unwrap()).expect("a message of the protocol")),
                2 => {}
                _ => return None,
            }
        }
        None
    }

    fn msg(&mut self) -> ServerMsg {
        self.next_text(Duration::from_secs(15)).expect("a message from the real endpoint")
    }

    fn hello(&mut self) -> String {
        self.send(&ClientMsg::Hello { v: 1, min_v: 1, offered: vec!["picture".into(), "input".into(), "events".into(), "calls".into()], needed: vec![], client: "real-test".into(), mode: None });
        match self.msg() {
            ServerMsg::HelloOk { challenge, .. } => challenge,
            other => panic!("{other:?}"),
        }
    }
}

/// A new device: hello, enrol with a fresh link of `ann`, answer the challenge.
fn enrolled(r: &Rig, seed: u8) -> (Client, String, DeviceKey) {
    let token = link::create_token(&r.data, "ann", now(), 300).unwrap();
    let key = DeviceKey::from_seed([seed; 32]);
    let mut c = Client::open(r.srv.local_addr());
    c.hello();
    c.send(&ClientMsg::Enrol { token, public: key.public_hex(), name: "Real phone".into() });
    let (device, challenge) = match c.msg() {
        ServerMsg::Enrolled { device, challenge } => (device, challenge),
        other => panic!("{other:?}"),
    };
    c.send(&ClientMsg::Auth { authorization: link::sign_answer(&key, &device, &challenge, now() as u64).unwrap() });
    assert!(matches!(c.msg(), ServerMsg::Authed { .. }));
    (c, device, key)
}

#[test]
fn the_real_gate_is_dark_while_off_and_serves_the_page_and_the_socket_when_on() {
    let r = rig("onoff", false);
    let a = r.srv.local_addr();
    for (m, p) in [("GET", "/connect"), ("GET", "/client/ws")] {
        let (code, _) = raw_http(a, &format!("{m} {p} HTTP/1.1\r\nHost: {a}\r\nConnection: close\r\n\r\n"));
        assert_eq!(code, 404, "{m} {p}");
    }
    let (code, _) = raw_http(a, &upgrade_request(a, ""));
    assert_eq!(code, 404);
    link::set_enabled(&r.data, true).unwrap();
    let (code, text) = raw_http(a, &format!("GET /connect HTTP/1.1\r\nHost: {a}\r\nConnection: close\r\n\r\n"));
    assert_eq!(code, 200, "{text}");
    assert!(text.contains("no-store") && text.contains("Referrer-Policy: no-referrer"), "{text}");
    let mut c = Client::open(a);
    assert!(!c.hello().is_empty());
}

#[test]
fn a_device_enrols_with_the_real_device_store_and_the_real_accounts_decide_who_signs_in() {
    let r = rig("signin", true);
    let (mut c, device, key) = enrolled(&r, 41);
    let listed = link::list_devices(&r.data);
    assert_eq!((listed.len(), listed[0].by.as_str()), (1, "ann"));

    // the device alone is no person
    c.send(&ClientMsg::Call { id: 1, capability: "camera.view".into(), unit: None });
    assert!(matches!(c.msg(), ServerMsg::Error { code: ErrorCode::NotSignedIn, .. }));
    // the real store refuses a wrong password and a stranger, and takes the right one
    c.send(&ClientMsg::SignIn { user: "ann".into(), password: "not-the-password".into() });
    assert!(matches!(c.msg(), ServerMsg::Error { code: ErrorCode::SignInRefused, .. }));
    c.send(&ClientMsg::SignIn { user: "nobody".into(), password: "annpass12345".into() });
    assert!(matches!(c.msg(), ServerMsg::Error { code: ErrorCode::SignInRefused, .. }));
    c.send(&ClientMsg::SignIn { user: "ann".into(), password: "annpass12345".into() });
    assert_eq!(c.msg(), ServerMsg::SignedIn { person: "ann".into() });

    // the same link cannot be spent again, even with another key
    let token = link::create_token(&r.data, "ann", now(), 300).unwrap();
    let mut d1 = Client::open(r.srv.local_addr());
    d1.hello();
    d1.send(&ClientMsg::Enrol { token: token.clone(), public: DeviceKey::from_seed([42; 32]).public_hex(), name: "Second".into() });
    assert!(matches!(d1.msg(), ServerMsg::Enrolled { .. }));
    let mut d2 = Client::open(r.srv.local_addr());
    d2.hello();
    d2.send(&ClientMsg::Enrol { token, public: DeviceKey::from_seed([43; 32]).public_hex(), name: "Third".into() });
    let spent = d2.msg();
    assert!(matches!(spent, ServerMsg::Error { code: ErrorCode::TokenUsed, .. }), "a spent link was answered with {spent:?}");

    // a returning device proves its key again
    let mut back = Client::open(r.srv.local_addr());
    let ch = back.hello();
    back.send(&ClientMsg::Auth { authorization: link::sign_answer(&key, &device, &ch, now() as u64).unwrap() });
    assert!(matches!(back.msg(), ServerMsg::Authed { .. }));
}

#[test]
fn a_revoke_through_the_files_closes_a_real_session_and_the_device_cannot_come_back() {
    let r = rig("revoke", true);
    let (mut c, device, key) = enrolled(&r, 51);
    assert_eq!(link::revoke_device(&r.data, &device, now()), Ok(true));
    let t0 = Instant::now();
    let mut reason = None;
    while t0.elapsed() < Duration::from_secs(5) {
        match c.next_text(Duration::from_millis(300)) {
            Some(ServerMsg::Bye { reason: why }) => {
                reason = Some(why);
                break;
            }
            Some(_) => {}
            None => {}
        }
    }
    assert_eq!(reason.as_deref(), Some("revoked"));
    let mut again = Client::open(r.srv.local_addr());
    let ch = again.hello();
    again.send(&ClientMsg::Auth { authorization: link::sign_answer(&key, &device, &ch, now() as u64).unwrap() });
    assert!(matches!(again.msg(), ServerMsg::Error { code: ErrorCode::DeviceRevoked, .. }));
}

#[test]
fn switching_the_setting_off_closes_a_real_session() {
    let r = rig("switchoff", true);
    let (mut c, _, _) = enrolled(&r, 61);
    link::set_enabled(&r.data, false).unwrap();
    let t0 = Instant::now();
    let mut reason = None;
    while t0.elapsed() < Duration::from_secs(5) {
        match c.next_text(Duration::from_millis(300)) {
            Some(ServerMsg::Bye { reason: why }) => {
                reason = Some(why);
                break;
            }
            Some(_) => {}
            None => {}
        }
    }
    assert_eq!(reason.as_deref(), Some("disabled"));
}

/// The child half of the race below: it does nothing unless the parent started it.
#[test]
fn child_redeems_the_token() {
    let (Ok(data), Ok(token), Ok(go)) = (std::env::var("IYAKKI_REAL_LINK_DATA"), std::env::var("IYAKKI_REAL_LINK_TOKEN"), std::env::var("IYAKKI_REAL_LINK_GO")) else { return };
    let go: u128 = go.parse().unwrap();
    while std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() < go {
        std::thread::sleep(Duration::from_millis(1));
    }
    let r = link::redeem_token(std::path::Path::new(&data), &token, now());
    println!("REDEEM:{}", if r.is_ok() { "ok".to_string() } else { format!("{r:?}") });
}

#[test]
fn processes_spending_one_link_at_the_same_instant_get_exactly_one_success() {
    let data = dir("race");
    let exe = std::env::current_exe().unwrap();
    for round in 0..4 {
        let token = link::create_token(&data, "ann", now(), 300).unwrap();
        let go = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() + 2500;
        let kids: Vec<_> = (0..6)
            .map(|_| {
                Command::new(&exe)
                    .args(["--exact", "child_redeems_the_token", "--nocapture", "--test-threads=1"])
                    .env("IYAKKI_REAL_LINK_DATA", &data)
                    .env("IYAKKI_REAL_LINK_TOKEN", &token)
                    .env("IYAKKI_REAL_LINK_GO", go.to_string())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap()
            })
            .collect();
        let mut won = 0;
        let mut lost = 0;
        for k in kids {
            let out = k.wait_with_output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            let answer = text.split_once("REDEEM:").map(|(_, rest)| rest.lines().next().unwrap_or("").trim().to_string()).unwrap_or_else(|| panic!("a child gave no answer: {text}"));
            if answer == "ok" {
                won += 1;
            } else {
                assert_eq!(answer, "Err(Used)", "round {round}");
                lost += 1;
            }
        }
        assert_eq!((won, lost), (1, 5), "round {round}: a one-time link is spent once, by one process");
        assert_eq!(link::open_tokens(&data, now()), 0);
    }
    let _ = std::fs::remove_dir_all(&data);
}
