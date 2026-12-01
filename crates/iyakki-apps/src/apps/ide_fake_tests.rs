//! The IDE over a fake port: the pieces that moved off the shell's services run with no shell context, no services and no machine.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use iyakki_agent_api::{DevDeployFacet, DevDevice};
use iyakki_core_fake::FakeCore;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::store_keys as keys;

use crate::apps::ide_port::{FakeIdePort, IdePort};
use super::{deploy_dev_with, dev_targets_with, DevTarget};
use crate::apps::tests::temp_dir;

fn fake(tag: &str) -> FakeIdePort {
    let dir = temp_dir(tag);
    let store = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&dir.join("settings.json")).unwrap()));
    FakeIdePort::new("ada", Role::Admin, &dir, Arc::new(FakeCore::new()), iyakki_agent_api::SettingsRef::of_store(&store))
}

/// A developer-mode deploy that remembers what it was asked.
#[derive(Default)]
struct Deploys {
    devices: Vec<DevDevice>,
    seen: Mutex<Vec<(String, Option<String>, PathBuf)>>,
}
impl DevDeployFacet for Deploys {
    fn paired_devices(&self, _user: &str) -> Vec<DevDevice> {
        self.devices.clone()
    }
    fn deploy(&self, user: &str, _policy: &Policy, paired: Option<&str>, dir: &Path, _key: &keys::SigningKey) -> Result<(String, String, String), String> {
        self.seen.lock().unwrap().push((user.into(), paired.map(String::from), dir.into()));
        Ok(("desk-clock".into(), "tile".into(), "installed".into()))
    }
}

fn key() -> keys::SigningKey {
    keys::SigningKey::from_bytes(&[7u8; 32])
}

#[test]
fn the_publish_dialog_lists_the_paired_devices_the_port_names() {
    let d = Arc::new(Deploys { devices: vec![DevDevice { name: "bench".into(), host: "192.0.2.7".into(), port: 7000 }], ..Default::default() });
    let p = fake("idefake-targets").with_dev_deploy(d);
    let t = dev_targets_with(&p);
    assert!(t.iter().any(|x| matches!(x, DevTarget::Paired(d) if d.name == "bench" && d.port == 7000)), "the paired device is a target");
}

#[test]
fn with_no_developer_mode_the_port_offers_no_paired_device() {
    let p = fake("idefake-targets-none");
    assert!(!dev_targets_with(&p).iter().any(|x| matches!(x, DevTarget::Paired(_))));
}

#[test]
fn a_deploy_goes_to_the_chosen_device_for_the_signed_in_person() {
    let d = Arc::new(Deploys::default());
    let p = fake("idefake-deploy").with_dev_deploy(d.clone());
    let dev = DevTarget::Paired(DevDevice { name: "bench".into(), host: "192.0.2.7".into(), port: 7000 });
    let out = deploy_dev_with(&p, &dev, Path::new("proj"), &key()).unwrap();
    assert_eq!(out.0, "desk-clock");
    deploy_dev_with(&p, &DevTarget::ThisDevice, Path::new("proj"), &key()).unwrap();
    let seen = d.seen.lock().unwrap().clone();
    assert_eq!(seen[0], ("ada".to_string(), Some("bench".to_string()), PathBuf::from("proj")));
    assert_eq!(seen[1].1, None, "this device is no paired name");
}

#[test]
fn a_deploy_with_no_developer_mode_says_so_instead_of_installing() {
    let p = fake("idefake-deploy-none");
    let e = deploy_dev_with(&p, &DevTarget::ThisDevice, Path::new("proj"), &key()).unwrap_err();
    assert!(!e.is_empty());
}

#[test]
fn the_router_rows_come_from_the_port_in_order() {
    let mut p = fake("idefake-plan");
    p.plan = vec![("t1".into(), "First".into(), vec![], "ready", None), ("t2".into(), "Second".into(), vec!["t1".into()], "waiting", Some("small".into()))];
    let rows = p.router_plan_rows();
    assert_eq!(rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["t1", "t2"]);
    assert_eq!(rows[1].2, vec!["t1".to_string()]);
}

#[test]
fn git_keys_of_the_fake_write_their_audit_lines_as_the_signed_in_person() {
    let p = fake("idefake-gitkeys");
    let keys = p.git_keys(Arc::new(iyakki_shared::gitkeys::Session::default()));
    let _ = keys.conns();
    (p.audit_sink())("git.test", "x");
    assert_eq!(p.audited().last().map(|l| l.0.as_str()), Some("ada"));
}

#[test]
#[should_panic(expected = "give it platform services")]
fn a_fake_port_never_falls_back_to_the_real_platform_services() {
    let p = fake("idefake-platform");
    let _ = p.platform_services();
}

