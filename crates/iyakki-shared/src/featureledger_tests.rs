use super::*;
use serde_json::json;

fn ev(v: Value) -> Event {
    Event::from_json(&v).expect("the event parses")
}

fn events(list: Vec<Value>) -> Vec<Event> {
    list.into_iter().map(ev).collect()
}

fn normal_run() -> Vec<Value> {
    vec![
        json!({"kind":"opened","at":100,"by":"person","v":"1.0","feature":"F-IDE-26","title":"Ledger model","summary":"Events and fold","goal":"Track every feature","fields":{"owner":"lead"}}),
        json!({"kind":"branch","at":101,"by":"task-manager","v":"1.0","name":"alpha.13/h-feature-ledger","base":"abc1234","remote":"gitea"}),
        json!({"kind":"agent","at":102,"by":"task-manager","v":"1.0","agent_kind":"copilot","model":"m1","session":"s-1"}),
        json!({"kind":"state","at":103,"by":"task-manager","v":"1.0","state":"running"}),
        json!({"kind":"decision","at":110,"by":"agent","v":"1.0","what":"Use serde flatten for extra","why":"keeps unknown fields","alternatives":["hand parse"],"decided_by":"agent","links":["commit:def5678"]}),
        json!({"kind":"implementation","at":150,"by":"core","v":"1.0","item":"commit","hash":"def5678","subject":"feat: ledger model","files":["crates/iyakki-shared/src/featureledger.rs"]}),
        json!({"kind":"state","at":200,"by":"task-manager","v":"1.0","state":"done"}),
        json!({"kind":"merge","at":210,"by":"core","v":"1.0","status":"merged","how":"squash","hash":"9988aabb"}),
    ]
}

// ---- slice 1: the model (F-IDE-26) ----

#[test]
fn unknown_kind_round_trips_unchanged() {
    let raw = json!({"kind":"review","at":5,"by":"copilot","v":"1.0","score":7,"tags":["a","b"]});
    let e = ev(raw.clone());
    assert!(matches!(&e, Event::Unknown { kind, .. } if kind == "review"));
    assert_eq!(e.to_json(), raw);
    // what the file holds, read back, means the same
    let text = serde_json::to_string(&e.to_json()).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), raw);
    // the fold ignores it and keeps nothing from it
    assert_eq!(fold(&[e]), Feature::default());
}

#[test]
fn unknown_field_is_kept_and_written_back() {
    let raw = json!({"kind":"note","at":9,"by":"person","v":"1.0","text":"hi","colour":"red","nested":{"a":1}});
    let e = ev(raw.clone());
    match &e {
        Event::Note(n) => assert_eq!(n.text, "hi"),
        other => panic!("expected a note, got {other:?}"),
    }
    assert_eq!(e.to_json(), raw);
}

#[test]
fn fold_normal_run_gives_start_end_summary_and_merge() {
    let f = fold(&events(normal_run()));
    assert_eq!(f.id, "F-IDE-26");
    assert_eq!(f.title, "Ledger model");
    assert_eq!(f.summary, "Events and fold");
    assert_eq!(f.goal.as_deref(), Some("Track every feature"));
    assert_eq!(f.fields.get("owner").map(String::as_str), Some("lead"));
    assert_eq!(f.branch.as_ref().map(|b| b.name.as_str()), Some("alpha.13/h-feature-ledger"));
    assert_eq!(f.agents.len(), 1);
    assert_eq!(f.start, Some(103));
    assert_eq!(f.end, Some(200));
    assert_eq!(f.state, Some(StateName::Done));
    assert_eq!(f.decisions.len(), 1);
    assert_eq!(f.decisions[0].what, "Use serde flatten for extra");
    assert_eq!(f.implementation.len(), 1);
    assert_eq!(
        f.merge,
        MergeStatus::Merged { how: "squash".to_string(), hash: "9988aabb".to_string() }
    );
}

