//! The core's post-quantum status and switch (F-PQ-03) and the audit of accepted connections (F-PQ-04) over the shared provider crate: what a person sees
//! and changes, who may change it, and what is written down (endpoint and group names only).
use super::*;
use iyakki_core_api::pqsec::PqSecurity;
use std::sync::{Arc, Mutex};

type Lines = Arc<Mutex<Vec<(String, String, String)>>>;

fn policies() -> Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> {
    Arc::new(|u: &str| match u {
        "root" => Some(iyakki_sec::policy::Role::Admin.template()),
        "gus" => Some(iyakki_sec::policy::Role::Guest.template()),
        _ => None,
    })
}

fn pq() -> (AgentPq, Lines) {
    let lines: Lines = Default::default();
    let l2 = lines.clone();
    let audit: Arc<dyn iyakki_core_api::AuditSink> = Arc::new(Sink(l2));
    (AgentPq::new(Some(policies()), audit), lines)
}

struct Sink(Lines);
impl iyakki_core_api::AuditSink for Sink {
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
}

#[test]
fn the_status_lists_the_core_endpoints_with_plain_labels_from_the_start() {
    let (p, _) = pq();
    let st = p.status("gus").unwrap();
    for (name, label) in [("webservice", "Web service"), ("remote", "Remote access"), ("link", "Connector"), ("cloudlisten", "Domains and cloud routes")] {
        let e = st.iter().find(|e| e.endpoint == name).unwrap_or_else(|| panic!("{name} is listed before any connection"));
        assert_eq!(e.label, label);
        assert!(e.hybrid_offer, "on by default");
    }
    let names: Vec<&str> = st.iter().map(|e| e.endpoint.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}

#[test]
fn an_administrator_switches_one_endpoint_and_the_audit_names_it_only() {
    let (p, lines) = pq();
    iyakki_tlsprov::register_endpoint("pqreal-a");
    p.set("root", "pqreal-a", false).unwrap();
    assert!(!iyakki_tlsprov::hybrid_on("pqreal-a"));
    assert!(!p.status("root").unwrap().iter().find(|e| e.endpoint == "pqreal-a").unwrap().hybrid_offer);
    p.set("root", "pqreal-a", true).unwrap();
    assert!(iyakki_tlsprov::hybrid_on("pqreal-a"));
    let l = lines.lock().unwrap().clone();
    assert_eq!(l, [("root".into(), "pq_set".into(), "pqreal-a off".into()), ("root".into(), "pq_set".into(), "pqreal-a on".into())]);
}

#[test]
fn a_guest_an_unknown_account_and_an_unknown_endpoint_change_nothing() {
    let (p, lines) = pq();
    iyakki_tlsprov::register_endpoint("pqreal-b");
    assert!(p.set("gus", "pqreal-b", false).unwrap_err().contains("administrator"));
    assert!(p.set("nobody", "pqreal-b", false).unwrap_err().contains("administrator"));
    assert!(iyakki_tlsprov::hybrid_on("pqreal-b"));
    assert!(p.set("root", "no-such-endpoint-xyz", false).unwrap_err().contains("no endpoint"));
    assert!(iyakki_tlsprov::stat("no-such-endpoint-xyz").is_none(), "a typo does not create an endpoint");
    let l = lines.lock().unwrap().clone();
    assert!(l.iter().all(|(_, e, d)| e == "pq_set_refused" && !d.contains("pqreal-b off")), "{l:?}");
    assert_eq!(l.len(), 3);
}

#[test]
fn without_a_policy_source_the_switch_is_refused() {
    let p = AgentPq::new(None, Arc::new(Sink(Default::default())));
    assert!(p.status("root").is_ok());
    assert!(p.set("root", "webservice", false).unwrap_err().contains("administrator"));
}

#[test]
fn an_accepted_connection_becomes_one_tls_group_audit_line_by_names_only() {
    let (p, lines) = pq();
    p.install_audit_sink();
    let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(ck.key_pair.serialize_der()).unwrap();
    let srv = Arc::new(iyakki_tlsprov::server_config_builder("pqreal-sink").with_no_client_auth().with_single_cert(vec![ck.cert.der().clone()], key).unwrap());
    let cli = iyakki_tlsprov::testing::pinned_client(iyakki_tlsprov::provider(), ck.cert.der().clone());
    let (_c, s) = iyakki_tlsprov::testing::handshake(srv, cli, "localhost");
    iyakki_tlsprov::note_server("pqreal-sink", &s);
    let l = lines.lock().unwrap().clone();
    assert!(l.iter().any(|(u, e, d)| u == "system" && e == "tls.group" && d == "endpoint=pqreal-sink group=X25519MLKEM768 hybrid=yes"), "{l:?}");
    iyakki_tlsprov::clear_audit_sink();
}
