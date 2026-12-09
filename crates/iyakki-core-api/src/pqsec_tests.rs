//! Tests of the post-quantum status facet (F-PQ-03): the wording, the quiet default and the in-memory fake the Settings page and the chat tools use.
use super::*;

fn ep(name: &str, offer: bool) -> PqEndpoint {
    PqEndpoint { endpoint: name.into(), label: label_of(name), hybrid_offer: offer, accepted: 0, hybrid: 0, classical: 0, downgrades: 0, last_group: None }
}

#[test]
fn the_line_says_on_or_off_in_words_and_names_a_fallback() {
    assert_eq!(ep("relay", true).line(), "Relay: Post-quantum key exchange: on");
    assert_eq!(ep("remote", false).line(), "Remote access: Post-quantum key exchange: off");
    let mut e = ep("link", true);
    e.downgrades = 2;
    assert_eq!(e.line(), "Connector: Post-quantum key exchange: on (the other side did not offer it on 2 connections)");
    e.downgrades = 1;
    assert!(e.line().ends_with("on 1 connection)"), "{}", e.line());
}

#[test]
fn known_endpoints_have_plain_labels_and_an_unknown_one_keeps_its_name() {
    assert_eq!(label_of("webservice"), "Web service");
    assert_eq!(label_of("cloudlisten"), "Domains and cloud routes");
    assert_eq!(label_of("something-new"), "something-new");
}

#[test]
fn a_core_without_the_facet_says_so_and_changes_nothing() {
    assert_eq!(NoPq.status("alice"), Err(NO_PQ.to_string()));
    assert_eq!(NoPq.set("alice", "relay", false), Err(NO_PQ.to_string()));
}

#[test]
fn the_fake_lists_endpoints_sorted_and_the_switch_is_for_administrators_only() {
    let f = FakePq::new(&["remote", "link", "relay"]);
    let names: Vec<String> = f.status("alice").unwrap().into_iter().map(|e| e.endpoint).collect();
    assert_eq!(names, ["link", "relay", "remote"]);
    assert!(f.status("alice").unwrap().iter().all(|e| e.hybrid_offer), "on by default");
    assert!(f.set("bob", "relay", false).unwrap_err().contains("administrator"));
    assert!(f.status("alice").unwrap().iter().all(|e| e.hybrid_offer), "a refused change changes nothing");
    f.set("admin", "relay", false).unwrap();
    let st = f.status("admin").unwrap();
    assert!(!st.iter().find(|e| e.endpoint == "relay").unwrap().hybrid_offer);
    assert!(st.iter().filter(|e| e.endpoint != "relay").all(|e| e.hybrid_offer));
    assert!(f.set("admin", "nothing", true).unwrap_err().contains("no endpoint"));
    assert_eq!(f.audit(), ["pq_set_refused bob", "pq_set relay off"], "names only, no address");
}
