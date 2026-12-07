use super::*;
use crate::layerrecord::{LayerFile, LayerRecord, Via, SCHEMA};
use serde_json::json;
use std::collections::BTreeMap;

fn tmp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-layerhistory-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("layer-history.jsonl")
}

fn vr(version: &str, commit: &str) -> VerRef {
    VerRef { version: version.into(), commit: commit.into(), sha256: format!("{commit:0<64}") }
}

fn changed(at: u64, layer: &str, from: &str, to: &str) -> LayerEvent {
    let mut e = LayerEvent::new(at, "laptop", Kind::Changed, layer, "patch");
    e.from = Some(vr("0.1.0-alpha.14", from));
    e.to = Some(vr("0.1.0-alpha.14", to));
    e.patch = Some("push-apps-core-a".into());
    e
}

fn record(layer: &str, commit: &str, via: Via) -> LayerRecord {
    LayerRecord {
        layer: layer.into(),
        version: "0.1.0-alpha.14".into(),
        commit: commit.into(),
        commit_full: format!("{commit}{}", "0".repeat(33)),
        tree_clean: true,
        profile: "release".into(),
        target: "x86_64-unknown-linux-musl".into(),
        built: 1,
        host_class: "build-amd".into(),
        sha256: format!("{commit:0<64}"),
        provides: BTreeMap::new(),
        requires: BTreeMap::new(),
        via,
        previous: None,
        extra: BTreeMap::new(),
    }
}

#[test]
fn events_are_appended_in_order_under_one_header_and_read_back() {
    let p = tmp("order");
    append(&p, &Entry::Known(changed(10, "core", "1a2b3c4", "9d8c7b6"))).unwrap();
    append(&p, &Entry::Known(changed(20, "core", "9d8c7b6", "5e5e5e5"))).unwrap();
    let text = std::fs::read_to_string(&p).unwrap();
    assert_eq!(text.lines().count(), 3, "a header and two events: {text}");
    assert!(text.lines().next().unwrap().contains("layer-events"));
    let got = read(&p).unwrap();
    assert_eq!(known(&got).iter().map(|e| e.at).collect::<Vec<_>>(), vec![10, 20]);
}

