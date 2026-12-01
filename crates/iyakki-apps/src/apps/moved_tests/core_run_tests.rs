// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use std::collections::HashMap;
    pub use std::sync::{Arc, Mutex, PoisonError};
    pub use iyakki_agent_api::{ChatRun, ExtRunSpec, RunRequest, RunStarter};
    pub use iyakki_shared::agent::{RunLimits, ToolDef};
    pub use iyakki_shared::chat::{Message, Role};
    pub use iyakki_shared::context::ContextOptions;
    pub use iyakki_shared::toolblock::COMPACT_PROMPT as AGENT_SYSTEM_PROMPT;
    pub use iyakki_chatrun::apps::RunCx;
}
use moved_names::*;
use iyakki_chatrun::apps::core_run::*;

    /// A scripted `ChatRuns`: what a core says to the program over the socket, with every call the program made noted, and no clock.
    #[derive(Default)]
    struct Script {
        state: Mutex<ScriptState>,
    }
    #[derive(Default)]
    struct ScriptState {
        events: Vec<iyakki_shared::agent::RunEvent>,
        said: Vec<String>,
        started: Option<RunRequest>,
        refuse: bool,
        done: bool,
    }
    impl Script {
        fn said(&self) -> Vec<String> {
            self.state.lock().unwrap().said.clone()
        }
    }
    impl iyakki_agent_api::ChatRuns for Script {
        fn start(&self, req: RunRequest) -> Result<String, String> {
            let mut st = self.state.lock().unwrap();
            if st.refuse {
                return Err("The agent is not enabled for your account.".into());
            }
            st.started = Some(req);
            Ok("run-1".into())
        }
        fn poll(&self, user: &str, run: &str) -> Vec<iyakki_shared::agent::RunEvent> {
            let mut st = self.state.lock().unwrap();
            st.said.push(format!("poll {user} {run}"));
            std::mem::take(&mut st.events)
        }
        fn is_done(&self, _user: &str, _run: &str) -> bool {
            let st = self.state.lock().unwrap();
            st.done || (st.events.is_empty() && st.said.iter().any(|s| s == "cancel"))
        }
        fn decide(&self, _user: &str, _run: &str, call: &str, v: iyakki_shared::agent::Verdict) -> Result<(), String> {
            self.state.lock().unwrap().said.push(format!("decide {call} {v:?}"));
            Ok(())
        }
        fn cancel(&self, _user: &str, _run: &str) -> Result<(), String> {
            self.state.lock().unwrap().said.push("cancel".into());
            Ok(())
        }
        fn pause(&self, _user: &str, _run: &str) -> Result<(), String> {
            self.state.lock().unwrap().said.push("pause".into());
            Ok(())
        }
        fn forget(&self, _user: &str, _run: &str) {
            self.state.lock().unwrap().said.push("forget".into());
        }
    }

    #[test]
    fn a_run_of_the_core_is_the_run_the_chat_reads_events_from_and_the_core_forgets_it_when_the_chat_lets_it_go() {
        use iyakki_shared::agent::RunEvent;
        let runs = Arc::new(Script::default());
        let evs = vec![RunEvent::Model { text: "hi".into(), calls: vec![] }, RunEvent::Final { text: "hello".into() }];
        {
            let mut st = runs.state.lock().unwrap();
            st.events = evs.clone();
            st.done = true;
        }
        let mut r = req("ann");
        r.session = "s1".into();
        r.history = vec![Message::user("earlier")];
        let mut run = remote_run(runs.clone(), r.clone()).unwrap();
        assert_eq!(run.id(), "run-1");
        assert_eq!(runs.state.lock().unwrap().started.as_ref(), Some(&r), "the core got the request as it was");
        assert_eq!(run.poll(), evs, "the events of the core, in order");
        assert!(run.poll().is_empty(), "and only once");
        assert!(run.is_done());
        let run = run.in_session("s1");
        drop(run);
        let said = runs.said();
        assert_eq!(said.last().map(String::as_str), Some("forget"), "{said:?}");
        assert!(!said.contains(&"cancel".to_string()), "a run that is over is not cancelled: {said:?}");
    }

    #[test]
    fn the_persons_answer_to_an_approval_card_and_the_stop_and_pause_buttons_reach_the_core() {
        use iyakki_shared::agent::Verdict;
        let runs = Arc::new(Script::default());
        let mut run = remote_run(runs.clone(), req("ann")).unwrap();
        run.decide("c1", Verdict::Approve);
        run.decide("c2", Verdict::Deny);
        run.pause();
        run.cancel();
        let said = runs.said();
        assert_eq!(said.iter().filter(|s| s.starts_with("decide")).count(), 2, "{said:?}");
        assert!(said.iter().any(|s| s.starts_with("decide c1")) && said.iter().any(|s| s.starts_with("decide c2")), "{said:?}");
        assert!(said.contains(&"pause".to_string()) && said.contains(&"cancel".to_string()), "{said:?}");
    }

    #[test]
    fn a_chat_that_drops_a_run_that_still_goes_stops_it_first_and_a_refused_start_is_the_cores_sentence() {
        let runs = Arc::new(Script::default());
        let run = remote_run(runs.clone(), req("ann")).unwrap();
        drop(run);
        let said = runs.said();
        let (cancel, forget) = (said.iter().position(|s| s == "cancel"), said.iter().position(|s| s == "forget"));
        assert!(cancel.is_some() && forget.is_some() && cancel < forget, "stopped, then forgotten: {said:?}");
        let runs = Arc::new(Script::default());
        runs.state.lock().unwrap().refuse = true;
        let err = remote_run(runs, req("ann")).err().unwrap();
        assert_eq!(err, "The agent is not enabled for your account.");
    }

    fn starter(tag: &'static str) -> CoreRunStarter {
        CoreRunStarter::new(Arc::new(move |user| (user == "root").then(|| crate::apps::tests::cx_with_admin_store(tag).0)))
    }

    fn req(user: &str) -> RunRequest {
        RunRequest { user: user.into(), prompt: "hello".into(), ..Default::default() }
    }

    #[test]
    fn an_unknown_account_and_an_agent_that_is_not_configured_are_refused_by_name() {
        let s = starter("core-run-refuse");
        assert!(s.start(&req("nobody")).err().unwrap().contains("no account"));
        let mut r = req("root");
        r.ext = Some("claude".into());
        assert!(s.start(&r).err().unwrap().contains("no longer configured"));
    }

    #[test]
    fn an_account_run_starts_in_the_core_with_the_chats_grants_kept_per_session() {
        let s = starter("core-run-start");
        let mut r = req("root");
        r.session = "s1".into();
        let run = s.start(&r).expect("the core builds the chain and starts the run");
        assert!(!run.id().is_empty());
        run.cancel();
        let (a, b) = (s.grants_for("root", "s1").unwrap(), s.grants_for("root", "s1").unwrap());
        assert!(Arc::ptr_eq(&a, &b), "one chat session keeps one set of grants");
        assert!(s.grants_for("root", "").is_none(), "a run without a chat session keeps none");
    }

    #[test]
    fn a_workspace_run_starts_in_the_core_with_the_project_given_by_name() {
        let s = starter("core-run-project");
        let root = std::env::temp_dir().join(format!("iyakki-core-run-project-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut r = req("root");
        r.session = "s2".into();
        r.project = Some(("demo".into(), root.display().to_string()));
        let run = s.start(&r).expect("the core builds the workspace chain from the name and the folder");
        run.cancel();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_attached_state_is_resolved_only_by_its_name_for_its_owner_and_only_as_its_kind() {
        let reg = ScopeRegistry::default();
        let cluster = Scope::Cluster(crate::apps::chat::ClusterLink { slot: Default::default(), namespace: "dev".into(), runner: Arc::new(iyakki_shared::wsexec::FakeRunner::new(&[])) });
        let name = reg.attach("root", cluster);
        assert!(name.starts_with("cluster:"));
        assert!(matches!(reg.get("root", &name), Ok(Scope::Cluster(_))));
        assert!(reg.get("ann", &name).is_err(), "another account cannot use the name");
        reg.detach(&name);
        assert!(reg.get("root", &name).is_err(), "a detached name is gone");
        // a name of the wrong kind in a request is refused by the starter
        let s = starter("core-run-scope-kind");
        let n2 = scopes().attach("root", Scope::Cluster(crate::apps::chat::ClusterLink { slot: Default::default(), namespace: "dev".into(), runner: Arc::new(iyakki_shared::wsexec::FakeRunner::new(&[])) }));
        let mut r = req("root");
        r.dash = Some(n2.clone());
        assert!(s.start(&r).err().unwrap().contains("not a dashboard"));
        r.dash = Some("dash:999999".into());
        assert!(s.start(&r).err().unwrap().contains("no attached state"));
        scopes().detach(&n2);
    }
