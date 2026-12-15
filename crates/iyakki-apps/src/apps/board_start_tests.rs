//! F-SDK-6201: the shell's board starts agents on ready rows through the core's task manager when no AI IDE hosts the board. The manager here is a fake that records every
//! `spawn`; the real manager is the same one the IDE's Tasks tab uses (`ide_tasks_run::shared_manager`). How to remove: delete this file, its `mod` line in `board_sdk.rs`,
//! `start_agents_through` and the branch at the top of `assign`.

use std::sync::Mutex;

use iyakki_agent_api::TaskMgr;
use iyakki_shared::tasks::NewTask;

use super::*;

#[derive(Default)]
struct Mgr {
    spawned: Mutex<Vec<NewTask>>,
    owned: Vec<String>,
    /// The manager refuses the spawn after this many have been started.
    refuse_after: Option<usize>,
}

impl TaskMgr for Mgr {
    fn spawn(&self, n: NewTask) -> Result<String, String> {
        let mut s = self.spawned.lock().unwrap();
        if self.refuse_after.is_some_and(|k| s.len() >= k) {
            return Err("Too many tasks are running; wait for one to finish.".into());
        }
        s.push(n);
        Ok(format!("t{}", s.len()))
    }
    fn owner_of(&self, row: &str) -> Option<String> {
        self.owned.iter().any(|r| r == row).then(|| "Agent 1".to_string())
    }
}

fn feats() -> Vec<(String, String)> {
    (1..=9).map(|n| (format!("F-A-0{n}"), format!("Row {n}"))).collect()
}

fn ids(n: &[u32]) -> Vec<String> {
    n.iter().map(|n| format!("F-A-0{n}")).collect()
}

#[test]
fn each_chosen_row_becomes_one_task_named_like_the_ides_tasks_tab_names_it() {
    let m = Mgr::default();
    let said = start_agents_through(&m, &feats(), &ids(&[1, 2])).unwrap();
    assert_eq!(said, "Started 2 agents on the ready rows.");
    let s = m.spawned.lock().unwrap();
    assert_eq!((s[0].title.as_str(), s[0].goal.as_str(), s[0].rows.clone()), ("F-A-01 Row 1", "Do board row F-A-01: Row 1", vec!["F-A-01".to_string()]));
    assert!(!s[0].override_deps, "dependencies are never overridden from this screen");
    assert_eq!(start_agents_through(&Mgr::default(), &feats(), &ids(&[3])).unwrap(), "Started 1 agent on the ready rows.");
}

#[test]
fn at_most_six_start_at_once_and_the_answer_says_how_many_wait() {
    let m = Mgr::default();
    let said = start_agents_through(&m, &feats(), &ids(&[1, 2, 3, 4, 5, 6, 7, 8])).unwrap();
    assert_eq!(m.spawned.lock().unwrap().len(), 6);
    assert!(said.starts_with("Started 6 agents") && said.contains("2 more row(s) wait") && said.contains("at most 6"), "{said}");
}

#[test]
fn a_row_with_an_agent_or_not_on_the_board_is_named_and_skipped_and_nothing_started_is_an_error() {
    let m = Mgr { owned: ids(&[2]), ..Default::default() };
    let said = start_agents_through(&m, &feats(), &["F-A-01".into(), "F-A-02".into(), "F-Z-99".into()]).unwrap();
    assert!(said.contains("Started 1 agent") && said.contains("Skipped, already has an agent: F-A-02") && said.contains("Not on the board: F-Z-99"), "{said}");
    let none = Mgr { owned: ids(&[2]), ..Default::default() };
    let e = start_agents_through(&none, &feats(), &["F-A-02".into(), "F-Z-99".into()]).unwrap_err();
    assert!(e.contains("No agent was started") && e.contains("F-Z-99") && e.contains("F-A-02"), "{e}");
    assert!(none.spawned.lock().unwrap().is_empty());
}

