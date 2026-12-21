//! F-SDK-7490n (test first): the adapter that lets the model chooser's Manage models dialog work through the Agents port of Settings, with the tile's own state model
//! (`tiles::state_of`): no second state machine, the same words and the same rule for which button a state allows.

use crate::managedialog::AgentsManage;
use crate::ports::MemAgents;
use iyakki_ui_sdk::modelmanage::{ManageAction, ManagePort};
use std::time::Duration;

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

// ---- KI-25000 ----

#[test]
fn a_running_install_gives_the_dialog_its_percent_line_elapsed_and_a_cancel_button() {
    let (mut a, m) = adapter();
    a.agent_action("github-copilot", ManageAction::Install).unwrap();
    m.advance();
    let row = a.agents().into_iter().find(|r| r.id == "github-copilot").unwrap();
    assert_eq!(row.state, "Installing");
    assert_eq!(row.actions, vec![ManageAction::Cancel]);
    let job = row.job.expect("the job of a running install");
    assert_eq!(job.percent, Some(25));
    assert!(job.line.contains("Download") && job.failed.is_none(), "{job:?}");
    assert!(!job.tail.is_empty());
}

#[test]
fn a_failed_install_gives_the_why_the_last_lines_and_retry_which_starts_the_install_again() {
    let (mut a, m) = adapter();
    m.fail_next_install("the download stopped at 3 of 9 MB");
    a.agent_action("github-copilot", ManageAction::Install).unwrap();
    for _ in 0..4 {
        m.advance();
    }
    let row = a.agents().into_iter().find(|r| r.id == "github-copilot").unwrap();
    assert_eq!(row.state, "Problem");
    assert_eq!(row.actions, vec![ManageAction::Retry]);
    let job = row.job.unwrap();
    assert!(job.failed.unwrap().contains("the download stopped at 3 of 9 MB"));
    assert!(job.tail.iter().any(|l| l.contains("failed")), "{:?}", job.tail);
    a.agent_action("github-copilot", ManageAction::Retry).unwrap();
    assert_eq!(m.installs(), vec!["github-copilot", "github-copilot"]);
}

#[test]
fn cancel_stops_the_install_through_the_port() {
    let (mut a, m) = adapter();
    a.agent_action("github-copilot", ManageAction::Install).unwrap();
    assert!(a.agent_action("github-copilot", ManageAction::Cancel).unwrap().contains("cancel"));
    let row = a.agents().into_iter().find(|r| r.id == "github-copilot").unwrap();
    assert_eq!(row.state, "Not installed");
    drop(m);
}

// ---- KI-25001: after the vendor sign-in the dialog looks again by itself and says Ready or why not ----

fn signed_out_copilot() -> (AgentsManage, MemAgents) {
    let mem = MemAgents::new(true);
    mem.set_installed("github-copilot");
    (AgentsManage::new(Box::new(mem.clone())).with_recheck(Duration::ZERO), mem)
}

#[test]
fn after_the_sign_in_button_the_dialog_looks_again_by_itself_and_shows_ready() {
    let (mut a, m) = signed_out_copilot();
    assert_eq!(a.agents().iter().find(|r| r.id == "github-copilot").unwrap().state, "Sign in needed");
    a.agent_action("github-copilot", ManageAction::SignIn).unwrap();
    m.forget_jobs();
    m.signed_in_at_next_check("github-copilot");
    let before = m.checks();
    let row = a.agents().into_iter().find(|r| r.id == "github-copilot").unwrap();
    assert!(m.checks() > before, "the dialog asked for a new look");
    assert_eq!(row.state, "Ready", "{row:?}");
}

#[test]
fn a_sign_in_that_did_not_work_stays_in_words_with_check_again_and_keeps_looking() {
    let (mut a, m) = signed_out_copilot();
    a.agent_action("github-copilot", ManageAction::SignIn).unwrap();
    m.forget_jobs();
    let row = a.agents().into_iter().find(|r| r.id == "github-copilot").unwrap();
    assert_eq!(row.state, "Sign in needed");
    assert!(row.actions.contains(&ManageAction::Check), "{:?}", row.actions);
    assert!(row.detail.contains("not signed in") || row.detail.to_lowercase().contains("sign"), "{}", row.detail);
    let n = m.checks();
    assert!(a.agent_action("github-copilot", ManageAction::Check).is_ok());
    assert!(m.checks() > n, "Check again looks at the program");
    m.signed_in_at_next_check("github-copilot");
    assert_eq!(a.agents().into_iter().find(|r| r.id == "github-copilot").unwrap().state, "Ready");
}

#[test]
fn an_install_that_ends_makes_one_look_so_the_row_is_not_stale() {
    let (mut a, m) = adapter();
    a.agent_action("github-copilot", ManageAction::Install).unwrap();
    assert_eq!(a.agents().iter().find(|r| r.id == "github-copilot").unwrap().state, "Installing");
    let n = m.checks();
    for _ in 0..4 {
        m.advance();
    }
    a.agents();
    assert!(m.checks() > n, "the end of the install made a look");
}
