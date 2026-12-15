//! `iyakki dev work` changes (F-DEV-21): assign from a file, cancel, pause, resume, plan propose, accept and reject, the kill switch, under the `work`
//! scope an administrator grants on the device. Written before the code (red, then green). Everything runs against a fake changer: nothing here has
//! talked to a real work master.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use serde_json::{json, Value};

use super::api::{self, Out};
use super::cli_work::{self, Work};
use super::scopes::Scope;
use super::tests_adb::{call, call_audited, key, rig};
use super::workread::{HubWorkAct, WorkAct};

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
    not_master: bool,
}

impl Fake {
    fn note(&self, s: String) -> Result<(), String> {
        self.calls.lock().unwrap().push(s);
        if self.not_master {
            Err("This computer is not the fleet's work master: ask the master.".into())
        } else {
            Ok(())
        }
    }
}

impl WorkAct for Fake {
    fn assign(&self, spec: &Value) -> Result<String, String> {
        self.note(format!("assign {}", spec["title"].as_str().unwrap_or("")))?;
        Ok("w-new".into())
    }
    fn cancel(&self, id: &str) -> Result<String, String> {
        self.note(format!("cancel {id}"))?;
        Ok(format!("Cancelled {id}."))
    }
    fn pause(&self, id: &str, on: bool) -> Result<String, String> {
        self.note(format!("pause {id} {on}"))?;
        Ok(format!("{id} {}.", if on { "held back" } else { "let go" }))
    }
    fn plan_propose(&self, plan: &Value) -> Result<String, String> {
        self.note(format!("propose {}", plan["title"].as_str().unwrap_or("")))?;
        Ok("plan-1".into())
    }
    fn plan_accept(&self, id: &str) -> Result<String, String> {
        self.note(format!("accept {id}"))?;
        Ok(format!("Plan {id} accepted."))
    }
    fn plan_reject(&self, id: &str) -> Result<String, String> {
        self.note(format!("reject {id}"))?;
        Ok(format!("Plan {id} rejected."))
    }
    fn kill(&self, on: bool) -> Result<String, String> {
        self.note(format!("kill {on}"))?;
        Ok(format!("The kill switch is {}.", if on { "ON" } else { "off" }))
    }
}

fn admin() -> iyakki_sec::policy::Policy {
    Role::Admin.template()
}

fn jv(o: &Out) -> Value {
    serde_json::from_slice(&o.body).unwrap_or(Value::Null)
}

fn text(o: &Out) -> String {
    String::from_utf8_lossy(&o.body).to_string()
}

const CHANGES: [&str; 8] = ["assign", "cancel", "pause", "resume", "plan/propose", "plan/accept", "plan/reject", "kill"];

#[test]
fn every_change_route_needs_the_work_scope_and_the_reads_stay_under_debug() {
    for c in CHANGES {
        assert_eq!(api::scope_of("POST", &format!("/v1/dev/work/{c}")), Some(Some(Scope::Work)), "{c}");
        assert_eq!(api::scope_of("GET", &format!("/v1/dev/work/{c}")), None, "a change is never a GET: {c}");
    }
    for p in ["status", "digest", "watch"] {
        assert_eq!(api::scope_of("GET", &format!("/v1/dev/work/{p}")), Some(Some(Scope::Debug)));
    }
}

