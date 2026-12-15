//! F-SDK-7490n (test first): the adapter that lets the model chooser's Manage models dialog work through the Agents port of Settings, with the tile's own state model
//! (`tiles::state_of`): no second state machine, the same words and the same rule for which button a state allows.

use crate::managedialog::AgentsManage;
use crate::ports::MemAgents;
use iyakki_ui_sdk::modelmanage::{ManageAction, ManagePort};

fn adapter() -> (AgentsManage, MemAgents) {
    let mem = MemAgents::new(true);
    (AgentsManage::new(Box::new(mem.clone())), mem)
}

#[test]
fn the_dialog_rows_use_the_tiles_state_words_and_allowed_buttons() {
    let (mut a, _m) = adapter();
    let rows = a.agents();
    let claude = rows.iter().find(|r| r.id == "claude-code").unwrap();
    let copilot = rows.iter().find(|r| r.id == "github-copilot").unwrap();
    assert_eq!((claude.state.as_str(), claude.actions.clone()), ("Ready", vec![ManageAction::Test, ManageAction::SignOut]));
    assert_eq!((copilot.state.as_str(), copilot.actions.clone()), ("Not installed", vec![ManageAction::Install]));
    assert_eq!(claude.models, vec!["default", "big"]);
}

#[test]
fn install_sign_out_and_test_go_to_the_settings_port() {
    let (mut a, m) = adapter();
    assert!(a.agent_action("github-copilot", ManageAction::Install).is_ok());
    assert_eq!(m.installs(), vec!["github-copilot"]);
    assert!(a.agent_action("claude-code", ManageAction::SignOut).is_ok());
    assert_eq!(m.logins(), vec![("claude-code".to_string(), true)]);
    assert!(a.agent_action("claude-code", ManageAction::Test).is_ok());
}

#[test]
fn a_refusal_of_the_port_comes_back_as_its_own_sentence() {
    let (mut a, m) = adapter();
    m.refuse_next("Installing needs the administrator.");
    assert_eq!(a.agent_action("github-copilot", ManageAction::Install), Err("Installing needs the administrator.".into()));
}

#[test]
fn the_default_model_is_set_for_that_agent_only_to_one_of_its_models() {
    let (mut a, m) = adapter();
    assert!(a.set_default_model("claude-code", "big").is_ok());
    assert_eq!(m.row("claude-code").unwrap().model, "big");
    assert!(a.set_default_model("claude-code", "nonsense").is_err());
    assert_eq!(m.row("claude-code").unwrap().model, "big");
}

#[test]
fn the_models_tab_is_not_this_adapters_and_says_so_in_words() {
    let (mut a, _m) = adapter();
    assert!(a.models().is_empty());
    assert!(a.add_local_model("x").unwrap_err().contains("Settings, Models"));
}
