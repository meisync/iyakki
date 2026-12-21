//! The assistant's domain tools: the list is free, every change asks every time (also in Auto mode), the firewall opening is its own
//! call with its own card, and no certificate or key text passes through the assistant.

use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::agent::{hard_ask, Risk, Tools};
use crate::domains::domains_tests_support::{free_port, rig, Rig};

fn tools(r: &Rig) -> DomainTools {
    DomainTools::new(Arc::new(crate::assign::tests_support::NoTools), r.mgr.clone())
}

#[test]
fn the_list_is_free_and_every_change_asks_every_time_with_no_standing_grant() {
    let r = rig("t-ask");
    let t = tools(&r);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk);
    assert_eq!(risk("domains_list"), Some(Risk::Safe));
    for n in WRITE_TOOLS {
        assert_eq!(risk(n), Some(Risk::Ask), "{n}");
        assert!(hard_ask(n, &json!({})).is_some(), "{n} is on the hard-ask list: Auto mode asks too");
        assert!(t.grant_blocker(n, &json!({})).is_some(), "{n} cannot be allowed for the session");
        assert!(!t.pre_approved(n) && !t.approved_always(n));
    }
    assert!(hard_ask("domains_list", &json!({})).is_none());
    assert_eq!(crate::toolblock::group_of("domain_route_add"), crate::toolblock::Group::Network);
}

#[test]
fn a_route_is_added_by_chat_with_the_checkers_words_and_a_card_that_says_what_it_does() {
    let r = rig("t-add");
    let t = tools(&r);
    let args = json!({"host": "store.local", "port": 30580});
    let card = t.preview("domain_route_add", &args).unwrap();
    assert!(card.contains("store.local/") && card.contains("port 30580 on this device") && card.contains("does not open the firewall") && card.contains("announced on the local network"), "{card}");
    assert!(t.refusal("domain_route_add", &args).is_none());
    let out = t.call("domain_route_add", &args).unwrap();
    assert!(out.contains("The listener is off"), "{out}");
    assert_eq!(r.mgr.routes().len(), 1);
    // the engine's own messages come back
    assert!(t.refusal("domain_route_add", &json!({"host": "nohost", "port": 80})).unwrap().contains("is not a host name"));
    assert!(t.refusal("domain_route_add", &json!({"host": "a.local"})).unwrap().contains("either port"));
    assert!(t.refusal("domain_route_add", &json!({"host": "a.local", "port": 80, "scheme": "https"})).unwrap().contains("needs a certificate"));
    assert!(t.refusal("domain_route_add", &json!({"host": "a.local", "port": 80, "scheme": "https", "certificate": "ghost"})).unwrap().contains("no certificate called"));
    assert!(t.refusal("domain_route_add", &json!({"host": "a.local", "port": 80, "certificate": "x"})).unwrap().contains("belongs to an https route"));
    // certificate or key text is refused and never echoed
    let secret = json!({"host": "a.local", "port": 80, "scheme": "https", "certificate": "-----BEGIN PRIVATE KEY-----\nSECRETBYTES"});
    let e = t.refusal("domain_route_add", &secret).unwrap();
    assert!(e.contains("Never send keys") && !e.contains("SECRETBYTES"), "{e}");
    // a trial certificate is made only when the person approved the call
    let https = json!({"host": "tls.local", "port": 30580, "scheme": "https", "certificate": "trial"});
    assert!(t.preview("domain_route_add", &https).unwrap().contains("self-signed trial certificate"));
    assert!(r.store.map.lock().unwrap().is_empty(), "a card (preview) makes nothing");
    t.call("domain_route_add", &https).unwrap();
    assert!(r.store.map.lock().unwrap().contains_key("domain.tls-local-chain"));
    // a cluster service by NAMESPACE/NAME
    t.call("domain_route_add", &json!({"host": "web.local", "service": "shop/web", "service_port": 3000})).unwrap();
    assert_eq!(r.mgr.namespace_of(&r.mgr.route("web.local", "/").unwrap()).as_deref(), Some("shop"));
    // an SSH tunnel and a VPN peer by chat; a public address, two targets at once and a bad id are refused with the reason
    t.call("domain_route_add", &json!({"host": "intra.local", "ssh_tunnel": "t2"})).unwrap();
    t.call("domain_route_add", &json!({"host": "vpn.local", "peer": "10.8.0.4", "peer_port": 8080})).unwrap();
    assert!(t.refusal("domain_route_add", &json!({"host": "pub.local", "peer": "8.8.8.8", "peer_port": 80})).unwrap().contains("not a private address"));
    assert!(t.refusal("domain_route_add", &json!({"host": "b.local", "ssh_tunnel": "t2", "port": 80})).unwrap().contains("exactly one target"));
    assert!(t.refusal("domain_route_add", &json!({"host": "b.local", "ssh_tunnel": "../x"})).unwrap().contains("not an SSH tunnel id"));
    assert!(t.refusal("domain_route_add", &json!({"host": "b.local", "peer": "10.8.0.4"})).unwrap().contains("peer_port"));
    let l = t.call("domains_list", &json!({})).unwrap();
    assert!(l.contains("intra.local/ -> SSH tunnel t2") && l.contains("vpn.local/ -> VPN peer 10.8.0.4:8080"), "{l}");
    assert!(l.contains("store.local/ -> port 30580 on this device") && l.contains("tls.local/") && l.contains("certificate: valid for") && l.contains("found in the cluster: iyakki-store/iyakki-store-nodeport port 8080 (NodePort 30580"), "{l}");
    assert!(!l.contains("BEGIN") && !l.contains("kube-dns"), "{l}");
    // removing
    assert!(t.preview("domain_route_remove", &json!({"host": "store.local"})).unwrap().contains("certificates stay in the vault"));
    t.call("domain_route_remove", &json!({"host": "store.local"})).unwrap();
    assert!(t.refusal("domain_route_remove", &json!({"host": "store.local"})).unwrap().contains("there is no route"));
}

