//! Unit tests of the assist store on a temp folder with a fake clock: counters over the day window, pauses, cool-downs, the
//! watch, suggestions and their trim.

use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicI64, Ordering};

const H: i64 = 3_600_000;

struct Setup {
    root: PathBuf,
    clock: Arc<AtomicI64>,
    store: AssistStore,
}

fn setup(tag: &str) -> Setup {
    let root = std::env::temp_dir().join(format!("assist-store-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let clock = Arc::new(AtomicI64::new(100 * DAY_MS));
    let c = clock.clone();
    let store = AssistStore::from_fn(&root, move || c.load(Ordering::SeqCst));
    Setup { root, clock, store }
}

fn mkflow(s: &Setup, id: &str) {
    std::fs::create_dir_all(s.root.join(id)).unwrap();
}

fn sug(flow: &str, created_ms: i64, base_version: u32, status: &str) -> Suggestion {
    serde_json::from_value(json!({
        "id": "",
        "flow_id": flow,
        "class": "fix",
        "status": status,
        "created_ms": created_ms,
        "base_version": base_version,
        "reason": "step failed",
        "summary": "change a header",
        "diff": ["~ node n1"],
        "proposed": {"id": flow, "name": "F"},
        "hash": "h",
        "by": "agent:assist",
        "run_id": format!("run-{created_ms}"),
    }))
    .unwrap()
}

#[test]
fn status_open_means_waiting_for_the_person() {
    assert!(Status::Pending.open());
    assert!(Status::Loaded.open());
    assert!(!Status::Approved.open());
    assert!(!Status::RolledBack.open());
    assert_eq!(Status::default(), Status::Pending);
}

#[test]
fn bad_flow_id_is_refused_with_its_name() {
    let s = setup("bad-id");
    assert_eq!(s.store.record("bad id", "draft", 0, "x"), Err("`bad id` is not a flow id".into()));
    assert!(s.store.book("bad id").events.is_empty());
}

#[test]
fn drafts_today_count_only_events_inside_the_last_day() {
    let s = setup("window");
    mkflow(&s, "f1");
    s.store.record("f1", "draft", 0, "first").unwrap();
    assert_eq!(s.store.drafts_today("f1"), 1);
    // exactly one day later the event is no longer inside the window (strictly after now - one day)
    s.clock.store(100 * DAY_MS + DAY_MS, Ordering::SeqCst);
    assert_eq!(s.store.drafts_today("f1"), 0);
    s.clock.store(100 * DAY_MS + DAY_MS - 1, Ordering::SeqCst);
    assert_eq!(s.store.drafts_today("f1"), 1);
}

#[test]
fn a_publish_counts_for_the_flow_and_the_account() {
    let s = setup("publish");
    mkflow(&s, "f1");
    s.store.record_publish("f1", "fixed").unwrap();
    assert_eq!(s.store.publishes_today("f1"), 1);
    assert_eq!(s.store.publishes_today_all(), 1);
}

#[test]
fn old_publishes_fall_out_of_both_day_counts() {
    let s = setup("publish-old");
    mkflow(&s, "f1");
    s.store.record_publish("f1", "old").unwrap();
    s.clock.fetch_add(DAY_MS + H, Ordering::SeqCst);
    s.store.record_publish("f1", "new").unwrap();
    assert_eq!(s.store.publishes_today("f1"), 1);
    assert_eq!(s.store.publishes_today_all(), 1);
    assert_eq!(s.store.global().publishes.len(), 1);
}

#[test]
fn cool_down_ends_exactly_when_its_hours_have_passed() {
    let s = setup("cooldown");
    mkflow(&s, "f1");
    assert!(!s.store.cooling("f1"));
    s.store.start_cooldown("f1", 2).unwrap();
    assert!(s.store.cooling("f1"));
    s.clock.fetch_add(2 * H - 1, Ordering::SeqCst);
    assert!(s.store.cooling("f1"));
    s.clock.fetch_add(1, Ordering::SeqCst);
    assert!(!s.store.cooling("f1"));
}

#[test]
fn adding_a_suggestion_numbers_it_and_lists_newest_first() {
    let s = setup("add");
    mkflow(&s, "f1");
    let a = s.store.add(sug("f1", 10, 1, "pending")).unwrap();
    let b = s.store.add(sug("f1", 20, 1, "pending")).unwrap();
    assert_eq!(a.id, "s1");
    assert_eq!(b.id, "s2");
    let ids: Vec<String> = s.store.list("f1").into_iter().map(|x| x.id).collect();
    assert_eq!(ids, vec!["s2", "s1"]);
    assert_eq!(s.store.get("f1", "s2").unwrap().created_ms, 20);
}

#[test]
fn a_newer_published_version_supersedes_only_older_open_suggestions() {
    let s = setup("supersede");
    mkflow(&s, "f1");
    s.store.add(sug("f1", 1, 1, "pending")).unwrap();
    s.store.add(sug("f1", 2, 2, "pending")).unwrap();
    s.store.add(sug("f1", 3, 1, "rejected")).unwrap();
    assert_eq!(s.store.supersede_older("f1", 2), 1);
    assert_eq!(s.store.get("f1", "s1").unwrap().status, Status::Superseded);
    assert_eq!(s.store.get("f1", "s2").unwrap().status, Status::Pending);
    assert_eq!(s.store.get("f1", "s3").unwrap().status, Status::Rejected);
}

#[test]
fn the_suggestion_folder_keeps_forty_and_drops_the_oldest_decided_ones() {
    let s = setup("trim");
    mkflow(&s, "f1");
    for i in 1..=41 {
        s.store.add(sug("f1", i, 1, "rejected")).unwrap();
    }
    let kept = s.store.list("f1");
    assert_eq!(kept.len(), 40);
    assert_eq!(kept.last().unwrap().created_ms, 2);
}
