//! F-SDK-9580: the core's object storage door over a made-up vault and a made-up upstream: the Files-app path as the core sees it. Written test first. No real bucket.

use std::sync::{Arc, Mutex};

use iyakki_core_api::objectdoor::{b64_encode, ObjectReply, ObjectReq, SecretText};
use iyakki_proxy::{Upstream, UpstreamResponse};

use crate::gdrive_tests::MemSecrets;
use crate::objectstore_door::AgentObjectDoor;
use crate::objectstore_vault::vault_names;
use crate::remotefiles::Secrets;
use crate::services::Services;

const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";

type Seen = Arc<Mutex<Vec<(String, String)>>>;

struct Up {
    seen: Seen,
    status: u16,
    body: Vec<u8>,
}

impl Upstream for Up {
    fn request(&self, method: &str, url: &str, _headers: &[(String, String)], _body: &[u8]) -> Result<UpstreamResponse, String> {
        self.seen.lock().unwrap().push((method.into(), url.into()));
        Ok(UpstreamResponse { status: self.status, body: self.body.clone() })
    }
}

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

const LIST: &str = "<?xml version=\"1.0\"?><ListBucketResult><CommonPrefixes><Prefix>docs/</Prefix></CommonPrefixes><Contents><Key>a.txt</Key><Size>3</Size></Contents><IsTruncated>false</IsTruncated></ListBucketResult>";