#[test]
fn switching_the_listener_on_and_opening_the_firewall_are_two_calls_with_two_cards() {
    let r = rig("t-listen");
    let t = tools(&r);
    let (http, https) = (free_port(), free_port());
    let both = json!({"enabled": true, "open_firewall": true, "http_port": http, "https_port": https});
    assert!(t.refusal("domains_listener_set", &both).unwrap().contains("two steps"));
    assert!(t.refusal("domains_listener_set", &json!({"open_firewall": true})).unwrap().contains("switch it on first"));
    assert!(t.refusal("domains_listener_set", &json!({})).unwrap().contains("nothing to change"));
    let on = json!({"enabled": true, "http_port": http, "https_port": https});
    let c1 = t.preview("domains_listener_set", &on).unwrap();
    assert!(c1.contains("ON") && c1.contains("127.0.0.1") && !c1.contains("FIREWALL"), "{c1}");
    t.call("domains_listener_set", &on).unwrap();
    assert!(r.mgr.status().enabled);
    let open = json!({"open_firewall": true, "expires_hours": 3});
    let c2 = t.preview("domains_listener_set", &open).unwrap();
    assert!(c2.contains("FIREWALL") && c2.contains("LOCAL NETWORK") && c2.contains("3 hour") && c2.contains(&http.to_string()) && c2.contains("never the internet"), "{c2}");
    t.call("domains_listener_set", &open).unwrap();
    assert!(r.mgr.settings().firewall);
    // the standard ports show on the card as such, and the approval flag is the model's statement the card carries
    let std = t.preview("domains_listener_set", &json!({"http_port": 80, "https_port": 443, "standard_ports": true})).unwrap();
    assert!(std.contains("below 1024"), "{std}");
    t.call("domains_listener_set", &json!({"enabled": false})).unwrap();
    assert!(!r.mgr.settings().firewall && !r.mgr.status().running);
}

