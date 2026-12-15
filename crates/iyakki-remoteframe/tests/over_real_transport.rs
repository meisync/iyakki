//! F-SDK-6500 and F-SDK-1752: the frame (`RemoteFrame`) over the REAL web transport (`iyakki_proxy::https::BrowserFetch`), not over a table of pages.
//! A page server of this test runs on a real loopback socket and keeps the head of every request it answers. The name the frame is asked for
//! (`pinned.example`) resolves nowhere in the world: only the address the frame's environment answers can reach the server, so the page, its
//! picture and the later page of a link prove that the connection goes to the address that was checked, with the name kept in the `Host` line.
//! The environment counts its resolutions: one load (the page, the picture, the link) asks once, never again for the same name inside the load.
//! The administrator's allowance of the one private host is what lets a loopback server be the target.
//! Nothing is slept on; the server thread is ended by the guard's Drop.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_proxy::https::BrowserFetch;
use iyakki_remoteframe::{FrameEnv, RemoteFrame};

/// A real page server on loopback: answers every request from a table, keeps the request heads; ended and joined on Drop.
struct Server {
    port: u16,
    heads: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn start(pages: Vec<(&'static str, &'static str, Vec<u8>)>) -> Server {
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
                let mut head = String::from_utf8_lossy(&head).into_owned();
                // a body announced by Content-Length is read to the end and kept after the head
                let want = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                if want > 0 {
                    let mut body = vec![0u8; want];
                    let _ = c.read_exact(&mut body);
                    head.push_str(&String::from_utf8_lossy(&body));
                }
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
        Server { port, heads, stop, thread }
    }
    fn heads(&self) -> Vec<String> {
        self.heads.lock().unwrap().clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port)); // wakes the accept
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The core's side: the one allowed private host, and a resolver that answers the real address and counts how often it was asked.
struct Env {
    allowed: HashSet<String>,
    asked: AtomicU64,
    audit: Mutex<Vec<String>>,
}

impl FrameEnv for Env {
    fn host_allowed(&self, host: &str) -> bool {
        self.allowed.contains(host)
    }
    fn resolve(&self, host: &str) -> Vec<IpAddr> {
        if host != "pinned.example" {
            return Vec::new();
        }
        self.asked.fetch_add(1, Ordering::SeqCst);
        vec!["127.0.0.1".parse().unwrap()]
    }
    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.audit.lock().unwrap().push(format!("{who} {action} {detail}"));
    }
    fn now_ms(&self) -> u64 {
        0
    }
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(20, 120, 220, 255));
    pm.encode_png().unwrap()
}

fn token_after(html: &str, marker: &str) -> String {
    html.split(marker).nth(1).unwrap().split("&amp;t=").nth(1).unwrap().split('"').next().unwrap().to_string()
}

#[test]
fn a_page_its_picture_and_a_link_are_fetched_over_the_real_transport_from_the_address_that_was_checked() {
    let srv = Server::start(vec![
        ("/", "text/html", br#"<html><head><title>Real</title></head><body><p>from a real socket</p><img src="/p.png"><a href="/next">on</a></body></html>"#.to_vec()),
        ("/p.png", "image/png", png(8, 6)),
        ("/next", "text/html", b"<html><head><title>Second</title></head><body><p>second page</p></body></html>".to_vec()),
    ]);
    let env = Arc::new(Env { allowed: ["pinned.example".to_string()].into_iter().collect(), asked: AtomicU64::new(0), audit: Mutex::new(Vec::new()) });
    let f = RemoteFrame::new(Arc::new(BrowserFetch::default()), env.clone());

    let o = f.open("ann", &format!("http://pinned.example:{}/", srv.port)).unwrap();
    let h = f.page("ann", &o.id).unwrap().html;
    assert!(h.contains("from a real socket") && o.page.title == "Real", "{h}");
    // the picture: fetched over the same pin, checked by its bytes, drawn again by the frame
    let (kind, bytes) = f.image(&o.view, &token_after(&h, "/frame/img?v=")).unwrap();
    assert_eq!(kind, "image/png");
    assert_eq!((u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap())), (8, 6));
    // the link of the page: the next load is a new load with its own one resolution
    f.go(&o.view, &token_after(&h, "/frame/go?v=")).unwrap();
    assert!(f.page("ann", &o.id).unwrap().html.contains("second page"));

    let heads = srv.heads();
    assert_eq!(heads.len(), 3, "one request each for the page, the picture and the link: {heads:?}");
    for (head, path) in heads.iter().zip(["/", "/p.png", "/next"]) {
        assert!(head.starts_with(&format!("GET {path} HTTP/1.1")), "{head}");
        assert!(head.to_ascii_lowercase().contains(&format!("host: pinned.example:{}", srv.port)), "the name stays in the Host line: {head}");
    }
    // three loads (the page, the picture, the link), one resolution each: the name is never asked again inside a load
    assert_eq!(env.asked.load(Ordering::SeqCst), 3);
    assert!(env.audit.lock().unwrap().iter().any(|l| l.starts_with("ann remote.frame.open host=pinned.example")), "{:?}", env.audit.lock().unwrap());
}

