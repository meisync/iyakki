//! The Mobile view's port calls on the client endpoint over a real local socket (F-MOB-48, D-MOBILE-60): `port.calls` is advertised in hello
//! and agreed only when the client offers it; a call is taken only from a signed-in person's enrolled device that agreed on it; a device
//! nobody switched the Mobile view on for is told `off` and the screen never sees its call; with the switch on the screen is handed the
//! device, the scopes the REAL approval book holds for it and the line, and its answer goes back unread; a switch turned off, or a scope
//! taken away, counts from the next call. Fake screen and gate, the real broker over the real approval book in a temporary data folder.
//! What the screen does with a call (the call's own scope, the core) is tested in `iyakki-mobile-apps` and `iyakki-apps`.

use iyakki_agent::clientlink as link;
use iyakki_agent::clientmedia::{mobile_scopes, set_mobile_scopes, MOBILE_DEFAULT};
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

/// A screen that answers calls: it records (device, scopes, line) and answers like the Mobile view's computer side would.
struct Fake {
    calls: Arc<Mutex<Vec<(String, String, String)>>>,
    answers: bool,
    /// What `mobile.waiting` says now (its digest), and every `set_stream` the session made.
    digest: Arc<Mutex<String>>,
    streams: Arc<Mutex<Vec<bool>>>,
}

impl Screen for Fake {
    fn user(&self) -> String {
        "ann".into()
    }
    fn input(&mut self, _: Input) {}
    fn set_stream(&mut self, on: bool) {
        self.streams.lock().unwrap().push(on);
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
        if !self.answers {
            return Err(AppRefusal::new("unsupported", "this screen answers no calls of the Mobile view"));
        }
        self.calls.lock().unwrap().push((device.to_string(), scopes.to_string(), line.to_string()));
        if line.contains("agents.big") {
            return Ok("x".repeat(proto::MAX_PORT_ANSWER));
        }
        if line.contains("agents.broken") {
            return Err(AppRefusal::new("failed", "the shell did not answer in time"));
        }
        let id = line.split(' ').nth(1).unwrap_or("0");
        if line.contains("mobile.waiting") {
            return Ok(format!("ok {id} mobile.waiting\n{}\t1000\t1\ntask-1\tshop\tAdd the page\tquestion", self.digest.lock().unwrap()));
        }
        Ok(format!("ok {id} agents.agents\n1000\ntask-1\tshop\tAdd the page"))
    }
    fn finished(&self) -> bool {
        false
    }
}

struct FakeGate {
    digest: Arc<Mutex<String>>,
    streams: Arc<Mutex<Vec<bool>>>,
    calls: Arc<Mutex<Vec<(String, String, String)>>>,
    answers: bool,
    ep: Arc<ClientEndpoint>,
}

impl Gate for FakeGate {
    fn login(&self, user: &str, password: &str) -> Result<Box<dyn Screen>, LoginError> {
        if user == "ann" && password == "right" {
            Ok(Box::new(Fake { calls: self.calls.clone(), answers: self.answers, digest: self.digest.clone(), streams: self.streams.clone() }))
        } else {
            Err(LoginError::Invalid)
        }
    }
    fn client_endpoint(&self) -> Option<&ClientEndpoint> {
        Some(&self.ep)
    }
}

