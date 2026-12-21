//! Lane H (2026-12-11): F-SDK-5902 (and the engine under F-SDK-9580). The object-storage engine over a REAL socket: the engine's requests go out through the
//! core's real HTTP client (`UreqUpstream`) to a server on 127.0.0.1 that reads each request off the wire, recomputes the AWS Signature Version 4 with its own
//! secret, and keeps objects in memory. No fake transport. The server is a stand-in for a bucket: the real bucket run stays the owner's.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_proxy::https::UreqUpstream;
use iyakki_proxy::Upstream;
use iyakki_webcrypto::sigv4::{amz_date, presign_get, sign_v4};

use crate::objectstore::{ObjectStore, S3Request, S3Response, S3Transport, StoreConfig, StoreError};

const ACCESS: &str = "AKIDEXAMPLE0001";
const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
const NOW: i64 = 1_794_571_200;
fn now() -> i64 {
    NOW
}

struct Wire {
    up: UreqUpstream,
}
impl S3Transport for Wire {
    fn send(&self, r: &S3Request) -> Result<S3Response, String> {
        let mut url = format!("http://{}{}", r.host, r.path);
        if !r.query.is_empty() {
            let q: Vec<String> = r.query.iter().map(|(k, v)| format!("{}={}", iyakki_webcrypto::sigv4::uri_encode(k, false), iyakki_webcrypto::sigv4::uri_encode(v, false))).collect();
            url.push('?');
            url.push_str(&q.join("&"));
        }
        let (resp, headers) = self.up.request_full(&r.method, &url, &r.headers, &r.body)?;
        Ok(S3Response { status: resp.status, headers, body: resp.body })
    }
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 1 && i + 2 <= b.len() - 1 {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

#[derive(Default)]
struct State {
    objects: BTreeMap<String, Vec<u8>>,
    /// "METHOD key" of every request that passed the signature check
    seen: Vec<String>,
    /// requests refused because the signature did not match
    refused: usize,
    /// the method of every request line that reached the server, in order
    methods: Vec<String>,
}

fn xml_err(code: &str) -> String {
    format!("<?xml version=\"1.0\"?><Error><Code>{code}</Code><Message>m</Message></Error>")
}

fn handle(mut c: TcpStream, st: &Mutex<State>, secret: &str, port: u16) {
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut buf = Vec::new();
    let mut b = [0u8; 4096];
    let head_end = loop {
        let n = match c.read(&mut b) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        buf.extend_from_slice(&b[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap().split_whitespace();
    let (method, target) = (first.next().unwrap().to_string(), first.next().unwrap().to_string());
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).collect();
    let h = |n: &str| headers.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
    let want: usize = h("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    while buf.len() < head_end + want {
        let n = c.read(&mut b).unwrap();
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&b[..n]);
    }
    let body = buf[head_end..head_end + want].to_vec();
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let pairs: Vec<(String, String)> = query.split('&').filter(|s| !s.is_empty()).map(|kv| kv.split_once('=').map(|(k, v)| (dec(k), dec(v))).unwrap_or((dec(kv), String::new()))).collect();
    let host = format!("127.0.0.1:{port}");
    st.lock().unwrap().methods.push(method.clone());

    // the signature, from the wire
    let presigned = pairs.iter().any(|(k, _)| k == "X-Amz-Signature");
    let ok = if presigned {
        let date = pairs.iter().find(|(k, _)| k == "X-Amz-Date").map(|(_, v)| v.clone()).unwrap_or_default();
        let expires: u64 = pairs.iter().find(|(k, _)| k == "X-Amz-Expires").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
        let q = presign_get(ACCESS, secret, "us-east-1", &host, path, &date, expires);
        q == query
    } else {
        let auth = h("authorization").unwrap_or_default();
        let signed: Vec<&str> = auth.split("SignedHeaders=").nth(1).and_then(|s| s.split(',').next()).unwrap_or("").split(';').collect();
        let hv: Vec<(String, String)> = signed.iter().map(|n| (n.to_string(), if *n == "host" { host.clone() } else { h(n).unwrap_or_default() })).collect();
        let hv: Vec<(&str, &str)> = hv.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let q: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let payload = h("x-amz-content-sha256").unwrap_or_default();
        let date = h("x-amz-date").unwrap_or_default();
        // the body must be the body that was signed
        let body_ok = payload == iyakki_webcrypto::sigv4::EMPTY_SHA256 && body.is_empty() || payload == iyakki_webcrypto::sigv4::sha256_hex(&body);
        body_ok && sign_v4(ACCESS, secret, "us-east-1", "s3", &method, path, &q, &hv, &payload, &date).authorization == auth
    };
    let (status, ctype, out): (u16, &str, Vec<u8>) = if !ok {
        st.lock().unwrap().refused += 1;
        (403, "application/xml", xml_err("SignatureDoesNotMatch").into_bytes())
    } else {
        let key = dec(path.trim_start_matches('/').strip_prefix("bkt").unwrap_or("").trim_start_matches('/'));
        let mut s = st.lock().unwrap();
        s.seen.push(format!("{method} {key}"));
        match method.as_str() {
            "GET" if key.is_empty() => {
                let prefix = pairs.iter().find(|(k, _)| k == "prefix").map(|(_, v)| v.clone()).unwrap_or_default();
                let (mut contents, mut dirs) = (String::new(), std::collections::BTreeSet::new());
                for (k, v) in s.objects.iter().filter(|(k, _)| k.starts_with(&prefix)) {
                    let rest = &k[prefix.len()..];
                    match rest.split_once('/') {
                        Some((d, _)) => {
                            dirs.insert(format!("{prefix}{d}/"));
                        }
                        None => contents.push_str(&format!("<Contents><Key>{k}</Key><Size>{}</Size></Contents>", v.len())),
                    }
                }
                let dirs: String = dirs.iter().map(|d| format!("<CommonPrefixes><Prefix>{d}</Prefix></CommonPrefixes>")).collect();
                (200, "application/xml", format!("<?xml version=\"1.0\"?><ListBucketResult><IsTruncated>false</IsTruncated>{contents}{dirs}</ListBucketResult>").into_bytes())
            }
            "GET" | "HEAD" => match s.objects.get(&key) {
                Some(v) => (200, "application/octet-stream", if method == "GET" { v.clone() } else { vec![] }),
                None => (404, "application/xml", xml_err("NoSuchKey").into_bytes()),
            },
            "PUT" => {
                if let Some(src) = h("x-amz-copy-source") {
                    let from = dec(src.trim_start_matches("/bkt/"));
                    match s.objects.get(&from).cloned() {
                        Some(v) => {
                            s.objects.insert(key, v);
                            (200, "application/xml", b"<CopyObjectResult/>".to_vec())
                        }
                        None => (404, "application/xml", xml_err("NoSuchKey").into_bytes()),
                    }
                } else {
                    s.objects.insert(key, body);
                    (200, "text/plain", vec![])
                }
            }
            "DELETE" => {
                s.objects.remove(&key);
                (204, "text/plain", vec![])
            }
            _ => (405, "text/plain", vec![]),
        }
    };
    let reason = if status < 300 { "OK" } else { "Error" };
    let _ = write!(c, "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
    let _ = c.write_all(&out);
}

fn start() -> (u16, Arc<Mutex<State>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let st = Arc::new(Mutex::new(State::default()));
    let s2 = st.clone();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let s3 = s2.clone();
            std::thread::spawn(move || handle(c, &s3, SECRET, port));
        }
    });
    (port, st)
}

fn store(port: u16, secret: &str) -> ObjectStore {
    let up = UreqUpstream::with_timeout(Duration::from_secs(20));
    ObjectStore::new(StoreConfig { host: format!("127.0.0.1:{port}"), region: "us-east-1".into(), bucket: "bkt".into() }, ACCESS, secret, Box::new(Wire { up }), now)
}

#[test]
fn over_a_real_socket_write_read_list_and_copy_pass_the_servers_own_signature_check() {
    let (port, st) = start();
    let s = store(port, SECRET);
    s.write("notes/a b.txt", b"hello", true).unwrap();
    s.write("notes/c.txt", &vec![7u8; 100_000], true).unwrap();
    s.write("top.txt", b"x", true).unwrap();
    assert_eq!(s.read("notes/a b.txt").unwrap(), b"hello");
    assert_eq!(s.read("notes/c.txt").unwrap().len(), 100_000, "a body bigger than one packet crosses the wire whole");
    // the top level: the folder first, then the file
    let top = s.list("").unwrap();
    assert_eq!(top.iter().map(|i| (i.name.as_str(), i.is_dir)).collect::<Vec<_>>(), vec![("notes", true), ("top.txt", false)]);
    let inner = s.list("notes").unwrap();
    assert_eq!(inner.iter().map(|i| (i.name.as_str(), i.size)).collect::<Vec<_>>(), vec![("a b.txt", 5), ("c.txt", 100_000)]);
    s.write("top.txt", b"yy", true).unwrap();
    assert_eq!(s.read("top.txt").unwrap(), b"yy");
    s.copy("notes/a b.txt", "copy/a.txt").unwrap();
    assert_eq!(s.read("copy/a.txt").unwrap(), b"hello");
    assert_eq!(s.read("nothing.txt"), Err(StoreError::NotFound));
    let seen = st.lock().unwrap();
    assert_eq!(seen.refused, 0, "every request the engine signed was accepted by the server's own check");
    assert!(seen.seen.len() >= 10, "{:?}", seen.seen);
}

/// KI-8000: `UreqUpstream::request_full` sends every method it does not know (HEAD) as a GET, so the HEAD that `ObjectStore::exists` signs reaches a real S3
/// server as a GET signed for HEAD and is refused. Fixed 2026-12-16 (a HEAD arm in `request_full`); the `ignore` attributes are gone.
#[test]
fn a_head_request_reaches_the_server_as_head_and_so_a_write_that_must_not_replace_works() {
    let (port, st) = start();
    let up = UreqUpstream::with_timeout(Duration::from_secs(20));
    let _ = up.request_full("HEAD", &format!("http://127.0.0.1:{port}/bkt/x"), &[], b"");
    assert_eq!(st.lock().unwrap().methods, vec!["HEAD".to_string()], "the server saw a different method");
    let s = store(port, SECRET);
    s.write("notes/a b.txt", b"hello", false).unwrap();
    assert_eq!(s.write("notes/a b.txt", b"y", false), Err(StoreError::Exists));
    s.delete("notes/a b.txt").unwrap();
    assert_eq!(s.delete("notes/a b.txt"), Err(StoreError::NotFound));
    // the one refusal is the unsigned probe at the top of this test; every request the engine signed was accepted
    assert_eq!(st.lock().unwrap().refused, 1);
}

#[test]
fn over_a_real_socket_a_wrong_secret_is_refused_in_words_that_name_no_key() {
    let (port, st) = start();
    let s = store(port, "not-the-secret-0000000000000000000000000");
    let e = s.write("a.txt", b"x", false).unwrap_err();
    let StoreError::Refused(m) = &e else { panic!("{e:?}") };
    assert!(m.contains("refused the keys"), "{m}");
    assert!(!m.contains(ACCESS) && !m.contains("not-the-secret"), "{m}");
    assert!(st.lock().unwrap().objects.is_empty(), "nothing was stored");
    assert!(st.lock().unwrap().refused >= 1);
}

#[test]
fn a_share_link_made_by_the_engine_is_read_over_the_wire_by_anyone_and_a_changed_link_is_not() {
    let (port, _st) = start();
    let s = store(port, SECRET);
    s.write("pics/one.bin", &[1, 2, 3, 4], false).unwrap();
    let link = s.share_link("pics/one.bin", 600).unwrap();
    assert!(!link.contains(SECRET), "no secret in the link");
    let up = UreqUpstream::with_timeout(Duration::from_secs(20));
    let got = up.request("GET", &link, &[], b"").unwrap();
    assert_eq!((got.status, got.body), (200, vec![1, 2, 3, 4]));
    // a longer lifetime pasted into the same link breaks the signature
    let tampered = link.replace("X-Amz-Expires=600", "X-Amz-Expires=6000000");
    assert_ne!(tampered, link);
    assert_eq!(up.request("GET", &tampered, &[], b"").unwrap().status, 403);
    assert_eq!(amz_date(NOW), "20261113T120000Z");
}