#[test]
fn latest_summary_wins() {
    let mut list = normal_run();
    list.insert(
        5,
        json!({"kind":"opened","at":120,"by":"person","v":"1.0","feature":"F-IDE-26","title":"Ledger model","summary":"Events, fold and store"}),
    );
    assert_eq!(fold(&events(list)).summary, "Events, fold and store");
}

#[test]
fn stop_by_usage_limit_keeps_reason_and_ahead() {
    let list = vec![
        json!({"kind":"opened","at":100,"by":"person","v":"1.0","feature":"F-IDE-26","title":"Ledger model","summary":"Events and fold"}),
        json!({"kind":"branch","at":101,"by":"task-manager","v":"1.0","name":"alpha.13/h-feature-ledger"}),
        json!({"kind":"agent","at":102,"by":"task-manager","v":"1.0","agent_kind":"claude-code"}),
        json!({"kind":"state","at":103,"by":"task-manager","v":"1.0","state":"running"}),
        json!({"kind":"progress","at":140,"by":"agent","v":"1.0","text":"tests 12 of 20","tests_written":20,"tests_run":12}),
        json!({"kind":"state","at":150,"by":"task-manager","v":"1.0","state":"stopped","reason":"usage_limit"}),
        json!({"kind":"merge","at":151,"by":"core","v":"1.0","status":"ahead","ahead":3}),
    ];
    let f = fold(&events(list));
    assert_eq!(f.state, Some(StateName::Stopped));
    assert_eq!(f.stop_reason.as_deref(), Some("usage_limit"));
    assert_eq!(f.end, Some(150));
    assert_eq!(f.start, Some(103));
    assert_eq!(f.merge, MergeStatus::Ahead(3));
    assert_eq!(f.progress.as_ref().and_then(|p| p.tests_run), Some(12));
}

#[test]
fn higher_major_version_is_refused_in_words() {
    let raw = json!({"kind":"note","at":1,"by":"x","v":"2.0","text":"from the future"});
    let err = Event::from_json(&raw).unwrap_err();
    assert!(matches!(err, LedgerError::NewerSchema { .. }));
    let msg = err.to_string();
    assert!(msg.contains("schema 2.0"), "{msg}");
    assert!(msg.contains("Update IYAKKI"), "{msg}");
    // an unknown kind with a higher major is refused as well
    let unknown = json!({"kind":"review","at":1,"by":"x","v":"2.0"});
    assert!(matches!(Event::from_json(&unknown), Err(LedgerError::NewerSchema { .. })));
}

#[test]
fn lower_or_equal_version_reads() {
    for v in ["1.0", "1.7", "0.9"] {
        let e = ev(json!({"kind":"note","at":1,"by":"x","v":v,"text":"ok"}));
        assert!(matches!(e, Event::Note(_)), "version {v} reads");
    }
}

#[test]
fn feature_id_with_dotdot_or_slash_is_refused() {
    for bad in ["../etc", "a/b", "a\\b", "..", "", ".hidden", "a b"] {
        assert!(matches!(check_id(bad), Err(LedgerError::BadFeatureId(_))), "{bad:?} must be refused");
    }
    for good in ["F-IDE-26", "x.y_z-1", "alpha.13"] {
        assert!(check_id(good).is_ok(), "{good:?} is a valid id");
    }
    let store = MemStore::new();
    assert!(matches!(store.append("a/b", &ev(json!({"kind":"note","at":1,"by":"x","v":"1.0","text":"t"}))), Err(LedgerError::BadFeatureId(_))));
}

#[test]
fn mem_store_lists_features_and_keeps_order() {
    let store = MemStore::new();
    let n = |t: &str| ev(json!({"kind":"note","at":1,"by":"x","v":"1.0","text":t}));
    store.append("F-B", &n("b1")).unwrap();
    store.append("F-A", &n("a1")).unwrap();
    store.append("F-B", &n("b2")).unwrap();
    assert_eq!(store.features().unwrap(), vec!["F-A".to_string(), "F-B".to_string()]);
    assert_eq!(store.events("F-B").unwrap(), vec![n("b1"), n("b2")]);
    assert!(store.events("F-none").unwrap().is_empty());
}