#[test]
fn the_name_that_resolves_to_a_private_address_is_refused_without_a_connection_when_no_administrator_allowed_it() {
    let srv = Server::start(vec![("/", "text/html", b"<html><body>secret</body></html>".to_vec())]);
    let env = Arc::new(Env { allowed: HashSet::new(), asked: AtomicU64::new(0), audit: Mutex::new(Vec::new()) });
    let f = RemoteFrame::new(Arc::new(BrowserFetch::default()), env.clone());
    let e = f.open("ann", &format!("http://pinned.example:{}/", srv.port)).unwrap_err();
    assert_eq!(e.code, "frame_private_host", "{e}");
    assert!(srv.heads().is_empty(), "the real server was never connected to: {:?}", srv.heads());
}

#[test]
fn a_form_is_posted_over_the_real_transport_only_after_the_yes_with_its_typed_and_hidden_values_to_the_address_that_was_checked() {
    let srv = Server::start(vec![
        ("/login", "text/html", br#"<html><head><title>Sign in</title></head><body><form action="/session" method="post"><input type="hidden" name="csrf" value="tok-777"><input type="text" name="email"><input type="password" name="pw"><input type="submit" value="Go"></form></body></html>"#.to_vec()),
        ("/session", "text/html", b"<html><head><title>Welcome</title></head><body><p>Signed in as the person.</p></body></html>".to_vec()),
    ]);
    let env = Arc::new(Env { allowed: ["pinned.example".to_string()].into_iter().collect(), asked: AtomicU64::new(0), audit: Mutex::new(Vec::new()) });
    let f = RemoteFrame::new(Arc::new(BrowserFetch::default()), env.clone());
    let o = f.open("ann", &format!("http://pinned.example:{}/login", srv.port)).unwrap();
    let form = f.forms("ann", &o.id).unwrap().into_iter().next().unwrap();
    let card = f.submit_card("ann", &o.id, &form.id, &[("email".to_string(), "me@example.org".to_string()), ("pw".to_string(), "hunter2-secret".to_string())]).unwrap();
    assert_eq!(srv.heads().len(), 1, "before the yes only the page was fetched: {:?}", srv.heads());
    let shown = f.submit("ann", &o.id, &card.card, true).unwrap();
    assert!(shown.html.contains("Signed in as the person"), "{}", shown.html);
    let heads = srv.heads();
    assert_eq!(heads.len(), 2, "{heads:?}");
    let post = &heads[1];
    assert!(post.starts_with("POST /session HTTP/1.1"), "{post}");
    assert!(post.to_ascii_lowercase().contains(&format!("host: pinned.example:{}", srv.port)), "{post}");
    assert!(post.to_ascii_lowercase().contains("content-type: application/x-www-form-urlencoded"), "{post}");
    for part in ["csrf=tok-777", "email=me%40example.org", "pw=hunter2-secret"] {
        assert!(post.contains(part), "{part} in {post}");
    }
    assert!(!env.audit.lock().unwrap().iter().any(|l| l.contains("hunter2") || l.contains("me@example.org")), "{:?}", env.audit.lock().unwrap());
}