#[test]
fn the_certificate_choice_is_reached_from_the_same_tools_generate_or_load_and_asks_every_time() {
    let r = rig("t-cert");
    let t = tools(&r);
    let defs = t.defs();
    for n in ["domain_cert_generate", "domain_cert_load"] {
        assert_eq!(defs.iter().find(|d| d.spec.name == n).map(|d| d.risk), Some(Risk::Ask), "{n}");
        assert!(hard_ask(n, &json!({})).is_some() && t.grant_blocker(n, &json!({})).is_some(), "{n}");
        assert_eq!(crate::toolblock::group_of(n), crate::toolblock::Group::Network);
    }
    // generate: the card names the covered names, the validity and that browsers warn; nothing is made by a card
    let g = json!({"name": "lab", "hosts": ["store.local", "192.168.1.20"], "days": 90});
    let card = t.preview("domain_cert_generate", &g).unwrap();
    assert!(card.contains("store.local, 192.168.1.20") && card.contains("90 days") && card.contains("self-signed") && card.contains("warn") && card.contains("vault"), "{card}");
    assert!(r.store.map.lock().unwrap().is_empty());
    assert!(t.refusal("domain_cert_generate", &json!({"name": "lab", "hosts": []})).unwrap().contains("hosts"));
    assert!(t.refusal("domain_cert_generate", &json!({"name": "lab", "hosts": ["a.local"], "days": 5000})).unwrap().contains("1 to 825"));
    let out = t.call("domain_cert_generate", &g).unwrap();
    assert!(out.contains("lab") && out.contains("SHA-256") && out.contains("domain_route_add"), "{out}");
    let key = r.store.map.lock().unwrap().get("domain.lab-key").cloned().unwrap();
    let marker = key.lines().nth(2).unwrap_or("zz").to_string();
    assert!(!out.contains(&marker) && !out.contains("PRIVATE KEY"));
    // the list shows the fingerprint, and an https route can use the named certificate
    let l = t.call("domains_list", &json!({})).unwrap();
    assert!(l.contains("certificate lab") && l.contains("SHA-256"), "{l}");
    t.call("domain_route_add", &json!({"host": "store.local", "service": "shop/web", "service_port": 3000, "scheme": "https", "certificate": "lab"})).unwrap();
    assert!(r.mgr.route("store.local", "/").unwrap().cert.is_some());
    // load: the person's files by path; certificate text is refused, the card names the files and never the key
    let e = t.refusal("domain_cert_load", &json!({"name": "mine", "host": "a.local", "chain_file": "-----BEGIN CERTIFICATE-----\nAAA", "key_file": "/k.pem"})).unwrap();
    assert!(e.contains("Never send keys") && !e.contains("AAA"), "{e}");
    let d = crate::domains::domains_tests_support::tmp("t-cert-files");
    let (chain, ckey) = crate::cloudroute::self_signed_at("a.local", crate::domains::domains_tests_support::NOW).unwrap();
    let (c, k) = (d.join("c.pem"), d.join("k.pem"));
    std::fs::write(&c, &chain).unwrap();
    std::fs::write(&k, &ckey).unwrap();
    let a = json!({"name": "mine", "host": "a.local", "chain_file": c.to_str().unwrap(), "key_file": k.to_str().unwrap()});
    let card = t.preview("domain_cert_load", &a).unwrap();
    assert!(card.contains("c.pem") && card.contains("k.pem") && card.contains("a.local") && !card.contains(ckey.lines().nth(2).unwrap_or("zz")), "{card}");
    let ok = t.call("domain_cert_load", &a).unwrap();
    assert!(ok.contains("mine") && ok.contains("SHA-256"), "{ok}");
    assert!(r.store.map.lock().unwrap().contains_key("domain.mine-key"));
    let bad = json!({"name": "x", "host": "a.local", "chain_file": c.to_str().unwrap(), "key_file": "/nonexistent/k.pem"});
    assert!(t.call("domain_cert_load", &bad).unwrap_err().contains("could not read"));
}

/// KI-48314 (HP 2026-12-19): a route for rtc-demo.iyakki.test with a certificate that covers rtc.iyakki.test only was accepted without a word.
#[test]
fn an_https_route_with_a_certificate_that_does_not_cover_the_host_is_refused_in_words_and_the_card_names_the_certificate() {
    let r = rig("t-cert-cover");
    let t = tools(&r);
    t.call("domain_cert_generate", &json!({"name": "rtc-gen", "hosts": ["rtc.iyakki.test"], "days": 30})).unwrap();
    let wrong = json!({"host": "rtc-demo.iyakki.test", "service": "shop/web", "service_port": 80, "scheme": "https", "certificate": "rtc-gen"});
    let why = t.refusal("domain_route_add", &wrong).expect("refused before any card");
    assert!(why.contains("rtc-gen") && why.contains("covers rtc.iyakki.test") && why.contains("not rtc-demo.iyakki.test") && why.contains("domain_cert_generate"), "{why}");
    assert!(t.call("domain_route_add", &wrong).is_err() && r.mgr.route("rtc-demo.iyakki.test", "/").is_none(), "nothing was added");
    // the covered host passes, and the card names the certificate and what it covers
    let right = json!({"host": "rtc.iyakki.test", "service": "shop/web", "service_port": 80, "scheme": "https", "certificate": "rtc-gen"});
    assert!(t.refusal("domain_route_add", &right).is_none());
    let card = t.preview("domain_route_add", &right).unwrap();
    assert!(card.contains("certificate \"rtc-gen\"") && card.contains("covers rtc.iyakki.test"), "{card}");
    // a wildcard covers one more label, not two, and not the bare zone
    assert!(super::cert_name_covers("*.iyakki.test", "a.iyakki.test") && !super::cert_name_covers("*.iyakki.test", "a.b.iyakki.test") && !super::cert_name_covers("*.iyakki.test", "iyakki.test"));
}
