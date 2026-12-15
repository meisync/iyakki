//! F-MOB-07a (test first): the core's facet that makes a signed pairing offer for the Settings page: only an administrator, only while client connections are on,
//! the same signed offer the chat tool makes, and what crosses is the link, the first digits of the key and of the certificate and the minutes (never the token
//! on its own).

use super::*;
use iyakki_agent_api::DevModeFacet;
use iyakki_sec::policy::Role;

const PIN: &str = "AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89";

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-offer-facet-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn urls() -> Vec<String> {
    vec!["https://kitchen-ab12.local:8443".into(), "https://192.168.1.20:8443".into()]
}

#[test]
fn an_administrator_gets_the_link_and_the_first_digits_of_the_key_and_the_certificate() {
    let d = dir("ok");
    iyakki_shared::clientlink::set_enabled(&d, true).unwrap();
    let (link, key, fp, minutes) = offer_parts(&d, "ann", 1_800_000_000, &urls(), Some(PIN)).unwrap();
    assert!(link.starts_with("https://kitchen-ab12.local:8443/connect/m#"), "{link}");
    assert_eq!(key.len(), 9, "two groups of four: {key}");
    assert_eq!(fp, "abcd ef01");
    assert_eq!(minutes, 10);
}

#[test]
fn without_a_certificate_an_address_or_with_client_connections_off_nothing_is_made() {
    let d = dir("off");
    assert!(offer_parts(&d, "ann", 1_800_000_000, &urls(), Some(PIN)).unwrap_err().contains("off"));
    iyakki_shared::clientlink::set_enabled(&d, true).unwrap();
    assert!(offer_parts(&d, "ann", 1_800_000_000, &urls(), None).is_err());
    assert!(offer_parts(&d, "ann", 1_800_000_000, &[], Some(PIN)).is_err());
    assert!(iyakki_shared::clientlink::list_devices(&d).is_empty());
}

#[test]
fn the_facet_refuses_an_account_that_is_not_an_administrator() {
    let d = dir("who");
    iyakki_shared::clientlink::set_enabled(&d, true).unwrap();
    let user = Role::User.template();
    assert!(RealDevMode.mobile_offer(&d, &user, "bob", &urls()).unwrap_err().contains("administrator"));
    let admin = Role::Admin.template();
    // an administrator on a computer with no certificate yet is told so in words
    assert!(RealDevMode.mobile_offer(&d, &admin, "ann", &urls()).unwrap_err().contains("certificate"));
}
