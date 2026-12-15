//! Property tests of the ledger's text form (`ledger::encode` / `ledger::decode`): random records round-trip; a cut anywhere in the last
//! record is a torn write (dropped and reported); a changed byte in any other record is refused (the CRC-32 catches it).

use iyakki_work_model::ledger::{self, decode, encode, encode_record};
use iyakki_work_model::sim::Rng;
use iyakki_work_model::*;

/// Text with the characters that are hard for a line format: quotes, backslashes, line breaks, tabs, non-ASCII.
fn text(rng: &mut Rng, max: u64) -> String {
    const ALPHA: &[&str] = &["a", "Z", "7", " ", "\"", "\\", "\n", "\t", "\r", "é", "日", "😀", "{", "}", ","];
    let n = rng.below(max);
    (0..n).map(|_| ALPHA[rng.below(ALPHA.len() as u64) as usize]).collect()
}

fn digest(rng: &mut Rng) -> Digest {
    Digest(format!("sha256:{:016x}{:016x}{:016x}{:016x}", rng.next(), rng.next(), rng.next(), rng.next()))
}

fn fence(rng: &mut Rng) -> Fence {
    Fence { term: 1 + rng.below(3) as u32, n: 1 + rng.below(1000) }
}

fn random_spec(rng: &mut Rng, i: u64) -> WorkSpec {
    let mut s = WorkSpec::simple(&format!("w{i}"));
    s.title = text(rng, 6);
    s.priority = rng.below(256) as u8;
    s.deadline_ticks = rng.below(3) * 50;
    if rng.below(2) == 0 {
        s = s.after(&format!("w{}", i.saturating_sub(1)), EdgeKind::Optional);
    }
    s
}

fn random_record(rng: &mut Rng, i: u64) -> Record {
    let at = rng.below(10_000);
    let work = WorkId::new(&format!("w{}", rng.below(20)));
    let host = HostId::new(&format!("h{}", rng.below(4)));
    match rng.below(12) {
        0 => Record::HostSeen { host, caps: HostCaps { slots: 1 + rng.below(8) as u32, tools: vec![text(rng, 3)], ..Default::default() }, at },
        1 => Record::Enqueued { spec: Box::new(random_spec(rng, i)), at },
        2 => Record::Leased { work, host, fence: fence(rng), layers: vec![], at },
        3 => Record::Progress { work, fence: fence(rng), host_seq: rng.below(1 << 40), text: text(rng, 12), pct: rng.below(101) as u8, cost_cents: rng.below(1 << 30), tokens: rng.next() >> 8, at },
        4 => Record::Completed { work, fence: fence(rng), result: ResultRef { digest: digest(rng), size: rng.below(1 << 20), summary: text(rng, 5) }, at },
        5 => Record::Failed { work, fence: fence(rng), words: text(rng, 8), retryable: rng.below(2) == 0, at },
        6 => Record::LeaseEnded { work, fence: fence(rng), why: [EndWhy::Expired, EndWhy::HostGone, EndWhy::Stolen, EndWhy::Killed][rng.below(4) as usize], at },
        7 => Record::Quiet { on: rng.below(2) == 0, at },
        8 => Record::Kill { on: rng.below(2) == 0, at },
        9 => Record::Suggested { suggestion: iyakki_work_model::command::Suggestion { id: format!("s{}", rng.below(9)), about: work, text: text(rng, 10) }, at },
        10 => Record::NeedsApproval { work, fence: fence(rng), card: Card { id: format!("c{}", rng.below(9)), summary: text(rng, 6) }, at },
        _ => Record::Cancelled { work, at },
    }
}

fn random_records(rng: &mut Rng, n: u64) -> Vec<Record> {
    let mut v = vec![Record::MasterStarted { term: 1, limits: Limits::default(), at: 0 }];
    for i in 1..n {
        v.push(random_record(rng, i));
    }
    v
}

#[test]
fn random_ledgers_round_trip_through_their_text_form() {
    for seed in 0..300u64 {
        let mut rng = Rng::new(seed);
        let n = 2 + rng.below(40);
        let recs = random_records(&mut rng, n);
        let text = encode(&recs);
        // one physical line per record, whatever the text says
        assert_eq!(text.matches('\n').count(), recs.len() + 1, "seed {seed}");
        let d = decode(&text).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(d.records, recs, "seed {seed}: every record comes back the same");
        assert!(!d.torn_tail && !d.needs_break, "seed {seed}");
        assert_eq!(d.good_bytes, text.len(), "seed {seed}");
        assert_eq!(d.next_index, recs.len() as u64, "seed {seed}");
    }
}

