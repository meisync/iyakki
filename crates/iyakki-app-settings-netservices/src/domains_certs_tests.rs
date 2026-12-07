//! F-SDK-7498 (lane W9, test first): the Domains form reads the certificate list for "How it is served". A call that failed is "the core did not answer"
//! and is not the same as "none": nothing is saved with a guessed list. An empty answer is "none": the route is saved with no certificate.

use super::kit_tests::*;
use crate::domains::DomainsPanel;
use crate::ports::*;

type H = iyakki_ui_sdk::host::Host<PanelApp<DomainsPanel>>;

/// The steps of one route: the host, the send-to choice, the port, the scheme, the certificate (the same as the page's own test helper).
fn steps(host: &'static str, send: usize, port: &'static str, scheme: usize, cert: usize) -> Vec<F> {
    vec![F::T(host), F::S, F::C(send), F::T(port), F::S, F::C(scheme), F::C(cert), F::S, F::S]
}

#[test]
fn a_failed_certificate_list_is_said_as_the_core_not_answering_and_nothing_is_saved() {
    let m = MemDomains::new();
    let mut h: H = host(DomainsPanel::new(Box::new(m.clone())), TALL);
    let before = m.routes().len();
    m.set_certs_fail(true);
    key(&mut h, 'a');
    fill(&mut h, &steps("docs.example.org", 0, "8081", 0, 0));
    assert_eq!(m.routes().len(), before, "nothing is saved while the list is unknown");
    let l = h.record();
    assert!(has_text(&l, "the core did not answer"), "{:?}", l.texts());
}

#[test]
fn an_empty_certificate_list_is_none_and_the_route_is_saved_without_one() {
    let m = MemDomains::new();
    let mut h: H = host(DomainsPanel::new(Box::new(m.clone())), TALL);
    let before = m.routes().len();
    m.set_certs_fail(false);
    key(&mut h, 'a');
    fill(&mut h, &steps("docs.example.org", 0, "8081", 0, 0));
    assert_eq!(m.routes().len(), before + 1, "an empty answer is none, so the route is saved");
    let l = h.record();
    assert!(!has_text(&l, "the core did not answer"));
}
