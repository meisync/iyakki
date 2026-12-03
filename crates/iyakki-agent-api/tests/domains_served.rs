//! F-SDK-7498 (lane W4-W2, 2026-12-02, D-1202-9, test first): the domains facet can say whether the core serves it. A core without it (the quiet default) says no,
//! so a page can tell "the core did not serve this" from "there are no routes"; an implementation that answers keeps the default `true` (additive: no meaning of an
//! existing call changed). To remove: this file, `DomainsMgr::served` and the override in `NoS6B`.

use iyakki_agent_api::{DomainsMgr, NoS6B};

struct Answers;

impl DomainsMgr for Answers {}

#[test]
fn the_quiet_default_does_not_serve_domains_and_an_implementation_that_answers_does() {
    assert!(!NoS6B.served(), "a core without the facet says it does not serve it");
    assert!(Answers.served(), "a manager that does not say otherwise is served");
    assert!(NoS6B.routes().is_empty(), "the quiet list is still empty: only `served` tells the two apart");
}
