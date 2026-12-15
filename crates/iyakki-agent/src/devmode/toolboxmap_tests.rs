//! D-TOOLBOX-MAP-1 (F-IDE-toolbox map): the workspace's toolbox mapping. Off unless set, or unless Hands-off is on for the workspace; set by an
//! administrator; switching on asks (hard ask); the commands of `toolbox_run` are audited with the workspace, the line and the exit code; the
//! container gets only the workspace folder's name and namespace (never a host path); a missing runner says so in words. Over a made-up device folder.

use std::sync::{Arc, Mutex};

use iyakki_sec::policy::Role;
use serde_json::json;

use super::handsoff::{HandsOffStore, SetRequest};
use super::tests_adb::{key, rig, Rig};
use super::toolboxmap::{self, RunOut, Runner, ToolboxStore};
use super::trusted::{TrustFor, TrustLevel};
use crate::devmode::scopes::Scope;

fn rig_ws(tag: &str) -> (Rig, std::path::PathBuf) {
    let r = rig(tag);
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Shell, Scope::Update, Scope::Power])];
    std::fs::write(r.dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
    let w = r.dir.join("work/shop");
    std::fs::create_dir_all(&w).unwrap();
    (r, w)
}

struct Fake {
    seen: Mutex<Vec<(String, String, String)>>,
    exit: i32,
}
impl Runner for Fake {
    fn run(&self, workspace: &std::path::Path, namespace: &str, line: &str) -> Result<RunOut, String> {
        self.seen.lock().unwrap().push((workspace.display().to_string(), namespace.into(), line.into()));
        Ok(RunOut { output: "hello\n".into(), exit: self.exit })
    }
}

fn audit() -> (Arc<Mutex<Vec<String>>>, impl Fn(&str, &str)) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    (log, move |a: &str, d: &str| l.lock().unwrap().push(format!("{a} {d}")))
}

#[test]
fn it_is_off_by_default_and_follows_hands_off_until_the_person_says_otherwise() {
    let (r, w) = rig_ws("tbm-def");
    assert!(!toolboxmap::mapped_for_run(&r.dm, &w), "nothing set: off");
    let adm = Role::Admin.template();
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    HandsOffStore::open(r.dm.dir()).set(&r.dm, &adm, "root", &w, &SetRequest { on: true, secrets: vec![], namespace: None }, 1).unwrap();
    assert!(toolboxmap::mapped_for_run(&r.dm, &w), "Hands-off on for the workspace turns the mapping on");
    let s = ToolboxStore::open(r.dm.dir());
    s.set(&adm, "root", &w, false, 2).unwrap();
    assert!(!toolboxmap::mapped_for_run(&r.dm, &w), "an explicit off wins over Hands-off");
    s.set(&adm, "root", &w, true, 3).unwrap();
    assert!(toolboxmap::mapped_for_run(&r.dm, &w));
}

#[test]
fn only_an_administrator_sets_it_the_file_is_private_and_outside_the_workspace() {
    let (r, w) = rig_ws("tbm-who");
    let s = ToolboxStore::open(r.dm.dir());
    assert!(s.set(&Role::User.template(), "bob", &w, true, 1).unwrap_err().contains("administrator"));
    assert!(s.set(&Role::Admin.template(), "root", std::path::Path::new("work/shop"), true, 1).is_err(), "relative folder");
    assert!(s.set(&Role::Admin.template(), "root", &r.dir.join("nowhere"), true, 1).is_err(), "missing folder");
    s.set(&Role::Admin.template(), "root", &w, true, 1).unwrap();
    assert!(!w.join(".iyakki").exists(), "nothing written into the workspace");
    use std::os::unix::fs::PermissionsExt;
    let f = r.dm.dir().join(toolboxmap::FILE);
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o077, 0);
    toolboxmap::SPEC.check().unwrap();
}

#[test]
fn the_chat_tools_are_a_free_status_a_hard_ask_set_and_the_run_tool() {
    let defs = toolboxmap::defs();
    let names: Vec<_> = defs.iter().map(|d| d.spec.name.as_str()).collect();
    assert_eq!(names, ["toolbox_map_status", "toolbox_map_set", "handsoff_boxes_set", "toolbox_run"]);
    assert!(toolboxmap::is_ours("toolbox_run") && !toolboxmap::is_ours("handsoff_set"));
    assert!(iyakki_shared::toolpolicy::hard_ask("toolbox_map_set", &json!({"on": true})).is_some());
}

#[test]
fn a_run_goes_to_the_container_with_the_name_and_namespace_only_and_is_audited_with_its_exit_code() {
    let (r, w) = rig_ws("tbm-run");
    let (log, a) = audit();
    let fake = Fake { seen: Mutex::new(vec![]), exit: 3 };
    let adm = Role::Admin.template();
    let args = json!({"workspace": w.display().to_string(), "command": "npm test"});
    let out = toolboxmap::call(&r.dm, &adm, "root", &a, &fake, "toolbox_run", &args).unwrap();
    assert!(out.contains("hello") && out.contains("exit 3"), "{out}");
    let seen = fake.seen.lock().unwrap();
    assert_eq!(seen[0].1, "shop-dev", "the workspace's own namespace");
    assert_eq!(seen[0].2, "npm test");
    let l = log.lock().unwrap().join("\n");
    assert!(l.contains("devmode.toolbox.run") && l.contains("shop") && l.contains("npm test") && l.contains("exit 3"), "{l}");
    assert!(!l.contains(&r.dir.display().to_string()), "no whole host path in the audit: {l}");
}

