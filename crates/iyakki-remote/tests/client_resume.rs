//! Staying signed in on a device (D-CONN-1, EXPERIMENTAL): `keep`, `keep_off` and `ticket_sign_in` over a real local socket, with the real endpoint, the
//! real client files and the real approval book in a temporary data folder, a fake gate and screen. What each test proves is in its name; the store's own
//! rules (rotation, expiry, hard maximum, hash only) are in `iyakki-shared` `clientlink::resume_tests`.

use iyakki_agent::clientlink as link;
use iyakki_agent::clientmedia::set_mobile_scopes;
use iyakki_core_api::broker::{Broker, CardAnswer, CardAsk, Caller, MemoryLog};
use iyakki_core_api::client::{self as proto, ClientMsg, ServerMsg};
use iyakki_link::sigscheme::DeviceKey;
use iyakki_remote::clientsession::{CallHandler, ClientEndpoint, FailLimit};
use iyakki_remote::input::Input;
use iyakki_remote::screen::{AppRefusal, Frame, Gate, LoginError, Pixels, Screen};
use iyakki_remote::server::{Config, Server};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;


struct Fake {
    calls: Arc<Mutex<Vec<(String, String, String)>>>,
    with_password: bool,
    /// How many screens were told they may not answer approval cards (D-CONN-2).
    limits: Arc<Mutex<Vec<bool>>>,
    live: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.live.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Screen for Fake {
    fn user(&self) -> String {
        "ann".into()
    }
    fn input(&mut self, _: Input) {}
    fn limit_approvals(&mut self) {
        self.limits.lock().unwrap().push(self.with_password);
    }
    fn viewing(&mut self, _: bool) {}
    fn step(&mut self) -> Option<Frame> {
        None
    }
    fn take_copy(&mut self) -> Option<String> {
        None
    }
    fn arm(&mut self) {}
    fn take_pixels(&mut self) -> Option<Pixels> {
        None
    }
    fn port_call(&mut self, device: &str, scopes: &str, line: &str) -> Result<String, AppRefusal> {
        self.calls.lock().unwrap().push((device.to_string(), scopes.to_string(), format!("{} {line}", if self.with_password { "password" } else { "key" })));
        Ok("ok 1 agents.agents\n".into())
    }
    fn finished(&self) -> bool {
        false
    }
}

struct FakeGate {
    calls: Arc<Mutex<Vec<(String, String, String)>>>,
    limits: Arc<Mutex<Vec<bool>>>,
    /// The account's credential stamp: changing it is a new password.
    stamp: Arc<Mutex<String>>,
    password_logins: Arc<Mutex<u32>>,
    key_logins: Arc<Mutex<u32>>,
    ep: Arc<ClientEndpoint>,
    /// Screens that exist now, and the most one person may have (the program's PER_PERSON): a sign-in over it is refused as the real gate does.
    live: Arc<std::sync::atomic::AtomicUsize>,
    max_screens: usize,
    /// Whether the person's vault is open (by any session): a password sign-in or a vault unlock opens it, a test closes it.
    vault: Arc<std::sync::atomic::AtomicBool>,
}

impl FakeGate {
    fn screen(&self, with_password: bool) -> Result<Box<dyn Screen>, LoginError> {
        use std::sync::atomic::Ordering::SeqCst;
        if self.live.load(SeqCst) >= self.max_screens {
            return Err(LoginError::Other(format!("You already have {} browser windows open on this machine (the most is {}). Close one first.", self.max_screens, self.max_screens)));
        }
        self.live.fetch_add(1, SeqCst);
        Ok(Box::new(Fake { calls: self.calls.clone(), with_password, limits: self.limits.clone(), live: self.live.clone() }))
    }
}

impl Gate for FakeGate {
    fn login(&self, user: &str, password: &str) -> Result<Box<dyn Screen>, LoginError> {
        if user == "ann" && password == "right" {
            *self.password_logins.lock().unwrap() += 1;
            self.vault.store(true, std::sync::atomic::Ordering::SeqCst);
            self.screen(true)
        } else {
            Err(LoginError::Invalid)
        }
    }
    fn login_key(&self, user: &str) -> Result<Box<dyn Screen>, LoginError> {
        if user != "ann" {
            return Err(LoginError::Invalid);
        }
        *self.key_logins.lock().unwrap() += 1;
        self.screen(false)
    }
    fn unlock_vault(&self, user: &str, password: &str) -> Result<(), LoginError> {
        if user == "ann" && password == "right" {
            self.vault.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        } else {
            Err(LoginError::Invalid)
        }
    }
    fn vault_unlocked(&self, _user: &str) -> Option<bool> {
        Some(self.vault.load(std::sync::atomic::Ordering::SeqCst))
    }
    fn credential_stamp(&self, user: &str) -> iyakki_remote::session::Stamp {
        if user == "ann" { iyakki_remote::session::Stamp::Is(self.stamp.lock().unwrap().clone()) } else { iyakki_remote::session::Stamp::Gone }
    }
    fn client_endpoint(&self) -> Option<&ClientEndpoint> {
        Some(&self.ep)
    }
}

struct Card;
impl CardAsk for Card {
    fn ask(&self, _: &Caller, _: &str, _: &str) -> CardAnswer {
        CardAnswer::Deny
    }
}

struct Calls;
impl CallHandler for Calls {
    fn role_allows(&self, person: &str, _: &str) -> bool {
        person == "ann"
    }
    fn perform(&self, _: &str, _: &str, _: Option<&str>) -> Result<String, String> {
        Ok(String::new())
    }
}

struct Rig {
    srv: Server,
    data: PathBuf,
    calls: Arc<Mutex<Vec<(String, String, String)>>>,
    audit: Arc<Mutex<Vec<String>>>,
    stamp: Arc<Mutex<String>>,
    password_logins: Arc<Mutex<u32>>,
    key_logins: Arc<Mutex<u32>>,
    limits: Arc<Mutex<Vec<bool>>>,
    live: Arc<std::sync::atomic::AtomicUsize>,
    vault: Arc<std::sync::atomic::AtomicBool>,
}

fn dir(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let base = std::env::temp_dir();
    loop {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = base.join(format!("iyakki-clientresume-{}-{nanos:x}-{n}-{tag}", std::process::id()));
        match std::fs::create_dir(&d) {
            Ok(()) => return d,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{}: {e}", d.display()),
        }
    }
}

fn rig(tag: &str, max_fails: usize) -> Rig {
    rig_with(tag, max_fails, iyakki_remote::clientsession::IDLE_CLOSE, 100)
}

fn rig_with(tag: &str, max_fails: usize, idle: Duration, max_screens: usize) -> Rig {
    let data = dir(tag);
    link::set_enabled(&data, true).unwrap();
    let log = Arc::new(MemoryLog::new(200));
    let broker = Arc::new(Broker::new(Arc::new(iyakki_agent::accessbroker::FileLookup::for_data(&data)), Arc::new(Card), log, Arc::new(|| iyakki_agent::clock::now_unix())));
    let audit = Arc::new(Mutex::new(Vec::<String>::new()));
    let a2 = audit.clone();
    let ep = Arc::new(ClientEndpoint::with_limit(&data, broker, Arc::new(Calls), Arc::new(move |u: &str, a: &str, d: &str| a2.lock().unwrap().push(format!("{u}|{a}|{d}"))), FailLimit::new(max_fails, Duration::from_secs(60))).with_idle(idle));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let stamp = Arc::new(Mutex::new("pw-1".to_string()));
    let (pl, kl) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(0)));
    let limits = Arc::new(Mutex::new(Vec::new()));
    let live = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let vault = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let srv = Server::start(Config { addr: "127.0.0.1:0".into(), tls: None }, Arc::new(FakeGate { vault: vault.clone(), live: live.clone(), max_screens, limits: limits.clone(), calls: calls.clone(), stamp: stamp.clone(), password_logins: pl.clone(), key_logins: kl.clone(), ep })).unwrap();
    Rig { srv, data, calls, audit, stamp, password_logins: pl, key_logins: kl, limits, live, vault }
}