#[test]
fn each_change_reaches_the_changer_with_its_arguments_and_the_answer_is_the_words() {
    let r = rig("wc-all");
    let fake = Arc::new(Fake::default());
    r.dm.set_work_actor(fake.clone());
    let k = key("laptop", "root", &[Scope::Work]);
    let post = |path: &str, body: Value| call(&r, &k, &admin(), "POST", path, &[], body.to_string().as_bytes()).unwrap();
    let a = post("/v1/dev/work/assign", json!({"title": "Build it", "goal": "make the thing"}));
    assert_eq!((a.status, jv(&a)["id"].as_str()), (200, Some("w-new")), "{}", text(&a));
    assert!(jv(&a)["said"].as_str().unwrap().contains("w-new"));
    assert_eq!(jv(&post("/v1/dev/work/cancel", json!({"id": "w-1"})))["said"], "Cancelled w-1.");
    assert!(jv(&post("/v1/dev/work/pause", json!({"id": "w-2"})))["said"].as_str().unwrap().contains("held back"));
    assert!(jv(&post("/v1/dev/work/resume", json!({"id": "w-2"})))["said"].as_str().unwrap().contains("let go"));
    assert_eq!(jv(&post("/v1/dev/work/plan/propose", json!({"title": "Big", "steps": []})))["id"], "plan-1");
    assert!(jv(&post("/v1/dev/work/plan/accept", json!({"id": "plan-1"})))["said"].as_str().unwrap().contains("accepted"));
    assert!(jv(&post("/v1/dev/work/plan/reject", json!({"id": "plan-1"})))["said"].as_str().unwrap().contains("rejected"));
    assert!(jv(&post("/v1/dev/work/kill", json!({"on": true})))["said"].as_str().unwrap().contains("ON"));
    assert!(jv(&post("/v1/dev/work/kill", json!({"on": false})))["said"].as_str().unwrap().contains("off"));
    assert_eq!(fake.calls.lock().unwrap().clone(), ["assign Build it", "cancel w-1", "pause w-2 true", "pause w-2 false", "propose Big", "accept plan-1", "reject plan-1", "kill true", "kill false"]);
}

#[test]
fn a_computer_without_the_work_scope_or_not_an_administrator_changes_nothing() {
    let r = rig("wc-refuse");
    let fake = Arc::new(Fake::default());
    r.dm.set_work_actor(fake.clone());
    let body = json!({"id": "w-1"}).to_string();
    // the read scope is not enough
    let k = key("laptop", "root", &[Scope::Debug]);
    let o = call(&r, &k, &admin(), "POST", "/v1/dev/work/cancel", &[], body.as_bytes()).unwrap();
    assert_eq!(o.status, 403);
    assert!(text(&o).contains("work"), "{}", text(&o));
    // the scope without an administrator account is refused too
    let k = key("laptop", "bob", &[Scope::Work]);
    let user = Role::User.template();
    let o = call(&r, &k, &user, "POST", "/v1/dev/work/cancel", &[], body.as_bytes()).unwrap();
    assert_eq!(o.status, 403);
    assert!(fake.calls.lock().unwrap().is_empty(), "the changer was never asked");
}

