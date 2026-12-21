//! A store behind a certificate no public authority signs (F-STORE-TLS-1): a real store server on 127.0.0.1 over HTTPS with a self-signed
//! certificate (port 0, a private identity made in a temporary folder). The public check refuses it; the Add card shows its fingerprint
//! next to the catalog key's; the person's yes pins both; a different certificate later is refused in plain words.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::json;

use super::catalog::fixtures::FakeFetch;
use super::catalog::{CertFacts, Fetch, HttpFetch, TLS_CHANGED};
use super::install::tests::{admin, fx, user};
use super::server::{Config, StoreServer};
use crate::pkg::{new_signing_key, signing_key_hex};

pub(crate) struct Up {
    pub(crate) port: u16,
    stop: Arc<AtomicBool>,
    dir: std::path::PathBuf,
    /// SHA-256 of the certificate, 64 lower-case hex digits.
    pub(crate) fp: String,
    pub(crate) key: String,
}

impl Drop for Up {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Up {
    pub(crate) fn url(&self) -> String {
        format!("https://127.0.0.1:{}/", self.port)
    }
    pub(crate) fn catalog(&self) -> String {
        format!("https://127.0.0.1:{}/catalog.json", self.port)
    }
}

pub(crate) fn start(tag: &str) -> Up {
    let dir = crate::testdir::short("tlspin", tag);
    std::fs::create_dir_all(&dir).unwrap();
    let id = crate::webservice::tls::self_signed(&dir.join("tls"), &["127.0.0.1".to_string()]).unwrap();
    let mut cfg = Config::new(&dir.join("store"));
    cfg.reads_per_min = 10_000;
    let srv = Arc::new(StoreServer::open(cfg, &signing_key_hex(&new_signing_key().unwrap())).unwrap());
    let key = srv.catalog_key();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let (s2, cfg2) = (stop.clone(), id.config.clone());
    std::thread::spawn(move || super::server_http::serve_tls(srv, l, s2, cfg2));
    Up { port, stop, fp: id.fingerprint.replace(':', "").to_ascii_lowercase(), key, dir }
}

/// The real transport with the public roots only.
fn public() -> HttpFetch {
    HttpFetch(Arc::new(iyakki_proxy::https::UreqUpstream::default()))
}

#[test]
fn a_store_behind_a_private_certificate_is_refused_by_the_public_check_then_pinned_then_a_different_certificate_is_refused() {
    let (a, b) = (start("a"), start("b"));
    let f = fx("tlspin");
    let fetch = public();
    // 1. the public roots do not sign it: the plain fetch is refused
    assert!(fetch.get(&a.catalog(), 1 << 20).is_err(), "no public authority signs this certificate");
    // 2. the Add card: the catalog is read over the certificate the server shows, which is shown as a second line
    let probe = f.store.probe_private(&fetch, &a.url()).unwrap();
    assert_eq!(probe.key, a.key, "the catalog key is read through the certificate");
    let tls = probe.tls.clone().expect("the certificate is shown");
    assert_eq!(tls.sha256, a.fp);
    assert!(!tls.subject.is_empty() && tls.not_after.len() == 10, "{tls:?}");
    // nothing is saved by looking
    assert!(f.store.config().sources.is_empty());
    // a person who is not an administrator pins nothing; a wrong key fingerprint pins nothing
    assert!(f.store.pin_probed(&user("bob"), "LAN", &probe, &probe.fingerprint).is_err());
    assert!(f.store.pin_probed(&admin(), "LAN", &probe, "0000").is_err());
    assert!(f.store.config().sources.is_empty());
    // 3. the yes pins BOTH, per source
    let id = f.store.pin_probed(&admin(), "LAN", &probe, &probe.fingerprint).unwrap();
    let cfg = f.store.config();
    let s = cfg.sources.iter().find(|s| s.id == id).unwrap();
    assert_eq!((s.pin.as_str(), s.tls_pin.as_str()), (a.key.as_str(), a.fp.as_str()));
    // the refresh now reads the store through the pin (the transport is still the public one)
    let r = f.store.refresh(&f.svc, &fetch);
    assert!(r.errors.is_empty() && r.loaded.len() == 1, "{:?}", r.errors);
    // 4. the same address now shows another certificate (a swapped server): refused in plain words, nothing is replaced
    let mut c = f.store.config();
    c.sources[0].location = b.catalog();
    c.save(f.store.dir()).unwrap();
    let r = f.store.refresh(&f.svc, &fetch);
    assert!(r.loaded.iter().all(|l| matches!(&l.origin, super::catalog::Origin::Remote { cached_at: Some(_), .. })), "nothing new is taken from a certificate the person did not trust (only the cached copy stays)");
    assert!(r.loaded.iter().all(|l| l.check.warnings.iter().any(|w| w.contains(TLS_CHANGED))), "the cached copy says why it could not be refreshed: {:?}", r.loaded.iter().map(|l| &l.check.warnings).collect::<Vec<_>>());
    // with no cached copy the plain refusal is the error itself
    let _ = std::fs::remove_dir_all(f.store.dir().join("cache"));
    let r = f.store.refresh(&f.svc, &fetch);
    assert!(r.loaded.is_empty() && r.errors.iter().any(|e| e.1.contains(TLS_CHANGED)), "{:?}", r.errors);
    assert_eq!(f.store.config().sources[0].tls_pin, a.fp, "a refusal never replaces the pin");
    // the transport itself says the same when asked for the old certificate at the other server
    assert!(fetch.get_pinned(&b.catalog(), 1 << 20, &a.fp).unwrap_err().contains("changed"), "a different certificate");
    assert!(fetch.get_pinned(&b.catalog(), 1 << 20, &b.fp).is_ok());
}

#[test]
fn a_store_behind_a_public_certificate_needs_no_pin_and_shows_no_certificate_line() {
    let f = fx("tlspin-public");
    let (srv, d) = {
        let d = crate::testdir::short("tlspub", "x");
        let mut cfg = Config::new(&d.join("data"));
        cfg.admin_token_hash = Some(super::server::hash_token("admin-token-for-tests-0123456789"));
        (Arc::new(StoreServer::open(cfg, &signing_key_hex(&new_signing_key().unwrap())).unwrap()), d)
    };
    let fetch = FakeFetch::default();
    let body = srv.handle(&super::server::Req { method: "GET".into(), path: "/catalog.json".into(), query: Default::default(), headers: Default::default(), body: vec![] }, "1.1.1.1").body;
    fetch.put("https://store.example.org/catalog.json", &body);
    let probe = f.store.probe_private(&fetch, "https://store.example.org/").unwrap();
    assert_eq!(probe.tls, None);
    let id = f.store.pin_probed(&admin(), "Team", &probe, &probe.fingerprint).unwrap();
    assert!(f.store.config().sources.iter().find(|s| s.id == id).unwrap().tls_pin.is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_tls_pin_tool_asks_names_the_fingerprint_and_pins_only_what_the_server_shows() {
    let a = start("tool");
    let f = fx("tlspin-tool");
    let probe = f.store.probe_private(&public(), &a.url()).unwrap();
    // a store whose key is pinned but whose certificate pin is empty (an older entry), or a changed one
    let id = f.store.pin_probed(&admin(), "LAN", &probe, &probe.fingerprint).unwrap();
    let mut c = f.store.config();
    c.set_tls_pin(&id, &"0".repeat(64)).unwrap();
    c.save(f.store.dir()).unwrap();
    let p = iyakki_sec::policy::Role::Admin.template();
    let d = super::tools::defs(&p);
    let t = d.iter().find(|t| t.spec.name == "store_tls_pin_set").expect("the tool exists");
    assert_eq!(t.risk, crate::agent::Risk::Ask);
    assert!(t.spec.description.len() < 330, "descriptions stay short: {}", t.spec.description.len());
    assert!(crate::agent::hard_ask("store_tls_pin_set", &json!({})).is_some(), "it decides who is believed, so Auto never runs it");
    let line = super::tools::describe(&f.svc, &p, "root", "store_tls_pin_set", &json!({"id": id, "fingerprint": a.fp})).unwrap();
    assert!(line.contains("PIN") && line.to_ascii_uppercase().contains(&a.fp[..8].to_ascii_uppercase()), "{line}");
    // the settings read says which stores are checked by a pin
    let text = super::tools_manage::call("store_settings", &json!({}), &f.svc, &p, "root").unwrap();
    assert!(text.contains("certificate pinned"), "{text}");
    // the fingerprint the person approved must be the one the server shows now
    let wrong = super::tools::call("store_tls_pin_set", &json!({"id": id, "fingerprint": "ab".repeat(32)}), &f.svc, &p, "root").unwrap_err();
    assert!(wrong.contains("not the certificate"), "{wrong}");
    assert_eq!(f.store.config().sources[0].tls_pin, "0".repeat(64), "nothing changed");
    // without a fingerprint it only says what the server shows
    let shown = super::tools::call("store_tls_pin_set", &json!({"id": id}), &f.svc, &p, "root").unwrap();
    assert!(shown.to_ascii_uppercase().contains(&a.fp[..8].to_ascii_uppercase()) && shown.contains("Nothing was changed"), "{shown}");
    let ok = super::tools::call("store_tls_pin_set", &json!({"id": id, "fingerprint": a.fp}), &f.svc, &p, "root").unwrap();
    assert!(ok.contains("pinned"), "{ok}");
    assert_eq!(f.store.config().sources[0].tls_pin, a.fp);
    // a person who is not an administrator is refused in words
    let u = iyakki_sec::policy::Role::User.template();
    let _ = CertFacts::default();
    assert!(super::tools::call("store_tls_pin_set", &json!({"id": id, "fingerprint": a.fp}), &f.svc, &u, "bob").is_err());
}

/// A transport whose public check refuses the certificate, which shows a certificate, and whose read through it fails for its own reason.
struct Scripted {
    shows: Result<CertFacts, String>,
    pinned: Result<Vec<u8>, String>,
}

impl Fetch for Scripted {
    fn get(&self, _url: &str, _max: usize) -> Result<Vec<u8>, String> {
        Err("could not reach 192.0.2.7:8443: invalid peer certificate: UnknownIssuer".into())
    }
    fn peer_cert(&self, _url: &str) -> Result<CertFacts, String> {
        self.shows.clone()
    }
    fn get_pinned(&self, _url: &str, _max: usize, _fp: &str) -> Result<Vec<u8>, String> {
        self.pinned.clone()
    }
}

/// KI-16421: the probe returned the FIRST error (`UnknownIssuer`) when the read through the shown certificate failed for another reason, so the person was
/// told the certificate was unknown when the read had failed on something else.
#[test]
fn a_failed_read_through_the_shown_certificate_is_named_not_hidden_behind_the_first_error() {
    let f = fx("tlspin-second");
    let facts = CertFacts { sha256: "ab".repeat(32), subject: "192.0.2.7".into(), not_after: "2027-01-01".into() };
    let e = f.store.probe_private(&Scripted { shows: Ok(facts.clone()), pinned: Err("peer closed connection without sending TLS close_notify".into()) }, "https://192.0.2.7:8443/").unwrap_err();
    assert!(e.contains("close_notify"), "the real failure is named: {e}");
    assert!(e.contains("UnknownIssuer"), "the first error is kept for context: {e}");
    let e = f.store.probe_private(&Scripted { shows: Err("192.0.2.7:8443: connection reset".into()), pinned: Ok(Vec::new()) }, "https://192.0.2.7:8443/").unwrap_err();
    assert!(e.contains("connection reset"), "{e}");
}