#[test]
fn every_cut_inside_the_last_record_is_a_torn_write_and_only_that_record_is_dropped() {
    for seed in 0..60u64 {
        let mut rng = Rng::new(seed ^ 0x7012);
        let n = 2 + rng.below(12);
        let recs = random_records(&mut rng, n);
        let text = encode(&recs);
        let body_end = text.len() - 1; // the final line break
        let last_start = text[..body_end].rfind('\n').map(|p| p + 1).expect("a header line");
        // every cut from the start of the last record up to (not including) the break after it
        for cut in last_start..body_end {
            // a cut inside a multi-byte character is not a text prefix (a reader works on bytes and cuts only at character edges)
            if !text.is_char_boundary(cut) {
                continue;
            }
            let d = decode(&text[..cut]).unwrap_or_else(|e| panic!("seed {seed}, cut {cut}: a torn tail must not be an error: {e}"));
            assert_eq!(d.records, recs[..recs.len() - 1], "seed {seed}, cut {cut}: the last record is dropped");
            assert_eq!(d.torn_tail, cut > last_start, "seed {seed}, cut {cut}: reported exactly when bytes of it were written");
            assert_eq!(d.good_bytes, last_start, "seed {seed}, cut {cut}: the writer truncates back to the last good line");
        }
        // the record whose break did not make it is still whole (its checksum proves it)
        let d = decode(&text[..body_end]).unwrap();
        assert_eq!(d.records, recs);
        assert!(d.needs_break && !d.torn_tail, "seed {seed}: the writer adds the missing break");
    }
}

#[test]
fn a_flipped_byte_in_any_record_but_the_last_is_refused_by_the_crc() {
    let mut flips = 0;
    for seed in 0..80u64 {
        let mut rng = Rng::new(seed ^ 0xC2C);
        let n = 3 + rng.below(20);
        let recs = random_records(&mut rng, n);
        let text = encode(&recs);
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        // every line that is a record and is not the last one; the header (line 0) is checked by its own test
        for _ in 0..40 {
            let li = 1 + rng.below((lines.len() - 2) as u64) as usize;
            let line = lines[li].as_bytes();
            let pos = rng.below((line.len() - 1) as u64) as usize; // never the line break
            let b = line[pos];
            if b >= 0x80 || b == b'\n' {
                continue;
            }
            // a different ASCII byte (never a line break, so the line structure stays): CRC-32 catches every single-byte change
            let mut new = b ^ (1 << rng.below(7));
            if new >= 0x80 || new == b'\n' || new == b {
                new = if b == b'x' { b'y' } else { b'x' };
            }
            let mut bytes = text.clone().into_bytes();
            let start: usize = lines[..li].iter().map(|l| l.len()).sum();
            bytes[start + pos] = new;
            let damaged = String::from_utf8(bytes).unwrap();
            let shown = format!("line {li} byte {pos}: {:?} became {:?}", lines[li], damaged.split_inclusive('\n').nth(li).unwrap_or(""));
            let err = match decode(&damaged) {
                Err(e) => e,
                Ok(_) => panic!("seed {seed}: a changed byte in the middle was accepted ({shown})"),
            };
            assert!(err.to_string().contains("damaged at line"), "seed {seed}: {err} ({shown})");
            flips += 1;
        }
    }
    assert!(flips > 1000, "the flips really happened: {flips}");
    println!("ledger flips: {flips} single-byte changes in the middle, all refused");
}

#[test]
fn a_single_record_line_is_self_checking_on_its_own() {
    let r = Record::Cancelled { work: WorkId::new("w1"), at: 9 };
    let whole = format!("{}{}", ledger::header(), encode_record(0, &r));
    assert_eq!(decode(&whole).unwrap().records, vec![r.clone()]);
    // the index is part of the checksum: the same line at another index is refused
    let moved = format!("{}{}", ledger::header(), encode_record(8, &r));
    assert!(decode(&moved).is_err(), "a record at the wrong index is not accepted");
}