fn rig(tag: &str, status: u16, body: &str) -> (AgentObjectDoor, Arc<MemSecrets>, Seen) {
    let d = crate::testdir::outside_project("object-door", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let services = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    services.on_login("pat", "a-long-test-password", false);
    let seen: Seen = Default::default();
    let door = AgentObjectDoor::with(services, Arc::new(Up { seen: seen.clone(), status, body: body.as_bytes().to_vec() }), || 1_794_571_200);
    let v = Arc::new(MemSecrets::default());
    door.use_secrets("pat", v.clone());
    (door, v, seen)
}

fn save(label: &str, address: &str) -> ObjectReq {
    ObjectReq::Save { label: label.into(), address: address.into(), access_key: SecretText("AKIDEXAMPLE0001".into()), secret_key: SecretText(SECRET.into()), region: String::new() }
}

#[test]
fn only_the_files_app_may_use_the_door_and_a_bad_request_goes_nowhere() {
    let (d, _v, seen) = rig("only", 200, LIST);
    let e = d.call("pat", "chat", &ObjectReq::Places).unwrap_err();
    assert!(e.contains("Only the Files app"), "{e}");
    assert!(d.call("pat", "files", &ObjectReq::Get { label: "../x".into(), key: "a".into() }).is_err());
    assert!(d.call("pat", "files", &ObjectReq::Get { label: "nas".into(), key: "../a".into() }).is_err());
    assert!(seen.lock().unwrap().is_empty());
    assert!(d.audit_lines().iter().any(|l| l.starts_with("refuse chat")));
}

#[test]
fn saving_a_store_writes_the_vault_entries_and_the_places_list_it_and_forgetting_takes_them_away() {
    let (d, v, _seen) = rig("save", 200, LIST);
    assert_eq!(d.call("pat", "files", &ObjectReq::Places).unwrap(), ObjectReply::Places { labels: vec![] });
    d.call("pat", "files", &save("nas", "https://s3.example.com/photos")).unwrap();
    let n = vault_names("nas").unwrap();
    assert_eq!(v.get(&n.address).unwrap().as_str(), "https://s3.example.com/photos");
    assert_eq!(v.get(&n.secret_key).unwrap().as_str(), SECRET);
    assert!(v.get(&n.region).is_err(), "an empty region writes no entry");
    assert_eq!(d.call("pat", "files", &ObjectReq::Places).unwrap(), ObjectReply::Places { labels: vec!["nas".into()] });
    d.call("pat", "files", &ObjectReq::Forget { label: "nas".into() }).unwrap();
    assert!(v.names().is_empty(), "{:?}", v.names());
    assert_eq!(d.call("pat", "files", &ObjectReq::Places).unwrap(), ObjectReply::Places { labels: vec![] });
    let log = d.audit_lines().join("\n");
    assert!(log.contains("save nas") && log.contains("forget nas") && !log.contains(SECRET) && !log.contains("AKIDEXAMPLE0001") && !log.contains("s3.example.com"), "{log}");
}

#[test]
fn an_address_that_is_not_plain_is_refused_and_nothing_is_saved() {
    let (d, v, _seen) = rig("badaddr", 200, LIST);
    for bad in ["https://user:pw@h/b", "https://h/b/c", "http://example.com/b", "ftp://h/b", "https://h"] {
        let e = d.call("pat", "files", &save("nas", bad)).unwrap_err();
        assert!(!e.contains("pw@h") && !e.contains("example.com"), "{e}");
    }
    assert!(v.names().is_empty());
}

#[test]
fn a_listing_goes_out_signed_through_the_upstream_and_comes_back_as_names_and_sizes() {
    let (d, _v, seen) = rig("list", 200, LIST);
    d.call("pat", "files", &save("nas", "https://s3.example.com/photos")).unwrap();
    let ObjectReply::Entries { bucket, entries, .. } = d.call("pat", "files", &ObjectReq::List { label: "nas".into(), prefix: String::new() }).unwrap() else { panic!() };
    assert_eq!(bucket, "photos");
    assert_eq!(entries.iter().map(|e| (e.name.as_str(), e.is_dir, e.size)).collect::<Vec<_>>(), vec![("docs", true, 0), ("a.txt", false, 3)]);
    let s = seen.lock().unwrap();
    assert_eq!(s.len(), 1);
    assert!(s[0].1.starts_with("https://s3.example.com/photos?") && !s[0].1.contains(SECRET), "{:?}", s[0]);
}

#[test]
fn a_store_that_is_not_saved_is_named_and_a_refusing_server_is_said_in_words_without_the_keys() {
    let (d, _v, _s) = rig("missing", 200, LIST);
    let e = d.call("pat", "files", &ObjectReq::List { label: "nope".into(), prefix: String::new() }).unwrap_err();
    assert!(e.contains("nope") && e.contains("not set up"), "{e}");
    let (d, _v, _s) = rig("refused", 403, "<Error><Code>SignatureDoesNotMatch</Code></Error>");
    d.call("pat", "files", &save("nas", "https://s3.example.com/photos")).unwrap();
    let e = d.call("pat", "files", &ObjectReq::Get { label: "nas".into(), key: "a".into() }).unwrap_err();
    assert!(e.contains("refused the keys") && !e.contains(SECRET), "{e}");
}

#[test]
fn a_write_never_replaces_a_key_and_a_missing_key_says_it_is_not_there() {
    // the made-up server answers 200 to HEAD, so the key "is there"
    let (d, _v, seen) = rig("write", 200, "");
    d.call("pat", "files", &save("nas", "https://s3.example.com/photos")).unwrap();
    let put = ObjectReq::Put { label: "nas".into(), key: "a.txt".into(), bytes_b64: b64_encode(b"x") };
    assert_eq!(d.call("pat", "files", &put).unwrap_err(), iyakki_core_api::objectdoor::TAKEN);
    assert_eq!(seen.lock().unwrap().iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), vec!["HEAD"], "only the look; nothing was written");
    let (d, _v, _s) = rig("gone", 404, "");
    d.call("pat", "files", &save("nas", "https://s3.example.com/photos")).unwrap();
    assert_eq!(d.call("pat", "files", &ObjectReq::Get { label: "nas".into(), key: "zz".into() }).unwrap_err(), iyakki_core_api::objectdoor::GONE);
    assert_eq!(d.call("pat", "files", &ObjectReq::Exists { label: "nas".into(), key: "zz".into() }).unwrap(), ObjectReply::Flag { yes: false });
}

#[test]
fn a_link_is_https_when_the_store_is_and_names_no_secret_key() {
    let (d, _v, _s) = rig("link", 200, "");
    d.call("pat", "files", &save("nas", "https://s3.example.com/photos")).unwrap();
    let ObjectReply::Text { text } = d.call("pat", "files", &ObjectReq::Link { label: "nas".into(), key: "a.txt".into(), secs: 3600 }).unwrap() else { panic!() };
    assert!(text.starts_with("https://s3.example.com/photos/a.txt?") && text.contains("X-Amz-Signature=") && !text.contains(SECRET), "{text}");
}
