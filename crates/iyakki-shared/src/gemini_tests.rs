//! KI-24900: the Test of Google Gemini says in words why there is no key: the vault is locked, no key is stored, or the key is turned off.
use super::*;
use crate::vault::LocalVault;
use iyakki_proxy::{Upstream, UpstreamResponse};
use std::sync::Arc;

struct Never;
impl Upstream for Never {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        panic!("nothing may be sent without a key")
    }
}

struct Google;
impl Upstream for Google {
    fn request(&self, _: &str, _: &str, h: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        assert!(h.iter().any(|(k, v)| k == "x-goog-api-key" && v == "AIzaSyFAKE-KEY-0123456789abcdef"));
        Ok(UpstreamResponse { status: 200, body: br#"{"candidates":[{"content":{"parts":[{"text":"OK"}]}}]}"#.to_vec() })
    }
}

fn vault(tag: &str) -> (iyakki_testkit::TestRoot, LocalVault) {
    let d = iyakki_testkit::TestRoot::new(&format!("gemtest-{tag}"));
    let v = LocalVault::create(&d.join("s.afv"), "user:root", "pass-phrase-1").unwrap();
    (d, v)
}

fn why(s: &Secrets) -> String {
    ping("gemini-2.5-flash", KEY_REF, Tier::Free, s, &Never).unwrap_err()
}

#[test]
fn the_test_says_locked_not_stored_or_turned_off_in_its_own_words() {
    // no vault at all in this process (a program that is not the core): locked, and where to look
    let e = why(&Secrets::new(None, Arc::new(Never)));
    assert!(e.contains("locked") && e.contains("Sign in"), "{e}");
    // an open vault without the key: not stored
    let (_d, v) = vault("empty");
    let e = why(&Secrets::new(Some(v), Arc::new(Never)));
    assert!(e.contains("No Gemini key is stored") && !e.contains("locked"), "{e}");
    // a key that is turned off
    let (_d, mut v) = vault("off");
    v.set(KEY_NAME, "AIzaSyFAKE-KEY-0123456789abcdef").unwrap();
    v.set_enabled(KEY_NAME, false).unwrap();
    let e = why(&Secrets::new(Some(v), Arc::new(Never)));
    assert!(e.contains("turned off"), "{e}");
    // an open vault with the key: the request goes, with the key in the header
    let (_d, mut v) = vault("ok");
    v.set(KEY_NAME, "AIzaSyFAKE-KEY-0123456789abcdef").unwrap();
    assert_eq!(ping("gemini-2.5-flash", KEY_REF, Tier::Free, &Secrets::new(Some(v), Arc::new(Never)), &Google).unwrap(), "OK");
}

#[test]
fn a_402_names_the_status_the_missing_credit_and_the_settings_page_and_keeps_googles_whole_sentence() {
    let said = "Your prepayment credits are depleted. Please go to AI Studio at https://aistudio.google.com/projects to manage your project and billing. Adding funds can also be done from the account page.";
    let body = format!("{{\"error\":{{\"message\":\"{said}\"}}}}");
    let t = explain(402, body.as_bytes(), "AIza-not-a-real-key-123456", Tier::Free);
    assert!(t.contains("402") && t.contains("no credit") && t.contains("Settings -> Models"), "{t}");
    assert!(t.contains("account page"), "Google's sentence is kept up to 300 characters: {t}");
    assert!(!t.contains("AIza-not-a-real-key"));
}