struct NoMgr;
impl iyakki_agent_api::TaskMgr for NoMgr {}

#[test]
fn a_workspace_attached_to_the_fleet_is_recorded_with_its_test_command() {
    let p = fake("idefake-fleet-attach");
    p.fleet_attach(Arc::new(NoMgr), Path::new("ws/alpha"), "cargo test");
    assert_eq!(p.fleet_attached(), vec![(PathBuf::from("ws/alpha"), "cargo test".to_string())]);
}

#[test]
fn the_fleet_readers_answer_from_the_port_each_time_they_are_called() {
    let mut p = fake("idefake-fleet-read");
    p.fleet_members = vec![("lab".into(), true), ("desk".into(), false)];
    p.fleet_conflicts = vec!["copy-1".into()];
    let (members, conflicts) = (p.fleet_members_src(), p.fleet_conflicts_src());
    assert_eq!(members(), vec![("lab".to_string(), true), ("desk".to_string(), false)]);
    assert_eq!(members(), members(), "a reader, not a one-shot");
    assert_eq!(conflicts(), vec!["copy-1".to_string()]);
}

#[test]
fn settling_a_conflict_goes_through_the_port_and_answers_what_was_kept() {
    let p = fake("idefake-fleet-settle");
    let settle = p.fleet_settle_src();
    assert_eq!(settle("copy-1", "mine").unwrap(), "kept mine");
    assert_eq!(p.fleet_settled(), vec![("copy-1".to_string(), "mine".to_string())]);
}

fn with_inbox_and_runs(tag: &str) -> (FakeIdePort, Arc<dyn iyakki_agent_api::InboxApi>) {
    let p = fake(tag);
    let inbox: Arc<dyn iyakki_agent_api::InboxApi> = Arc::new(iyakki_shared::inbox::Inbox::new(&p.dir.join("inbox")));
    let runs: Arc<dyn iyakki_agent_api::RunApi> = Arc::new(iyakki_agent::runs::RunStore::new(&p.dir.join("runs")));
    (p.with_inbox(inbox.clone()).with_runs(runs).with_tasks_facet(Arc::new(NoTasks)), inbox)
}

struct NoTasks;
impl iyakki_agent_api::TasksFacet for NoTasks {}

#[test]
fn a_task_that_reports_leaves_a_notice_in_the_signed_in_persons_inbox_named_by_its_workspace() {
    let (p, inbox) = with_inbox_and_runs("idefake-hooks-notify");
    let hooks = crate::apps::ide_tasks_run::hooks_with(&p, "Alpha");
    (hooks.notify.expect("a notify hook"))("Build done", "all green");
    let seen = inbox.list("ada");
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].title, "[Alpha] Build done");
    assert_eq!(seen[0].body, "all green");
    assert!(inbox.list("someone-else").is_empty(), "nobody else's inbox is touched");
}

#[test]
fn a_task_audit_line_is_written_as_the_signed_in_person_and_a_task_with_no_cluster_gets_none() {
    let (p, _inbox) = with_inbox_and_runs("idefake-hooks-audit");
    let hooks = crate::apps::ide_tasks_run::hooks_with(&p, "Alpha");
    (hooks.audit.expect("an audit hook"))("task.start", "t1");
    assert_eq!(p.audited(), vec![("ada".to_string(), "task.start".to_string(), "t1".to_string())]);
    assert!(hooks.cluster.is_none());
    assert!(hooks.record.is_some(), "every run is kept as a run log");
}

#[test]
fn the_task_tool_maker_passes_the_narrowed_policy_the_request_and_the_folder_on() {
    struct NoTools;
    impl iyakki_shared::agent::Tools for NoTools {
        fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
            vec![]
        }
        fn call(&self, _name: &str, _args: &serde_json::Value) -> Result<String, String> {
            Err("none".into())
        }
        fn describe(&self, _name: &str, _args: &serde_json::Value) -> String {
            String::new()
        }
    }
    let mut p = fake("idefake-tools");
    p.tools = Some(Arc::new(NoTools));
    let mut narrow = p.policy().clone();
    narrow.fs_read = vec!["/work/tree".into()];
    let make = p.task_tools();
    let _ = make(narrow.clone(), Some("fix it".into()), Some(PathBuf::from("/work/tree")));
    let seen = p.tool_calls();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0.fs_read, vec!["/work/tree".to_string()]);
    assert_eq!(seen[0].1.as_deref(), Some("fix it"));
    assert_eq!(seen[0].2.as_deref(), Some(Path::new("/work/tree")));
}

#[test]
#[should_panic(expected = "give it a chat backend")]
fn a_fake_port_never_falls_back_to_the_real_model() {
    let p = fake("idefake-backend");
    let _ = p.chat_backend();
}
