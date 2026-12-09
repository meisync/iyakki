//! `iyakki dev work` (F-DEV-20, the read half): the `work` scope, the three read routes (status, digest, watch) under the debug scope, the reader the
//! core puts in the developer mode, the refusals, and the command-line texts. Written before the code (compile-red, then green). Everything runs against a
//! fake reader: nothing here has talked to a real work master.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use serde_json::{json, Value};

use super::api::{self, Out};
use super::cli_work;
use super::scopes::Scope;
use super::tests_adb::{call, key, rig};
use super::workread::{HubWorkRead, WorkRead};

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
    not_master: bool,
}

impl WorkRead for Fake {
    fn status(&self, id: &str) -> Result<Value, String> {
        self.calls.lock().unwrap().push(format!("status {id}"));
        if self.not_master {
            return Err("This computer is not the fleet's work master.".into());
        }
        Ok(json!({ "id": id, "state": "Running", "host": "laptop", "pct": 40, "cost_cents": 12, "paused": false, "last_text": "building" }))
    }
    fn digest(&self) -> Result<Value, String> {
        self.calls.lock().unwrap().push("digest".into());
        if self.not_master {
            return Err("This computer is not the fleet's work master.".into());
        }
        Ok(json!({ "term": 1, "cursor": 7, "counts": { "running": 2, "waiting": 1 }, "needs_approval": ["w-9"], "hosts": [["laptop", "Up", 1, 2]], "cost_cents": 30, "killed": false, "quiet": false, "limits": ["no cap"] }))
    }
    fn watch(&self, since: u64, max: usize) -> Result<Value, String> {
        self.calls.lock().unwrap().push(format!("watch {since} {max}"));
        Ok(json!({ "events": [{ "work": "w-1", "what": "Started" }], "next": since + 1, "compacted": false }))
    }
}

fn jv(o: &Out) -> Value {
    serde_json::from_slice(&o.body).unwrap_or(Value::Null)
}

fn admin() -> iyakki_sec::policy::Policy {
    Role::Admin.template()
}

#[test]
fn the_work_scope_is_one_more_scope_for_the_changes_and_the_reads_stay_under_debug() {
    assert_eq!(Scope::parse("work"), Some(Scope::Work));
    assert_eq!(Scope::Work.id(), "work");
    assert!(Scope::ALL.contains(&Scope::Work) && Scope::ALL.len() == 14, "Settings lists every scope of ALL, so the switch is on the Developer page");
    assert!(Scope::Work.needs_admin() && Scope::Work.dangerous() && Scope::Work.requires().is_none());
    assert!(Scope::Work.label().contains("WORK") && Scope::Work.describe().contains("fleet"));
    assert!(!Scope::DIAGNOSTIC.contains(&Scope::Work), "grant-all-diagnostic never gives it");
    for p in ["/v1/dev/work/status", "/v1/dev/work/digest", "/v1/dev/work/watch"] {
        assert_eq!(api::scope_of("GET", p), Some(Some(Scope::Debug)), "{p}");
    }
    assert_eq!(api::scope_of("POST", "/v1/dev/work/assign"), Some(Some(Scope::Work)), "the changes (F-DEV-21) need the work scope");
}

#[test]
fn the_three_reads_answer_from_the_reader_and_are_logged() {
    let r = rig("work-read");
    let fake = Arc::new(Fake::default());
    r.dm.set_work_reader(fake.clone());
    let k = key("laptop", "root", &[Scope::Debug]);
    let d = call(&r, &k, &admin(), "GET", "/v1/dev/work/digest", &[], b"").unwrap();
    assert_eq!(d.status, 200);
    assert_eq!(jv(&d)["counts"]["running"], 2);
    let s = call(&r, &k, &admin(), "GET", "/v1/dev/work/status", &[("id", "w-5")], b"").unwrap();
    assert_eq!((s.status, jv(&s)["id"].as_str()), (200, Some("w-5")));
    let none = call(&r, &k, &admin(), "GET", "/v1/dev/work/status", &[], b"").unwrap();
    assert_eq!((none.status, jv(&none)["cursor"].as_u64()), (200, Some(7)), "status without an id is the digest");
    let w = call(&r, &k, &admin(), "GET", "/v1/dev/work/watch", &[("since", "3")], b"").unwrap();
    assert_eq!((w.status, jv(&w)["next"].as_u64()), (200, Some(4)));
    assert_eq!(fake.calls.lock().unwrap().clone(), ["digest", "status w-5", "digest", "watch 3 100"]);
    let log = r.dm.activity(20);
    assert!(log.iter().any(|a| a.action == "dev.work.digest" && a.ok), "{log:?}");
}

