//! The TLS pin of a store source (F-STORE-TLS-1): what is kept per source, how an address maps to `host:port`, the card line.

use super::*;

const FP: &str = "AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89";
const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn the_tls_pin_is_kept_with_its_source_and_survives_a_save_and_a_load() {
    let root = iyakki_testkit::TestRoot::new("tlspin");
    let dir = root.path().to_path_buf();
    let mut c = Config::default();
    let id = c.add_pinned_tls("LAN", "https://store.lan:8443/catalog.json", KEY, FP).unwrap();
    let plain = c.add_pinned("Public", "https://store.example.org/catalog.json", KEY).unwrap();
    c.save(&dir).unwrap();
    let back = Config::load(&dir);
    let s = back.sources.iter().find(|s| s.id == id).unwrap();
    assert_eq!(s.tls_pin, FP.replace(':', "").to_ascii_lowercase(), "kept as 64 lower-case hex digits");
    assert!(back.sources.iter().find(|s| s.id == plain).unwrap().tls_pin.is_empty(), "a store behind a public certificate needs no pin");
    assert_eq!(back.tls_pins(), vec![("store.lan:8443".to_string(), s.tls_pin.clone())]);
}

#[test]
fn a_bad_fingerprint_is_refused_and_a_disabled_source_pins_nothing() {
    let mut c = Config::default();
    assert!(c.add_pinned_tls("LAN", "https://store.lan/catalog.json", KEY, "not a fingerprint").unwrap_err().contains("64 hexadecimal"));
    assert!(c.sources.is_empty(), "nothing is added when the pin is bad");
    let id = c.add_pinned_tls("LAN", "https://store.lan/catalog.json", KEY, FP).unwrap();
    c.sources.iter_mut().find(|s| s.id == id).unwrap().enabled = false;
    assert!(c.tls_pins().is_empty());
    c.sources.iter_mut().find(|s| s.id == id).unwrap().enabled = true;
    c.set_tls_pin(&id, "").unwrap();
    assert!(c.tls_pins().is_empty(), "an empty text clears the pin");
    assert!(c.set_tls_pin("nope", FP).is_err());
}

#[test]
fn an_address_maps_to_host_and_port_and_only_https_counts() {
    assert_eq!(host_port("https://Store.LAN/catalog.json").as_deref(), Some("store.lan:443"));
    assert_eq!(host_port("https://10.0.0.5:8443/a/b?x=1").as_deref(), Some("10.0.0.5:8443"));
    assert_eq!(host_port("https://user@host.lan:9/x").as_deref(), Some("host.lan:9"));
    assert_eq!(host_port("http://store.lan/catalog.json"), None, "plain http is never pinned, it is refused for the engine");
    assert_eq!(host_port("/mnt/usb/store"), None);
}

#[test]
fn the_card_line_says_who_the_certificate_is_for_until_when_and_its_fingerprint() {
    let f = CertFacts { sha256: FP.replace(':', "").to_ascii_lowercase(), subject: "CN=store.lan".into(), not_after: "2027-03-01".into() };
    let l = f.card_line();
    assert!(l.contains("CN=store.lan") && l.contains("2027-03-01") && l.contains("ABCD EF01 2345 6789"), "{l}");
    assert!(l.contains("no public authority"), "it says why a second check is asked: {l}");
}