/// The person's card: answers what the test says (Deny by default) and remembers what was asked.
struct Card(Arc<Mutex<(CardAnswer, Vec<(String, String, String)>)>>);
impl CardAsk for Card {
    fn ask(&self, who: &Caller, capability: &str, label: &str) -> CardAnswer {
        let mut g = self.0.lock().unwrap();
        g.1.push((who.device.clone(), capability.to_string(), label.to_string()));
        g.0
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
    card: Arc<Mutex<(CardAnswer, Vec<(String, String, String)>)>>,
    digest: Arc<Mutex<String>>,
    streams: Arc<Mutex<Vec<bool>>>,
    srv: Server,
    data: PathBuf,
    calls: Arc<Mutex<Vec<(String, String, String)>>>,
    audit: Arc<Mutex<Vec<String>>>,
    log: Arc<MemoryLog>,
}

/// A folder that is this test's alone. The name carries the process id, the time and a counter, and the folder is made with `create_dir`,
/// which fails when it exists already: a folder is never taken over from, or cleared under, another run (two runs that share `TMPDIR`
/// and happen to have the same process id, as in a container or a gate that runs jobs side by side, used to share a name, and one
/// run's clearing of it took the other's token and device files away: "no such file or directory", "that link is not known").
fn dir(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let base = std::env::temp_dir();
    loop {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = base.join(format!("iyakki-clientmedia-{}-{nanos:x}-{n}-{tag}", std::process::id()));
        match std::fs::create_dir(&d) {
            Ok(()) => return d,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{}: {e}", d.display()),
        }
    }
}

fn rig(tag: &str, answers: bool) -> Rig {
    let data = dir(tag);
    link::set_enabled(&data, true).unwrap();
    let log = Arc::new(MemoryLog::new(200));
    let card = Arc::new(Mutex::new((CardAnswer::Deny, Vec::new())));
    // the real approval book in the temporary data folder: the Mobile view is switched with the same function Settings and the chat tool use
    let broker = Arc::new(Broker::new(Arc::new(iyakki_agent::accessbroker::FileLookup::for_data(&data)), Arc::new(Card(card.clone())), log.clone(), Arc::new(|| iyakki_agent::clock::now_unix())));
    let audit = Arc::new(Mutex::new(Vec::<String>::new()));
    let a2 = audit.clone();
    let ep = Arc::new(ClientEndpoint::with_limit(&data, broker, Arc::new(Calls), Arc::new(move |u: &str, a: &str, d: &str| a2.lock().unwrap().push(format!("{u}|{a}|{d}"))), FailLimit::new(50, Duration::from_secs(60))));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let digest = Arc::new(Mutex::new("d1".to_string()));
    let streams = Arc::new(Mutex::new(Vec::new()));
    let srv = Server::start(Config { addr: "127.0.0.1:0".into(), tls: None }, Arc::new(FakeGate { digest: digest.clone(), streams: streams.clone(), calls: calls.clone(), answers, ep })).unwrap();
    Rig { card, digest, streams, srv, data, calls, audit, log }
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

/// What the computer said to a port call, or any other text.
#[derive(Debug, PartialEq)]
enum Got {
    Answer(String),
    Err(String, String),
    Event(String),
    Msg(ServerMsg),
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

    fn raw(&mut self, text: &str) {
        self.s.write_all(&masked(1, text.as_bytes())).unwrap();
    }

    /// The next text message (binary ones are skipped); panics when none comes within 8 s.
    fn next(&mut self) -> Got {
        loop {
            let mut h = [0u8; 2];
            self.s.read_exact(&mut h).expect("a message");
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
            if h[0] & 0x0f != 1 {
                continue;
            }
            let t = std::str::from_utf8(&p).unwrap();
            if t.starts_with(r#"{"t":"port_"#) {
                // the engine's check of a pass-through message holds for what the computer really sent
                assert_eq!(proto::app_text(t).unwrap(), true, "{t}");
                let v: serde_json::Value = serde_json::from_str(t).unwrap();
                let f = |k: &str| v[k].as_str().unwrap_or_default().to_string();
                return match v["t"].as_str() {
                    Some("port_answer") => Got::Answer(f("text")),
                    Some("port_event") => Got::Event(f("text")),
                    _ => Got::Err(f("code"), f("message")),
                };
            }
            return Got::Msg(proto::decode_server(t).expect("a message of the protocol"));
        }
    }

    /// The next message within `ms`, or none.
    fn within(&mut self, ms: u64) -> Option<Got> {
        self.s.set_read_timeout(Some(Duration::from_millis(ms))).unwrap();
        let mut first = [0u8; 1];
        let got = match self.s.peek(&mut first) {
            Ok(n) if n > 0 => Some(self.next()),
            _ => None,
        };
        self.s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        got
    }

    fn hello(&mut self, offer_ports: bool) -> (String, Vec<String>) {
        let mut offered: Vec<String> = ["picture", "input", "events", "calls"].iter().map(|s| s.to_string()).collect();
        if offer_ports {
            offered.push("port.calls".into());
        }
        self.send(&ClientMsg::Hello { v: 1, min_v: 1, offered, needed: vec![], client: "test".into(), mode: None });
        match self.next() {
            Got::Msg(ServerMsg::HelloOk { challenge, caps, .. }) => (challenge, caps),
            other => panic!("{other:?}"),
        }
    }

    fn call(&mut self, line: &str) -> Got {
        self.send(&ClientMsg::PortCall { line: line.into() });
        self.next()
    }
}

fn now() -> u64 {
    iyakki_agent::clock::now_unix() as u64
}

/// Enrol a device named `name` with the key of `seed`, authenticate it and sign ann in. Gives the client, the agreed capabilities and the device's id.
fn connect(r: &Rig, seed: u8, name: &str, offer_ports: bool) -> (Client, Vec<String>, String) {
    let token = link::create_token(&r.data, "ann", now() as i64, 300).unwrap();
    let key = DeviceKey::from_seed([seed; 32]);
    let mut c = Client::open(r.srv.local_addr());
    let (_, caps) = c.hello(offer_ports);
    c.send(&ClientMsg::Enrol { token, public: key.public_hex(), name: name.into() });
    let (device, challenge) = match c.next() {
        Got::Msg(ServerMsg::Enrolled { device, challenge }) => (device, challenge),
        other => panic!("{other:?}"),
    };
    c.send(&ClientMsg::Auth { authorization: link::sign_answer(&key, &device, &challenge, now()).unwrap() });
    assert!(matches!(c.next(), Got::Msg(ServerMsg::Authed { .. })));
    c.send(&ClientMsg::SignIn { user: "ann".into(), password: "right".into() });
    assert_eq!(c.next(), Got::Msg(ServerMsg::SignedIn { person: "ann".into() }));
    (c, caps, device)
}

fn code(g: Got) -> String {
    match g {
        Got::Err(code, _) => code,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn port_calls_are_advertised_and_agreed_only_when_the_client_offers_them_and_an_older_client_is_unaffected() {
    let r = rig("caps", true);
    let (mut new, caps, _) = connect(&r, 1, "Phone", true);
    assert!(caps.iter().any(|c| c == "port.calls"), "{caps:?}");
    let (mut old, caps, _) = connect(&r, 2, "Old browser", false);
    assert!(!caps.iter().any(|c| c == "port.calls"), "{caps:?}");
    // a client that did not offer it is told so, and stays connected with everything it had
    assert_eq!(code(old.call("call 1 agents.agents")), "capability_missing");
    old.send(&ClientMsg::Ping { ts: 7 });
    assert_eq!(old.next(), Got::Msg(ServerMsg::Pong { ts: 7 }));
    new.send(&ClientMsg::Ping { ts: 8 });
    assert_eq!(new.next(), Got::Msg(ServerMsg::Pong { ts: 8 }));
    assert!(r.calls.lock().unwrap().is_empty());
}

#[test]
fn a_call_is_taken_only_after_the_sign_in_and_a_device_without_the_switch_is_told_off_and_never_reaches_the_screen() {
    let r = rig("off", true);
    // before the sign-in: the order of the session holds for the new message too
    let mut early = Client::open(r.srv.local_addr());
    early.hello(true);
    early.send(&ClientMsg::PortCall { line: "call 1 agents.agents".into() });
    match early.next() {
        Got::Msg(ServerMsg::Error { code, .. }) => assert_eq!(code, proto::ErrorCode::NotSignedIn),
        other => panic!("{other:?}"),
    }
    // signed in on an enrolled device that nobody gave the Mobile view: off, in words that say where to switch it on
    let (mut c, _, device) = connect(&r, 3, "Phone", true);
    assert!(mobile_scopes(&r.data, &device).is_empty());
    match c.call("call 1 agents.agents") {
        Got::Err(code, message) => {
            assert_eq!(code, "off");
            assert!(message.contains("Mobile view") && message.contains("Settings") && message.contains("mobile_view") && message.contains("Remote screen"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(code(c.call("call 2 agents.tell\ttask-1\tthe secret plan")), "off");
    assert!(r.calls.lock().unwrap().is_empty(), "the screen never saw a call");
    // audited once for the session, by the device; never the line
    let audit = r.audit.lock().unwrap().join("\n");
    assert_eq!(audit.matches("client.port.off").count(), 1, "{audit}");
    assert!(audit.contains(&format!("ann|client.port.off|{device}")) && !audit.contains("secret") && !audit.contains("agents."), "{audit}");
    // the access log has the broker's refusal with the device and the person
    let denied: Vec<_> = r.log.rows().into_iter().filter(|e| e.capability == "mobile.work.read" && !e.allowed).collect();
    assert!(denied.iter().any(|e| e.person == "ann" && e.device == "Phone" && e.reason == "not_granted"), "{denied:?}");
    // the rest of the session is as before
    c.send(&ClientMsg::Ping { ts: 9 });
    assert_eq!(c.next(), Got::Msg(ServerMsg::Pong { ts: 9 }));
}

#[test]
fn with_the_switch_on_the_screen_gets_the_device_its_scopes_and_the_line_and_a_change_counts_from_the_next_call() {
    let r = rig("on", true);
    let (mut c, _, device) = connect(&r, 4, "Phone", true);
    let (mut other, _, other_device) = connect(&r, 5, "Tablet", true);
    set_mobile_scopes(&r.data, &device, MOBILE_DEFAULT, "ann", now() as i64).unwrap();
    // the answer goes back as the screen gave it, tabs and line breaks inside
    assert_eq!(c.call("call 7 agents.agents"), Got::Answer("ok 7 agents.agents\n1000\ntask-1\tshop\tAdd the page".into()));
    assert_eq!(r.calls.lock().unwrap().last().unwrap(), &(device.clone(), "work.read work.answer".to_string(), "call 7 agents.agents".to_string()));
    // a line with a tab and words in it arrives unchanged
    c.call("call 8 agents.tell\ttask-1\tuse the other file");
    assert_eq!(r.calls.lock().unwrap().last().unwrap().2, "call 8 agents.tell\ttask-1\tuse the other file");
    // the switch is per device: the other device is still off
    assert_eq!(code(other.call("call 1 agents.agents")), "off");
    assert!(r.calls.lock().unwrap().iter().all(|(d, _, _)| *d != other_device));
    // one more scope for this device counts from its next call, and so does taking one away
    set_mobile_scopes(&r.data, &device, &["work.read", "work.answer", "work.control"], "ann", now() as i64).unwrap();
    c.call("call 9 agents.pause\ttask-1");
    assert_eq!(r.calls.lock().unwrap().last().unwrap().1, "work.read work.answer work.control");
    set_mobile_scopes(&r.data, &device, &["work.read"], "ann", now() as i64).unwrap();
    c.call("call 10 agents.agents");
    assert_eq!(r.calls.lock().unwrap().last().unwrap().1, "work.read");
    // shapes: an empty line, a line break inside and a line over the bound are refused here; an answer over the bound and a screen that fails are said
    let before = r.calls.lock().unwrap().len();
    assert_eq!(code(c.call("")), "bad_request");
    assert_eq!(code(c.call("call 11 agents.agents\ncall 12 agents.agents")), "bad_request");
    assert_eq!(code(c.call(&format!("call 13 agents.tell\ttask-1\t{}", "x".repeat(proto::MAX_PORT_CALL)))), "bad_request");
    assert_eq!(r.calls.lock().unwrap().len(), before);
    assert_eq!(code(c.call("call 14 agents.big")), "too_big");
    assert_eq!(code(c.call("call 15 agents.broken")), "failed");
    // off: refused from the next call, and the session goes on
    set_mobile_scopes(&r.data, &device, &[], "ann", now() as i64).unwrap();
    let before = r.calls.lock().unwrap().len();
    assert_eq!(code(c.call("call 16 agents.agents")), "off");
    assert_eq!(r.calls.lock().unwrap().len(), before);
    c.send(&ClientMsg::Ping { ts: 3 });
    assert_eq!(c.next(), Got::Msg(ServerMsg::Pong { ts: 3 }));
    // nothing of a call's words is in the session's audit lines (the screen audits by names)
    let audit = r.audit.lock().unwrap().join("\n");
    assert!(!audit.contains("use the other file") && !audit.contains("agents.tell"), "{audit}");
}

#[test]
fn a_screen_that_answers_no_calls_says_unsupported_and_a_newer_message_type_is_still_only_reported() {
    let r = rig("plain", false);
    let (mut c, _, device) = connect(&r, 6, "Phone", true);
    set_mobile_scopes(&r.data, &device, MOBILE_DEFAULT, "ann", now() as i64).unwrap();
    assert_eq!(code(c.call("call 1 agents.agents")), "unsupported");
    // a message this release does not know is reported and the connection goes on (charter rule 2)
    c.raw(r#"{"t":"port_stream_open","id":1}"#);
    match c.next() {
        Got::Msg(ServerMsg::Error { code, .. }) => assert_eq!(code, proto::ErrorCode::Unsupported),
        other => panic!("{other:?}"),
    }
    c.send(&ClientMsg::Ping { ts: 4 });
    assert_eq!(c.next(), Got::Msg(ServerMsg::Pong { ts: 4 }));
}

// F-MOB-121: the live feed. A phone that asks `mobile.watch on` gets one pushed event when what the computer's `mobile.waiting` says moves,
// never faster than every two seconds, nothing while it stays the same, and the screen stops streaming pictures to it.
#[test]
fn a_watching_phone_is_told_once_when_the_summary_moves_not_while_it_stays_and_never_faster_than_every_two_seconds() {
    let r = rig("watch", true);
    let (mut c, _, device) = connect(&r, 7, "Phone", true);
    set_mobile_scopes(&r.data, &device, MOBILE_DEFAULT, "ann", now() as i64).unwrap();
    assert!(c.within(2600).is_none(), "nobody asked to watch: nothing is pushed");
    assert_eq!(c.call("call 1 mobile.watch\ton\tquiet"), Got::Answer("ok 1 mobile.watch\non".into()));
    assert_eq!(r.streams.lock().unwrap().last(), Some(&false), "a watching session does not stream the picture");
    let t0 = std::time::Instant::now();
    // the first look is news (the phone has seen nothing yet)
    match c.within(4000) {
        Some(Got::Event(t)) => assert!(t.starts_with("ok 0 mobile.waiting\nd1\t"), "{t}"),
        other => panic!("{other:?}"),
    }
    // the same digest: silence
    assert!(c.within(2600).is_none(), "nothing moved, nothing is pushed");
    // it moves: one event, carrying the new digest; several moves inside one interval make one event
    *r.digest.lock().unwrap() = "d2".into();
    let moved = std::time::Instant::now();
    *r.digest.lock().unwrap() = "d3".into();
    match c.within(4000) {
        Some(Got::Event(t)) => assert!(t.contains("\nd3\t"), "{t}"),
        other => panic!("{other:?}"),
    }
    assert!(moved.duration_since(t0) >= Duration::from_millis(2000), "rate limit");
    assert!(c.within(2600).is_none());
    // every look is a call by the session itself, as the device (its scopes), never faster than every two seconds
    let n = r.calls.lock().unwrap().iter().filter(|(d, s, l)| *d == device && s.contains("work.read") && l.contains("mobile.waiting")).count();
    assert!(n >= 2 && n as u64 <= t0.elapsed().as_secs() / 2 + 3, "{n} looks in {:?}", t0.elapsed());
    // off: nothing more
    assert_eq!(c.call("call 2 mobile.watch\toff"), Got::Answer("ok 2 mobile.watch\noff".into()));
    *r.digest.lock().unwrap() = "d4".into();
    assert!(c.within(2600).is_none());
    // audited by the device and on/off only: no title, no digest
    let audit = r.audit.lock().unwrap().join("\n");
    assert!(audit.contains(&format!("ann|client.port.watch|{device} on")) && audit.contains(&format!("ann|client.port.watch|{device} off")), "{audit}");
    // the device id is random hex and can itself hold "d3": look for the digest with the id taken out
    let without_id = audit.replace(&device, "");
    assert!(!audit.contains("Add the page") && !without_id.contains("d3"), "{audit}");
}

#[test]
fn watching_needs_the_read_scope_and_the_agreed_capability_and_a_switch_turned_off_ends_it() {
    let r = rig("watch-scope", true);
    let (mut old, _, _) = connect(&r, 8, "Old", false);
    assert_eq!(code(old.call("call 1 mobile.watch\ton")), "capability_missing");
    let (mut c, _, device) = connect(&r, 9, "Phone", true);
    // off for the device: told off, as for every call
    assert_eq!(code(c.call("call 1 mobile.watch\ton")), "off");
    // write-only: no
    set_mobile_scopes(&r.data, &device, &["work.answer"], "ann", now() as i64).unwrap();
    assert_eq!(c.call("call 2 mobile.watch\ton"), Got::Answer("no 2 mobile.watch scope\tThis phone may not read your work on this computer.".into()));
    set_mobile_scopes(&r.data, &device, MOBILE_DEFAULT, "ann", now() as i64).unwrap();
    assert_eq!(c.call("call 3 mobile.watch\tmaybe"), Got::Answer("no 3 mobile.watch bad_request\tSay on or off.".into()));
    assert_eq!(c.call("call 4 mobile.watch\ton"), Got::Answer("ok 4 mobile.watch\non".into()));
    assert!(matches!(c.within(4000), Some(Got::Event(_))));
    // the person switches the Mobile view off for this device: the next look says so once and the watch ends
    set_mobile_scopes(&r.data, &device, &[], "ann", now() as i64).unwrap();
    assert_eq!(c.within(4500), Some(Got::Err("off".into(), "The Mobile view was switched off for this device on the computer.".into())));
    *r.digest.lock().unwrap() = "d9".into();
    assert!(c.within(2600).is_none());
    // a call that is not a call the session knows still goes to the screen as before
    set_mobile_scopes(&r.data, &device, MOBILE_DEFAULT, "ann", now() as i64).unwrap();
    assert!(matches!(c.call("call 5 agents.agents"), Got::Answer(_)));
}

#[test]
fn a_mute_on_the_computer_refuses_the_watch_and_ends_one_that_runs_without_touching_the_mobile_view() {
    let r = rig("watch-mute", true);
    let (mut c, _, device) = connect(&r, 10, "Phone", true);
    set_mobile_scopes(&r.data, &device, MOBILE_DEFAULT, "ann", now() as i64).unwrap();
    link::notify::set_muted(&r.data, &device, true).unwrap();
    assert_eq!(c.call("call 1 mobile.watch\ton"), Got::Answer("no 1 mobile.watch muted\tWatching is switched off for this phone on the computer.".into()));
    // the Mobile view itself is untouched
    assert!(matches!(c.call("call 2 agents.agents"), Got::Answer(a) if a.starts_with("ok 2 ")));
    link::notify::set_muted(&r.data, &device, false).unwrap();
    assert_eq!(c.call("call 3 mobile.watch\ton"), Got::Answer("ok 3 mobile.watch\non".into()));
    assert!(matches!(c.within(4000), Some(Got::Event(_))));
    link::notify::set_muted(&r.data, &device, true).unwrap();
    assert_eq!(c.within(4500), Some(Got::Err("muted".into(), "Watching was switched off for this phone on the computer.".into())));
    assert!(c.within(2600).is_none());
}

// Owner report 2026-12-07 ("clicking on Mobile view, it is not switching"): a device the Mobile view is off for can ASK; the person at the computer
// answers a card; only Allow gives the default scopes (never control or approve); nothing is granted by asking.
#[test]
fn a_device_with_the_mobile_view_off_can_ask_the_computer_and_only_the_persons_allow_switches_it_on_with_the_default_scopes() {
    let r = rig("ask", true);
    let (mut c, _, device) = connect(&r, 11, "IYAKKI app on SM-E156B", true);
    assert!(mobile_scopes(&r.data, &device).is_empty());
    // the person says no: nothing changes, the device is told in words, the card named the device
    assert_eq!(c.call("call 1 mobile.ask"), Got::Answer("no 1 mobile.ask declined\tThe person at the computer said no.".into()));
    assert!(mobile_scopes(&r.data, &device).is_empty(), "asking grants nothing");
    assert_eq!(r.card.lock().unwrap().1[0], ("IYAKKI app on SM-E156B".to_string(), "mobile.work.read".to_string(), "turn on the Mobile view for this phone".to_string()));
    // asked again at once: not another card
    assert_eq!(code_of_answer(c.call("call 2 mobile.ask")), "too_soon");
    assert_eq!(r.card.lock().unwrap().1.len(), 1, "one card, not a stream of them");
    assert_eq!(code(c.call("call 3 agents.agents")), "off", "still off");
    // nobody to ask
    let r2 = rig("ask-nocard", true);
    r2.card.lock().unwrap().0 = CardAnswer::Unavailable;
    let (mut c2, _, d2) = connect(&r2, 12, "Phone", true);
    assert_eq!(code_of_answer(c2.call("call 1 mobile.ask")), "no_card");
    assert!(mobile_scopes(&r2.data, &d2).is_empty());
    // the person allows: the default scopes, not control, not approve; the next call goes through
    let r3 = rig("ask-allow", true);
    r3.card.lock().unwrap().0 = CardAnswer::Allow;
    let (mut c3, _, d3) = connect(&r3, 13, "Phone", true);
    assert_eq!(c3.call("call 1 mobile.ask"), Got::Answer("ok 1 mobile.ask\nallowed".into()));
    assert_eq!(mobile_scopes(&r3.data, &d3), MOBILE_DEFAULT.to_vec());
    assert!(matches!(c3.call("call 2 agents.agents"), Got::Answer(a) if a.starts_with("ok 2 ")));
    // a device that holds the view is told so, with no card
    let cards = r3.card.lock().unwrap().1.len();
    assert_eq!(c3.call("call 3 mobile.ask"), Got::Answer("ok 3 mobile.ask\nallowed".into()));
    assert_eq!(r3.card.lock().unwrap().1.len(), cards);
    // audited by device and outcome only; an older client that did not agree to port calls cannot ask
    let a = r3.audit.lock().unwrap().join("\n");
    assert!(a.contains(&format!("ann|client.port.ask|{d3} allowed")), "{a}");
    assert!(r.audit.lock().unwrap().join("\n").contains(&format!("client.port.ask|{device} declined")));
    let (mut old, _, _) = connect(&r3, 14, "Old", false);
    assert_eq!(code(old.call("call 1 mobile.ask")), "capability_missing");
}

fn code_of_answer(g: Got) -> String {
    match g {
        Got::Answer(t) => t.split(' ').nth(3).unwrap_or("").split('\t').next().unwrap_or("").to_string(),
        other => panic!("expected an answer, got {other:?}"),
    }
}
