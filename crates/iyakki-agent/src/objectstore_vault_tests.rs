//! F-SDK-9580: the connecting part of object storage: the bucket address and the two keys are read from the person's vault, the requests leave through the core's upstream
//! (the network door) and the store is the engine of F-SDK-5902. A made-up upstream records what leaves; no real bucket is used. Written test first.

use std::sync::{Arc, Mutex};

use iyakki_proxy::{Upstream, UpstreamResponse};

use super::gdrive_tests::MemSecrets;
use super::objectstore::StoreError;
use super::objectstore_vault::{open_store, parse_address, vault_names};
use super::remotefiles::Secrets;

const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
const NOW: i64 = 1_794_571_200;

type Seen = Arc<Mutex<Vec<(String, String, Vec<(String, String)>, Vec<u8>)>>>;

struct Up {
    seen: Seen,
    answer: Result<(u16, Vec<u8>), String>,
}

impl Upstream for Up {
    fn request(&self, method: &str, url: &str, headers: &[(String, String)], body: &[u8]) -> Result<UpstreamResponse, String> {
        self.seen.lock().unwrap().push((method.into(), url.into(), headers.to_vec(), body.to_vec()));
        self.answer.clone().map(|(status, body)| UpstreamResponse { status, body })
    }
}

fn up(answer: Result<(u16, Vec<u8>), String>) -> (Arc<Up>, Seen) {
    let seen: Seen = Default::default();
    (Arc::new(Up { seen: seen.clone(), answer }), seen)
}

fn now() -> i64 {
    NOW
}

fn vault(address: &str) -> MemSecrets {
    let v = MemSecrets::default();
    let n = vault_names("photos").unwrap();
    v.set(&n.address, address).unwrap();
    v.set(&n.access_key, "AKIDEXAMPLE0001").unwrap();
    v.set(&n.secret_key, SECRET).unwrap();
    v
}

const LIST: &str = "<?xml version=\"1.0\"?><ListBucketResult><Contents><Key>a.txt</Key><Size>3</Size></Contents><IsTruncated>false</IsTruncated></ListBucketResult>";

#[test]
fn a_list_leaves_signed_through_the_upstream_to_the_vaults_address_and_no_secret_is_on_the_wire() {
    let (u, seen) = up(Ok((200, LIST.as_bytes().to_vec())));
    let store = open_store(&vault("https://s3.example.com/photos"), "photos", u, now).unwrap();
    let items = store.list("").unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "a.txt");
    let s = seen.lock().unwrap();
    assert_eq!(s.len(), 1);
    let (method, url, headers, _) = &s[0];
    assert_eq!(method, "GET");
    assert!(url.starts_with("https://s3.example.com/photos?"), "{url}");
    assert!(url.contains("list-type=2") && url.contains("delimiter=%2F"), "{url}");
    let auth = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("authorization")).map(|(_, v)| v.clone()).expect("signed");
    assert!(auth.contains("Credential=AKIDEXAMPLE0001/20261113/us-east-1/s3/aws4_request"), "{auth}");
    let all = format!("{url} {headers:?}");
    assert!(!all.contains(SECRET), "the secret key never leaves");
}

#[test]
fn the_region_entry_is_optional_and_a_port_stays_in_the_host_header() {
    let v = vault("https://minio.example.com:9000/photos");
    v.set(&vault_names("photos").unwrap().region, "eu-west-2").unwrap();
    let (u, seen) = up(Ok((200, LIST.as_bytes().to_vec())));
    open_store(&v, "photos", u, now).unwrap().list("").unwrap();
    let s = seen.lock().unwrap();
    assert!(s[0].1.starts_with("https://minio.example.com:9000/photos?"), "{}", s[0].1);
    let auth = s[0].2.iter().find(|(k, _)| k == "authorization").unwrap().1.clone();
    assert!(auth.contains("/eu-west-2/s3/"), "{auth}");
    assert!(s[0].2.iter().any(|(k, v)| k == "host" && v == "minio.example.com:9000"), "{:?}", s[0].2);
}

