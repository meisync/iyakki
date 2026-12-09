#![cfg_attr(not(test), allow(dead_code, unused_imports))]
//! F-MOB-09, written first: the camera scans of this computer (the sign-in dialog and the clipboard's Scan QR, both on `scan_core::Session`) put the
//! several QR codes of a long text together (`iyakki-mobile-proto::qrparts`) and hand over the WHOLE text; a single code works as before; the progress
//! is said in plain words that never repeat what was read.
use super::*;
use iyakki_mobile_proto::qrparts::{split, Kind};

fn parts(text: &str) -> Vec<Vec<u8>> {
    split(7, Kind::Text, text.as_bytes()).unwrap()
}

fn long() -> String {
    (0..40).map(|i| format!("line {i} of a text that is longer than one code. ")).collect()
}

#[test]
fn a_single_code_is_handed_over_as_it_is_and_collects_nothing() {
    let mut c = Collector::default();
    assert_eq!(c.feed(b"hello".to_vec()), Got::Whole(b"hello".to_vec()));
    assert!(!c.collecting());
}

#[test]
fn the_parts_of_a_long_text_in_any_order_and_repeated_come_out_as_the_whole_text() {
    let text = long();
    let p = parts(&text);
    assert!(p.len() >= 3, "{}", p.len());
    let mut c = Collector::default();
    let mut order: Vec<usize> = (0..p.len()).rev().collect();
    order.insert(1, order[0]); // one part twice
    let mut last = None;
    for i in order {
        last = Some(c.feed(p[i].clone()));
        if let Some(Got::Whole(_)) = last {
            break;
        }
        match &last {
            Some(Got::Waiting(w)) => assert!(w.contains("of") && !w.contains("line "), "progress in words, never the text: {w}"),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(last, Some(Got::Whole(text.into_bytes())));
    assert!(!c.collecting(), "the collector is empty again");
}

#[test]
fn another_code_while_collecting_is_ignored_and_a_part_of_another_transfer_is_said_and_kept_out() {
    let p = parts(&long());
    let other = split(8, Kind::Text, long().replace("line", "LINE").as_bytes()).unwrap();
    let mut c = Collector::default();
    assert!(matches!(c.feed(p[0].clone()), Got::Waiting(_)));
    // a plain code held up by mistake does not end the collection and is not handed over
    assert!(matches!(c.feed(b"hello".to_vec()), Got::Waiting(w) if w.contains("part")));
    assert!(c.collecting());
    // a part of another transfer is refused in words, the first one's parts are kept
    assert!(matches!(c.feed(other[1].clone()), Got::Waiting(w) if w.contains("another")));
    let mut got = None;
    for q in &p[1..] {
        got = Some(c.feed(q.clone()));
    }
    assert_eq!(got, Some(Got::Whole(long().into_bytes())));
}

#[test]
fn a_damaged_part_and_a_failed_checksum_are_said_and_a_new_start_is_possible() {
    let mut p = parts(&long());
    let mut c = Collector::default();
    let mut bad = p[0].clone();
    bad.truncate(bad.len() - 3);
    assert!(matches!(c.feed(bad), Got::Waiting(w) if w.contains("damaged")));
    // the right size but another content: the checksum fails when all are there
    let n = p.len();
    p[n - 1][30] ^= 0x55;
    let mut last = None;
    for q in &p {
        last = Some(c.feed(q.clone()));
    }
    assert!(matches!(&last, Some(Got::Waiting(w)) if w.contains("checksum")), "{last:?}");
    assert!(!c.collecting(), "empty again: a fresh run of the codes works");
    let good = parts(&long());
    let mut last = None;
    for q in &good {
        last = Some(c.feed(q.clone()));
    }
    assert_eq!(last, Some(Got::Whole(long().into_bytes())));
}
