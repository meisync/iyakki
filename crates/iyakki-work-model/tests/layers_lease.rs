//! F-FLEET-40: the master records the layer versions a host said with each lease, and a result names the versions it was built under.
//! The ledger stays readable both ways: a file written before this (no `layers` in a lease, no `built_under` in an item) still replays.

mod common;
use common::*;
use iyakki_work_model::*;
use serde_json::Value;

fn s(l: &[&str]) -> Vec<String> {
    l.iter().map(|x| x.to_string()).collect()
}

fn layered(l: &[&str]) -> HostCaps {
    HostCaps { layers: s(l), ..caps(2) }
}

/// The CRC-32 (IEEE) the ledger lines carry, written out here so the test builds an "old" file by hand.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// A ledger text as a program before F-FLEET-40 wrote it: no `layers` in a `leased` record, none in a snapshot's leases, no `built_under`.
fn old_format(records: &[Record]) -> String {
    let strip_state = |v: &mut Value| {
        if let Some(items) = v["state"]["items"].as_object_mut() {
            for i in items.values_mut() {
                if let Some(o) = i.as_object_mut() {
                    o.remove("built_under");
                    o.remove("done_host");
                    if let Some(l) = o.get_mut("lease").and_then(Value::as_object_mut) {
                        l.remove("layers");
                    }
                }
            }
        }
    };
    let mut out = ledger::header();
    for (n, r) in records.iter().enumerate() {
        let mut v = serde_json::to_value(r).unwrap();
        if v["rec"] == "leased" {
            v.as_object_mut().unwrap().remove("layers");
        }
        if v["rec"] == "snapshot" {
            strip_state(&mut v);
        }
        let json = v.to_string();
        out.push_str(&format!("{n} {:08x} {json}\n", crc32(format!("{n} {json}").as_bytes())));
    }
    out
}

fn run_one(m: &mut Master, host: &str, work: &str, now: Tick) -> LeaseGrant {
    m.assign(WorkSpec::simple(work), now).unwrap();
    let g = want(m, host, 1, now + 1).remove(0);
    assert_eq!(start(m, host, &g, now + 2), Some(Verdict::Accepted));
    g
}

#[test]
fn a_lease_records_the_layer_versions_the_host_said_and_the_result_names_them_even_after_the_host_updated() {
    let mut m = master();
    join_caps(&mut m, "a", layered(&["core=1.0", "apps=1.0"]), 0);
    let g = run_one(&mut m, "a", "w1", 1);
    let rec = m.ledger().iter().find_map(|r| if let Record::Leased { layers, .. } = r { Some(layers.clone()) } else { None }).expect("a leased record");
    assert_eq!(rec, s(&["core=1.0", "apps=1.0"]), "the lease carries what the host said when it was leased");
    assert_eq!(m.state().items[&wid("w1")].lease.as_ref().unwrap().layers, s(&["core=1.0", "apps=1.0"]));
    // the host updates and says so in its next hello; the running lease keeps the versions it was built under
    join_caps(&mut m, "a", layered(&["core=2.0"]), 5);
    assert_eq!(complete(&mut m, "a", &g, result(1), 10), Some(Verdict::Accepted));
    let st = m.status(&wid("w1")).unwrap();
    assert_eq!(st.built_under, s(&["core=1.0", "apps=1.0"]), "built under the versions of the lease, not the host's later words");
    let words = m.explain(&wid("w1")).unwrap();
    assert!(words.contains("built under core=1.0, apps=1.0"), "{words}");
    // the next item is leased under the new versions
    let g2 = run_one(&mut m, "a", "w2", 20);
    assert_eq!(complete(&mut m, "a", &g2, result(2), 30), Some(Verdict::Accepted));
    assert_eq!(m.status(&wid("w2")).unwrap().built_under, s(&["core=2.0"]));
    assert_eq!(State::replay(m.ledger()).unwrap(), *m.state(), "replay gives the same state, layers included");
}

#[test]
fn a_host_without_layer_words_writes_the_old_record_byte_for_byte_and_the_words_stay_silent() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    let g = run_one(&mut m, "a", "w1", 1);
    complete(&mut m, "a", &g, result(1), 5);
    let text = ledger::encode(m.ledger());
    assert!(!text.contains("layers\":[") || text.contains("\"caps\""), "no layers key in a lease record");
    let leased_line = text.lines().find(|l| l.contains("\"rec\":\"leased\"")).unwrap();
    assert!(!leased_line.contains("layers"), "{leased_line}");
    assert!(m.status(&wid("w1")).unwrap().built_under.is_empty());
    assert!(!m.explain(&wid("w1")).unwrap().contains("built under"));
}

#[test]
fn a_ledger_written_before_this_change_still_replays_with_no_layers_and_goes_on_being_written() {
    let mut m = master();
    join_caps(&mut m, "a", layered(&["core=1.0"]), 0);
    let g = run_one(&mut m, "a", "w1", 1);
    complete(&mut m, "a", &g, result(1), 5);
    run_one(&mut m, "a", "w2", 6);
    let old = old_format(m.ledger());
    assert!(!old.lines().any(|l| l.contains("\"rec\":\"leased\"") && l.contains("layers")), "the hand-made file is the old format");
    let d = ledger::decode(&old).expect("an old file decodes");
    assert!(!d.torn_tail);
    let st = State::replay(&d.records).expect("an old file replays");
    assert_eq!(st.items[&wid("w1")].state, ItemState::Succeeded);
    assert!(st.items[&wid("w1")].built_under.is_empty(), "nothing was recorded then: nothing is invented");
    assert!(st.items[&wid("w2")].lease.as_ref().unwrap().layers.is_empty());
    // a master recovers from it and takes new leases under the new rule
    let mut m2 = Master::recover(Config::default(), d.records, 100).unwrap();
    join_caps(&mut m2, "a", layered(&["core=3.0"]), 101);
    let g3 = run_one(&mut m2, "a", "w3", 102);
    complete(&mut m2, "a", &g3, result(3), 110);
    assert_eq!(m2.status(&wid("w3")).unwrap().built_under, s(&["core=3.0"]));
    assert!(m2.status(&wid("w1")).unwrap().built_under.is_empty());
}

#[test]
fn an_old_snapshot_from_a_compacted_ledger_replays_too() {
    let mut m = master();
    join_caps(&mut m, "a", layered(&["core=1.0"]), 0);
    let g = run_one(&mut m, "a", "w1", 1);
    complete(&mut m, "a", &g, result(1), 5);
    run_one(&mut m, "a", "w2", 6);
    m.compact();
    assert!(matches!(m.ledger()[0], Record::Snapshot { .. }));
    let old = old_format(m.ledger());
    assert!(!old.contains("built_under") && !old.contains("done_host"), "the snapshot is in the old format");
    let d = ledger::decode(&old).unwrap();
    let st = State::replay(&d.records).expect("an old snapshot replays");
    assert_eq!(st.items[&wid("w1")].state, ItemState::Succeeded);
    assert!(st.items[&wid("w2")].lease.as_ref().unwrap().layers.is_empty());
}
