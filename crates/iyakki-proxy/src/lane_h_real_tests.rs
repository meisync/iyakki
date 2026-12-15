//! Lane H (2026-12-11): the same code as the unit tests, run over REAL loopback sockets (127.0.0.1, no fake transport, no fake clock).
//! F-BROX-11 (Happy Eyeballs), F-BROX-22 (CONNECT through a proxy), F-SETUP-18 (the stall guard on a real, stalled connection).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use crate::guard::{Guarded, Limits};
use crate::h2proxy::{open_tunnel, ProxyError};
use crate::happy::{fastest_first, race};
use crate::{StreamHead, Streamer};

fn closed_addr() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
}

fn read_head(s: &mut TcpStream) -> String {
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b).unwrap() == 0 {
            break;
        }
        head.push(b[0]);
    }
    String::from_utf8_lossy(&head).into_owned()
}

// ---------------------------------------------------------------------------------------------------- F-BROX-11

#[test]
fn real_race_skips_refused_ports_at_once_and_the_listener_really_gets_the_connection() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let live = l.local_addr().unwrap();
    let (d1, d2) = (closed_addr(), closed_addr());
    let t = Instant::now();
    // the real connect (no fake), a long stagger: the refused ports must make room at once, so the live one wins long before 5 s
    let win = race(&[d1, d2, live], Duration::from_secs(5), Duration::from_secs(10), |a, left| TcpStream::connect_timeout(&a, left).map(|_| ())).unwrap();
    assert_eq!(win, live);
    assert!(t.elapsed() < Duration::from_secs(4), "refused ports did not wait for the stagger: {:?}", t.elapsed());
    // the kernel really queued the connection on the listener
    l.set_nonblocking(true).unwrap();
    let t0 = Instant::now();
    loop {
        match l.accept() {
            Ok(_) => break,
            Err(_) if t0.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => panic!("the listener saw no connection: {e}"),
        }
    }
}

#[test]
fn real_race_with_only_refused_ports_ends_with_the_last_reason_and_fastest_first_keeps_the_order() {
    let (d1, d2) = (closed_addr(), closed_addr());
    let t = Instant::now();
    let e = race(&[d1, d2], Duration::from_secs(5), Duration::from_secs(10), |a, left| TcpStream::connect_timeout(&a, left).map(|_| ())).unwrap_err();
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    assert!(!e.is_empty() && !e.contains("within"), "a refusal is a reason, not a timeout: {e}");
    // none connects: the interleaved order comes back unchanged
    assert_eq!(fastest_first(&[d1, d2]), vec![d1, d2]);
}

// ---------------------------------------------------------------------------------------------------- F-BROX-22

/// A proxy on a real socket: reads the CONNECT head, answers with `reply` (and `after` straight behind it), reports the head.
fn proxy(reply: &'static str, after: &'static [u8]) -> (SocketAddr, std::sync::mpsc::Receiver<String>, std::thread::JoinHandle<Vec<u8>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let (tx, rx) = channel();
    let h = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        tx.send(read_head(&mut s)).unwrap();
        s.write_all(reply.as_bytes()).unwrap();
        s.write_all(after).unwrap();
        // the tunnel: whatever the client sends next is echoed in capitals
        let mut got = Vec::new();
        let mut buf = [0u8; 64];
        if let Ok(n) = s.read(&mut buf) {
            got.extend_from_slice(&buf[..n]);
            let _ = s.write_all(&buf[..n].to_ascii_uppercase());
        }
        got
    });
    (addr, rx, h)
}

#[test]
fn a_real_proxy_opens_the_tunnel_gets_the_sign_in_and_not_one_byte_of_the_tunnel_is_read() {
    let (addr, rx, h) = proxy("HTTP/1.1 200 Connection Established\r\n\r\n", b"SERVER-FIRST ");
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    open_tunnel(&mut s, "example.test", 443, Some(("u", "p"))).unwrap();
    let head = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(head.starts_with("CONNECT example.test:443 HTTP/1.1\r\n"), "{head}");
    assert!(head.contains("Proxy-Authorization: Basic dTpw\r\n"), "{head}");
    // the bytes the proxy sent straight behind its 200 are still on the socket: the tunnel starts exactly after the head
    s.write_all(b"ping").unwrap();
    let mut back = Vec::new();
    let mut b = [0u8; 64];
    while back.len() < "SERVER-FIRST PING".len() {
        let n = s.read(&mut b).unwrap();
        assert!(n > 0, "closed early: {:?}", String::from_utf8_lossy(&back));
        back.extend_from_slice(&b[..n]);
    }
    assert_eq!(String::from_utf8_lossy(&back), "SERVER-FIRST PING");
    assert_eq!(h.join().unwrap(), b"ping");
}

