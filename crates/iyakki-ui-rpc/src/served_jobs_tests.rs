//! Unit tests for the job helpers: the wait a plan asks for, the lost store report, and the wire form of an applied plan (the reveal
//! values never cross the socket).

use super::*;
use iyakki_shared::devcluster::Source;
use iyakki_shared::platform_types::{Reveal, UrlInfo};
use iyakki_shared::privatemanage::Why as StoreWhy;
use zeroize::Zeroizing;

#[test]
fn a_wait_takes_its_tries_and_its_pause_in_milliseconds() {
    let w = wait_of((3, 250));
    assert_eq!(w.tries, 3);
    assert_eq!(w.pause, Duration::from_millis(250));
}

#[test]
fn a_lost_report_is_a_broken_store_with_the_cluster_down_and_the_reason() {
    let cluster = ClusterRef { name: "k".to_string(), kubeconfig: String::new(), context: String::new(), server: String::new(), source: Source::Project };
    let r = lost_report(&cluster, "ns1", "api down");
    assert_eq!(r.namespace, "ns1");
    assert_eq!(r.cluster.name, "k");
    match r.state {
        StoreState::Broken { why, reason } => {
            assert!(matches!(why, StoreWhy::ClusterDown));
            assert_eq!(reason, "api down");
        }
        _ => panic!("a lost report is a broken store"),
    }
}

#[test]
fn an_applied_plan_crosses_the_socket_with_labels_and_no_secret_values() {
    let applied = Applied {
        done: vec!["step one".to_string()],
        urls: Vec::<UrlInfo>::new(),
        reveal: vec![Reveal { label: "Password".to_string(), vault: "db.pass".to_string(), value: Zeroizing::new("hunter2".to_string()) }],
        ready: true,
        how_to_use: "open it".to_string(),
        instance: "iyakki-1".to_string(),
    };
    let wire = WApplied::from(applied);
    assert_eq!(wire.done, vec!["step one".to_string()]);
    assert_eq!(wire.reveal, vec![("Password".to_string(), "db.pass".to_string())]);
    assert!(wire.ready);
    assert_eq!(wire.instance, "iyakki-1");
}

#[test]
fn an_applied_plan_read_back_from_the_wire_has_empty_secret_values() {
    let wire = WApplied { done: Vec::new(), urls: Vec::new(), reveal: vec![("Password".to_string(), "db.pass".to_string())], ready: false, how_to_use: String::new(), instance: String::new() };
    let applied = Applied::from(wire);
    assert_eq!(applied.reveal.len(), 1);
    assert_eq!(applied.reveal[0].label, "Password");
    assert_eq!(applied.reveal[0].vault, "db.pass");
    assert!(applied.reveal[0].value.is_empty());
}
