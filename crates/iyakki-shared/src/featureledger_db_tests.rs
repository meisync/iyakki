//! Tests of the ledger's database store (F-IDE-32, slice 7), written before `featureledger_db.rs`: one table of events behind the same port,
//! replay from the files into the table (and back), once, with nothing lost and nothing doubled; the person's choice of store is a small file.
use super::*;
use crate::featureledger::*;
use crate::featureledger_auto::{record_start, StartInfo};

fn start(store: &dyn FeatureStore, id: &str) {
    record_start(store, &StartInfo { feature: id.into(), title: format!("{id} t"), summary: "s".into(), branch: format!("b/{id}"), base: None, agent_kind: "claude-code".into(), model: None, session: Some("s".into()), boot: "b1".into() }, 10).unwrap();
}

#[test]
fn a_table_of_events_behind_the_port_keeps_each_features_events_in_order_and_lists_the_features() {
    let db = DbStore::new(MemTable::default());
    start(&db, "F-A-1");
    start(&db, "F-B-1");
    let ev = db.events("F-A-1").unwrap();
    let kinds: Vec<&str> = ev.iter().map(|e| match e { Event::Opened(_) => "opened", Event::Branch(_) => "branch", Event::Agent(_) => "agent", Event::State(_) => "state", _ => "other" }).collect();
    assert_eq!(kinds, ["opened", "branch", "agent", "state"], "in the order they were written");
    assert_eq!(db.features().unwrap(), ["F-A-1", "F-B-1"]);
    assert!(db.events("F-NONE").unwrap().is_empty());
    assert!(db.append("../evil", &ev[0]).is_err(), "the same id rule as the files");
    // the fold gives the same answer as over the memory store
    let mem = MemStore::new();
    start(&mem, "F-A-1");
    assert_eq!(fold(&db.events("F-A-1").unwrap()).state, fold(&mem.events("F-A-1").unwrap()).state);
}

#[test]
fn replay_copies_every_event_once_and_a_second_replay_copies_nothing() {
    let files = MemStore::new();
    start(&files, "F-A-1");
    start(&files, "F-B-1");
    let db = DbStore::new(MemTable::default());
    let r = replay(&files, &db).unwrap();
    assert_eq!((r.features, r.copied, r.already), (2, 8, 0));
    assert_eq!(db.events("F-A-1").unwrap().len(), 4);
    let again = replay(&files, &db).unwrap();
    assert_eq!((again.copied, again.already), (0, 8), "nothing is doubled");
    // an event appended to the files later is the only thing the next replay copies
    files.append("F-A-1", &files.events("F-A-1").unwrap()[0].clone()).unwrap();
    let third = replay(&files, &db).unwrap();
    assert_eq!(third.copied, 1);
    // and back: the table's events fill an empty store of files
    let back = MemStore::new();
    assert_eq!(replay(&db, &back).unwrap().copied, 9);
    assert_eq!(back.events("F-B-1").unwrap().len(), 4);
}

#[test]
fn a_table_that_fails_says_so_and_a_half_replay_can_be_run_again() {
    let files = MemStore::new();
    start(&files, "F-A-1");
    let t = MemTable::default();
    t.fail_after(2);
    let db = DbStore::new(t);
    let e = replay(&files, &db).unwrap_err();
    assert!(e.contains("the table"), "{e}");
    // the table works again: the replay carries on where it stopped, with no event twice
    db.table().fail_after(usize::MAX);
    let r = replay(&files, &db).unwrap();
    assert_eq!(r.copied + r.already, 4);
    assert_eq!(db.events("F-A-1").unwrap().len(), 4);
}

#[test]
fn the_choice_of_store_is_a_small_file_that_defaults_to_files_and_never_holds_a_password() {
    let d = std::env::temp_dir().join(format!("iyakki-ledgerdb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    assert_eq!(load_backend(&d), Backend::Files, "a missing or broken file is files");
    std::fs::write(d.join(BACKEND_FILE), "{ not json").unwrap();
    assert_eq!(load_backend(&d), Backend::Files);
    save_backend(&d, &Backend::Database { service: "pg-main".into(), table: "ledger_events".into() }).unwrap();
    assert_eq!(load_backend(&d), Backend::Database { service: "pg-main".into(), table: "ledger_events".into() });
    // the service is named, never given: a name with a colon, an at sign or a space (a connection string) is refused
    assert!(save_backend(&d, &Backend::Database { service: "postgres://u:p@h/db".into(), table: "t".into() }).unwrap_err().contains("name"));
    assert!(save_backend(&d, &Backend::Database { service: "pg".into(), table: "drop table x;".into() }).unwrap_err().contains("table"));
    assert_eq!(load_backend(&d), Backend::Database { service: "pg-main".into(), table: "ledger_events".into() }, "a refused change leaves the choice as it was");
    save_backend(&d, &Backend::Files).unwrap();
    assert_eq!(load_backend(&d), Backend::Files);
}
