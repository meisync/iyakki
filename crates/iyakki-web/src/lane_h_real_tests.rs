//! Lane H (2026-12-11): F-BROW-51. The connection limiter is run over REAL loopback sockets: a transport that opens a TCP connection
//! per request to a server that counts how many connections are open at once. No fake transport, no fake clock.

use crate::fetch::{Fetch, Response};
use crate::net::{LimitedFetch, Limiter, GLOBAL, PER_HOST};
use crate::url::Url;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

struct Server {
    port: u16,
    now: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    served: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

fn serve(hold_ms: u64) -> Server {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let port = l.local_addr().unwrap().port();
    let s = Server { port, now: Arc::default(), peak: Arc::default(), served: Arc::default(), stop: Arc::default() };
    let (now, peak, served, stop) = (s.now.clone(), s.peak.clone(), s.served.clone(), s.stop.clone());
    std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            match l.accept() {
                Ok((mut c, _)) => {
                    let (now, peak, served) = (now.clone(), peak.clone(), served.clone());
                    std::thread::spawn(move || {
                        c.set_nonblocking(false).unwrap();
                        let n = now.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(n, Ordering::SeqCst);
                        // read the WHOLE request head: closing a socket with unread bytes makes the kernel send a reset that can destroy the answer on its way (a request that arrived in two pieces did exactly that under load)
                        let mut head = Vec::new();
                        let mut buf = [0u8; 1024];
                        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                            match c.read(&mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => head.extend_from_slice(&buf[..n]),
                            }
                        }
                        std::thread::sleep(Duration::from_millis(hold_ms));
                        let _ = c.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok");
                        now.fetch_sub(1, Ordering::SeqCst);
                        served.fetch_add(1, Ordering::SeqCst);
                    });
                }
                Err(_) => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    });
    s
}

/// One plain HTTP request per call, on its own TCP connection.
struct Tcp;
impl Fetch for Tcp {
    fn get(&self, u: &Url) -> Result<Response, String> {
        let mut s = TcpStream::connect((u.host.as_str(), u.port.unwrap_or(80))).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        // one write: `write!` on a bare socket sends the pieces of the format string one by one
        let req = format!("GET {} HTTP/1.0\r\nHost: {}\r\n\r\n", u.path, u.host);
        s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
        let mut all = Vec::new();
        s.read_to_end(&mut all).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&all).into_owned();
        let status = text.split_whitespace().nth(1).and_then(|c| c.parse().ok()).ok_or("not http")?;
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").as_bytes().to_vec();
        Ok(Response { status, body, ..Response::default() })
    }
}

#[test]
fn real_connections_to_one_host_never_exceed_six_and_every_request_is_answered() {
    let srv = serve(60);
    let f = Arc::new(LimitedFetch::new(Tcp, Arc::new(Limiter::new(PER_HOST, GLOBAL))));
    let hs: Vec<_> = (0..24)
        .map(|i| {
            let (f, port) = (f.clone(), srv.port);
            std::thread::spawn(move || f.get(&Url::parse(&format!("http://127.0.0.1:{port}/p{i}")).unwrap()).unwrap())
        })
        .collect();
    for h in hs {
        let r = h.join().unwrap();
        assert_eq!((r.status, r.body.as_slice()), (200, &b"ok"[..]));
    }
    srv.stop.store(true, Ordering::SeqCst);
    assert_eq!(srv.served.load(Ordering::SeqCst), 24, "every request reached the server");
    let peak = srv.peak.load(Ordering::SeqCst);
    assert!(peak <= 6, "the server saw {peak} connections at once");
    assert!(peak >= 2, "and they really ran side by side: {peak}");
    assert!(f.limiter().peaks().1 <= 6);
}

#[test]
fn without_the_limiter_the_same_real_burst_goes_past_six_so_the_limit_is_what_held_it() {
    let srv = serve(150);
    let f = Arc::new(Tcp);
    let hs: Vec<_> = (0..24)
        .map(|i| {
            let (f, port) = (f.clone(), srv.port);
            std::thread::spawn(move || f.get(&Url::parse(&format!("http://127.0.0.1:{port}/p{i}")).unwrap()).unwrap())
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    srv.stop.store(true, Ordering::SeqCst);
    assert!(srv.peak.load(Ordering::SeqCst) > 6, "control run: the server saw {}", srv.peak.load(Ordering::SeqCst));
}
