//! The signed pairing offer the instance makes (F-MOB-07): written test first.
use super::mobile_offer::*;
use iyakki_mobile_pair::offer;
use iyakki_shared::clientlink as cl;
use std::os::unix::fs::PermissionsExt;

const NOW: i64 = 1_800_000_000;
const PIN: &str = "AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89";

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-mobile-offer-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn urls() -> Vec<String> {
    vec!["https://kitchen-ab12.local:8443".into(), "https://192.168.1.20:8443".into(), "https://10.8.0.1:8443".into()]
}

#[test]
fn an_offer_is_signed_by_the_instances_own_kept_key_and_its_token_is_the_one_time_link_token() {
    let d = dir("make");
    let m = make(&d, "ann", NOW, "Kitchen computer", &urls(), Some(PIN), &[]).unwrap();
    let checked = offer::from_scan(m.signed.as_slice()).unwrap();
    assert_eq!(checked.accept(NOW as u64 + 5, None), Ok(()));
    assert_eq!(checked.seconds_left(NOW as u64), 600);
    // the token inside the offer is a real one-time token of the client link: it enrols once
    let token = checked.token_hex();
    assert_eq!(cl::redeem_token(&d, &token, NOW + 5), Ok("ann".to_string()));
    assert_eq!(cl::redeem_token(&d, &token, NOW + 6), Err(cl::TokenError::Used));
    // the link is the signed bytes in a fragment; the words carry the first digits of key and fingerprint, never the token
    assert!(m.link.starts_with("https://kitchen-ab12.local:8443/connect/m#"));
    assert!(m.words.contains(&m.key_start) && m.words.contains("AB:CD:EF:01"), "{}", m.words);
    assert!(!m.words.contains(&token) && !m.link.contains(&token) && !format!("{m:?}").contains(&token));
}

#[test]
fn the_key_is_made_once_kept_private_and_the_same_key_signs_the_next_offer() {
    let d = dir("key");
    let a = make(&d, "ann", NOW, "Kitchen", &urls(), Some(PIN), &[]).unwrap();
    let b = make(&d, "ann", NOW + 1, "Kitchen", &urls(), Some(PIN), &[]).unwrap();
    assert_eq!(a.key_start, b.key_start);
    let file = d.join("client/offer.key");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    // a phone that knows the key refuses an offer with another one
    let other = dir("key2");
    let c = make(&other, "ann", NOW, "Kitchen", &urls(), Some(PIN), &[]).unwrap();
    let known = offer::from_scan(a.signed.as_slice()).unwrap();
    let foreign = offer::from_scan(c.signed.as_slice()).unwrap();
    assert_eq!(foreign.accept(NOW as u64, Some(&known.signer)), Err(offer::OfferError::KeyChanged));
}

#[test]
fn addresses_are_marked_direct_or_through_the_vpn_and_a_bad_one_is_left_out_not_fatal() {
    let d = dir("addrs");
    let mut u = urls();
    u.push("https://[fe80::1]:8443".into());
    u.push("http://plain.local:80".into());
    let m = make(&d, "ann", NOW, "Kitchen", &u, Some(PIN), &["10.8.0.".to_string()]).unwrap();
    let c = offer::from_scan(m.signed.as_slice()).unwrap();
    let inst = c.to_instance();
    assert_eq!(inst.vpn, vec!["10.8.0.1:8443".to_string()]);
    assert_eq!(inst.direct, vec!["kitchen-ab12.local:8443".to_string(), "192.168.1.20:8443".to_string()]);
}

#[test]
fn without_a_certificate_or_an_address_nothing_is_made_and_no_token_is_spent() {
    let d = dir("refuse");
    assert!(make(&d, "ann", NOW, "Kitchen", &urls(), None, &[]).unwrap_err().contains("certificate"));
    assert!(make(&d, "ann", NOW, "Kitchen", &[], Some(PIN), &[]).unwrap_err().contains("address"));
    assert!(make(&d, "ann", NOW, "Kitchen", &urls(), Some("not a fingerprint"), &[]).unwrap_err().contains("certificate"));
    assert_eq!(cl::open_list(&d, NOW).len(), 0);
}

#[test]
fn a_long_name_is_cut_to_what_an_offer_carries_and_the_list_and_cancel_follow_the_open_links() {
    let d = dir("list");
    let m = make(&d, "ann", NOW, "A very long name for a kitchen computer indeed", &urls(), Some(PIN), &[]).unwrap();
    let c = offer::from_scan(m.signed.as_slice()).unwrap();
    assert!(c.to_instance().name.len() <= offer::NAME_MAX);
    let l = list(&d, NOW + 10);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].seconds_left, 590);
    assert_eq!(l[0].by, "ann");
    assert!(!l[0].id.is_empty() && l[0].id == m.id);
    assert_eq!(cancel(&d, &m.id, NOW + 11), Ok(true));
    assert_eq!(cancel(&d, &m.id, NOW + 11), Ok(false));
    assert!(list(&d, NOW + 12).is_empty());
    assert_eq!(cl::redeem_token(&d, &c.token_hex(), NOW + 12), Err(cl::TokenError::Unknown));
}