#[test]
fn a_refusal_of_the_manager_is_said_in_its_words_before_or_after_some_started() {
    let first = Mgr { refuse_after: Some(0), ..Default::default() };
    assert_eq!(start_agents_through(&first, &feats(), &ids(&[1])).unwrap_err(), "Too many tasks are running; wait for one to finish.");
    let later = Mgr { refuse_after: Some(1), ..Default::default() };
    let said = start_agents_through(&later, &feats(), &ids(&[1, 2, 3])).unwrap();
    assert!(said.starts_with("Started 1 agent(s), then the task manager said: Too many tasks"), "{said}");
}

#[test]
fn a_read_only_workspace_and_an_empty_choice_start_nothing_and_a_board_with_no_core_says_where() {
    let path = std::env::temp_dir().join(format!("iyakki-board-start-{}", std::process::id())).join("FEATURES.md");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "# Board\n\n| ID | Feature | Phase | Status | Priority | Notes |\n|---|---|---|---|---|---|\n| F-A-01 | First | P1 | planned | P1 | |\n").unwrap();
    let mut ro = CoreBoardPort::with_file(path.clone(), true);
    assert_eq!(ro.assign(&["F-A-01".to_string()], "").unwrap_err(), READ_ONLY);
    assert!(ro.assign(&[], "").unwrap_err().contains("at least one"));
    // no core and no IDE: the old sentence, which says where agents start
    let mut p = CoreBoardPort::with_file(path, false);
    assert_eq!(p.assign(&["F-A-01".to_string()], "").unwrap_err(), IDE_STARTS_AGENTS);
}

// F-SDK-6202: a typed message to a running Autopilot without the AI IDE goes into the run's queue file; a task agent, a finished Autopilot and an unknown key are refused in words.
#[test]
fn a_typed_message_reaches_a_running_autopilot_through_its_queue_file_and_nobody_else() {
    use iyakki_ui_sdk::board::AgentCmd;
    let dir = std::env::temp_dir().join(format!("iyakki-board-msg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("FEATURES.md");
    std::fs::write(&path, "# Board\n\n| ID | Feature | Phase | Status | Priority | Notes |\n|---|---|---|---|---|---|\n| F-A-01 | First | P1 | planned | P1 | |\n").unwrap();
    iyakki_shared::assign::update(&dir, |d| {
        d.register("autopilot:s1", "autopilot", "assistant", &[], "s1", 1);
        d.register("t1", "task", "assistant", &[], "t1", 1);
        d.register("autopilot:old", "autopilot", "assistant", &[], "old", 1);
        d.set_state("autopilot:old", iyakki_shared::assign::AState::Done, "finished", 2);
    });
    let mut p = CoreBoardPort::with_file(path.clone(), false);
    let said = p.agent_command("autopilot:s1", &AgentCmd::Message("use the shared helper".into())).unwrap();
    assert!(said.contains("next step"), "{said}");
    assert_eq!(iyakki_shared::runmsg::take(&dir, "autopilot:s1"), ["use the shared helper"], "the run reads it from its own queue file");
    for (key, why) in [("t1", "Only an Autopilot"), ("autopilot:old", "Only an Autopilot"), ("nobody", "no agent")] {
        let e = p.agent_command(key, &AgentCmd::Message("hi".into())).unwrap_err();
        assert!(e.contains(why), "{key}: {e}");
        assert_eq!(iyakki_shared::runmsg::waiting(&dir, key), 0, "nothing was queued for {key}");
    }
    assert!(p.agent_command("autopilot:s1", &AgentCmd::Message("   ".into())).unwrap_err().contains("nothing to send"));
    // a read-only workspace sends nothing
    let mut ro = CoreBoardPort::with_file(path, true);
    assert_eq!(ro.agent_command("autopilot:s1", &AgentCmd::Message("hi".into())).unwrap_err(), READ_ONLY);
    assert_eq!(iyakki_shared::runmsg::waiting(&dir, "autopilot:s1"), 0);
}