// ---- slice 1 (F-IDE-34): the task DAG, cycles, and restart detection ----

fn task(id: &str, depends: &[&str]) -> Value {
    json!({"kind":"task","at":1,"by":"task-manager","v":"1.0","task":id,"title":format!("task {id}"),"depends_on":depends})
}

#[test]
fn diamond_gives_the_right_order_and_critical_path() {
    // A; B and C wait for A; D waits for B and C (B listed first)
    let list = vec![task("A", &[]), task("B", &["A"]), task("C", &["A"]), task("D", &["B", "C"])];
    let g = fold(&events(list)).graph;
    assert_eq!(g.nodes.len(), 4);
    assert_eq!(g.edges.iter().filter(|e| e.kind == EdgeKind::DependsOn).count(), 4);
    assert!(g.refused.is_empty());
    assert_eq!(g.topological_order(), vec!["A", "B", "C", "D"]);
    assert_eq!(g.critical_path(), vec!["A", "B", "D"]);
}

#[test]
fn a_cycle_is_refused_in_words_and_the_rest_is_still_returned() {
    // A waits for B and B waits for A; C is free; D waits for C
    let list = vec![task("A", &["B"]), task("B", &["A"]), task("C", &[]), task("D", &["C"])];
    let g = fold(&events(list)).graph;
    assert_eq!(g.refused, vec!["task A waits for task B, which waits for A".to_string()]);
    assert_eq!(g.nodes.len(), 4, "every task is still a node");
    let has = |from: &str, to: &str| g.edges.iter().any(|e| e.from == from && e.to == to);
    assert!(has("A", "B"), "the edge that does not close the cycle stays");
    assert!(!has("B", "A"), "the edge that closes the cycle is left out");
    assert!(has("D", "C"), "the rest of the graph is kept");
    let order = g.topological_order();
    assert_eq!(order.len(), 4);
    assert!(order.iter().position(|x| x == "C") < order.iter().position(|x| x == "D"));
}

#[test]
fn an_unknown_depends_on_id_shows_as_an_unknown_node() {
    let g = fold(&events(vec![task("X", &["ghost"])])).graph;
    let ghost = g.nodes.iter().find(|n| n.id == "ghost").expect("the missing id is a node, not dropped");
    assert!(ghost.unknown);
    assert_eq!(ghost.title, None);
    assert!(g.edges.iter().any(|e| e.from == "X" && e.to == "ghost"));
    assert_eq!(g.topological_order(), vec!["ghost", "X"]);
}

#[test]
fn a_task_event_keeps_its_title_agent_and_branch_and_a_parent_is_an_edge_not_a_dependency() {
    // the task event's own fields reach the node; `parent` is a split-off edge, never a wait
    let child = json!({"kind":"task","at":1,"by":"task-manager","v":"1.0","task":"B1","title":"split of B","agent":"agent-b","branch":"alpha.14/b1","depends_on":[],"parent":"B"});
    let g = fold(&events(vec![task("B", &[]), child, task("C", &["B1"])])).graph;
    let b1 = g.nodes.iter().find(|n| n.id == "B1").expect("the child is a node");
    assert_eq!((b1.title.as_deref(), b1.agent.as_deref(), b1.branch.as_deref()), (Some("split of B"), Some("agent-b"), Some("alpha.14/b1")));
    assert!(!b1.unknown);
    assert!(g.edges.iter().any(|e| e.from == "B1" && e.to == "B" && e.kind == EdgeKind::Parent), "{:?}", g.edges);
    assert!(!g.edges.iter().any(|e| e.from == "B1" && e.to == "B" && e.kind == EdgeKind::DependsOn), "a parent is not a wait");
    assert_eq!(g.topological_order(), vec!["B", "B1", "C"], "the split-off task still waits only for what it depends on");
    assert!(g.refused.is_empty());
    // a parent id that no event defines is shown as an unknown node, like a missing dependency
    let orphan = json!({"kind":"task","at":1,"by":"task-manager","v":"1.0","task":"Z","depends_on":[],"parent":"gone"});
    let z = fold(&events(vec![orphan])).graph;
    assert!(z.nodes.iter().find(|n| n.id == "gone").expect("shown, never dropped").unknown);
}

