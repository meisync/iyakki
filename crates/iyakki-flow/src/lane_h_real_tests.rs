//! Lane H (2026-12-11): F-LIFE-02. The run store on a REAL folder with REAL threads: a reader that hammers `run.json` while a writer
//! saves the run again and again must never see a missing, empty or half-written file; no temp file is left; a second store
//! opened on the same folder (a restart) reads what the first wrote.

use crate::model::{Flow, Node};
use crate::runstore::RunStore;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn tmp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("flow-lane-h-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_reader_never_sees_a_torn_run_while_a_writer_saves_it_again_and_again() {
    let d = tmp("torn");
    let mut f = Flow::new("f", "f");
    f.nodes.push(Node::new("s", "start", serde_json::json!({})));
    let mut run = crate::graph::test_run(f);
    run.id = "r1".into();
    let store = Arc::new(RunStore::new(&d));
    store.save(&run).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let reader = {
        let (store, stop) = (store.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut reads = 0u32;
            while !stop.load(Ordering::SeqCst) {
                assert!(store.load("r1").is_some(), "a read found no whole run.json (after {reads} good reads)");
                reads += 1;
            }
            reads
        })
    };
    let began = Instant::now();
    let mut n = 0i64;
    while began.elapsed() < Duration::from_millis(1500) {
        run.ended_ms = n;
        // a growing payload makes a half-written file easy to catch
        run.outputs = serde_json::json!({ "pad": "x".repeat((n as usize % 50) * 400) });
        store.save(&run).unwrap();
        n += 1;
    }
    stop.store(true, Ordering::SeqCst);
    let reads = reader.join().unwrap();
    assert!(n > 20 && reads > 20, "the race really ran: {n} saves, {reads} reads");
    // a restart: a new store on the same folder reads the last save; nothing but run.json is left in the run's folder
    let again = RunStore::new(&d);
    assert_eq!(again.load("r1").unwrap().ended_ms, n - 1);
    let names: Vec<String> = std::fs::read_dir(d.join("runs/r1")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, vec!["run.json".to_string()], "no temp file left behind");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_stale_temp_file_of_a_dead_writer_does_not_hide_or_replace_the_saved_run() {
    let d = tmp("stale");
    let mut f = Flow::new("f", "f");
    f.nodes.push(Node::new("s", "start", serde_json::json!({})));
    let mut run = crate::graph::test_run(f);
    run.id = "r2".into();
    run.ended_ms = 7;
    let store = RunStore::new(&d);
    store.save(&run).unwrap();
    // a power cut in the middle of a save leaves a half file beside the good one
    std::fs::write(d.join("runs/r2/run.json.tmp.99999"), b"{\"id\":\"r2\",\"flow").unwrap();
    let again = RunStore::new(&d);
    assert_eq!(again.load("r2").unwrap().ended_ms, 7);
    assert_eq!(again.ids(), vec!["r2".to_string()]);
    run.ended_ms = 8;
    again.save(&run).unwrap();
    assert_eq!(RunStore::new(&d).load("r2").unwrap().ended_ms, 8);
    let _ = std::fs::remove_dir_all(d);
}
