//! The ledger as a real file: create, append with fsync, reopen, a torn last record, compaction by rename (F-FLEET-25).

mod common;
use common::*;
use iyakki_work_model::file::LedgerFile;
use iyakki_work_model::*;
use std::io::Write;

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-ledger-file-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn busy() -> Master {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    m.assign(WorkSpec::simple("w1"), 1).unwrap();
    m.assign(WorkSpec::simple("w2"), 1).unwrap();
    m
}

#[test]
fn a_new_file_gets_the_header_and_an_empty_ledger_and_appended_records_come_back_on_reopen() {
    let p = dir("new").join("work.ledger");
    let o = LedgerFile::open(&p).unwrap();
    assert!(o.records.is_empty() && !o.torn_tail);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), ledger::header());
    let m = busy();
    let mut f = o.file;
    f.append(m.ledger()).unwrap();
    assert_eq!(f.next_index(), m.ledger().len() as u64);
    drop(f);
    let back = LedgerFile::open(&p).unwrap();
    assert_eq!(back.records, m.ledger());
    assert_eq!(State::replay(&back.records).unwrap(), *m.state());
}

#[test]
fn a_torn_last_record_is_dropped_reported_and_cut_off_before_the_next_append() {
    let p = dir("torn").join("work.ledger");
    let m = busy();
    let n = m.ledger().len();
    let mut f = LedgerFile::open(&p).unwrap().file;
    f.append(m.ledger()).unwrap();
    drop(f);
    // the power went in the middle of the next line
    let mut raw = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
    raw.write_all(format!("{n} deadbeef {{\"rec\":\"enque").as_bytes()).unwrap();
    drop(raw);
    let o = LedgerFile::open(&p).unwrap();
    assert!(o.torn_tail, "reported");
    assert_eq!(o.records.len(), n, "the good records are all there");
    // the writer cut the torn bytes off: the next append is a clean line and the file reads whole
    let mut m2 = Master::recover(Config::default(), o.records, 5).unwrap();
    let mut f = o.file;
    let before = f.next_index() as usize;
    m2.assign(WorkSpec::simple("w3"), 6).unwrap();
    f.append(&m2.ledger()[before..]).unwrap();
    drop(f);
    let again = LedgerFile::open(&p).unwrap();
    assert!(!again.torn_tail);
    assert_eq!(again.records, m2.ledger());
}

#[test]
fn damage_in_the_middle_is_refused_with_the_line_number() {
    let p = dir("mid").join("work.ledger");
    let m = busy();
    let mut f = LedgerFile::open(&p).unwrap().file;
    f.append(m.ledger()).unwrap();
    drop(f);
    let text = std::fs::read_to_string(&p).unwrap();
    let broken = text.replacen("\"w1\"", "\"wX\"", 1);
    std::fs::write(&p, broken).unwrap();
    let e = LedgerFile::open(&p).err().expect("refused");
    assert!(e.contains("line"), "{e}");
}

#[test]
fn a_compaction_rewrites_the_file_by_rename_and_appends_go_on_after_the_snapshot() {
    let p = dir("compact").join("work.ledger");
    let mut m = busy();
    let mut f = LedgerFile::open(&p).unwrap().file;
    f.append(m.ledger()).unwrap();
    m.compact();
    f.rewrite(m.ledger()).unwrap();
    assert_eq!(f.next_index(), 1);
    m.assign(WorkSpec::simple("w3"), 9).unwrap();
    f.append(&m.ledger()[1..]).unwrap();
    drop(f);
    let back = LedgerFile::open(&p).unwrap();
    assert!(matches!(back.records[0], Record::Snapshot { .. }));
    assert_eq!(State::replay(&back.records).unwrap(), *m.state());
    assert!(!p.with_extension("tmp").exists(), "no temporary file is left");
}

#[test]
fn a_header_that_was_being_written_is_a_torn_empty_ledger_and_is_made_whole() {
    let p = dir("head").join("work.ledger");
    std::fs::write(&p, &ledger::header()[..10]).unwrap();
    let o = LedgerFile::open(&p).unwrap();
    assert!(o.torn_tail && o.records.is_empty());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), ledger::header());
}

#[test]
fn a_file_of_a_newer_schema_or_another_kind_is_refused_and_left_alone() {
    let p = dir("newer").join("work.ledger");
    std::fs::write(&p, "{\"ledger\":\"iyakki-work\",\"v\":9}\n").unwrap();
    let e = LedgerFile::open(&p).err().expect("refused");
    assert!(e.contains("version 9"), "{e}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\"ledger\":\"iyakki-work\",\"v\":9}\n");
}

#[test]
fn the_ledger_alpha14_wrote_is_read_by_every_later_release_torn_tail_included() {
    // tests/compat/alpha14/work-ledger-v1.txt: six records and a torn seventh line (F-FLEET-25's first on-disk ledger)
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/compat/alpha14/work-ledger-v1.txt")).unwrap();
    let d = ledger::decode(&text).unwrap();
    assert!(d.torn_tail);
    assert_eq!(d.records.len(), 6);
    let s = State::replay(&d.records).unwrap();
    assert_eq!(s.term, 1);
    let m = Master::recover(Config::default(), d.records, 50).unwrap();
    let st = m.status(&WorkId::new("w1")).unwrap();
    assert_eq!(st.state, ItemState::Running);
    assert_eq!(st.fence, Some(Fence { term: 1, n: 1 }), "a restarted master keeps the lease and its fence");
}