fn running_under(boot: &str) -> Vec<Value> {
    vec![
        json!({"kind":"opened","at":100,"by":"person","v":"1.0","feature":"F-IDE-34","title":"Task graph","summary":"DAG"}),
        json!({"kind":"state","at":103,"by":"task-manager","v":"1.0","state":"running","boot":boot}),
    ]
}

#[test]
fn interrupted_since_is_true_for_running_under_an_older_boot() {
    assert!(interrupted_since(&events(running_under("b1")), "b2"));
}

#[test]
fn interrupted_since_is_false_when_the_last_state_is_done() {
    let mut list = running_under("b1");
    list.push(json!({"kind":"state","at":200,"by":"task-manager","v":"1.0","state":"done","boot":"b1"}));
    assert!(!interrupted_since(&events(list), "b2"));
}

#[test]
fn interrupted_since_is_false_under_the_same_boot() {
    assert!(!interrupted_since(&events(running_under("b1")), "b1"));
}

#[test]
fn the_interrupted_state_keeps_where_the_work_stopped() {
    let mut list = running_under("b1");
    list.push(json!({"kind":"state","at":150,"by":"core","v":"1.0","state":"interrupted","cause":"power cut","boot":"b1",
        "place":{"plan_step":"step 3 of 5","last_prompt":"write the tests","session_id":"sess-9","branch":"alpha.13/h-feature-ledger","last_commit":"def5678"}}));
    let evs = events(list);
    let f = fold(&evs);
    assert_eq!(f.state, Some(StateName::Interrupted));
    assert_eq!(f.place.as_ref().and_then(|p| p.session_id.as_deref()), Some("sess-9"));
    assert_eq!(f.place.as_ref().and_then(|p| p.plan_step.as_deref()), Some("step 3 of 5"));
    assert!(!interrupted_since(&evs, "b2"), "an interrupted state is the last state, so it is not asked again");
}

// ---- slice 2: the file store (F-IDE-27) ----

use std::io::Write;

