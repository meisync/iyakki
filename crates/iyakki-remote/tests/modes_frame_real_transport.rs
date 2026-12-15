//! F-SDK-1422 and F-SDK-1423 over the REAL stack of mode 1: a real HTTP server of `iyakki-remote` on loopback (sign-in with cookie and CSRF value),
//! the real `RemoteFrame` behind it, and the REAL web transport (`iyakki_proxy::https::BrowserFetch`) to a real page server on a second loopback
//! socket. `tests/modes_frame.rs` runs the same routes over a table of pages; this file puts a socket where the table was. The page's name
//! (`pinned.example`) resolves nowhere, the environment allows that one host and answers the loopback address, so the page, its picture and its link
//! reach the page server only through the pinned dial. The sign-in gate and the screen are made-up (the machine is not a core).
//! No sleeps; the page server is ended by its guard's Drop.

use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_proxy::https::BrowserFetch;
use iyakki_remote::input::Input;
use iyakki_remote::screen::{Frame, Gate, LoginError, Screen};
use iyakki_remote::server::{Config, Server};
use iyakki_remoteframe::{FrameEnv, RemoteFrame};

struct Fake(String);
impl Screen for Fake {
    fn user(&self) -> String {
        self.0.clone()
    }
    fn input(&mut self, _: Input) {}
    fn viewing(&mut self, _: bool) {}
    fn step(&mut self) -> Option<Frame> {
        std::thread::sleep(Duration::from_millis(5)); // flaky-ok: paces the made-up screen's poll loop, nothing waits on it
        None
    }
    fn take_copy(&mut self) -> Option<String> {
        None
    }
    fn finished(&self) -> bool {
        false
    }
}

struct Machine {
    audit: Mutex<Vec<String>>,
}
struct FrameMachine(Arc<Machine>);
impl FrameEnv for FrameMachine {
    fn host_allowed(&self, host: &str) -> bool {
        host == "pinned.example"
    }
    fn resolve(&self, host: &str) -> Vec<IpAddr> {
        if host == "pinned.example" { vec!["127.0.0.1".parse().unwrap()] } else { Vec::new() }
    }
    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.0.audit.lock().unwrap().push(format!("{who} {action} {detail}"));
    }
    fn now_ms(&self) -> u64 {
        0
    }
}

struct TestGate(Option<Arc<RemoteFrame>>);
impl Gate for TestGate {
    fn login(&self, user: &str, password: &str) -> Result<Box<dyn Screen>, LoginError> {
        if user == "ann" && password == "right" { Ok(Box::new(Fake(user.into()))) } else { Err(LoginError::Invalid) }
    }
    fn frames(&self) -> Option<Arc<RemoteFrame>> {
        self.0.clone()
    }
}

