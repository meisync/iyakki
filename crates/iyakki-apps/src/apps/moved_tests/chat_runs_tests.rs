// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_ui_sdk::runlog::{fmt_time, one_line, timeline};
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
    pub use iyakki_chatrun::apps::chat_themes::{no_args, Entry, Env};
    pub use iyakki_chatrun::apps::runs_port::{to_integrity, to_log, to_meta};
}
use moved_names::*;
use iyakki_chatrun::apps::chat_runs::*;

    use crate::apps::chat_port::FakeChatPort;
    use iyakki_agent_api::RunApi;
    use iyakki_core_fake::FakeCore;
    use iyakki_sec::policy::Role;
    use iyakki_shared::agent::{Risk, RunEvent, Tools};
    use iyakki_shared::runs::{Integrity, LiveRun, RunLog, RunMeta};
    use iyakki_shared::settings::SettingsStore;
    use iyakki_shared::settingstools::SettingsTools;
    use std::sync::{Arc, Mutex};

    /// A run store in memory: the person's runs (the store keeps whose they are), the ones that go on, and a record of the stops.
    #[derive(Default)]
    struct MemStore {
        logs: Mutex<Vec<RunLog>>,
        live: Mutex<Vec<LiveRun>>,
        stopped: Mutex<Vec<String>>,
        tampered: Mutex<Vec<String>>,
    }

    impl RunApi for MemStore {
        fn delete(&self, user: &str, id: &str) -> Result<(), String> {
            let mut l = self.logs.lock().unwrap();
            let n = l.len();
            l.retain(|r| !(r.user == user && r.id == id));
            if l.len() == n { Err("no such run".into()) } else { Ok(()) }
        }
        fn list(&self, user: &str) -> Vec<RunMeta> {
            let mut v: Vec<RunMeta> = self.logs.lock().unwrap().iter().filter(|r| r.user == user).map(|r| RunMeta { id: r.id.clone(), started: r.started, prompt: r.prompt.clone(), status: r.status.clone(), tool_calls: 1, model_ms: 0, tools_ms: 0, overhead_ms: 0, first_token_ms: 0, total_ms: 0, task_id: r.task_id.clone(), row: r.row.clone(), agent: r.agent.clone(), origin: None }).collect();
            v.sort_by(|a, b| b.started.cmp(&a.started));
            v
        }
        fn live(&self) -> Vec<LiveRun> {
            self.live.lock().unwrap().clone()
        }
        fn load(&self, user: &str, id: &str) -> Result<(RunLog, Integrity), String> {
            let l = self.logs.lock().unwrap().iter().find(|r| r.user == user && r.id == id).cloned().ok_or("no such run")?;
            let i = if self.tampered.lock().unwrap().contains(&l.id) { Integrity::Tampered("line 3 does not follow line 2".into()) } else { Integrity::Verified };
            Ok((l, i))
        }
        fn save(&self, log: &RunLog) -> Result<(), String> {
            self.logs.lock().unwrap().push(log.clone());
            Ok(())
        }
        fn stop_all_live(&self, _user: Option<&str>) -> usize {
            0
        }
        fn stop_live(&self, id: &str) -> bool {
            self.stopped.lock().unwrap().push(id.to_string());
            true
        }
    }

    struct NoTools;
    impl iyakki_shared::agent::Tools for NoTools {
        fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
            vec![]
        }
        fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
            Err(format!("no tool {name}"))
        }
        fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
            name.to_string()
        }
    }

    fn log(user: &str, id: &str, started: u64) -> RunLog {
        RunLog {
            id: id.into(),
            session: None,
            task_id: None,
            row: None,
            agent: None,
            origin: None,
            user: user.into(),
            started,
            prompt: format!("task {id}"),
            status: "completed".into(),
            events: vec![RunEvent::Decision { id: "c1".into(), name: "read_file".into(), approved: true, by: "auto".into() }, RunEvent::Final { text: "Done.".into() }],
        }
    }

    fn live(id: &str, user: &str) -> LiveRun {
        LiveRun { id: id.into(), user: user.into(), prompt: "p".into(), started: 0, pending: 0, steps: 0, tokens: 0, last: String::new() }
    }

    fn rig(tag: &str) -> (Arc<MemStore>, SettingsTools, Arc<Mutex<Vec<(String, String)>>>) {
        let store = Arc::new(MemStore::default());
        store.save(&log("ada", "run-a", 100)).unwrap();
        store.save(&log("ada", "run-b", 200)).unwrap();
        store.save(&log("bob", "run-c", 300)).unwrap();
        let core = Arc::new(FakeCore::new());
        let dir = std::env::temp_dir().join(format!("iyakki-chatruns-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = Arc::new(Mutex::new(SettingsStore::open(&dir.join("settings.json")).unwrap()));
        let port = FakeChatPort::new("ada", Role::Admin.template(), &dir, core, iyakki_agent_api::SettingsRef::of_store(&settings)).with_runs(store.clone());
        let audit: Arc<Mutex<Vec<(String, String)>>> = Default::default();
        let a2 = audit.clone();
        let env = iyakki_agent::settingstools::Env { dir: dir.clone(), user: "ada".into(), admin: true, settings: port.settings(), audit: Arc::new(move |a: &str, s: &str| a2.lock().unwrap().push((a.to_string(), s.to_string()))) };
        (store, SettingsTools::new(Arc::new(NoTools), true, entries(&port, &env)), audit)
    }

    #[test]
    fn the_read_tools_are_free_and_the_two_that_change_something_ask() {
        let (_s, t, _a) = rig("risk");
        let risk = |n: &str| t.defs().into_iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("no tool {n}")).risk;
        assert_eq!((risk("runs_list"), risk("runs_get")), (Risk::Safe, Risk::Safe));
        assert_eq!((risk("runs_stop"), risk("run_delete")), (Risk::Ask, Risk::Ask));
        for n in TOOLS {
            assert!(t.defs().iter().any(|d| d.spec.name == n), "{n} is offered");
        }
    }

    #[test]
    fn runs_list_names_only_the_persons_own_runs_newest_first() {
        let (_s, t, _a) = rig("list");
        let said = t.call("runs_list", &json!({})).unwrap();
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines.len(), 2, "{said}");
        assert!(lines[0].starts_with("run-b · completed · 1970-01-01 00:03 UTC · 1 tool call · task run-b"), "{said}");
        assert!(lines[1].starts_with("run-a ·") && !said.contains("run-c"), "{said}");
    }

    /// KI-49824 (red first: the list named only the recorded runs, so the assistant had no id to give `runs_stop`).
    #[test]
    fn runs_list_names_the_persons_runs_that_go_on_first_with_the_id_runs_stop_takes() {
        let (s, t, _a) = rig("listlive");
        s.live.lock().unwrap().extend([live("run-live", "ada"), live("run-bobs", "bob")]);
        let said = t.call("runs_list", &json!({})).unwrap();
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines.len(), 3, "{said}");
        assert!(lines[0].starts_with("run-live · going on now ·") && lines[0].ends_with("· p"), "{said}");
        assert!(lines[1].starts_with("run-b · completed") && !said.contains("run-bobs"), "{said}");
    }

    #[test]
    fn runs_get_reads_one_run_in_the_screens_words_and_says_when_its_record_is_not_intact() {
        let (s, t, _a) = rig("get");
        let said = t.call("runs_get", &json!({"id": "run-a"})).unwrap();
        assert!(said.contains("Run run-a · completed") && said.contains("Record: verified (hash chain intact)."), "{said}");
        assert!(said.contains("You: task run-a") && said.contains("✓ allowed read_file automatically (safe tool)") && said.contains("Answer: Done."), "{said}");
        s.tampered.lock().unwrap().push("run-a".into());
        assert!(t.call("runs_get", &json!({"id": "run-a"})).unwrap().contains("Record: NOT TRUSTWORTHY: line 3 does not follow line 2"));
        assert_eq!(t.call("runs_get", &json!({"id": "run-c"})).unwrap_err(), "no such run", "bob's run is not there");
        assert!(t.call("runs_get", &json!({"id": "../etc"})).unwrap_err().contains("give the run `id`"));
        assert!(t.call("runs_get", &json!({})).is_err());
    }

    #[test]
    fn runs_stop_stops_only_a_run_of_the_person_that_goes_on_and_audits() {
        let (s, t, a) = rig("stop");
        assert_eq!(t.call("runs_stop", &json!({"id": "run-a"})).unwrap_err(), "that run is not going on");
        s.live.lock().unwrap().push(live("run-c", "bob"));
        assert_eq!(t.call("runs_stop", &json!({"id": "run-c"})).unwrap_err(), "that run is not going on", "bob's run");
        s.live.lock().unwrap().push(live("run-b", "ada"));
        assert!(t.call("runs_stop", &json!({"id": "run-b"})).unwrap().contains("asked to stop"));
        assert_eq!(*s.stopped.lock().unwrap(), ["run-b"]);
        assert_eq!(*a.lock().unwrap(), [("runs.chat.stop".to_string(), "run-b".to_string())]);
        assert!(t.refusal("runs_stop", &json!({"id": "a b"})).is_some(), "a bad id is refused before the person is asked");
    }

    #[test]
    fn run_delete_deletes_one_run_and_its_record_audits_and_never_another_persons() {
        let (s, t, a) = rig("delete");
        assert_eq!(t.call("run_delete", &json!({"id": "run-c"})).unwrap_err(), "no such run");
        assert_eq!(s.list("bob").len(), 1);
        assert!(t.call("run_delete", &json!({"id": "run-a"})).unwrap().contains("deleted"));
        assert_eq!(s.list("ada").iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["run-b"]);
        assert_eq!(*a.lock().unwrap(), [("runs.delete".to_string(), "run-a".to_string())]);
        assert_eq!(t.call("run_delete", &json!({"id": "run-a"})).unwrap_err(), "no such run", "a second delete finds nothing");
        assert!(t.describe("run_delete", &json!({"id": "run-b"})).contains("Delete the run run-b"));
    }