struct Cleanup(std::path::PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_root(tag: &str) -> (std::path::PathBuf, Cleanup) {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("iyakki-ledger-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    (dir.clone(), Cleanup(dir))
}

fn note(text: &str) -> Event {
    ev(json!({"kind":"note","at":7,"by":"person","v":"1.0","text":text}))
}

fn diamond() -> Vec<Value> {
    vec![task("A", &[]), task("B", &["A"]), task("C", &["A"]), task("D", &["B", "C"])]
}

#[test]
fn file_store_append_reopen_replay_equals_mem_store() {
    let (dir, _guard) = temp_root("replay");
    let mem = MemStore::new();
    let file = FileStore::open(&dir).unwrap();
    let mut all = vec![("F-IDE-26", events(normal_run())), ("F-IDE-34", events(diamond()))];
    all[0].1.push(ev(json!({"kind":"review","at":300,"by":"copilot","v":"1.0","score":7})));
    for (feature, list) in &all {
        for e in list {
            mem.append(feature, e).unwrap();
            file.append(feature, e).unwrap();
        }
    }
    drop(file);
    let reopened = FileStore::open(&dir).unwrap();
    assert_eq!(reopened.features().unwrap(), mem.features().unwrap());
    for feature in mem.features().unwrap() {
        assert_eq!(reopened.events(&feature).unwrap(), mem.events(&feature).unwrap(), "{feature}");
    }
    assert_eq!(fold(&reopened.events("F-IDE-26").unwrap()), fold(&mem.events("F-IDE-26").unwrap()));
}

#[test]
fn torn_last_line_is_skipped_and_reported() {
    let (dir, _guard) = temp_root("torn");
    let file = FileStore::open(&dir).unwrap();
    file.append("F-IDE-26", &note("first")).unwrap();
    file.append("F-IDE-26", &note("second")).unwrap();
    let path = dir.join("F-IDE-26.jsonl");
    let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    f.write_all(b"{\"kind\":\"note\",\"at\":").unwrap();
    drop(f);
    let r = file.read("F-IDE-26").unwrap();
    assert_eq!(r.events, vec![note("first"), note("second")]);
    assert!(r.torn_tail, "the skipped line is reported");
    // the next append repairs the tear: the fragment is removed and the new event is a whole line
    file.append("F-IDE-26", &note("after the tear")).unwrap();
    let r2 = file.read("F-IDE-26").unwrap();
    assert_eq!(r2.events, vec![note("first"), note("second"), note("after the tear")]);
    assert!(!r2.torn_tail);
}

#[test]
fn two_appends_never_interleave_bytes() {
    let (dir, _guard) = temp_root("interleave");
    let first = FileStore::open(&dir).unwrap();
    first.append("F-IDE-26", &note("start")).unwrap();
    let big = "x".repeat(4000);
    let mut handles = Vec::new();
    for t in 0..8 {
        let root = dir.clone();
        let big = big.clone();
        handles.push(std::thread::spawn(move || {
            let store = FileStore::open(&root).unwrap();
            for i in 0..50 {
                store.append("F-IDE-26", &note(&format!("t{t} i{i} {big}"))).unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let text = std::fs::read_to_string(dir.join("F-IDE-26.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1 + 1 + 8 * 50, "header, the first event and 400 appends");
    for line in &lines {
        assert!(serde_json::from_str::<Value>(line).is_ok(), "every line parses: {line:.80}");
    }
    assert_eq!(FileStore::open(&dir).unwrap().events("F-IDE-26").unwrap().len(), 1 + 8 * 50);
}

#[test]
fn header_is_written_once_as_the_first_line() {
    let (dir, _guard) = temp_root("header");
    let file = FileStore::open(&dir).unwrap();
    for i in 0..3 {
        file.append("F-IDE-26", &note(&format!("n{i}"))).unwrap();
    }
    let text = std::fs::read_to_string(dir.join("F-IDE-26.jsonl")).unwrap();
    let lines: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 4);
    assert!(lines[0].get("ledger").is_some(), "the first line is the header");
    assert_eq!(lines[0]["v"], json!("1.0"));
    assert_eq!(lines.iter().filter(|l| l.get("ledger").is_some()).count(), 1);
}

#[test]
fn replay_into_copies_every_event_in_order() {
    let (dir, _guard) = temp_root("into");
    let src = MemStore::new();
    for e in events(normal_run()) {
        src.append("F-IDE-26", &e).unwrap();
    }
    for e in events(diamond()) {
        src.append("F-IDE-34", &e).unwrap();
    }
    let dest = FileStore::open(&dir).unwrap();
    let copied = replay_into(&src, &dest).unwrap();
    assert_eq!(copied, normal_run().len() + diamond().len());
    assert_eq!(dest.features().unwrap(), src.features().unwrap());
    for feature in src.features().unwrap() {
        assert_eq!(dest.events(&feature).unwrap(), src.events(&feature).unwrap(), "{feature}");
    }
}

#[test]
fn file_store_refuses_a_bad_id_and_writes_nothing() {
    let (dir, _guard) = temp_root("badid");
    let root = dir.join("ledger");
    let file = FileStore::open(&root).unwrap();
    assert!(matches!(file.append("../escape", &note("x")), Err(LedgerError::BadFeatureId(_))));
    assert!(matches!(file.events("a/b"), Err(LedgerError::BadFeatureId(_))));
    assert!(!dir.join("escape.jsonl").exists(), "nothing is written outside the folder");
    assert!(file.features().unwrap().is_empty());
}

#[test]
fn file_store_refuses_a_newer_major_line() {
    let (dir, _guard) = temp_root("newer");
    let file = FileStore::open(&dir).unwrap();
    file.append("F-IDE-26", &note("old")).unwrap();
    let mut f = std::fs::OpenOptions::new().append(true).open(dir.join("F-IDE-26.jsonl")).unwrap();
    f.write_all(b"{\"kind\":\"note\",\"at\":1,\"by\":\"x\",\"v\":\"2.0\",\"text\":\"future\"}\n").unwrap();
    drop(f);
    match file.read("F-IDE-26") {
        Err(LedgerError::NewerSchema { found }) => assert_eq!(found, "2.0"),
        other => panic!("expected a refusal in words, got {other:?}"),
    }
}

/// F-IDE-27: the ledger lives in the person's profile disk, `<home>/.data/ide/ledger/`. A home that is not there (an encrypted home not unlocked yet) is
/// refused in words and NOTHING is created, so events never land in a plain folder on the wrong disk.
#[test]
fn the_store_for_a_home_is_under_dot_data_ide_ledger_and_survives_a_reopen() {
    let (home, _guard) = temp_root("home");
    let store = FileStore::open_for_home(&home).unwrap();
    assert_eq!(store.root(), home.join(".data").join("ide").join("ledger"));
    store.append("F-IDE-27", &note("kept")).unwrap();
    drop(store);
    assert!(home.join(".data/ide/ledger/F-IDE-27.jsonl").is_file());
    let again = FileStore::open_for_home(&home).unwrap();
    assert_eq!(again.events("F-IDE-27").unwrap().len(), 1);
}

#[test]
fn a_home_that_is_not_there_is_refused_in_words_and_nothing_is_created() {
    let (base, _guard) = temp_root("nohome");
    let missing = base.join("locked-home");
    let err = FileStore::open_for_home(&missing).err().expect("refused");
    let words = err.to_string();
    assert!(words.contains("home") && words.contains("unlock"), "{words}");
    assert!(!missing.exists(), "nothing was created on the wrong disk");
    // a path that is a file, not a folder, is refused too
    let file = base.join("a-file");
    std::fs::write(&file, b"x").unwrap();
    assert!(FileStore::open_for_home(&file).is_err());
}

// ---- F-IDE-26 (2026-12-05): every kind of event reads and writes back, and an empty ledger folds to nothing ----

#[test]
fn every_kind_of_event_reads_and_writes_back_as_it_was_and_an_empty_ledger_folds_to_nothing() {
    let mut list = normal_run();
    list.push(json!({"kind":"progress","at":160,"by":"agent","v":"1.0","text":"half done","done":"model","left":"fold","impl":50,"tests_written":3,"tests_run":2}));
    list.push(json!({"kind":"note","at":170,"by":"person","v":"1.0","text":"looks good"}));
    list.push(json!({"kind":"task","at":180,"by":"task-manager","v":"1.0","task":"T1","title":"Model","agent":"copilot","branch":"alpha/t1","state":"done"}));
    for raw in &list {
        assert_eq!(&ev(raw.clone()).to_json(), raw, "{raw}");
    }
    let f = fold(&events(list));
    assert!(f.progress.is_some(), "the progress event is folded");
    assert_eq!(f.notes.len(), 1, "the note is kept");
    let empty = fold(&[]);
    assert!(empty.start.is_none() && empty.end.is_none() && empty.decisions.is_empty(), "an empty ledger has no story");
    assert!(MemStore::new().features().unwrap().is_empty(), "an empty store lists no feature");
}