struct Pages {
    port: u16,
    heads: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Pages {
    fn start(pages: Vec<(&'static str, &'static str, Vec<u8>)>) -> Pages {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let heads = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (h2, s2) = (heads.clone(), stop.clone());
        let thread = Some(std::thread::spawn(move || {
            for c in l.incoming() {
                if s2.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut c) = c else { continue };
                let mut head = Vec::new();
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if c.read(&mut b).unwrap_or(0) == 0 {
                        break;
                    }
                    head.push(b[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                h2.lock().unwrap().push(head);
                match pages.iter().find(|(p, _, _)| *p == path) {
                    Some((_, ct, body)) => {
                        let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                        let _ = c.write_all(body);
                    }
                    None => {
                        let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
        }));
        Pages { port, heads, stop, thread }
    }
}
impl Drop for Pages {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Rig {
    server: Server,
    machine: Arc<Machine>,
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.server.stop();
    }
}

fn http(rig: &Rig, raw: &str) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(rig.server.local_addr()).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(raw.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let at = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(out.len());
    let head = String::from_utf8_lossy(&out[..at]).into_owned();
    let body = out.get(at + 4..).unwrap_or(&[]).to_vec();
    (head.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0), head, body)
}

fn get(rig: &Rig, path: &str) -> (u16, String, Vec<u8>) {
    let a = rig.server.local_addr();
    http(rig, &format!("GET {path} HTTP/1.1\r\nHost: {a}\r\n\r\n"))
}

fn post(rig: &Rig, path: &str, body: &str, cookie: &str, csrf: &str) -> (u16, String, Vec<u8>) {
    let a = rig.server.local_addr();
    let extra = format!("{}{}", if cookie.is_empty() { String::new() } else { format!("Cookie: {cookie}\r\n") }, if csrf.is_empty() { String::new() } else { format!("X-CSRF: {csrf}\r\n") });
    http(rig, &format!("POST {path} HTTP/1.1\r\nHost: {a}\r\nOrigin: http://{a}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\n\r\n{body}", body.len()))
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(10, 200, 90, 255));
    pm.encode_png().unwrap()
}

#[test]
fn a_frame_opened_over_the_real_server_shows_a_page_fetched_by_the_real_transport_with_its_picture_and_link_and_nothing_of_its_script() {
    let pages = Pages::start(vec![
        ("/", "text/html", br#"<html><head><title>Live</title><script>evil()</script></head><body><h1>Hi from a socket</h1><img src="/p.png"><a href="/two">two</a></body></html>"#.to_vec()),
        ("/p.png", "image/png", png(5, 4)),
        ("/two", "text/html", b"<html><body><p>second over the wire</p></body></html>".to_vec()),
    ]);
    let machine = Arc::new(Machine { audit: Mutex::new(Vec::new()) });
    let frames = Arc::new(RemoteFrame::new(Arc::new(BrowserFetch::default()), Arc::new(FrameMachine(machine.clone()))));
    let server = Server::start(Config { addr: "127.0.0.1:0".into(), tls: None }, Arc::new(TestGate(Some(frames)))).unwrap();
    let r = Rig { server, machine };

    let (code, head, b) = post(&r, "/api/login", r#"{"user":"ann","password":"right"}"#, "", "");
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&b));
    let cookie = head.lines().find_map(|l| l.strip_prefix("Set-Cookie: ")).unwrap().split(';').next().unwrap().to_string();
    let csrf = serde_json::from_slice::<serde_json::Value>(&b).unwrap()["csrf"].as_str().unwrap().to_string();

    let (code, _, b) = post(&r, "/frame/open", &format!(r#"{{"address":"http://pinned.example:{}/"}}"#, pages.port), &cookie, &csrf);
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&b));
    let o: serde_json::Value = serde_json::from_slice(&b).unwrap();
    let view = o["view"].as_str().unwrap().to_string();
    let (code, _, doc) = get(&r, &format!("/frame/view?v={view}"));
    let doc = String::from_utf8_lossy(&doc).into_owned();
    assert_eq!(code, 200);
    assert!(doc.contains("<h1>Hi from a socket</h1>") && !doc.contains("evil()") && !doc.contains("<script") && !doc.contains("href=\"http"), "{doc}");
    // the picture: fetched by the frame over the real transport, drawn again, served from this machine
    let img = doc.split("/frame/img?").nth(1).unwrap().split('"').next().unwrap().replace("&amp;", "&");
    let (code, head, bytes) = get(&r, &format!("/frame/img?{img}"));
    assert_eq!(code, 200);
    assert!(head.contains("image/png") && bytes.starts_with(b"\x89PNG"));
    // the link: one use, then the next page of the same frame
    let go = doc.split("/frame/go?").nth(1).unwrap().split('"').next().unwrap().replace("&amp;", "&");
    assert_eq!(get(&r, &format!("/frame/go?{go}")).0, 303);
    assert!(String::from_utf8_lossy(&get(&r, &format!("/frame/view?v={view}")).2).contains("second over the wire"));
    assert_eq!(get(&r, &format!("/frame/go?{go}")).0, 403, "a link works once");

    let heads = pages.heads.lock().unwrap().clone();
    assert_eq!(heads.len(), 3, "the page, its picture and the linked page each reached the real page server once: {heads:?}");
    for h in &heads {
        assert!(h.to_ascii_lowercase().contains(&format!("host: pinned.example:{}", pages.port)), "{h}");
    }
    let lines = r.machine.audit.lock().unwrap().clone();
    assert!(lines.iter().any(|l| l.starts_with("ann remote.frame.open host=pinned.example")), "{lines:?}");
}
