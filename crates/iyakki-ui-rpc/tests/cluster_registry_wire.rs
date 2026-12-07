//! The pure parts of the served cluster registry (KI-1097 `cluster_registry`): the cap and the plain form of the cluster ids the screen sends,
//! and the entry as it crosses the socket. Uncompiled when written.

use iyakki_shared::clusters::ClusterEntry;
use iyakki_ui_rpc::served_cluster_registry::{clean_ids, MAX_IDS, MAX_ID_CHARS};

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn clean_ids_keeps_plain_ids_in_order() {
    assert_eq!(clean_ids(&s(&["local", "gpu-box", "lab_2"])), s(&["local", "gpu-box", "lab_2"]));
}

#[test]
fn clean_ids_caps_the_count() {
    let many: Vec<String> = (0..MAX_IDS + 10).map(|i| format!("c{i}")).collect();
    let got = clean_ids(&many);
    assert_eq!(got.len(), MAX_IDS);
    assert_eq!(got[0], "c0");
}

#[test]
fn clean_ids_drops_empty_long_and_odd_ids() {
    let long = "a".repeat(MAX_ID_CHARS + 1);
    let ok = "b".repeat(MAX_ID_CHARS);
    let got = clean_ids(&[String::new(), long, "../etc".into(), "a b".into(), "x;y".into(), ok.clone()]);
    assert_eq!(got, vec![ok]);
}

#[test]
fn clean_ids_drops_repeats() {
    assert_eq!(clean_ids(&s(&["a", "a", "b", "a"])), s(&["a", "b"]));
}

#[test]
fn an_entry_crosses_the_wire_unchanged() {
    let e = ClusterEntry { id: "gpu-box".into(), name: "GPU box".into(), context: "ctx".into(), visible_to_users: false, created_at: 7, ..ClusterEntry::default() };
    let v = serde_json::to_value(&e).unwrap();
    assert_eq!(serde_json::from_value::<ClusterEntry>(v).unwrap(), e);
}