#[test]
fn an_unknown_kind_and_an_unknown_field_are_kept_and_written_back() {
    let p = tmp("unknown");
    std::fs::write(&p, format!("{}\n{}\n{}\n", r#"{"ledger":"layer-events","v":"1.0"}"#, r#"{"at":5,"by":"x","v":"1.1","kind":"quarantined","layer":"core","note":"a newer kind"}"#, r#"{"at":6,"by":"laptop","v":"1.0","kind":"changed","layer":"ui","via":"patch","future_field":{"a":1}}"#)).unwrap();
    let got = read(&p).unwrap();
    assert!(matches!(got[0], Entry::Unknown(_)));
    let Entry::Known(k) = &got[1] else { panic!() };
    assert_eq!(k.extra.get("future_field"), Some(&json!({"a": 1})));
    append(&p, &Entry::Known(changed(7, "core", "a", "b"))).unwrap();
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains("\"quarantined\"") && text.contains("\"future_field\""), "{text}");
    assert!(describe(&got, 100)[1].contains("another kind of change (quarantined)"));
}

#[test]
fn a_torn_last_line_is_skipped_and_cut_off_by_the_next_append() {
    let p = tmp("torn");
    append(&p, &Entry::Known(changed(10, "core", "a", "b"))).unwrap();
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(br#"{"at":11,"by":"lap"#).unwrap();
    assert_eq!(known(&read(&p).unwrap()).len(), 1);
    append(&p, &Entry::Known(changed(12, "core", "b", "c"))).unwrap();
    let got = read(&p).unwrap();
    assert_eq!(known(&got).iter().map(|e| e.at).collect::<Vec<_>>(), vec![10, 12]);
}

#[test]
fn a_damaged_middle_line_is_an_error_naming_the_line() {
    let p = tmp("damaged");
    std::fs::write(&p, "{\"ledger\":\"layer-events\",\"v\":\"1.0\"}\nnot json\n{\"at\":1,\"by\":\"x\",\"v\":\"1.0\",\"kind\":\"changed\",\"layer\":\"core\",\"via\":\"image\"}\n").unwrap();
    let e = read(&p).unwrap_err().to_string();
    assert!(e.contains("line 2"), "{e}");
}

#[test]
fn a_newer_major_version_is_refused_in_words_and_nothing_is_appended() {
    let p = tmp("newer");
    std::fs::write(&p, "{\"ledger\":\"layer-events\",\"v\":\"2.0\"}\n").unwrap();
    let e = read(&p).unwrap_err().to_string();
    assert!(e.contains("newer major version"), "{e}");
    assert!(append(&p, &Entry::Known(changed(1, "core", "a", "b"))).is_err());
    assert_eq!(std::fs::read_to_string(&p).unwrap().lines().count(), 1);
}

#[test]
fn a_description_names_who_what_how_and_why_a_check_was_overridden_newest_first() {
    let mut a = changed(1_000, "core", "1a2b3c4", "9d8c7b6");
    a.overridden = vec!["different profile or tree: core is built from commit 9d8c7b6 with profile device".into()];
    a.reason = Some("testing on the Lenovo".into());
    let b = changed(5_000, "ui", "1a2b3c4", "5e5e5e5");
    let lines = describe(&[Entry::Known(a), Entry::Known(b)], 10_000);
    assert!(lines[0].contains("ui changed from 0.1.0-alpha.14 @ 1a2b3c4 to 0.1.0-alpha.14 @ 5e5e5e5") && lines[0].contains("by laptop") && lines[0].contains("via patch push-apps-core-a"), "{}", lines[0]);
    assert!(lines[1].contains("check overridden") && lines[1].contains("testing on the Lenovo") && lines[1].contains("2 h ago"), "{}", lines[1]);
}

#[test]
fn the_first_sight_of_an_image_records_every_layer_and_the_same_image_again_records_nothing() {
    let f = LayerFile { schema: SCHEMA, layers: vec![record("base", "1a2b3c4", Via::Image), record("core", "1a2b3c4", Via::Image)], extra: BTreeMap::new() };
    let first = observe_image(&[], &f, 50);
    assert_eq!(first.len(), 2);
    assert!(first.iter().all(|e| e.from.is_none() && e.via == "image" && e.by == "image"));
    let entries: Vec<Entry> = first.into_iter().map(Entry::Known).collect();
    assert!(observe_image(&entries, &f, 60).is_empty());
}

#[test]
fn a_new_image_records_only_the_layers_that_changed_from_the_record_the_history_ended_on() {
    let old = LayerFile { schema: SCHEMA, layers: vec![record("base", "1a2b3c4", Via::Image), record("core", "1a2b3c4", Via::Image)], extra: BTreeMap::new() };
    let entries: Vec<Entry> = observe_image(&[], &old, 50).into_iter().map(Entry::Known).collect();
    let new = LayerFile { schema: SCHEMA, layers: vec![record("base", "1a2b3c4", Via::Image), record("core", "7777777", Via::Image)], extra: BTreeMap::new() };
    let ev = observe_image(&entries, &new, 99);
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].layer, "core");
    assert_eq!(ev[0].from.as_ref().unwrap().commit, "1a2b3c4");
    assert_eq!(ev[0].to.as_ref().unwrap().commit, "7777777");
}

#[test]
fn a_record_made_by_a_patch_is_not_an_image_change() {
    let f = LayerFile { schema: SCHEMA, layers: vec![record("core", "9d8c7b6", Via::Patch { name: "fix".into() })], extra: BTreeMap::new() };
    assert!(observe_image(&[], &f, 1).is_empty());
}
