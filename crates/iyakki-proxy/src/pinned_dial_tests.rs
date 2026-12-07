//! F-SDK-9101 (test first): the real web transport connects to the address it is given (`Fetch::get_pinned`) and keeps the name of the address for the `Host` header
//! (and for TLS), so a name that would resolve elsewhere the second time is never asked again. To remove: delete this file, its `mod` line and `get_pinned` of `BrowserFetch`.
use crate::https::{parse_proxy, BrowserFetch};
use iyakki_web::{Fetch, Url, PIN_UNSUPPORTED};
use std::io::{Read, Write};
use std::net::TcpListener;

/// A page server that keeps the head of the one request it answers.
fn page_server() -> (u16, std::thread::JoinHandle<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let h = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if c.read(&mut b).unwrap_or(0) == 0 {
                break;
            }
            head.push(b[0]);
        }
        c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 6\r\nConnection: close\r\n\r\npinned").unwrap();
        String::from_utf8_lossy(&head).into_owned()
    });
    (port, h)
}

#[test]
fn a_page_is_fetched_from_the_address_that_was_given_with_the_name_kept_for_the_host_header() {
    let (port, srv) = page_server();
    // the name does not resolve anywhere: only the given address can answer
    let url = Url::parse(&format!("http://pinned-name.invalid:{port}/news?x=1")).unwrap();
    let f = BrowserFetch::default();
    let r = f.get_pinned(&url, "127.0.0.1".parse().unwrap()).unwrap();
    assert_eq!((r.status, r.body.as_slice()), (200, &b"pinned"[..]));
    let head = srv.join().unwrap();
    assert!(head.starts_with("GET /news?x=1 HTTP/1.1"), "{head}");
    assert!(head.to_ascii_lowercase().contains(&format!("host: pinned-name.invalid:{port}")), "the name stays in the Host header: {head}");
    // the same name through a plain get is not found (it resolves nowhere), so the pinned call really used the given address
    assert!(f.get(&Url::parse(&format!("http://pinned-name.invalid:{port}/")).unwrap()).is_err());
}

#[test]
fn a_transport_behind_an_upstream_proxy_says_it_cannot_pin() {
    // the proxy resolves names itself, so a pinned address could not be honoured: the frame then falls back as before
    let f = BrowserFetch::default().with_proxy(parse_proxy("127.0.0.1:9").unwrap()).unwrap();
    let e = f.get_pinned(&Url::parse("http://news.example/").unwrap(), "93.184.216.34".parse().unwrap()).unwrap_err();
    assert_eq!(e, PIN_UNSUPPORTED);
}

/// F-SDK-1751 (test first): the real transport posts a body with its type and the page it answers comes back.
#[test]
fn a_post_reaches_the_server_with_its_type_and_body() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let mut got = Vec::new();
        let mut b = [0u8; 1];
        while !got.ends_with(b"\r\n\r\n") {
            if c.read(&mut b).unwrap_or(0) == 0 {
                break;
            }
            got.push(b[0]);
        }
        let head = String::from_utf8_lossy(&got).into_owned();
        let n: usize = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
        let mut body = vec![0u8; n];
        c.read_exact(&mut body).unwrap();
        c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 4\r\nConnection: close\r\n\r\nsent").unwrap();
        (head, body)
    });
    let r = BrowserFetch::default().post(&Url::parse(&format!("http://127.0.0.1:{port}/submit")).unwrap(), "application/x-www-form-urlencoded", b"q=rust&n=1").unwrap();
    assert_eq!((r.status, r.body.as_slice()), (200, &b"sent"[..]));
    let (head, body) = srv.join().unwrap();
    assert!(head.starts_with("POST /submit HTTP/1.1") && head.to_ascii_lowercase().contains("content-type: application/x-www-form-urlencoded"), "{head}");
    assert_eq!(body, b"q=rust&n=1");
}

/// F-SDK-9998 (test first): a post with a cookie goes to the given address too, the name stays in the `Host` header, the name resolves nowhere.
#[test]
fn a_post_with_a_cookie_goes_to_the_given_address_with_the_name_kept_for_the_host_header() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let mut got = Vec::new();
        let mut b = [0u8; 1];
        while !got.ends_with(b"\r\n\r\n") {
            if c.read(&mut b).unwrap_or(0) == 0 {
                break;
            }
            got.push(b[0]);
        }
        let head = String::from_utf8_lossy(&got).into_owned();
        let n: usize = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
        let mut body = vec![0u8; n];
        c.read_exact(&mut body).unwrap();
        c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 4\r\nConnection: close\r\n\r\nsent").unwrap();
        (head, body)
    });
    let url = Url::parse(&format!("http://pinned-name.invalid:{port}/submit")).unwrap();
    let mut req = iyakki_web::Request::get(&url);
    req.method = "POST".into();
    req.content_type = "application/x-www-form-urlencoded".into();
    req.body = b"q=rust".to_vec();
    req.cookie = "sid=abc".into();
    let r = BrowserFetch::default().send_pinned(&req, "127.0.0.1".parse().unwrap()).unwrap();
    assert_eq!((r.status, r.body.as_slice()), (200, &b"sent"[..]));
    let (head, body) = srv.join().unwrap();
    let low = head.to_ascii_lowercase();
    assert!(head.starts_with("POST /submit HTTP/1.1"), "{head}");
    assert!(low.contains(&format!("host: pinned-name.invalid:{port}")) && low.contains("cookie: sid=abc"), "{head}");
    assert_eq!(body, b"q=rust");
}

#[test]
fn a_pinned_send_behind_an_upstream_proxy_says_it_cannot_pin() {
    let f = BrowserFetch::default().with_proxy(parse_proxy("127.0.0.1:9").unwrap()).unwrap();
    let e = f.send_pinned(&iyakki_web::Request::get(&Url::parse("http://news.example/").unwrap()), "93.184.216.34".parse().unwrap()).unwrap_err();
    assert_eq!(e, PIN_UNSUPPORTED);
}
