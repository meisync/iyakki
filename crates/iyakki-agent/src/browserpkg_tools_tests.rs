use super::*;
use iyakki_shared::store_catalog::SourceCfg;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

fn key(n: u8) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&[n; 32])
}

/// A store in memory: url to bytes.
struct Files(BTreeMap<String, Vec<u8>>);
impl Fetch for Files {
    fn get(&self, url: &str, max: usize) -> Result<Vec<u8>, String> {
        let b = self.0.get(url).ok_or_else(|| format!("{url} answered 404"))?;
        if b.len() > max {
            return Err("too big".into());
        }
        Ok(b.clone())
    }
}

fn store(version: &str, k: u8) -> StoreSource {
    let bytes = vec![3u8; 4000];
    let m = browserpkg::Manifest { version: version.into(), size: 4000, sha256: crate::pkg::hex(&Sha256::digest(&bytes)), arch: "x86_64".into() };
    let mut f = BTreeMap::new();
    f.insert("https://store.example/browser/x86_64/manifest.json".to_string(), browserpkg::manifest_doc(&m, &key(k)).to_string().into_bytes());
    f.insert("https://store.example/browser/x86_64/webview-helper".to_string(), bytes);
    StoreSource { fetch: Arc::new(Files(f)), base: "https://store.example".into(), arch: "x86_64".into() }
}

