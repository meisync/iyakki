//! F-MOB-07 (test first): Settings, Remote access, Connect a client shows a SIGNED pairing offer (experimental) beside the plain one-time link: a row that exists
//! only where the core can make one, a dialog with the code and the link, and the first digits of the signing key and of the certificate beside the code so the
//! person can compare them on the phone. The audit says that an offer was made, never what it holds. Runs over the in-memory port.

use super::kit_tests::*;
use crate::ports::*;
use crate::remote::{RemotePanel, Section, KEYWORDS_CONNECT};
use iyakki_ui_sdk::event::UiKey;
use std::rc::Rc;

type H = iyakki_ui_sdk::host::Host<PanelApp<RemotePanel>>;

fn page(m: &MemRemote) -> H {
    let mut h = host(RemotePanel::new(Rc::new(m.clone()), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    h.record();
    h
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

#[test]
fn the_row_is_there_only_where_the_core_can_make_an_offer() {
    let m = MemRemote::new();
    let mut h = page(&m);
    assert!(action_of(&h.record(), "New signed offer").is_none(), "an older core: no row");
    let m = MemRemote::new();
    m.enable_offers();
    let mut h = page(&m);
    let l = h.record();
    assert!(action_of(&l, "New signed offer").is_some(), "{:?}", names(&l));
    assert!(has_text(&l, "EXPERIMENTAL") || l.texts().iter().any(|t| t.contains("EXPERIMENTAL")), "{:?}", l.texts());
}

#[test]
fn an_offer_opens_a_dialog_with_the_code_the_link_and_the_first_digits_of_the_key_and_the_certificate() {
    let m = MemRemote::new();
    m.enable_offers();
    let mut h = page(&m);
    tap(&mut h, "New signed offer");
    assert!(h.app.p.link_dialog_open());
    let l = h.record();
    let all = l.texts().join(" ");
    for want in ["Key starts 3fa9 c1d2", "Certificate starts 9b2e 44aa", "Compare these first digits on the phone", "iyakki://offer#"] {
        assert!(all.contains(want), "{want}: {:?}", l.texts());
    }
    assert!(names(&l).iter().any(|n| n.contains("QR code")), "{:?}", names(&l));
    assert!(action_of(&l, "Copy link").is_some() && action_of(&l, "Close").is_some());
    assert!(status(&h).contains("signed offer"), "{}", status(&h));
}

#[test]
fn the_audit_says_an_offer_was_made_and_never_what_it_holds() {
    let m = MemRemote::new();
    m.enable_offers();
    let mut h = page(&m);
    tap(&mut h, "New signed offer");
    let log = m.audit_log();
    assert_eq!(log.last().map(|(a, _)| a.as_str()), Some("settings.mobile_offer"));
    assert!(!log.iter().any(|(_, d)| d.contains("iyakki://") || d.contains("3fa9") || d.contains("9b2e")), "{log:?}");
}

#[test]
fn esc_closes_the_offer_dialog_and_a_refusal_of_the_port_is_said_in_its_own_words() {
    let m = MemRemote::new();
    m.enable_offers();
    let mut h = page(&m);
    tap(&mut h, "New signed offer");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.link_dialog_open());
    m.refuse_offers("Client connections are off: switch them on in Settings, Remote access, first.");
    tap(&mut h, "New signed offer");
    assert!(!h.app.p.link_dialog_open());
    assert!(status(&h).contains("Client connections are off"), "{}", status(&h));
}
