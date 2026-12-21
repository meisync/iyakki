//! `iyakki dev config provider add ... --allow-home-http` (owner decision 2026-12-17): a trusted dev computer may save a provider whose key goes
//! over plain http on the HOME network without the person pressing Allow; a public host, a computer without the switch and a missing flag are
//! all still refused, a changed URL clears the acknowledgement, and the audit line names the computer, the provider and the host (never the key).

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use iyakki_proxy::Upstream;
use iyakki_sec::policy::Role;
use serde_json::{json, Value};

use super::config::provider;
use crate::services::Services;

const KEY: &str = "sk-test-0123456789-never-printed";

fn open(tag: &str) -> (Arc<Services>, std::path::PathBuf) {
    let d = crate::testdir::short("iyakki-devhttp", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let up: Arc<dyn Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(2)));
    let svc = Services::open(&d.join("svc"), up.clone(), up).unwrap();
    svc.on_login("root", "rootpass12", true);
    (svc, d)
}

struct Run {
    out: Result<Value, String>,
    audit: Vec<(String, String)>,
}

fn add(svc: &Services, id: &str, url: &str, flag: bool, trusted: bool) -> Run {
    let lines = RefCell::new(Vec::new());
    let mut a = json!({ "action": "add", "id": id, "kind": "openai", "url": url, "key": KEY });
    if flag {
        a["allow_home_http"] = json!(true);
    }
    let out = provider(svc, &Role::Admin.template(), &a, "laptop", trusted, &|k: &str, d: &str| lines.borrow_mut().push((k.to_string(), d.to_string())));
    Run { out, audit: lines.into_inner() }
}

fn acked(svc: &Services, id: &str) -> Option<bool> {
    svc.settings.lock().unwrap().get().provider(id).map(|p| p.plain_http_ack)
}

#[test]
fn with_the_flag_a_home_network_http_provider_is_saved_with_the_acknowledgement_and_an_audit_line() {
    let (svc, d) = open("ok");
    for (i, url) in ["http://192.168.52.100:31435/api/v1", "http://10.0.0.5:8080/v1", "http://lemon.local:31435/api/v1"].into_iter().enumerate() {
        let id = format!("lemon{i}");
        let r = add(&svc, &id, url, true, true);
        r.out.unwrap_or_else(|e| panic!("{url}: {e}"));
        assert_eq!(acked(&svc, &id), Some(true), "{url}");
        let line = r.audit.iter().find(|(k, _)| k == iyakki_shared::providers::PLAIN_HTTP_AUDIT_ACTION).unwrap_or_else(|| panic!("an audit line for {url}: {:?}", r.audit));
        assert!(line.1.contains("laptop") && line.1.contains(&id), "{}", line.1);
        assert!(r.audit.iter().all(|(k, d)| !k.contains(KEY) && !d.contains(KEY)), "never the key");
    }
    let host_line = add(&svc, "lemonx", "http://192.168.52.100:31435/api/v1", true, true).audit;
    assert!(host_line[0].1.contains("192.168.52.100"), "{host_line:?}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn without_the_flag_the_same_provider_is_still_refused_and_nothing_is_saved() {
    let (svc, d) = open("noflag");
    let r = add(&svc, "lemon", "http://192.168.52.100:31435/api/v1", false, true);
    assert!(r.out.unwrap_err().contains("https://"));
    assert!(acked(&svc, "lemon").is_none() && r.audit.is_empty());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_flag_without_the_trusted_dev_computer_switch_is_refused_in_words() {
    let (svc, d) = open("untrusted");
    let r = add(&svc, "lemon", "http://192.168.52.100:31435/api/v1", true, false);
    let e = r.out.unwrap_err();
    assert!(e.contains("Trusted dev computer"), "{e}");
    assert!(acked(&svc, "lemon").is_none() && r.audit.is_empty());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_flag_never_opens_a_public_host() {
    let (svc, d) = open("public");
    for url in ["http://example.org/v1", "http://8.8.8.8:8080/v1", "http://172.32.0.1/v1", "http://192.168.1.1.example.org/v1"] {
        let r = add(&svc, "pub", url, true, true);
        assert!(r.out.unwrap_err().contains("https://"), "{url}");
        assert!(acked(&svc, "pub").is_none() && r.audit.is_empty(), "{url}");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_changed_url_clears_the_acknowledgement_and_the_flag_is_needed_again() {
    let (svc, d) = open("changed");
    add(&svc, "lemon", "http://192.168.52.100:31435/api/v1", true, true).out.unwrap();
    assert_eq!(acked(&svc, "lemon"), Some(true));
    // the same id at another address, without the flag: refused, and the saved one still holds its old acknowledgement for the old URL only
    assert!(add(&svc, "lemon", "http://192.168.52.101:31435/api/v1", false, true).out.is_err());
    assert_eq!(svc.settings.lock().unwrap().get().provider("lemon").unwrap().base_url.as_deref(), Some("http://192.168.52.100:31435/api/v1"));
    // moved to https: nothing left to acknowledge
    add(&svc, "lemon", "https://lemon.example.org/v1", true, true).out.unwrap();
    assert_eq!(acked(&svc, "lemon"), Some(false));
    // moved back to a home http address with the flag: acknowledged again, with its own audit line
    let r = add(&svc, "lemon", "http://192.168.52.102:1/v1", true, true);
    r.out.unwrap();
    assert_eq!(acked(&svc, "lemon"), Some(true));
    assert!(r.audit[0].1.contains("192.168.52.102"));
    // a plain key change by the flagless route keeps what the person or the flag granted for this very URL, and a key action with the flag works too
    let a = json!({ "action": "key", "id": "lemon", "key": KEY, "allow_home_http": true });
    provider(&svc, &Role::Admin.template(), &a, "laptop", true, &|_: &str, _: &str| {}).unwrap();
    assert_eq!(acked(&svc, "lemon"), Some(true));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn https_and_localhost_are_unchanged_and_take_no_acknowledgement() {
    let (svc, d) = open("plain");
    for (id, url, flag) in [("a", "https://api.example.org/v1", false), ("b", "https://api.example.org/v1", true), ("c", "http://localhost:11434/v1", false), ("d", "http://127.0.0.1:11434/v1", true)] {
        let r = add(&svc, id, url, flag, true);
        r.out.unwrap_or_else(|e| panic!("{url}: {e}"));
        assert_eq!(acked(&svc, id), Some(false), "{url}");
        assert!(r.audit.is_empty(), "no acknowledgement, no audit line: {url}");
    }
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_dev_client_usage_lists_the_flag() {
    assert!(super::cli::usage().contains("--allow-home-http"));
}
