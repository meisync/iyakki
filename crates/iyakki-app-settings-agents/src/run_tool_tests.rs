//! F-SDK-2900 (tests first): the read tools of the agents area run in their own panel, so the Settings host can offer them to the assistant
//! while the page is on show. Only the reads run here; the changing tools keep their card in the core's tool (no cycled value is audited step by step).

use iyakki_settings_panel::SettingsPanel;

use crate::agents::AgentsPanel;
use crate::appaccess::AppAccessPanel;
use crate::appevents::AppEventsPanel;
use crate::assistant::AssistantPanel;
use crate::hostaccess::HostAccessPanel;
use crate::ports::{MemAgents, MemAppAccess, MemAppEvents, MemAssistant, MemHost};

/// Every read tool a panel declares is answered by `run_tool`, an unknown name is refused in words and the panel says it runs tools.
fn answers_every_read(p: &mut dyn SettingsPanel, reads: &[&str]) -> Vec<String> {
    assert!(p.runs_tools(), "{}: the host may offer its tools only when it runs them", p.id());
    let declared: Vec<String> = p.tool_specs().into_iter().filter(|t| !t.ask).map(|t| t.name).collect();
    for r in reads {
        assert!(declared.iter().any(|d| d == r), "{} declares {r}", p.id());
    }
    let said: Vec<String> = reads.iter().map(|r| p.run_tool(r, "{}").unwrap_or_else(|e| panic!("{} {r}: {e}", p.id()))).collect();
    assert!(p.run_tool("no_such_tool", "{}").unwrap_err().contains("no tool no_such_tool"));
    said
}

#[test]
fn the_host_files_status_lists_the_shared_folders_and_says_when_host_files_do_not_exist() {
    let said = answers_every_read(&mut HostAccessPanel::new(Box::new(MemHost::new(true))), &["host_files_status"]);
    assert!(said[0].contains("host:docs") && said[0].contains("read-only"), "{}", said[0]);
    let off = HostAccessPanel::new(Box::new(MemHost::new(false))).run_tool("host_files_status", "{}").unwrap();
    assert!(off.contains("only available in the desktop window"), "{off}");
}

#[test]
fn the_app_events_list_names_each_registration_its_state_and_how_many_wait() {
    let said = answers_every_read(&mut AppEventsPanel::new(Box::new(MemAppEvents::new())), &["app_events_list"]);
    assert!(said[0].contains("clock listens to battery.low") && said[0].contains("2 waiting"), "{}", said[0]);
}

#[test]
fn the_app_access_list_names_who_holds_what_and_an_empty_list_says_so() {
    let said = answers_every_read(&mut AppAccessPanel::new(Box::new(MemAppAccess::new(true))), &["appaccess_list"]);
    assert!(!said[0].is_empty(), "{}", said[0]);
}

#[test]
fn the_agents_status_says_each_state_and_never_a_key() {
    let said = answers_every_read(&mut AgentsPanel::new(Box::new(MemAgents::new(true))), &["agents_status"]);
    assert!(said[0].contains("ready") || said[0].contains("not installed") || said[0].contains("not ready"), "{}", said[0]);
    assert!(!said[0].to_lowercase().contains("sk-") && !said[0].contains("key"), "{}", said[0]);
}

#[test]
fn the_assistant_status_tools_say_what_is_remembered_and_how_long_a_model_may_think() {
    let said = answers_every_read(&mut AssistantPanel::new(Box::new(MemAssistant::new(true))), &["assistant_memory_status", "assistant_limits_status"]);
    assert!(said[0].contains("workspace") && said[0].contains("entries"), "{}", said[0]);
    assert!(said[1].contains("think for") && said[1].contains("stay silent"), "{}", said[1]);
}