#[test]
fn a_real_proxy_that_wants_a_sign_in_or_refuses_is_told_in_words_and_a_bad_host_never_leaves_the_machine() {
    let (addr, _rx, h) = proxy("HTTP/1.1 407 Proxy Authentication Required\r\n\r\n", b"");
    let mut s = TcpStream::connect(addr).unwrap();
    assert_eq!(open_tunnel(&mut s, "example.test", 443, None), Err(ProxyError::AuthRequired));
    drop(s);
    let _ = h.join();
    let (addr, _rx, h) = proxy("HTTP/1.1 502 Bad Gateway\r\n\r\n", b"");
    let mut s = TcpStream::connect(addr).unwrap();
    assert_eq!(open_tunnel(&mut s, "example.test", 443, Some(("u", "p"))), Err(ProxyError::Refused(502)));
    drop(s);
    let _ = h.join();
    // a name that could add a header is refused before a byte is written: a listener that expects nothing sees an empty connection
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut s = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (mut peer, _) = l.accept().unwrap();
    assert!(matches!(open_tunnel(&mut s, "a.test\r\nX-Evil: 1", 443, None), Err(ProxyError::Bad(_))));
    drop(s);
    let mut rest = Vec::new();
    peer.read_to_end(&mut rest).unwrap();
    assert!(rest.is_empty(), "nothing was written: {rest:?}");
}

#[test]
fn a_real_proxy_that_hangs_up_is_a_plain_error_not_a_hang() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let h = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let _ = read_head(&mut s);
        // closes without an answer
    });
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let e = open_tunnel(&mut s, "example.test", 443, None).unwrap_err();
    assert!(matches!(e, ProxyError::Bad(ref m) if m.contains("closed")), "{e:?}");
    h.join().unwrap();
}

// ---------------------------------------------------------------------------------------------------- F-SETUP-18

/// A transport that really speaks HTTP/1.0 over a TCP socket (no TLS), enough for the guard to watch a real body.
struct TcpGet;
impl Streamer for TcpGet {
    fn open(&self, url: &str, _headers: &[(String, String)]) -> Result<StreamHead, String> {
        let rest = url.strip_prefix("http://").ok_or("http only")?;
        let (hostport, path) = rest.split_once('/').unwrap_or((rest, ""));
        let mut s = TcpStream::connect(hostport).map_err(|e| e.to_string())?;
        write!(s, "GET /{path} HTTP/1.0\r\nHost: {hostport}\r\n\r\n").map_err(|e| e.to_string())?;
        let head = read_head(&mut s);
        let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).ok_or("not http")?;
        Ok(StreamHead { status, headers: vec![], body: Box::new(s) })
    }
}

#[test]
fn a_real_download_that_goes_quiet_ends_as_a_network_problem_and_one_that_flows_is_read_whole() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        // connection 1: sends part of the body, then goes quiet for a long while (held open)
        let (mut a, _) = l.accept().unwrap();
        read_head(&mut a);
        a.write_all(b"HTTP/1.0 200 OK\r\n\r\nfirst-part").unwrap();
        a.flush().unwrap();
        // connection 2: a whole body, then close
        let (mut b, _) = l.accept().unwrap();
        read_head(&mut b);
        b.write_all(b"HTTP/1.0 200 OK\r\n\r\n").unwrap();
        b.write_all(&vec![b'x'; 300_000]).unwrap();
        drop(b);
        std::thread::sleep(Duration::from_millis(1500));
        drop(a);
    });
    let limits = Limits { start: Duration::from_secs(30), first_byte: Duration::from_secs(30), stall: Duration::from_millis(400) };
    let g = Guarded::new(TcpGet, limits);
    let mut h = g.open(&format!("http://127.0.0.1:{port}/a.bin"), &[]).unwrap();
    assert_eq!(h.status, 200);
    let mut b = [0u8; 64];
    let n = h.body.read(&mut b).unwrap();
    assert_eq!(&b[..n], b"first-part");
    let t = Instant::now();
    let e = h.body.read(&mut b).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
    assert!(e.to_string().starts_with("network problem: no data from 127.0.0.1"), "{e}");
    assert!(t.elapsed() < Duration::from_millis(1400), "gave up at the stall limit, not when the server closed: {:?}", t.elapsed());
    let mut h2 = g.open(&format!("http://127.0.0.1:{port}/b.bin"), &[]).unwrap();
    let mut all = Vec::new();
    h2.body.read_to_end(&mut all).unwrap();
    assert_eq!(all.len(), 300_000);
    server.join().unwrap();
}