#[test]
fn a_missing_entry_is_named_in_words_and_no_value_is_shown() {
    let v = MemSecrets::default();
    v.set(&vault_names("photos").unwrap().address, "https://s3.example.com/photos").unwrap();
    let (u, seen) = up(Ok((200, vec![])));
    let e = open_store(&v, "photos", u, now).err().expect("refused");
    assert!(e.contains("object-storage-photos-access-key") && e.contains("object-storage-photos-secret-key"), "{e}");
    assert!(!e.contains("s3.example.com"), "{e}");
    assert!(seen.lock().unwrap().is_empty(), "nothing leaves before the keys are there");
}

#[test]
fn a_bad_address_is_refused_in_words_without_echoing_a_password_in_it() {
    for bad in ["s3.example.com/photos", "https://s3.example.com", "https://s3.example.com/photos/more", "https://user:hunter2@s3.example.com/photos", "https://s3.example.com/photos?x=1", "ftp://s3.example.com/photos", "https:///photos"] {
        let (u, _) = up(Ok((200, vec![])));
        let e = open_store(&vault(bad), "photos", u, now).err().unwrap_or_else(|| panic!("{bad} must be refused"));
        assert!(e.contains("address"), "{bad}: {e}");
        assert!(!e.contains("hunter2"), "{e}");
    }
}

#[test]
fn plain_http_is_only_for_this_computer_or_the_local_network() {
    for ok in ["http://127.0.0.1:9000/photos", "http://localhost:9000/photos", "http://192.168.1.20:9000/photos", "http://10.0.0.5/photos", "http://nas.local:9000/photos"] {
        let (u, _) = up(Ok((200, vec![])));
        assert!(open_store(&vault(ok), "photos", u, now).is_ok(), "{ok}");
    }
    // D-SECR-8 (R-8): the address is parsed, never matched by its first letters: a public name that starts with 10. or 127. is not the local network
    for ok in ["http://[::1]:9000/photos", "http://172.20.0.3:9000/photos", "http://[fd00::5]/photos"] {
        let (u, _) = up(Ok((200, vec![])));
        assert!(open_store(&vault(ok), "photos", u, now).is_ok(), "{ok}");
    }
    for bad in ["http://s3.example.com/photos", "http://8.8.8.8/photos", "http://10.example.com/photos", "http://192.168.example.org/photos", "http://127.evil.net:9000/photos", "http://172.32.0.1/photos", "http://localhost.evil.com/photos", "http://10.0.0.1.evil.com/photos"] {
        let (u, _) = up(Ok((200, vec![])));
        let e = open_store(&vault(bad), "photos", u, now).err().unwrap_or_else(|| panic!("{bad} must be refused"));
        assert!(e.contains("https"), "{bad}: {e}");
    }
}

#[test]
fn a_label_that_is_not_plain_is_refused_and_each_entry_name_carries_the_label() {
    assert!(vault_names("../x").is_err() && vault_names("").is_err() && vault_names("a b").is_err() && vault_names(&"a".repeat(41)).is_err());
    let n = vault_names("my-photos_2").unwrap();
    assert_eq!(n.address, "object-storage-my-photos_2-address");
    assert_eq!(n.access_key, "object-storage-my-photos_2-access-key");
    assert_eq!(n.secret_key, "object-storage-my-photos_2-secret-key");
    assert_eq!(n.region, "object-storage-my-photos_2-region");
}

#[test]
fn a_server_that_cannot_be_reached_and_one_that_refuses_the_keys_are_said_in_words() {
    let (u, _) = up(Err("connection refused".into()));
    let e = open_store(&vault("https://s3.example.com/photos"), "photos", u, now).unwrap().list("").unwrap_err();
    assert!(matches!(&e, StoreError::Refused(m) if m.contains("did not answer") && !m.contains(SECRET)), "{e:?}");
    let (u, _) = up(Ok((403, b"<Error><Code>SignatureDoesNotMatch</Code></Error>".to_vec())));
    let e = open_store(&vault("https://s3.example.com/photos"), "photos", u, now).unwrap().list("").unwrap_err();
    assert!(matches!(&e, StoreError::Refused(m) if m.contains("refused the keys")), "{e:?}");
}

#[test]
fn a_write_sends_the_bytes_and_a_key_with_odd_characters_is_encoded_in_the_address() {
    let (u, seen) = up(Ok((200, vec![])));
    let store = open_store(&vault("https://s3.example.com/photos"), "photos", u, now).unwrap();
    store.write("trips/my photo+1.txt", b"hello", true).unwrap();
    let s = seen.lock().unwrap();
    let put = s.iter().find(|r| r.0 == "PUT").expect("a PUT");
    assert_eq!(put.1, "https://s3.example.com/photos/trips/my%20photo%2B1.txt");
    assert_eq!(put.3, b"hello");
}