#[test]
fn watch_clamps_how_many_events_one_page_carries_and_refuses_a_cursor_that_is_not_a_number() {
    let r = rig("work-watch");
    let fake = Arc::new(Fake::default());
    r.dm.set_work_reader(fake.clone());
    let k = key("laptop", "root", &[Scope::Debug]);
    call(&r, &k, &admin(), "GET", "/v1/dev/work/watch", &[("since", "0"), ("max", "100000")], b"").unwrap();
    assert_eq!(fake.calls.lock().unwrap().last().unwrap(), "watch 0 500");
    let bad = call(&r, &k, &admin(), "GET", "/v1/dev/work/watch", &[("since", "soon")], b"").unwrap();
    assert_eq!(bad.status, 422);
}

#[test]
fn a_computer_without_the_debug_scope_is_refused_before_the_reader_is_asked() {
    let r = rig("work-refuse");
    let fake = Arc::new(Fake::default());
    r.dm.set_work_reader(fake.clone());
    let k = key("laptop", "root", &[Scope::Install]);
    let o = call(&r, &k, &admin(), "GET", "/v1/dev/work/digest", &[], b"").unwrap();
    assert_eq!(o.status, 403);
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn a_device_that_is_not_the_work_master_or_has_no_reader_says_so_in_words() {
    let r = rig("work-nomaster");
    let k = key("laptop", "root", &[Scope::Debug]);
    let none = call(&r, &k, &admin(), "GET", "/v1/dev/work/digest", &[], b"").unwrap();
    assert_eq!(none.status, 503);
    assert!(String::from_utf8_lossy(&none.body).contains("work"), "{}", String::from_utf8_lossy(&none.body));
    r.dm.set_work_reader(Arc::new(Fake { not_master: true, ..Default::default() }));
    let o = call(&r, &k, &admin(), "GET", "/v1/dev/work/digest", &[], b"").unwrap();
    assert_eq!(o.status, 409);
    assert!(String::from_utf8_lossy(&o.body).contains("not the fleet's work master"));
}

#[test]
fn the_real_reader_of_a_computer_in_no_fleet_says_it_is_not_the_master() {
    let dir = std::env::temp_dir().join(format!("iyakki-workread-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rd = HubWorkRead::new(dir.clone());
    assert!(rd.digest().unwrap_err().contains("not the fleet's work master"));
    assert!(rd.status("w-1").unwrap_err().contains("not the fleet's work master"));
    assert!(rd.watch(0, 10).unwrap_err().contains("not the fleet's work master"));
    assert!(!dir.join("fleet").exists(), "asking made nothing on disk (a computer in no fleet stays as it was)");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_line_names_the_work_commands_and_writes_each_answer_in_plain_lines() {
    let u = super::cli::usage();
    assert!(u.contains("work status [ID] | digest | watch [--since N]"), "usage lists the work commands");
    let digest = Fake::default().digest().unwrap();
    let t = cli_work::render_digest(&digest);
    assert!(t.contains("2 running") && t.contains("1 waiting") && t.contains("w-9") && t.contains("laptop"), "{t}");
    let st = cli_work::render_status(&Fake::default().status("w-5").unwrap());
    assert!(st.contains("w-5") && st.contains("Running") && st.contains("laptop") && st.contains("40%"), "{st}");
    let w = cli_work::render_watch(&Fake::default().watch(3, 100).unwrap());
    assert!(w.contains("w-1") && w.contains("Started") && w.contains("--since 4"), "the last line says where to go on: {w}");
    // the arguments: the cursor is a whole number, the id is a word
    assert_eq!(cli_work::parse(&["status".into()]), Ok(cli_work::Work::Status(None)));
    assert_eq!(cli_work::parse(&["status".into(), "w-5".into()]), Ok(cli_work::Work::Status(Some("w-5".into()))));
    assert_eq!(cli_work::parse(&["watch".into(), "--since".into(), "9".into()]), Ok(cli_work::Work::Watch(9)));
    assert!(cli_work::parse(&["watch".into(), "--since".into(), "x".into()]).is_err());
    assert!(cli_work::parse(&["assign".into()]).unwrap_err().starts_with("usage:"), "the changes are F-DEV-21: assign needs a file");
}
