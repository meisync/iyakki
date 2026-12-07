use super::*;
use iyakki_core_api::Core;
use iyakki_proxy::{Upstream, UpstreamResponse};

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

fn svc(tag: &str) -> Arc<Services> {
    let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-openaddr-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap()
}

/// F-SDK-3904: the core asks on a card, gives the address back only after a yes, and its audit holds names only.
#[test]
fn the_core_asks_on_a_card_opens_only_after_a_yes_and_logs_the_host_and_never_the_path() {
    let a = AgentOpenAddress::new(svc("log"));
    let card = a.ask("pat", "widgets", "https://example.org/reset?token=SECRET123#frag").unwrap();
    assert!(card.words.contains("widgets") && card.words.contains("example.org"), "{}", card.words);
    assert!(a.answer("sam", &card.id, true).is_err(), "another account cannot answer");
    assert_eq!(a.answer("pat", &card.id, true).unwrap().as_deref(), Some("https://example.org/reset?token=SECRET123#frag"));
    assert!(a.answer("pat", &card.id, true).is_err(), "one use");
    let no = a.ask("pat", "widgets", "https://example.org/x").unwrap();
    assert_eq!(a.answer("pat", &no.id, false).unwrap(), None);
    assert!(a.ask("pat", "widgets", "javascript:alert(1)").is_err());
    assert!(a.ask("pat", "widgets", "file:///etc/passwd").is_err());
    let log = a.audit();
    assert!(log.iter().any(|l| l == "ask widgets: example.org") && log.iter().any(|l| l == "allow example.org") && log.iter().any(|l| l == "deny") && log.iter().filter(|l| l.starts_with("refuse widgets")).count() == 2, "{log:?}");
    assert!(log.iter().all(|l| !l.contains("SECRET123") && !l.contains("/reset") && !l.contains("javascript") && !l.contains("passwd")), "no path, query or refused text in the audit: {log:?}");
}

/// The real core handle gives the facet, not the quiet default.
#[test]
fn the_real_core_handle_serves_open_address() {
    let core = crate::corehandle::AgentCore::new(svc("core"));
    let card = core.open_address().ask("pat", "widgets", "https://example.org/").expect("the real core serves it");
    assert_eq!(core.open_address().answer("pat", &card.id, false).unwrap(), None);
}