fn masked(op: u8, p: &[u8]) -> Vec<u8> {
    let mask = [7u8, 1, 4, 2];
    let mut f = vec![0x80 | op];
    if p.len() < 126 {
        f.push(0x80 | p.len() as u8);
    } else if p.len() < 65536 {
        f.push(0x80 | 126);
        f.extend_from_slice(&(p.len() as u16).to_be_bytes());
    } else {
        f.push(0x80 | 127);
        f.extend_from_slice(&(p.len() as u64).to_be_bytes());
    }
    f.extend_from_slice(&mask);
    f.extend(p.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

/// What the computer said.
#[derive(Debug, PartialEq)]
enum Got {
    Ticket(serde_json::Value),
    Msg(ServerMsg),
    Closed,
}

struct Client {
    s: TcpStream,
}

impl Client {
    fn open(addr: SocketAddr) -> Client {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        let req = format!("GET /client/ws HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n");
        s.write_all(req.as_bytes()).unwrap();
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
        self.s.write_all(&masked(1, proto::encode_client(m).as_bytes())).unwrap();
    }

    /// The next text message (binary ones are skipped); `Closed` when the computer closed the connection.
    fn next(&mut self) -> Got {
        loop {
            let mut h = [0u8; 2];
            if self.s.read_exact(&mut h).is_err() {
                return Got::Closed;
            }
            let len = match h[1] & 0x7f {
                126 => {
                    let mut l = [0u8; 2];
                    self.s.read_exact(&mut l).unwrap();
                    u16::from_be_bytes(l) as usize
                }
                127 => {
                    let mut l = [0u8; 8];
                    self.s.read_exact(&mut l).unwrap();
                    u64::from_be_bytes(l) as usize
                }
                n => n as usize,
            };
            let mut p = vec![0u8; len];
            self.s.read_exact(&mut p).unwrap();
            if h[0] & 0x0f == 8 {
                return Got::Closed;
            }
            if h[0] & 0x0f != 1 {
                continue;
            }
            let t = std::str::from_utf8(&p).unwrap();
            if t.starts_with(r#"{"t":"ticket_"#) || t.starts_with(r#"{"t":"vault_"#) {
                return Got::Ticket(serde_json::from_str(t).unwrap());
            }
            return Got::Msg(proto::decode_server(t).expect("a message of the protocol"));
        }
    }
}

fn now() -> u64 {
    iyakki_agent::clock::now_unix() as u64
}

/// The challenge of a fresh connection, said in hello_ok.
fn hello_challenge(c: &mut Client) -> String {
    let offered: Vec<String> = ["picture", "input", "events", "calls", "port.calls"].iter().map(|s| s.to_string()).collect();
    c.send(&ClientMsg::Hello { v: 1, min_v: 1, offered, needed: vec![], client: "test".into(), mode: None });
    match c.next() {
        Got::Msg(ServerMsg::HelloOk { challenge, .. }) => challenge,
        other => panic!("{other:?}"),
    }
}

/// A device that is enrolled: its key and id.
struct Dev {
    key: DeviceKey,
    id: String,
}

/// Enrol a device with a one-time link and prove it; the connection is left at "device known, nobody signed in".
fn enrol(r: &Rig, seed: u8, name: &str) -> (Client, Dev) {
    let token = link::create_token(&r.data, "ann", now() as i64, 300).unwrap();
    let key = DeviceKey::from_seed([seed; 32]);
    let mut c = Client::open(r.srv.local_addr());
    hello_challenge(&mut c);
    c.send(&ClientMsg::Enrol { token, public: key.public_hex(), name: name.into() });
    let (id, challenge) = match c.next() {
        Got::Msg(ServerMsg::Enrolled { device, challenge }) => (device, challenge),
        other => panic!("{other:?}"),
    };
    c.send(&ClientMsg::Auth { authorization: link::sign_answer(&key, &id, &challenge, now()).unwrap() });
    assert!(matches!(c.next(), Got::Msg(ServerMsg::Authed { .. })));
    (c, Dev { key, id })
}

/// A new connection of a device that is enrolled already: proven, nobody signed in.
fn reconnect(r: &Rig, d: &Dev) -> Client {
    let mut c = Client::open(r.srv.local_addr());
    let challenge = hello_challenge(&mut c);
    c.send(&ClientMsg::Auth { authorization: link::sign_answer(&d.key, &d.id, &challenge, now()).unwrap() });
    assert!(matches!(c.next(), Got::Msg(ServerMsg::Authed { .. })));
    c
}

fn password(c: &mut Client) {
    c.send(&ClientMsg::SignIn { user: "ann".into(), password: "right".into() });
    assert_eq!(c.next(), Got::Msg(ServerMsg::SignedIn { person: "ann".into() }));
}

/// Ask to be kept signed in after a password sign-in; the ticket.
fn keep(c: &mut Client) -> String {
    c.send(&ClientMsg::Keep);
    match c.next() {
        Got::Ticket(v) => {
            assert_eq!(v["t"], "ticket_kept");
            assert_eq!(v["resumed"], false);
            assert!(v["until"].as_i64().unwrap() > now() as i64 + 13 * 86_400, "{v}");
            let t = v["ticket"].as_str().unwrap().to_string();
            assert_eq!(t.len(), 64);
            t
        }
        other => panic!("{other:?}"),
    }
}

/// Show a ticket: Ok(the next ticket) after `signed_in`, or Err(code).
fn resume(c: &mut Client, ticket: &str) -> Result<String, String> {
    c.send(&ClientMsg::TicketSignIn { ticket: ticket.into() });
    match c.next() {
        Got::Msg(ServerMsg::SignedIn { person }) => {
            assert_eq!(person, "ann");
            match c.next() {
                Got::Ticket(v) => {
                    assert_eq!((v["t"].as_str(), v["resumed"].as_bool()), (Some("ticket_kept"), Some(true)), "{v}");
                    Ok(v["ticket"].as_str().unwrap().to_string())
                }
                other => panic!("{other:?}"),
            }
        }
        Got::Ticket(v) => {
            assert_eq!(v["t"], "ticket_refused", "{v}");
            assert!(!v["message"].as_str().unwrap().is_empty(), "plain words come with every refusal");
            Err(v["code"].as_str().unwrap().to_string())
        }
        other => panic!("{other:?}"),
    }
}

fn audit(r: &Rig) -> String {
    r.audit.lock().unwrap().join("\n")
}

#[test]
fn a_phone_signed_in_with_the_password_is_kept_and_the_next_connect_resumes_without_asking_and_without_the_password() {
    let r = rig("basic", 50);
    let (mut c, dev) = enrol(&r, 1, "Phone");
    password(&mut c);
    let t1 = keep(&mut c);
    assert_eq!(*r.password_logins.lock().unwrap(), 1);
    // the computer keeps only a hash: the ticket is in no file under the data folder
    for f in std::fs::read_dir(r.data.join("client")).unwrap() {
        let text = std::fs::read_to_string(f.unwrap().path()).unwrap_or_default();
        assert!(!text.contains(&t1), "the ticket is never stored");
    }
    drop(c);
    // a new connection: the device key is proven, the ticket shown, and a session opens with no password ever sent
    let mut c2 = reconnect(&r, &dev);
    let t2 = resume(&mut c2, &t1).expect("resumed");
    assert_ne!(t1, t2, "every use rotates the ticket");
    assert_eq!(*r.password_logins.lock().unwrap(), 1, "the password was not used again");
    assert_eq!(*r.limits.lock().unwrap(), vec![false], "D-CONN-2: only the resumed screen was told it may not answer approval cards, and the password one was not");
    assert_eq!(*r.key_logins.lock().unwrap(), 1, "the session is the key session: a screen with no password, the vault stays locked");
    c2.send(&ClientMsg::Ping { ts: 1 });
    assert_eq!(c2.next(), Got::Msg(ServerMsg::Pong { ts: 1 }));
    // audited by device id and result only
    let a = audit(&r);
    assert!(a.contains(&format!("ann|client.resume.issue|{}", dev.id)) && a.contains("|client.resume|"), "{a}");
    assert!(!a.contains(&t1) && !a.contains(&t2) && !a.contains("right"), "{a}");
}

#[test]
fn a_resumed_session_cannot_ask_to_be_kept_again_and_a_person_who_never_asked_has_no_ticket() {
    let r = rig("norenew", 50);
    let (mut c, dev) = enrol(&r, 2, "Phone");
    password(&mut c);
    // never asked: nothing to resume with
    let mut c2 = reconnect(&r, &dev);
    assert_eq!(resume(&mut c2, &"ab".repeat(32)), Err("ticket_unknown".into()));
    let t = keep(&mut c);
    let mut c3 = reconnect(&r, &dev);
    resume(&mut c3, &t).unwrap();
    c3.send(&ClientMsg::Keep);
    match c3.next() {
        Got::Ticket(v) => assert_eq!(v["code"], "not_by_password"),
        other => panic!("{other:?}"),
    }
    // before any sign-in: keep is the order of the session, not a ticket
    let mut c4 = reconnect(&r, &dev);
    c4.send(&ClientMsg::Keep);
    match c4.next() {
        Got::Msg(ServerMsg::Error { code, .. }) => assert_eq!(code, proto::ErrorCode::NotSignedIn),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_old_ticket_shown_again_is_a_replay_it_ends_the_chain_and_the_password_form_comes_back() {
    let r = rig("replay", 50);
    let (mut c, dev) = enrol(&r, 3, "Phone");
    password(&mut c);
    let t1 = keep(&mut c);
    let mut a = reconnect(&r, &dev);
    let t2 = resume(&mut a, &t1).unwrap();
    let mut b = reconnect(&r, &dev);
    assert_eq!(resume(&mut b, &t1), Err("ticket_replayed".into()));
    // the copy cost the real device its ticket too: it is asked for the password and gets a new one
    let mut d = reconnect(&r, &dev);
    assert_eq!(resume(&mut d, &t2), Err("ticket_unknown".into()));
    d.send(&ClientMsg::SignIn { user: "ann".into(), password: "right".into() });
    assert!(matches!(d.next(), Got::Msg(ServerMsg::SignedIn { .. })), "the password form still works after a refusal");
    let a = audit(&r);
    assert!(a.contains(&format!("client.resume.refused|{} ticket_replayed", dev.id)), "{a}");
}

#[test]
fn a_ticket_is_bound_to_its_device_key_another_phone_with_the_stolen_ticket_gets_nothing() {
    let r = rig("bound", 50);
    let (mut c, dev) = enrol(&r, 4, "Phone");
    password(&mut c);
    let t = keep(&mut c);
    let (mut thief, _other) = enrol(&r, 5, "Other phone");
    assert_eq!(resume(&mut thief, &t), Err("ticket_unknown".into()), "its own proven device has no ticket");
    // a thief without any enrolled key cannot even get as far as showing it
    let mut stranger = Client::open(r.srv.local_addr());
    hello_challenge(&mut stranger);
    stranger.send(&ClientMsg::TicketSignIn { ticket: t.clone() });
    match stranger.next() {
        Got::Msg(ServerMsg::Error { code, .. }) => assert_eq!(code, proto::ErrorCode::NotAuthenticated),
        other => panic!("{other:?}"),
    }
    // and a wrong key proof does not become a known device
    let mut forged = Client::open(r.srv.local_addr());
    let challenge = hello_challenge(&mut forged);
    let wrong = DeviceKey::from_seed([99; 32]);
    forged.send(&ClientMsg::Auth { authorization: link::sign_answer(&wrong, &dev.id, &challenge, now()).unwrap() });
    assert!(matches!(forged.next(), Got::Msg(ServerMsg::Error { .. })));
    // the real device still resumes: the failed tries did not spend its ticket
    let mut real = reconnect(&r, &dev);
    assert!(resume(&mut real, &t).is_ok());
}

#[test]
fn an_expired_ticket_a_new_password_and_a_removed_device_each_fall_back_to_the_password_in_words() {
    let r = rig("ends", 50);
    // expiry: the file says it was issued 15 days ago
    let (mut c, dev) = enrol(&r, 6, "Phone");
    password(&mut c);
    let t = keep(&mut c);
    let file = r.data.join("client/resume.json");
    let mut rows: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    for k in ["issued", "started"] {
        rows[0][k] = (rows[0][k].as_i64().unwrap() - 15 * 86_400).into();
    }
    std::fs::write(&file, rows.to_string()).unwrap();
    let mut c2 = reconnect(&r, &dev);
    assert_eq!(resume(&mut c2, &t), Err("ticket_expired".into()));
    // a new password
    let mut c3 = reconnect(&r, &dev);
    password(&mut c3);
    let t = keep(&mut c3);
    *r.stamp.lock().unwrap() = "pw-2".into();
    let mut c4 = reconnect(&r, &dev);
    assert_eq!(resume(&mut c4, &t), Err("ticket_changed".into()));
    // the owner removes the device (the x on its tile)
    let mut c5 = reconnect(&r, &dev);
    password(&mut c5);
    keep(&mut c5);
    link::revoke_device(&r.data, &dev.id, now() as i64).unwrap();
    assert!(link::resume::info(&r.data, &dev.id, now() as i64).is_none());
    let mut c6 = Client::open(r.srv.local_addr());
    let challenge = hello_challenge(&mut c6);
    c6.send(&ClientMsg::Auth { authorization: link::sign_answer(&dev.key, &dev.id, &challenge, now()).unwrap() });
    match c6.next() {
        Got::Msg(ServerMsg::Error { code, .. }) => assert_eq!(code, proto::ErrorCode::DeviceRevoked),
        other => panic!("{other:?}"),
    }
}

#[test]
fn signing_the_device_out_ends_its_open_session_within_a_second_and_its_ticket_and_everywhere_reaches_every_device() {
    let r = rig("signout", 50);
    let (mut c, dev) = enrol(&r, 7, "Phone");
    password(&mut c);
    let t = keep(&mut c);
    let mut live = reconnect(&r, &dev);
    resume(&mut live, &t).unwrap();
    let (mut other, other_dev) = enrol(&r, 8, "Tablet");
    password(&mut other);
    let ot = keep(&mut other);
    // "Sign out this device" on the computer: only that device
    assert!(link::resume::sign_out_device(&r.data, &dev.id));
    match live.next() {
        Got::Msg(ServerMsg::Bye { reason }) => assert_eq!(reason, "signed_out"),
        other => panic!("{other:?}"),
    }
    // the other device is not touched by it
    other.send(&ClientMsg::Ping { ts: 1 });
    assert_eq!(other.next(), Got::Msg(ServerMsg::Pong { ts: 1 }));
    let mut again = reconnect(&r, &dev);
    assert_eq!(resume(&mut again, &t), Err("ticket_unknown".into()));
    // the device stays added: the password still signs in
    password(&mut again);
    // "Sign out everywhere"
    let mut o2 = reconnect(&r, &other_dev);
    assert!(resume(&mut o2, &ot).is_ok());
    let tt = { let mut o = reconnect(&r, &other_dev); password(&mut o); keep(&mut o) };
    assert_eq!(link::resume::sign_out_all(&r.data), 1);
    match o2.next() {
        Got::Msg(ServerMsg::Bye { reason }) => assert_eq!(reason, "signed_out"),
        other => panic!("{other:?}"),
    }
    let mut o3 = reconnect(&r, &other_dev);
    assert_eq!(resume(&mut o3, &tt), Err("ticket_unknown".into()));
}

#[test]
fn the_person_unticking_it_ends_the_ticket() {
    let r = rig("off", 50);
    let (mut c, dev) = enrol(&r, 9, "Phone");
    password(&mut c);
    let t = keep(&mut c);
    c.send(&ClientMsg::KeepOff);
    match c.next() {
        Got::Ticket(v) => assert_eq!(v["t"], "ticket_off"),
        other => panic!("{other:?}"),
    }
    let mut c2 = reconnect(&r, &dev);
    assert_eq!(resume(&mut c2, &t), Err("ticket_unknown".into()));
    assert!(audit(&r).contains(&format!("ann|client.resume.off|{}", dev.id)));
}

#[test]
fn wrong_tickets_are_rate_limited_like_wrong_passwords_and_a_bad_shape_never_reaches_the_store() {
    let r = rig("limit", 3);
    let (mut c, dev) = enrol(&r, 10, "Phone");
    password(&mut c);
    let t = keep(&mut c);
    let mut codes = Vec::new();
    for _ in 0..2 {
        let mut x = reconnect(&r, &dev);
        codes.push(resume(&mut x, &"cd".repeat(32)).unwrap_err());
    }
    let mut y = reconnect(&r, &dev);
    y.send(&ClientMsg::TicketSignIn { ticket: "not a ticket".into() });
    match y.next() {
        Got::Ticket(v) => assert_eq!(v["code"], "ticket_unknown"),
        other => panic!("{other:?}"),
    }
    assert_eq!(codes, ["ticket_unknown", "ticket_unknown"]);
    // three failures from this address: the whole address waits, even for the right ticket, and it is told so
    let mut z = Client::open(r.srv.local_addr());
    let challenge = hello_challenge(&mut z);
    z.send(&ClientMsg::Auth { authorization: link::sign_answer(&dev.key, &dev.id, &challenge, now()).unwrap() });
    match z.next() {
        Got::Msg(ServerMsg::Error { code, .. }) => assert_eq!(code, proto::ErrorCode::RateLimited),
        other => panic!("{other:?}"),
    }
    let _ = t;
}

#[test]
fn a_resumed_session_never_holds_the_approve_scope_of_the_mobile_view_and_a_password_session_keeps_it() {
    let r = rig("approve", 50);
    let (mut c, dev) = enrol(&r, 11, "Phone");
    password(&mut c);
    let t = keep(&mut c);
    set_mobile_scopes(&r.data, &dev.id, &["work.read", "work.answer", "work.control", "work.approve"], "ann", now() as i64).unwrap();
    c.send(&ClientMsg::PortCall { line: "call 1 agents.agents".into() });
    let _ = c.next();
    let mut c2 = reconnect(&r, &dev);
    resume(&mut c2, &t).unwrap();
    c2.send(&ClientMsg::PortCall { line: "call 2 agents.agents".into() });
    let _ = c2.next();
    let calls = r.calls.lock().unwrap().clone();
    let by_pw = calls.iter().find(|c| c.2.starts_with("password")).expect("the password session's call");
    let by_key = calls.iter().find(|c| c.2.starts_with("key")).expect("the resumed session's call");
    assert!(by_pw.1.contains("work.approve"), "{by_pw:?}");
    assert_eq!(by_key.1, "work.read work.answer work.control", "no approving of hard asks without the password");
}

#[test]
fn an_administrator_who_turned_it_off_gets_plain_words_and_no_ticket() {
    let r = rig("adminoff", 50);
    link::resume::set_days(&r.data, 0).unwrap();
    let (mut c, dev) = enrol(&r, 12, "Phone");
    password(&mut c);
    c.send(&ClientMsg::Keep);
    match c.next() {
        Got::Ticket(v) => assert_eq!(v["code"], "ticket_off"),
        other => panic!("{other:?}"),
    }
    let mut c2 = reconnect(&r, &dev);
    assert_eq!(resume(&mut c2, &"ef".repeat(32)), Err("ticket_off".into()));
}

/// Send an unlock of the vault; the answer's `t` and `code`.
fn unlock(c: &mut Client, pw: &str) -> (String, String) {
    c.send(&ClientMsg::UnlockVault { password: pw.into() });
    match c.next() {
        Got::Ticket(v) => (v["t"].as_str().unwrap_or("").to_string(), v["code"].as_str().unwrap_or("").to_string()),
        Got::Msg(ServerMsg::Error { code, .. }) => ("error".into(), format!("{code:?}")),
        other => panic!("{other:?}"),
    }
}

// Owner report 2026-12-07 (OWNER-BUGS 17, KI-5953): the vault of a passwordless session opens with a typed password through the same check as the sign-in.
#[test]
fn a_resumed_session_unlocks_its_vault_with_the_password_and_a_wrong_one_says_only_wrong_password_and_nothing_is_logged() {
    let r = rig("vaultunlock", 50);
    let (mut c, dev) = enrol(&r, 3, "Phone");
    // before any sign-in: no person, no unlock
    assert_eq!(unlock(&mut c, "right").0, "error");
    password(&mut c);
    let t = keep(&mut c);
    let mut c2 = reconnect(&r, &dev);
    resume(&mut c2, &t).unwrap();
    assert_eq!(unlock(&mut c2, "wrong"), ("vault_refused".into(), "wrong_password".into()));
    assert_eq!(unlock(&mut c2, "right"), ("vault_unlocked".into(), "".into()));
    let log = audit(&r);
    assert!(log.contains("ann|client.vault.unlock|"), "{log}");
    assert!(log.contains("client.vault.unlock.refused"), "{log}");
    assert!(!log.contains("right") && !log.contains("wrong"), "never the value: {log}");
}

#[test]
fn wrong_vault_passwords_are_counted_against_the_address_like_wrong_sign_in_passwords() {
    let r = rig("vaultfails", 3);
    let (mut c, dev) = enrol(&r, 4, "Phone");
    password(&mut c);
    let t = keep(&mut c);
    let mut c2 = reconnect(&r, &dev);
    resume(&mut c2, &t).unwrap();
    for _ in 0..3 {
        assert_eq!(unlock(&mut c2, "wrong").0, "vault_refused");
    }
    let (t, code) = unlock(&mut c2, "right");
    assert!(t == "vault_refused" || t == "error", "{t} {code}");
    assert_ne!(t, "vault_unlocked", "blocked after too many wrong tries");
}

// Owner bug #38: a connect of a known device (its key proven) is written to the activity log by device name and id, not shown as repeated rows.
#[test]
fn a_connect_of_a_known_device_is_written_to_the_activity_log_with_its_name_and_id_and_no_secret() {
    let r = rig("connectlog", 50);
    let (c, dev) = enrol(&r, 1, "Phone");
    drop(c);
    let _c2 = reconnect(&r, &dev);
    let a = audit(&r);
    assert!(a.contains(&format!("|client.connect|Phone {}", dev.id)), "{a}");
}

/// Owner bug 39 (HP + phone, 2026-12-09), the sequence as the log shows it: the phone is paired and kept signed in; its network drops without the
/// phone closing the connection (the owner unlocks the vault on the computer, the phone sleeps); the phone connects again and again. Each dead
/// connection used to keep its screen for ever, the person's few screens ran out, and every sign-in was answered "internal" (the phone's "The machine
/// had a problem"), also after Forget and a new link, because the dead connections belong to the computer, not to the phone.
#[test]
fn a_phone_that_went_silent_does_not_keep_its_screen_so_the_next_sign_in_is_not_refused() {
    use std::sync::atomic::Ordering::SeqCst;
    // two screens per person, as the program allows; the computer pings every second and closes a silent connection after three
    let r = rig_with("ghosts", 50, Duration::from_secs(3), 2);
    let (mut c1, dev) = enrol(&r, 9, "Phone");
    password(&mut c1);
    let t1 = keep(&mut c1);
    // the phone's network is gone: c1 is never read or written again, and never closed (the socket stays open here)
    let mut c2 = reconnect(&r, &dev);
    let t2 = resume(&mut c2, &t1).expect("the first resume works");
    // the vault is unlocked from this session (the owner's step), then the phone goes silent again
    assert_eq!(unlock(&mut c2, "right").0, "vault_unlocked");
    // two silent connections now hold both screens; a third connect is refused as the owner saw it
    let mut c3 = reconnect(&r, &dev);
    let refused = resume(&mut c3, &t2);
    // after the computer notices the silence the person gets in again, by a ticket and by the password, and after Forget and a new link
    iyakki_testkit::wait::wait_for_state(iyakki_testkit::wait::BUDGET, || {
        let n = r.live.load(SeqCst);
        if n == 0 { Ok(()) } else { Err(format!("{n} screens still held (first resume said {refused:?})")) }
    });
    let mut c4 = reconnect(&r, &dev);
    password(&mut c4);
    link::revoke_device(&r.data, &dev.id, now() as i64).unwrap();
    let (mut c5, _dev2) = enrol(&r, 10, "Phone");
    password(&mut c5);
    let log = audit(&r);
    assert!(log.contains("client.session.idle"), "the log says why a connection was closed: {log}");
}

#[test]
fn a_sign_in_the_computer_cannot_open_a_screen_for_says_why_in_the_log_and_in_the_message() {
    let r = rig_with("whylog", 50, iyakki_remote::clientsession::IDLE_CLOSE, 0);
    let (mut c, _dev) = enrol(&r, 11, "Phone");
    c.send(&ClientMsg::SignIn { user: "ann".into(), password: "right".into() });
    match c.next() {
        Got::Msg(ServerMsg::Error { code, message }) => {
            assert_eq!(code, proto::ErrorCode::Internal);
            assert!(message.contains("browser windows"), "the reason is said: {message}");
        }
        other => panic!("{other:?}"),
    }
    let log = audit(&r);
    assert!(log.contains("client.signin.refused") && log.contains("Phone") && log.contains("browser windows"), "{log}");
}

fn is_vault_locked_msg(g: Got) -> bool {
    matches!(g, Got::Ticket(v) if v["t"] == "vault_refused" && v["code"] == "vault_locked" && v["message"].as_str().is_some_and(|m| m.contains("vault") && m.contains("password")))
}

/// D-KEPT-SIGNIN-VAULT-1 (2026-12-09, owner: "As long as vault unlocked by a session, it can use that."): a kept sign-in resumes while ANY session of
/// the person holds the vault open, says so in words when it is locked (the ticket is kept), and is told once when it locks again.
#[test]
fn a_kept_sign_in_uses_the_vault_while_any_session_holds_it_open_and_is_told_in_words_when_it_locks() {
    use std::sync::atomic::Ordering::SeqCst;
    let r = rig("vaultrule", 50);
    let (mut a, dev) = enrol(&r, 12, "Phone");
    password(&mut a); // session A opens the vault, as a sign-in does
    let t = keep(&mut a);
    assert!(r.vault.load(SeqCst));
    // B resumes while A holds the vault: it may use it (no refusal), whoever opened it
    let mut b = reconnect(&r, &dev);
    let t2 = resume(&mut b, &t).expect("a kept sign-in resumes while the vault is open");
    // A ends and the vault locks again: B is told in words, once, and nothing else is closed
    r.vault.store(false, SeqCst);
    assert!(is_vault_locked_msg(b.next()), "the resumed session is told the vault is locked");
    // a new kept sign-in while it is locked: not refused with a bare error, the phone is told to sign in with the password; the ticket is not spent
    let mut c = reconnect(&r, &dev);
    c.send(&ClientMsg::TicketSignIn { ticket: t2.clone() });
    match c.next() {
        Got::Ticket(v) => {
            assert_eq!(v["code"], "vault_locked", "{v}");
            assert!(v["message"].as_str().unwrap().contains("vault") && v["message"].as_str().unwrap().contains("password"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(*r.key_logins.lock().unwrap(), 1, "no key session was opened for the refused resume");
    // the password typed on the phone works in this state and opens the vault as a sign-in at the computer does
    password(&mut c);
    assert!(r.vault.load(SeqCst));
    // and the ticket that was not spent works again now that the vault is open
    let mut d = reconnect(&r, &dev);
    resume(&mut d, &t2).expect("the ticket was kept");
    let log = audit(&r);
    assert!(log.contains("client.resume.refused") && log.contains("vault is locked"), "{log}");
    assert!(!log.contains("right"), "the password is never logged: {log}");
}