#[test]
fn parse_address_refuses_a_public_name_that_only_starts_like_a_private_address() {
    assert!(parse_address("http://10.example.com/photos").is_err());
    assert!(parse_address("http://10.0.0.5/photos").is_ok());
}

/// F-SDK-9580 over the real network transport: the core's own HTTP client (`UreqUpstream`) talks over a real socket on this computer to a small
/// S3-like server of the test (it keeps the bytes of a PUT, answers a GET of a key and the list, and refuses a request that is not signed). The vault
/// is the in-memory one; no real bucket is used.
#[test]
fn a_write_a_read_a_list_and_a_delete_travel_over_a_real_local_socket_signed_and_the_secret_never_arrives() {
    use std::io::{Read, Write};
    let objects: Arc<Mutex<std::collections::BTreeMap<String, Vec<u8>>>> = Default::default();
    let heads: Arc<Mutex<Vec<String>>> = Default::default();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (objs, hs) = (objects.clone(), heads.clone());
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let head_end = loop {
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break None,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
                if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break Some(p + 4);
                }
            };
            let Some(he) = head_end else { continue };
            let head = String::from_utf8_lossy(&buf[..he]).into_owned();
            let len = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<usize>().ok()).unwrap_or(0);
            while buf.len() < he + len {
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
            }
            hs.lock().unwrap().push(head.clone());
            let mut first = head.lines().next().unwrap_or("").split(' ');
            let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
            let path = target.split('?').next().unwrap_or("").to_string();
            let signed = head.lines().any(|l| l.to_ascii_lowercase().starts_with("authorization: aws4-hmac-sha256 credential=akidexample0001/"));
            let (status, body): (u16, Vec<u8>) = if !signed {
                (403, b"<Error><Code>AccessDenied</Code></Error>".to_vec())
            } else {
                let key = path.trim_start_matches("/photos").trim_start_matches('/').to_string();
                let mut o = objs.lock().unwrap();
                match method {
                    "PUT" => {
                        o.insert(key, buf[he..he + len].to_vec());
                        (200, vec![])
                    }
                    "DELETE" => {
                        o.remove(&key);
                        (204, vec![])
                    }
                    "GET" if key.is_empty() => {
                        let items: String = o.iter().map(|(k, v)| format!("<Contents><Key>{k}</Key><Size>{}</Size></Contents>", v.len())).collect();
                        (200, format!("<?xml version=\"1.0\"?><ListBucketResult>{items}<IsTruncated>false</IsTruncated></ListBucketResult>").into_bytes())
                    }
                    "GET" => o.get(&key).map_or((404, b"<Error><Code>NoSuchKey</Code></Error>".to_vec()), |v| (200, v.clone())),
                    "HEAD" => o.get(&key).map_or((404, vec![]), |_| (200, vec![])),
                    _ => (405, vec![]),
                }
            };
            let reason = match status {
                200 => "OK",
                204 => "No Content",
                403 => "Forbidden",
                404 => "Not Found",
                _ => "Error",
            };
            let _ = s.write_all(format!("HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
            let _ = s.write_all(&body);
            let _ = s.flush();
        }
    });
    let up: Arc<dyn Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
    let store = open_store(&vault(&format!("http://127.0.0.1:{port}/photos")), "photos", up, now).unwrap();
    assert!(store.list("").unwrap().is_empty(), "an empty bucket lists nothing");
    store.write("trips/my photo+1.txt", b"hello over a socket", true).unwrap();
    assert_eq!(objects.lock().unwrap().get("trips/my%20photo%2B1.txt").map(Vec::as_slice), Some(&b"hello over a socket"[..]), "the bytes arrived under the encoded key");
    assert_eq!(store.read("trips/my photo+1.txt").unwrap(), b"hello over a socket");
    let items = store.list("").unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    store.delete("trips/my photo+1.txt").unwrap();
    assert!(objects.lock().unwrap().is_empty());
    let heads = heads.lock().unwrap().join("\n");
    assert!(!heads.contains(SECRET), "the secret key never arrives at the server");
}
