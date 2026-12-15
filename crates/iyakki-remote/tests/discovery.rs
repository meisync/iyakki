//! Find computers, the computer's side (F-MOB-60): `GET /.well-known/iyakki` over a real local socket. Five facts and nothing else, no cookie, a rate
//! limit, 404 when the gate has nothing to say, and the default reads the certificate of the data folder. A fake gate and screen; no phone was used.

use iyakki_mobile_proto::discover::{parse_answer, short_fingerprint};
use iyakki_remote::screen::{Discovery, Gate, LoginError, Screen};
use iyakki_remote::server::{Config, Server, DISCOVERY_PER_MINUTE};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

const FP: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct Gate1 {
    facts: Option<Discovery>,
}

impl Gate for Gate1 {
    fn login(&self, _: &str, _: &str) -> Result<Box<dyn Screen>, LoginError> {
        Err(LoginError::Invalid)
    }
    fn discovery(&self) -> Option<Discovery> {
        self.facts.clone()
    }
}

fn start(facts: Option<Discovery>) -> Server {
    Server::start(Config { addr: "127.0.0.1:0".into(), tls: None }, Arc::new(Gate1 { facts })).unwrap()
}

fn get(srv: &Server, method: &str, path: &str, extra: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(srv.local_addr()).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{extra}\r\n").as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).into_owned();
    let code = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let (head, body) = text.split_once("\r\n\r\n").map(|(h, b)| (h.to_string(), b.to_string())).unwrap_or_default();
    (code, head, body)
}

fn desk() -> Discovery {
    Discovery { name: "Desk".into(), fingerprint: FP.into(), clients: true }
}

#[test]
fn the_answer_has_exactly_five_facts_reads_with_the_phones_rules_and_sets_no_cookie() {
    let srv = start(Some(desk()));
    // a cookie or a login header of the asker is not needed and not looked at
    let (code, head, body) = get(&srv, "GET", "/.well-known/iyakki", "Cookie: iyakki_session=abc\r\nAuthorization: Bearer x\r\n");
    assert_eq!(code, 200, "{head}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["clients", "fingerprint", "name", "product", "version"], "nothing else is said");
    let a = parse_answer(body.as_bytes()).expect("the phone's reader takes it");
    assert_eq!((a.name.as_str(), a.fingerprint.as_str(), a.clients, a.product.as_str()), ("Desk", FP, true, "IYAKKI"));
    assert_eq!(short_fingerprint(&a.fingerprint), "01:23:45:67:89:ab");
    assert!(!a.version.is_empty());
    let lower = head.to_ascii_lowercase();
    assert!(!lower.contains("set-cookie"), "no session is made: {head}");
    assert!(lower.contains("cache-control: no-store"), "{head}");
    assert!(!body.contains("ann") && !body.contains("session"), "no person, no session");
}

#[test]
fn a_computer_with_clients_off_says_so_and_a_gate_with_nothing_to_say_is_404() {
    let off = start(Some(Discovery { clients: false, ..desk() }));
    let (code, _, body) = get(&off, "GET", "/.well-known/iyakki", "");
    assert_eq!(code, 200);
    assert!(!parse_answer(body.as_bytes()).unwrap().clients);
    let none = start(None);
    assert_eq!(get(&none, "GET", "/.well-known/iyakki", "").0, 404);
}

#[test]
fn only_a_get_is_answered_and_the_address_is_rate_limited_per_minute() {
    let srv = start(Some(desk()));
    assert_ne!(get(&srv, "POST", "/.well-known/iyakki", "Content-Length: 0\r\n").0, 200, "a post is not an answer");
    assert_ne!(get(&srv, "GET", "/.well-known/iyakki/extra", "").0, 200);
    let mut ok = 0;
    let mut last = 0;
    for _ in 0..DISCOVERY_PER_MINUTE + 5 {
        last = get(&srv, "GET", "/.well-known/iyakki", "").0;
        if last == 200 {
            ok += 1;
        }
    }
    assert_eq!(ok, DISCOVERY_PER_MINUTE, "exactly the allowed number");
    assert_eq!(last, 429, "then it is asked to wait");
    // the page of the machine is not slowed by it
    assert_eq!(get(&srv, "GET", "/healthz", "").0, 200);
}

/// A gate with a data folder and no client endpoint: the default reads the certificate that is there.
struct DataGate(std::path::PathBuf);
impl Gate for DataGate {
    fn login(&self, _: &str, _: &str) -> Result<Box<dyn Screen>, LoginError> {
        Err(LoginError::Invalid)
    }
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.0.clone())
    }
}

#[test]
fn the_default_reads_the_certificate_of_the_data_folder_and_says_clients_are_off_without_an_endpoint() {
    let data = iyakki_agent::testdir::outside_project("iyakki-disc", "data");
    let id = iyakki_remote::tls::identity(&data.join("tls"), &["iyakki".to_string()]).unwrap();
    let d = DataGate(data.clone()).discovery().expect("a certificate is there");
    assert_eq!(d.fingerprint, id.fingerprint.replace(':', "").to_ascii_lowercase());
    assert!(!d.clients && !d.name.is_empty());
    // no certificate yet: nothing to say
    let empty = iyakki_agent::testdir::outside_project("iyakki-disc", "empty");
    assert!(DataGate(empty).discovery().is_none());
}

// ---- F-SET-140 (lane set-b, 2026-12-07, test first): the switch of the answer, on by default ----

struct Gate2 {
    dir: std::path::PathBuf,
}

impl Gate for Gate2 {
    fn login(&self, _: &str, _: &str) -> Result<Box<dyn Screen>, LoginError> {
        Err(LoginError::Invalid)
    }
    fn discovery(&self) -> Option<Discovery> {
        Some(desk())
    }
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.dir.clone())
    }
}

#[test]
fn the_answer_is_there_by_default_and_a_computer_that_switched_it_off_answers_nothing() {
    let dir = std::env::temp_dir().join(format!("iyakki-discovery-switch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let srv = Server::start(Config { addr: "127.0.0.1:0".into(), tls: None }, Arc::new(Gate2 { dir: dir.clone() })).unwrap();
    assert_eq!(get(&srv, "GET", "/.well-known/iyakki", "").0, 200, "on by default");
    iyakki_shared::clientlink::set_discovery(&dir, false).unwrap();
    assert_eq!(get(&srv, "GET", "/.well-known/iyakki", "").0, 404, "off: the route is as if it were not there");
    iyakki_shared::clientlink::set_discovery(&dir, true).unwrap();
    assert_eq!(get(&srv, "GET", "/.well-known/iyakki", "").0, 200);
    let _ = std::fs::remove_dir_all(&dir);
}