fn data(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-bpkg-tools-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn pin(n: u8) -> String {
    crate::pkg::public_key_hex(&key(n))
}

#[test]
fn the_three_tools_exist_only_for_accounts_with_the_store_and_the_browser_and_two_of_them_always_ask() {
    let all = iyakki_sec::policy::Role::Admin.template();
    let d = defs(&all);
    let names: Vec<_> = d.iter().map(|t| (t.spec.name.as_str(), t.risk)).collect();
    assert_eq!(names, vec![("browser_package_status", Risk::Safe), ("browser_package_install", Risk::Ask), ("browser_package_remove", Risk::Ask)]);
    assert!(d.iter().all(|t| is_package_tool(&t.spec.name)));
    let mut no_store = iyakki_sec::policy::Role::Admin.template();
    no_store.apps.remove(&App::Store);
    assert!(defs(&no_store).is_empty());
    for n in ["browser_package_install", "browser_package_remove"] {
        assert!(iyakki_shared::toolpolicy::hard_ask(n, &json!({})).is_some(), "{n} always asks");
    }
}

#[test]
fn install_from_a_pinned_store_then_status_then_remove_and_nothing_without_a_pinned_store() {
    let d = data("flow");
    let s = store("2.1.0", 1);
    assert!(run("browser_package_status", &json!({}), &d, None, "x86_64").unwrap().contains("not installed"));
    let card = run("browser_package_status", &json!({"check": true}), &d, Some((&s, &pin(1))), "x86_64").unwrap();
    assert!(card.contains("2.1.0") && card.contains("network and play sound"), "{card}");
    assert!(run("browser_package_status", &json!({"check": true}), &d, None, "x86_64").unwrap().contains("pinned key"));
    assert!(run("browser_package_install", &json!({}), &d, None, "x86_64").unwrap_err().contains("pinned key"));
    assert!(run("browser_package_install", &json!({}), &d, Some((&s, &pin(2))), "x86_64").unwrap_err().contains("not signed by the store key you trust"), "another key is refused");
    assert!(browserpkg::installed_version(&d).is_none(), "a refused install leaves nothing");
    assert!(run("browser_package_install", &json!({}), &d, Some((&s, &pin(1))), "x86_64").unwrap().contains("2.1.0"));
    assert!(run("browser_package_status", &json!({}), &d, None, "x86_64").unwrap().contains("2.1.0 is installed"));
    assert!(run("browser_package_remove", &json!({}), &d, None, "x86_64").unwrap().contains("removed"));
    assert!(browserpkg::installed_helper(&d).is_none());
    assert!(run("browser_package_remove", &json!({}), &d, None, "x86_64").unwrap().contains("nothing to remove"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_missing_file_in_the_store_is_a_plain_error_and_only_a_pinned_https_source_is_used() {
    let d = data("missing");
    let mut s = store("1.0.0", 1);
    s.base = "https://other.example".into();
    assert!(run("browser_package_install", &json!({}), &d, Some((&s, &pin(1))), "x86_64").unwrap_err().contains("404"));
    let src = |loc: &str, pin: &str, on: bool| SourceCfg { id: "a".into(), name: "a".into(), kind: SourceKind::Url, location: loc.into(), enabled: on, pin: pin.into(), tls_pin: String::new() };
    let mut cfg = Config::default();
    assert!(pinned_source(&cfg).is_none());
    cfg.sources = vec![src("https://s.example/catalog.json", "", true), src("http://plain.example/catalog.json", "ab", true), src("https://off.example", "cd", false), src("https://good.example/catalog.json", "ef", true)];
    assert_eq!(pinned_source(&cfg), Some(("https://good.example".to_string(), "ef".to_string())));
    let _ = std::fs::remove_dir_all(&d);
}

/// A streaming transport in memory: url to bytes.
struct Streams(BTreeMap<String, Vec<u8>>);
impl iyakki_proxy::Streamer for Streams {
    fn open(&self, url: &str, _: &[(String, String)]) -> Result<iyakki_proxy::StreamHead, String> {
        match self.0.get(url) {
            Some(b) => Ok(iyakki_proxy::StreamHead { status: 200, headers: vec![], body: Box::new(std::io::Cursor::new(b.clone())) }),
            None => Ok(iyakki_proxy::StreamHead { status: 404, headers: vec![], body: Box::new(std::io::empty()) }),
        }
    }
}

fn streams(version: &str, k: u8) -> Arc<Streams> {
    let bytes = vec![5u8; 6000];
    let m = browserpkg::Manifest { version: version.into(), size: 6000, sha256: crate::pkg::hex(&Sha256::digest(&bytes)), arch: std::env::consts::ARCH.into() };
    let arch = std::env::consts::ARCH;
    let mut f = BTreeMap::new();
    f.insert(format!("https://store.example/browser/{arch}/manifest.json"), browserpkg::manifest_doc(&m, &key(k)).to_string().into_bytes());
    f.insert(format!("https://store.example/browser/{arch}/webview-helper"), bytes);
    Arc::new(Streams(f))
}

/// A root like a `web` image without its helper: the engine's library is there, so the one-file package is what this machine takes.
fn web_root(d: &std::path::Path) -> std::path::PathBuf {
    let root = d.join("root-of-a-web-image");
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    std::fs::write(root.join("usr/lib/libWPEWebKit-2.0.so.1"), "the image's engine").unwrap();
    root
}

const ROOM: &dyn Fn() -> u64 = &|| 10 << 30;

#[test]
fn the_stores_install_job_streams_the_package_from_the_pinned_store_and_only_from_it() {
    let d = data("job");
    let root = web_root(&d);
    let mc = Machine { data: &d, root: &root, arch: std::env::consts::ARCH, libc: "musl", free: ROOM };
    let install_with_streamer = |_d: &std::path::Path, s: Arc<Streams>| install_job(&mc, s);
    // no store pinned: a plain refusal, nothing fetched, nothing kept
    let e = install_with_streamer(&d, streams("3.0.0", 1)).unwrap_err();
    assert!(e.contains("pinned key"), "{e}");
    let mut cfg = Config::default();
    cfg.sources = vec![SourceCfg { id: "a".into(), name: "a".into(), kind: SourceKind::Url, location: "https://store.example/catalog.json".into(), enabled: true, pin: pin(1), tls_pin: String::new() }];
    std::fs::create_dir_all(d.join("store")).unwrap();
    cfg.save(&d.join("store")).unwrap();
    // a package signed by another key is refused and leaves nothing
    let mut other = Config::default();
    other.sources = vec![SourceCfg { id: "a".into(), name: "a".into(), kind: SourceKind::Url, location: "https://store.example/catalog.json".into(), enabled: true, pin: pin(2), tls_pin: String::new() }];
    other.save(&d.join("store")).unwrap();
    assert!(install_with_streamer(&d, streams("3.0.0", 1)).unwrap_err().contains("not signed by the store key you trust"));
    assert!(browserpkg::installed_version(&d).is_none());
    cfg.save(&d.join("store")).unwrap();
    assert_eq!(install_with_streamer(&d, streams("3.0.0", 1)).unwrap(), "3.0.0");
    assert_eq!(browserpkg::installed_version(&d).as_deref(), Some("3.0.0"));
    // the store answering 404 for the program is a plain error, and the installed version stays
    let mut broken = streams("3.1.0", 1);
    Arc::get_mut(&mut broken).unwrap().0.retain(|u, _| u.ends_with("manifest.json"));
    assert!(install_with_streamer(&d, broken).unwrap_err().contains("404"));
    assert_eq!(browserpkg::installed_version(&d).as_deref(), Some("3.0.0"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_cards_lines_come_from_the_pinned_store_with_the_version_and_size_or_the_plain_reason() {
    let d = data("cardlines");
    let root = web_root(&d);
    let mc = Machine { data: &d, root: &root, arch: std::env::consts::ARCH, libc: "musl", free: ROOM };
    let card_lines_with = |_d: &std::path::Path, f: Arc<dyn Fetch>| card_lines_on(&mc, f);
    // no store pinned: the reason, nothing fetched
    let none: Arc<dyn Fetch> = Arc::new(Files(BTreeMap::new()));
    assert!(card_lines_with(&d, none.clone()).unwrap_err().contains("pinned key"));
    let mut cfg = Config::default();
    cfg.sources = vec![SourceCfg { id: "s".into(), name: "s".into(), kind: SourceKind::Url, location: "https://store.example/catalog.json".into(), enabled: true, pin: pin(1), tls_pin: String::new() }];
    std::fs::create_dir_all(d.join("store")).unwrap();
    cfg.save(&d.join("store")).unwrap();
    // the store's files for this machine's architecture (the card asks for it)
    let files = |version: &str, k: u8| -> Arc<dyn Fetch> {
        let arch = std::env::consts::ARCH;
        let m = browserpkg::Manifest { version: version.into(), size: 4000, sha256: crate::pkg::hex(&Sha256::digest(vec![3u8; 4000])), arch: arch.into() };
        let mut f = BTreeMap::new();
        f.insert(format!("https://store.example/browser/{arch}/manifest.json"), browserpkg::manifest_doc(&m, &key(k)).to_string().into_bytes());
        Arc::new(Files(f))
    };
    let lines = card_lines_with(&d, files("2026.11-1", 1)).unwrap();
    assert!(lines[0].contains("2026.11-1") && lines[0].contains("1 MB"), "{lines:?}");
    // a store that does not answer, and one signed by another key: plain errors, no panic
    assert!(card_lines_with(&d, none).unwrap_err().contains("404"));
    assert!(card_lines_with(&d, files("9", 2)).unwrap_err().contains("not signed by the store key"));
    let _ = std::fs::remove_dir_all(&d);
}

// ------------------------------------------------------------------------------------------------ the engine layer (F-BROW-106)
// The same three tools on an image that has no engine library of its own: they take the whole engine (`enginelayer.rs`) from the pinned
// store. Written before the code; the first run failed against stubs.

use crate::enginelayer::{self, HELPER_REL};

/// A store with the engine layer for x86_64 (the fixture's helper is an x86_64 program).
fn layer_store(version: &str, fill: u8, k: u8) -> Arc<Streams> {
    let (doc, bytes) = enginelayer::tests::tiny_layer(version, fill, k);
    let mut f = BTreeMap::new();
    f.insert("https://store.example/browser/x86_64/engine.json".to_string(), doc.to_string().into_bytes());
    f.insert("https://store.example/browser/x86_64/engine.tar.zst".to_string(), bytes);
    Arc::new(Streams(f))
}

/// (the data volume, a root like a default image: no engine library).
fn bare_machine(tag: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let top = data(tag);
    let (dv, root) = (top.join("data"), top.join("root"));
    std::fs::create_dir_all(&dv).unwrap();
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    (top, dv, root)
}

const ROOMY: &dyn Fn() -> u64 = &|| 10 << 30;

#[test]
fn on_an_image_without_the_engine_the_three_tools_install_report_and_remove_the_whole_engine_with_audit_lines() {
    let (top, dv, root) = bare_machine("layer");
    let mc = Machine { data: &dv, root: &root, arch: "x86_64", libc: "musl", free: ROOMY };
    let layer = LayerStream { streamer: layer_store("3.0.0", 1, 1), base: "https://store.example".into(), arch: "x86_64".into() };
    let log = std::cell::RefCell::new(Vec::<(String, String)>::new());
    let audit = |e: &str, t: &str| log.borrow_mut().push((e.to_string(), t.to_string()));
    let (p1, p2) = (pin(1), pin(2));
    let good = Some((&layer as &dyn Source, p1.as_str()));
    // looking: what is there, what this image lacks, and with `check` the card of what the store offers; no audit line
    let s = run_on("browser_package_status", &json!({"check": true}), &mc, None, good, &audit).unwrap();
    assert!(s.contains("not installed") && s.contains("no web engine of its own") && s.contains("version 3.0.0") && s.contains("replaces nothing of it"), "{s}");
    assert!(log.borrow().is_empty());
    // another key: refused, nothing kept, nothing linked, the refusal is in the audit log
    let bad = Some((&layer as &dyn Source, p2.as_str()));
    assert!(run_on("browser_package_install", &json!({}), &mc, None, bad, &audit).unwrap_err().contains("not signed by the store key you trust"));
    assert!(enginelayer::installed_version(&dv).is_none() && !root.join("usr/libexec").exists());
    assert_eq!(log.borrow().last().map(|l| l.0.clone()).as_deref(), Some("browser.engine.install.refused"));
    // install: the whole engine, in use at once
    let out = run_on("browser_package_install", &json!({}), &mc, None, good, &audit).unwrap();
    assert!(out.contains("3.0.0") && out.contains("No restart is needed") && out.contains("9 files"), "{out}");
    assert!(root.join(HELPER_REL).is_file() && root.join("usr/libexec/wpe-webkit-2.0/WPEWebProcess").is_file());
    let last = log.borrow().last().cloned().unwrap();
    assert!(last.0 == "browser.engine.install" && last.1.contains("3.0.0") && last.1.contains("9 files"), "{last:?}");
    let s = run_on("browser_package_status", &json!({}), &mc, None, None, &audit).unwrap();
    assert!(s.contains("3.0.0 is installed and in use") && s.contains("software rendering"), "{s}");
    // remove: the links and the folder, with its line
    let r = run_on("browser_package_remove", &json!({}), &mc, None, None, &audit).unwrap();
    assert!(r.contains("removed") && r.contains("9 links"), "{r}");
    assert!(std::fs::symlink_metadata(root.join(HELPER_REL)).is_err() && enginelayer::installed_version(&dv).is_none());
    assert_eq!(log.borrow().last().map(|l| l.0.clone()).as_deref(), Some("browser.engine.remove"));
    assert!(run_on("browser_package_remove", &json!({}), &mc, None, None, &audit).unwrap().contains("nothing to remove"));
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn the_form_follows_the_image_and_the_store_and_the_stores_install_job_and_card_take_the_layer_on_a_bare_image() {
    let (top, dv, root) = bare_machine("form");
    assert_eq!(form_for(&root, &dv, true), Form::Layer, "no engine in the image, the store has the layer");
    assert_eq!(form_for(&root, &dv, false), Form::Helper, "a store without the layer: the helper package as before");
    // the pinned store of this machine
    let mut cfg = Config::default();
    cfg.sources = vec![SourceCfg { id: "a".into(), name: "a".into(), kind: SourceKind::Url, location: "https://store.example/catalog.json".into(), enabled: true, pin: pin(1), tls_pin: String::new() }];
    std::fs::create_dir_all(dv.join("store")).unwrap();
    cfg.save(&dv.join("store")).unwrap();
    let mc = Machine { data: &dv, root: &root, arch: "x86_64", libc: "musl", free: ROOMY };
    // the card of the Store page: the layer's lines (read through the small-file transport)
    let (doc, _) = enginelayer::tests::tiny_layer("3.0.0", 1, 1);
    let mut small = BTreeMap::new();
    small.insert("https://store.example/browser/x86_64/engine.json".to_string(), doc.to_string().into_bytes());
    let lines = card_lines_on(&mc, Arc::new(Files(small))).unwrap();
    assert!(lines[0].contains("version 3.0.0") && lines.iter().any(|l| l.contains("replaces nothing of it")), "{lines:?}");
    // the Store's install job: the layer, linked; its line says what it is
    let line = install_job(&mc, layer_store("3.0.0", 1, 1)).unwrap();
    assert!(line.contains("3.0.0") && line.contains("the whole engine"), "{line}");
    assert!(root.join(HELPER_REL).is_file() && browserpkg::installed_version(&dv).is_none());
    // an image that carries the engine libraries itself keeps taking the one-file helper package, even when the store has the layer too
    let (top2, dv2, root2) = bare_machine("form2");
    std::fs::write(root2.join("usr/lib/libWPEWebKit-2.0.so.1"), "the image's engine").unwrap();
    assert_eq!(form_for(&root2, &dv2, true), Form::Helper);
    std::fs::create_dir_all(dv2.join("store")).unwrap();
    cfg.save(&dv2.join("store")).unwrap();
    let mut both = BTreeMap::new();
    let (doc, bytes) = enginelayer::tests::tiny_layer("3.0.0", 1, 1);
    both.insert("https://store.example/browser/x86_64/engine.json".to_string(), doc.to_string().into_bytes());
    both.insert("https://store.example/browser/x86_64/engine.tar.zst".to_string(), bytes);
    let helper = vec![5u8; 6000];
    let hm = browserpkg::Manifest { version: "2.0.0".into(), size: 6000, sha256: crate::pkg::hex(&Sha256::digest(&helper)), arch: "x86_64".into() };
    both.insert("https://store.example/browser/x86_64/manifest.json".to_string(), browserpkg::manifest_doc(&hm, &key(1)).to_string().into_bytes());
    both.insert("https://store.example/browser/x86_64/webview-helper".to_string(), helper);
    let mc2 = Machine { data: &dv2, root: &root2, arch: "x86_64", libc: "musl", free: ROOMY };
    assert_eq!(install_job(&mc2, Arc::new(Streams(both))).unwrap(), "2.0.0");
    assert!(browserpkg::installed_version(&dv2).is_some() && enginelayer::installed_version(&dv2).is_none());
    let _ = std::fs::remove_dir_all(&top);
    let _ = std::fs::remove_dir_all(&top2);
}

/// KI-16402: the one-file package is only the helper program; on an image without the engine's libraries it could never start. Such an
/// image takes the whole engine or nothing: when the pinned store has no whole engine for it, the install is refused with the reason
/// (by the Store's job, the card and the chat tool), and nothing is kept.
#[test]
fn an_image_without_the_engine_refuses_the_one_file_package_when_the_store_has_no_whole_engine() {
    let (top, dv, root) = bare_machine("nolayer");
    let mut cfg = Config::default();
    cfg.sources = vec![SourceCfg { id: "a".into(), name: "a".into(), kind: SourceKind::Url, location: "https://store.example/catalog.json".into(), enabled: true, pin: pin(1), tls_pin: String::new() }];
    std::fs::create_dir_all(dv.join("store")).unwrap();
    cfg.save(&dv.join("store")).unwrap();
    let arch = std::env::consts::ARCH;
    let mc = Machine { data: &dv, root: &root, arch, libc: "musl", free: ROOMY };
    let wants = |e: &str| assert!(e.contains("no web engine of its own") && e.contains("cannot work") && e.contains("engine.json"), "{e}");
    // the Store's job: the store has the helper package alone
    wants(&install_job(&mc, streams("3.0.0", 1)).unwrap_err());
    assert!(browserpkg::installed_version(&dv).is_none() && enginelayer::installed_version(&dv).is_none());
    // the card says the same instead of offering what cannot work
    let m = browserpkg::Manifest { version: "3.0.0".into(), size: 4000, sha256: crate::pkg::hex(&Sha256::digest(vec![3u8; 4000])), arch: arch.into() };
    let mut small = BTreeMap::new();
    small.insert(format!("https://store.example/browser/{arch}/manifest.json"), browserpkg::manifest_doc(&m, &key(1)).to_string().into_bytes());
    wants(&card_lines_on(&mc, Arc::new(Files(small))).unwrap_err());
    // the chat tool: refused, with its line in the audit log; the status says what the image lacks
    let helper = StreamSource { streamer: streams("3.0.0", 1), base: "https://store.example".into(), arch: arch.into() };
    let layer = LayerStream { streamer: streams("3.0.0", 1), base: "https://store.example".into(), arch: arch.into() };
    let log = std::cell::RefCell::new(Vec::<String>::new());
    let audit = |e: &str, _t: &str| log.borrow_mut().push(e.to_string());
    let p1 = pin(1);
    let both = (Some((&helper as &dyn Source, p1.as_str())), Some((&layer as &dyn Source, p1.as_str())));
    wants(&run_on("browser_package_install", &json!({}), &mc, both.0, both.1, &audit).unwrap_err());
    assert_eq!(log.borrow().as_slice(), ["browser.engine.install.refused"]);
    assert!(browserpkg::installed_version(&dv).is_none());
    let s = run_on("browser_package_status", &json!({"check": true}), &mc, both.0, both.1, &audit).unwrap();
    assert!(s.contains("no web engine of its own") && s.contains("could not be read"), "{s}");
    // with no pinned store at all the tool says that, and still installs nothing
    assert!(run_on("browser_package_install", &json!({}), &mc, None, None, &audit).unwrap_err().contains("pinned key"));
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn a_store_source_carries_its_tls_pin_and_http_is_still_refused_for_the_engine() {
    let mut cfg = Config::default();
    let id = cfg.add_pinned_tls("LAN", "https://store.lan:8443/catalog.json", &pin(1), &"ab".repeat(32)).unwrap();
    let (base, p, tls) = pinned_source_tls(&cfg).unwrap();
    assert_eq!((base.as_str(), p.as_str(), tls.as_deref()), ("https://store.lan:8443", pin(1).as_str(), Some("ab".repeat(32).as_str())));
    assert_eq!(pinned_source(&cfg), Some((base, p)), "the old accessor is unchanged");
    cfg.set_tls_pin(&id, "").unwrap();
    assert_eq!(pinned_source_tls(&cfg).unwrap().2, None, "a store behind a public certificate has no pin");
    let mut http = Config::default();
    http.add_pinned_tls("LAN", "http://store.lan/catalog.json", &pin(1), &"ab".repeat(32)).unwrap();
    assert!(pinned_source_tls(&http).is_none() && pinned_source(&http).is_none(), "http stays refused for the engine, pin or not");
}

#[test]
fn the_engine_is_streamed_through_the_pinned_certificate_only() {
    use crate::store::tls_pin_tests::start;
    use iyakki_proxy::Streamer as _;
    let (a, b) = (start("eng-a"), start("eng-b"));
    let plain: Arc<dyn iyakki_proxy::Streamer> = iyakki_proxy::https::download_streamer();
    let hp = |u: &crate::store::tls_pin_tests::Up| format!("127.0.0.1:{}", u.port);
    // the public check alone refuses a certificate no public authority signs
    assert!(plain.open(&a.catalog(), &[]).is_err());
    let ok = PinnedStreamer { inner: plain.clone(), host_port: hp(&a), fp: a.fp.clone() };
    assert_eq!(ok.open(&a.catalog(), &[]).unwrap().status, 200, "the pinned certificate is accepted");
    // another server (another certificate) at a pinned address is refused in plain words, and nothing of its body is read
    let moved = PinnedStreamer { inner: plain, host_port: hp(&b), fp: a.fp.clone() };
    let e = moved.open(&b.catalog(), &[]).err().expect("refused");
    assert_eq!(e, iyakki_shared::store_catalog::TLS_CHANGED);
}
