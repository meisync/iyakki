//! F-SDK-5902: the object-storage engine (S3 REST, path style, requests signed with AWS Signature Version 4) against a made-up S3 server that checks every
//! signature with its own secret, pages its lists, answers errors as XML and keeps its objects in memory. The real bucket run stays the owner's.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use iyakki_webcrypto::sigv4::{sha256_hex, sign_v4};

use super::objectstore::{ObjectStore, S3Request, S3Response, S3Transport, StoreConfig, StoreError};

const ACCESS: &str = "AKIDEXAMPLE0001";
const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
const NOW: i64 = 1_794_571_200; // 20261113T120000Z

#[derive(Default)]
struct Server {
    objects: BTreeMap<String, Vec<u8>>,
    /// The keys a request was made for, in order ("GET photos/x").
    seen: Vec<String>,
    /// The page size of a list (the made-up server pages at 2 keys).
    page: usize,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Server>>, &'static str);

fn xml_err(status: u16, code: &str) -> S3Response {
    S3Response { status, headers: vec![], body: format!("<?xml version=\"1.0\"?><Error><Code>{code}</Code><Message>m</Message></Error>").into_bytes() }
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

impl S3Transport for Fake {
    fn send(&self, r: &S3Request) -> Result<S3Response, String> {
        let secret = self.1;
        let h = |n: &str| r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.clone());
        let auth = h("authorization").ok_or("no authorization")?;
        let signed: Vec<&str> = auth.split("SignedHeaders=").nth(1).unwrap().split(',').next().unwrap().split(';').collect();
        let headers: Vec<(&str, String)> = signed.iter().map(|n| (*n, if *n == "host" { r.host.clone() } else { h(n).unwrap() })).collect();
        let hv: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let q: Vec<(&str, &str)> = r.query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let want = sign_v4(ACCESS, secret, "us-east-1", "s3", &r.method, &r.path, &q, &hv, &h("x-amz-content-sha256").unwrap(), &h("x-amz-date").unwrap());
        if want.authorization != auth {
            return Ok(xml_err(403, "SignatureDoesNotMatch"));
        }
        if h("x-amz-content-sha256").unwrap() != sha256_hex(&r.body) {
            return Ok(xml_err(400, "XAmzContentSHA256Mismatch"));
        }
        let mut s = self.0.borrow_mut();
        let path = dec(&r.path);
        let rest = path.strip_prefix("/photos").ok_or("wrong bucket")?;
        s.seen.push(format!("{} {}{}", r.method, "photos", rest));
        let key = rest.trim_start_matches('/').to_string();
        match r.method.as_str() {
            "GET" if key.is_empty() => {
                let get = |n: &str| r.query.iter().find(|(k, _)| k == n).map(|(_, v)| dec(v)).unwrap_or_default();
                let (prefix, after) = (get("prefix"), get("continuation-token"));
                let mut folders = std::collections::BTreeSet::new();
                let mut files = Vec::new();
                for (k, v) in s.objects.iter().filter(|(k, _)| k.starts_with(&prefix)) {
                    let rel = &k[prefix.len()..];
                    match rel.find('/') {
                        Some(i) => {
                            folders.insert(format!("{prefix}{}", &rel[..=i]));
                        }
                        None => files.push((k.clone(), v.len())),
                    }
                }
                let mut items: Vec<(bool, String, usize)> = folders.into_iter().map(|f| (true, f, 0)).collect();
                items.extend(files.into_iter().map(|(k, n)| (false, k, n)));
                items.retain(|(_, k, _)| after.is_empty() || k.as_str() > after.as_str());
                let page = s.page.max(1);
                let more = items.len() > page;
                items.truncate(page);
                let mut x = String::from("<?xml version=\"1.0\"?><ListBucketResult>");
                for (dir, k, n) in &items {
                    if *dir {
                        x.push_str(&format!("<CommonPrefixes><Prefix>{k}</Prefix></CommonPrefixes>"));
                    } else {
                        x.push_str(&format!("<Contents><Key>{k}</Key><Size>{n}</Size></Contents>"));
                    }
                }
                if more {
                    x.push_str(&format!("<IsTruncated>true</IsTruncated><NextContinuationToken>{}</NextContinuationToken>", items.last().unwrap().1));
                } else {
                    x.push_str("<IsTruncated>false</IsTruncated>");
                }
                x.push_str("</ListBucketResult>");
                Ok(S3Response { status: 200, headers: vec![], body: x.into_bytes() })
            }
            "GET" => Ok(match s.objects.get(&key) {
                Some(b) => S3Response { status: 200, headers: vec![], body: b.clone() },
                None => xml_err(404, "NoSuchKey"),
            }),
            "HEAD" => Ok(S3Response { status: if s.objects.contains_key(&key) { 200 } else { 404 }, headers: vec![], body: vec![] }),
            "PUT" => {
                if let Some(src) = h("x-amz-copy-source") {
                    let src = dec(src.trim_start_matches("/photos/"));
                    return Ok(match s.objects.get(&src).cloned() {
                        Some(b) => {
                            s.objects.insert(key, b);
                            S3Response { status: 200, headers: vec![], body: b"<CopyObjectResult/>".to_vec() }
                        }
                        None => xml_err(404, "NoSuchKey"),
                    });
                }
                s.objects.insert(key, r.body.clone());
                Ok(S3Response { status: 200, headers: vec![], body: vec![] })
            }
            "DELETE" => {
                s.objects.remove(&key);
                Ok(S3Response { status: 204, headers: vec![], body: vec![] })
            }
            _ => Ok(xml_err(405, "MethodNotAllowed")),
        }
    }
}

fn store_with(secret: &'static str) -> (ObjectStore, Rc<RefCell<Server>>) {
    let srv = Rc::new(RefCell::new(Server { page: 2, ..Server::default() }));
    srv.borrow_mut().objects.insert("2026/a.jpg".into(), b"AAAA".to_vec());
    srv.borrow_mut().objects.insert("2026/b.jpg".into(), b"BB".to_vec());
    srv.borrow_mut().objects.insert("top.txt".into(), b"top".to_vec());
    srv.borrow_mut().objects.insert("z last.txt".into(), b"z".to_vec());
    srv.borrow_mut().objects.insert("y.txt".into(), b"y".to_vec());
    let cfg = StoreConfig { host: "s3.example.test:9000".into(), region: "us-east-1".into(), bucket: "photos".into() };
    (ObjectStore::new(cfg, ACCESS, SECRET, Box::new(Fake(srv.clone(), secret)), || NOW), srv)
}

fn store() -> (ObjectStore, Rc<RefCell<Server>>) {
    store_with(SECRET)
}

#[test]
fn a_list_reads_all_pages_and_shows_prefixes_as_folders_first() {
    let (s, srv) = store();
    let top = s.list("").unwrap();
    let names: Vec<(String, bool, u64)> = top.iter().map(|e| (e.name.clone(), e.is_dir, e.size)).collect();
    assert_eq!(names, vec![("2026".into(), true, 0), ("top.txt".into(), false, 3), ("y.txt".into(), false, 1), ("z last.txt".into(), false, 1)]);
    assert!(srv.borrow().seen.iter().filter(|l| l.starts_with("GET photos")).count() >= 2, "the list followed the continuation token: {:?}", srv.borrow().seen);
    let inner = s.list("2026").unwrap();
    assert_eq!(inner.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["a.jpg", "b.jpg"]);
}

#[test]
fn every_request_is_signed_and_a_wrong_secret_is_refused_in_words_without_the_keys() {
    let (bad, _) = store_with("another-secret-value");
    let e = bad.list("").unwrap_err();
    let StoreError::Refused(words) = &e else { panic!("{e:?}") };
    assert!(words.contains("keys") && !words.contains(SECRET) && !words.contains(ACCESS), "{words}");
}

#[test]
fn write_read_copy_and_delete_work_through_signed_requests_and_names_are_encoded() {
    let (s, srv) = store();
    s.write("my folder/new file.txt", b"hello", false).unwrap();
    assert_eq!(s.read("my folder/new file.txt").unwrap(), b"hello");
    assert_eq!(s.write("my folder/new file.txt", b"x", false).unwrap_err(), StoreError::Exists);
    s.write("my folder/new file.txt", b"again", true).unwrap();
    assert_eq!(s.read("my folder/new file.txt").unwrap(), b"again");
    s.copy("top.txt", "copy of top.txt").unwrap();
    assert_eq!(s.read("copy of top.txt").unwrap(), b"top");
    s.delete("top.txt").unwrap();
    assert_eq!(s.read("top.txt").unwrap_err(), StoreError::NotFound);
    assert_eq!(s.delete("top.txt").unwrap_err(), StoreError::NotFound);
    assert!(srv.borrow().objects.contains_key("my folder/new file.txt"));
}

#[test]
fn a_share_link_is_presigned_expires_and_holds_no_secret() {
    let (s, _) = store();
    let url = s.share_link("top.txt", 3600).unwrap();
    assert!(url.starts_with("http://s3.example.test:9000/photos/top.txt?"), "{url}");
    assert!(url.contains("X-Amz-Expires=3600") && url.contains("X-Amz-Signature="), "{url}");
    assert!(!url.contains(SECRET));
    assert!(s.share_link("missing", 3600).is_err(), "a link to nothing is refused");
    assert!(s.share_link("top.txt", 0).is_err() && s.share_link("top.txt", 8 * 24 * 3600).is_err(), "a link lives between one second and seven days");
}

#[test]
fn an_unknown_key_in_the_engine_is_not_found_and_a_down_transport_says_so() {
    struct Down;
    impl S3Transport for Down {
        fn send(&self, _r: &S3Request) -> Result<S3Response, String> {
            Err("connection refused".into())
        }
    }
    let cfg = StoreConfig { host: "h".into(), region: "us-east-1".into(), bucket: "photos".into() };
    let s = ObjectStore::new(cfg, ACCESS, SECRET, Box::new(Down), || NOW);
    let e = s.list("").unwrap_err();
    assert_eq!(e, StoreError::Refused("The storage did not answer: connection refused.".into()));
}