#[test]
fn with_no_container_connected_the_run_says_so_and_still_audits() {
    let (r, w) = rig_ws("tbm-none");
    let (log, a) = audit();
    let e = toolboxmap::call(&r.dm, &Role::Admin.template(), "root", &a, &toolboxmap::NoRunner, "toolbox_run", &json!({"workspace": w.display().to_string(), "command": "ls"})).unwrap_err();
    assert!(e.contains("no toolbox container"), "{e}");
    assert!(log.lock().unwrap().iter().any(|l| l.contains("devmode.toolbox.run") && l.contains("not run")));
}

#[test]
fn bad_input_is_refused_before_anything_runs() {
    let (r, w) = rig_ws("tbm-bad");
    let wsx = w.display().to_string();
    assert!(toolboxmap::refusal(&r.dm, &Role::Admin.template(), "toolbox_run", &json!({"workspace": wsx, "command": "  "})).is_some());
    assert!(toolboxmap::refusal(&r.dm, &Role::Admin.template(), "toolbox_run", &json!({"command": "ls"})).is_some(), "no workspace");
    assert!(toolboxmap::refusal(&r.dm, &Role::Admin.template(), "toolbox_run", &json!({"workspace": wsx, "command": "ls"})).is_none());
    assert!(toolboxmap::refusal(&r.dm, &Role::User.template(), "toolbox_map_set", &json!({"workspace": wsx, "on": true})).is_some(), "not an administrator");
}

#[test]
fn the_boxes_are_all_empty_by_default_are_set_by_an_administrator_and_count_only_while_hands_off_is_on() {
    let (r, w) = rig_ws("tbm-box");
    let adm = Role::Admin.template();
    let s = ToolboxStore::open(r.dm.dir());
    assert_eq!(toolboxmap::boxes_for_run(&r.dm, &w), Default::default(), "nothing ticked");
    let b = iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: true, ssh_hosts: vec!["mac-mini".into()], git_remotes: vec!["origin".into()], destructive: true, package_mirrors: vec!["10.43.0.20/32".into()] };
    assert!(s.set_boxes(&Role::User.template(), "bob", &w, &b, 1).unwrap_err().contains("administrator"));
    s.set_boxes(&adm, "root", &w, &b, 2).unwrap();
    // ticked but Hands-off is not on for the workspace: nothing is pre-approved
    assert_eq!(toolboxmap::boxes_for_run(&r.dm, &w), Default::default(), "the boxes count only while Hands-off is on for the workspace");
    r.dm.trusted_on(&adm, "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    HandsOffStore::open(r.dm.dir()).set(&r.dm, &adm, "root", &w, &SetRequest { on: true, secrets: vec![], namespace: None }, 3).unwrap();
    assert_eq!(toolboxmap::boxes_for_run(&r.dm, &w), b);
    // one tap revokes everything
    s.set_boxes(&adm, "root", &w, &Default::default(), 4).unwrap();
    assert_eq!(toolboxmap::boxes_for_run(&r.dm, &w).ssh_hosts.len(), 0);
}

#[test]
fn bad_hosts_remotes_and_mirrors_are_refused_and_the_tool_always_asks_when_it_grants() {
    let (r, w) = rig_ws("tbm-boxbad");
    let adm = Role::Admin.template();
    let s = ToolboxStore::open(r.dm.dir());
    for bad in ["", "a b", "x;y", "-o", "user@host"] {
        let b = iyakki_shared::toolpolicy::HandsOffBoxes { ssh_hosts: vec![bad.into()], ..Default::default() };
        assert!(s.set_boxes(&adm, "root", &w, &b, 1).is_err(), "host {bad:?}");
        let b = iyakki_shared::toolpolicy::HandsOffBoxes { git_remotes: vec![bad.into()], ..Default::default() };
        assert!(s.set_boxes(&adm, "root", &w, &b, 1).is_err(), "remote {bad:?}");
    }
    for bad in ["0.0.0.0/0", "10.0.0.0/8", "nonsense", "10.43.0.20"] {
        let b = iyakki_shared::toolpolicy::HandsOffBoxes { package_mirrors: vec![bad.into()], ..Default::default() };
        assert!(s.set_boxes(&adm, "root", &w, &b, 1).is_err(), "mirror {bad:?}");
    }
    assert!(toolboxmap::is_ours("handsoff_boxes_set"));
    let args = json!({"workspace": w.display().to_string(), "ssh_hosts": ["mac-mini"]});
    assert!(iyakki_shared::toolpolicy::hard_ask("handsoff_boxes_set", &args).is_some(), "granting always asks");
    assert!(iyakki_shared::toolpolicy::hard_ask("handsoff_boxes_set", &json!({"workspace": "/x"})).is_none(), "clearing every box stays easy");
    let (log, a) = audit();
    let out = toolboxmap::call(&r.dm, &adm, "root", &a, &toolboxmap::NoRunner, "handsoff_boxes_set", &args).unwrap();
    assert!(out.contains("mac-mini"), "{out}");
    assert!(log.lock().unwrap().iter().any(|l| l.contains("devmode.handsoff.boxes") && l.contains("mac-mini")));
    let card = toolboxmap::preview("handsoff_boxes_set", &args).unwrap();
    assert!(card.contains("mac-mini") && card.contains("ssh"), "the card names exactly what is granted: {card}");
}