#[test]
fn a_device_with_no_changer_or_not_the_master_says_so_and_a_bad_body_is_named() {
    let r = rig("wc-nomaster");
    let k = key("laptop", "root", &[Scope::Work]);
    let body = json!({"id": "w-1"}).to_string();
    let none = call(&r, &k, &admin(), "POST", "/v1/dev/work/cancel", &[], body.as_bytes()).unwrap();
    assert_eq!(none.status, 503);
    r.dm.set_work_actor(Arc::new(Fake { not_master: true, ..Default::default() }));
    let o = call(&r, &k, &admin(), "POST", "/v1/dev/work/cancel", &[], body.as_bytes()).unwrap();
    assert_eq!(o.status, 409);
    assert!(text(&o).contains("not the fleet's work master"));
    r.dm.set_work_actor(Arc::new(Fake::default()));
    for (path, b) in [("cancel", "not json"), ("cancel", "{}"), ("kill", "{}"), ("kill", r#"{"on":"yes"}"#), ("assign", "[1]"), ("pause", r#"{"id": 5}"#)] {
        let o = call(&r, &k, &admin(), "POST", &format!("/v1/dev/work/{path}"), &[], b.as_bytes()).unwrap();
        assert_eq!(o.status, 422, "{path} {b}: {}", text(&o));
    }
}

#[test]
fn a_spec_that_holds_a_credential_or_is_too_big_is_refused_and_a_shell_command_needs_the_shell_scope_too() {
    let r = rig("wc-spec");
    let fake = Arc::new(Fake::default());
    r.dm.set_work_actor(fake.clone());
    let k = key("laptop", "root", &[Scope::Work]);
    let secret = json!({"title": "t", "goal": "use -----BEGIN OPENSSH PRIVATE KEY-----\nabcdef\n-----END OPENSSH PRIVATE KEY----- to log in"}).to_string();
    let o = call(&r, &k, &admin(), "POST", "/v1/dev/work/assign", &[], secret.as_bytes()).unwrap();
    assert_eq!(o.status, 422);
    assert!(text(&o).contains("credential") && !text(&o).contains("abcdef"), "{}", text(&o));
    let huge = json!({"title": "t", "goal": "x".repeat(70_000)}).to_string();
    assert_eq!(call(&r, &k, &admin(), "POST", "/v1/dev/work/assign", &[], huge.as_bytes()).unwrap().status, 413);
    let shell = json!({"title": "t", "command": {"name": "shell", "line": "ls"}}).to_string();
    let o = call(&r, &k, &admin(), "POST", "/v1/dev/work/assign", &[], shell.as_bytes()).unwrap();
    assert_eq!(o.status, 403);
    assert!(text(&o).contains("shell"), "{}", text(&o));
    assert!(fake.calls.lock().unwrap().is_empty());
    let both = key("laptop", "root", &[Scope::Work, Scope::Shell]);
    let o = call(&r, &both, &admin(), "POST", "/v1/dev/work/assign", &[], shell.as_bytes()).unwrap();
    assert_eq!(o.status, 200, "{}", text(&o));
    // a command that is not a shell line needs only the work scope
    let tests = json!({"title": "t2", "command": {"name": "run_tests", "profile": "quick"}}).to_string();
    assert_eq!(call(&r, &k, &admin(), "POST", "/v1/dev/work/assign", &[], tests.as_bytes()).unwrap().status, 200);
}

#[test]
fn each_change_is_audited_by_name_and_no_line_carries_what_the_file_said() {
    let r = rig("wc-audit");
    r.dm.set_work_actor(Arc::new(Fake::default()));
    let k = key("laptop", "root", &[Scope::Work]);
    let lines = Mutex::new(Vec::<String>::new());
    let audit = |w: &str, d: &str| lines.lock().unwrap().push(format!("{w} {d}"));
    let go = |path: &str, body: Value| call_audited(&r, &k, &admin(), &audit, "POST", path, &[], body.to_string().as_bytes()).unwrap();
    go("/v1/dev/work/assign", json!({"title": "Quiet title", "goal": "private goal words"}));
    go("/v1/dev/work/cancel", json!({"id": "w-1"}));
    go("/v1/dev/work/pause", json!({"id": "w-1"}));
    go("/v1/dev/work/resume", json!({"id": "w-1"}));
    go("/v1/dev/work/plan/propose", json!({"title": "Plan title", "steps": []}));
    go("/v1/dev/work/plan/accept", json!({"id": "plan-1"}));
    go("/v1/dev/work/plan/reject", json!({"id": "plan-1"}));
    go("/v1/dev/work/kill", json!({"on": true}));
    let all = lines.lock().unwrap().join("\n");
    for w in ["devmode.work.assign id=w-new", "devmode.work.cancel id=w-1", "devmode.work.pause id=w-1", "devmode.work.resume id=w-1", "devmode.work.plan.propose id=plan-1", "devmode.work.plan.accept id=plan-1", "devmode.work.plan.reject id=plan-1", "devmode.work.kill on=true"] {
        assert!(all.contains(w), "{w} missing from:\n{all}");
    }
    assert!(!all.contains("Quiet title") && !all.contains("private goal") && !all.contains("Plan title"), "{all}");
    let log = r.dm.activity(30);
    assert!(log.iter().any(|a| a.action == "dev.work.cancel" && a.ok) && log.iter().all(|a| !a.detail.contains("private goal")), "{log:?}");
}

#[test]
fn the_real_changer_of_a_computer_in_no_fleet_says_it_is_not_the_master_and_makes_nothing() {
    let dir = std::env::temp_dir().join(format!("iyakki-workact-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a = HubWorkAct::new(dir.clone());
    assert!(a.assign(&json!({"title": "x"})).unwrap_err().contains("not the fleet's work master"));
    assert!(a.cancel("w-1").unwrap_err().contains("not the fleet's work master"));
    assert!(a.pause("w-1", true).unwrap_err().contains("not the fleet's work master"));
    assert!(a.plan_accept("p").unwrap_err().contains("not the fleet's work master"));
    assert!(a.kill(true).unwrap_err().contains("not the fleet's work master"));
    assert!(!dir.join("fleet").exists(), "asking made nothing on disk");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_line_parses_each_change_and_builds_its_signed_post() {
    let w = |a: &[&str]| cli_work::parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(w(&["assign", "spec.json"]), Ok(Work::Assign("spec.json".into())));
    assert_eq!(w(&["cancel", "w-1"]), Ok(Work::Cancel("w-1".into())));
    assert_eq!(w(&["pause", "w-1"]), Ok(Work::Pause("w-1".into(), true)));
    assert_eq!(w(&["resume", "w-1"]), Ok(Work::Pause("w-1".into(), false)));
    assert_eq!(w(&["plan", "propose", "p.json"]), Ok(Work::PlanPropose("p.json".into())));
    assert_eq!(w(&["plan", "accept", "plan-1"]), Ok(Work::PlanAccept("plan-1".into())));
    assert_eq!(w(&["plan", "reject", "plan-1"]), Ok(Work::PlanReject("plan-1".into())));
    assert_eq!(w(&["kill", "on"]), Ok(Work::Kill(true)));
    assert_eq!(w(&["kill", "off"]), Ok(Work::Kill(false)));
    for bad in [&["assign"][..], &["cancel"], &["cancel", "-x"], &["pause", "a", "b"], &["plan"], &["plan", "frob", "x"], &["kill"], &["kill", "maybe"]] {
        assert!(w(bad).unwrap_err().starts_with("usage:"), "{bad:?}");
    }
    // the request: a POST of JSON; a file is read here, on the developer's computer, and sent as the body
    let read = |p: &str| -> Result<Vec<u8>, String> { if p == "spec.json" { Ok(br#"{"title":"t"}"#.to_vec()) } else { Err(format!("cannot read {p}")) } };
    let (path, body) = cli_work::post_of(&Work::Assign("spec.json".into()), &read).unwrap().unwrap();
    assert_eq!((path.as_str(), body.as_slice()), ("/v1/dev/work/assign", &br#"{"title":"t"}"#[..]));
    assert!(cli_work::post_of(&Work::Assign("nope.json".into()), &read).unwrap_err().contains("cannot read"));
    let bad = |p: &str| -> Result<Vec<u8>, String> { let _ = p; Ok(b"not json".to_vec()) };
    assert!(cli_work::post_of(&Work::Assign("x".into()), &bad).unwrap_err().contains("JSON"));
    let big = |p: &str| -> Result<Vec<u8>, String> { let _ = p; Ok(vec![b' '; 70_000]) };
    assert!(cli_work::post_of(&Work::PlanPropose("x".into()), &big).unwrap_err().contains("64"));
    let (path, body) = cli_work::post_of(&Work::Pause("w-2".into(), false), &read).unwrap().unwrap();
    assert_eq!((path.as_str(), serde_json::from_slice::<Value>(&body).unwrap()), ("/v1/dev/work/resume", json!({"id": "w-2"})));
    let (path, body) = cli_work::post_of(&Work::Kill(true), &read).unwrap().unwrap();
    assert_eq!((path.as_str(), serde_json::from_slice::<Value>(&body).unwrap()), ("/v1/dev/work/kill", json!({"on": true})));
    assert!(cli_work::post_of(&Work::Digest, &read).unwrap().is_none(), "a read is not a post");
    assert!(super::cli::usage().contains("work assign FILE.json"), "the usage names the change commands");
}
