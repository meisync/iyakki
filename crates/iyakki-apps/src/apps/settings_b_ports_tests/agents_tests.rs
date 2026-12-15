//! The `agents` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::apps_port::AgentsPort;
use iyakki_extagentx::{Auth, Mode, Status};

fn ready(version: &str) -> Status {
    Status { installed: true, version: version.into(), auth: Auth::SignedIn("amy".into()), mode: Mode::Bridged, chip: "ready".into(), fix: String::new() }
}

fn rig(tag: &str, admin: bool) -> (FakeB, SettingsApp) {
    let p = FakeB::new(admin, temp_dir(tag));
    p.agents.status.lock().unwrap().insert(iyakki_extagentx::CLAUDE_CODE.into(), ready("2.1.0"));
    (p, app_on(&format!("{tag}-app"), Tab::Agents))
}

#[test]
fn the_list_has_both_built_in_agents_and_a_custom_one_is_saved_audited_and_removed_after_a_question() {
    let (p, mut a) = rig("b-ag-custom", true);
    assert_eq!(SettingsApp::agent_ids(&p).len(), 2);
    let f = Form::new("c").text("Id", "aider", "").text("Name", "Aider", "").text("Command", "aider --message {prompt}", "").text("Key", "", "").text("Models", "", "");
    let r = a.agents_submit(&p, &FormKind::AgentCustom(None), &f).unwrap();
    assert!(r.unwrap().contains("aider"));
    assert_eq!(SettingsApp::agent_ids(&p).len(), 3);
    a.sel[a.tab] = 2;
    a.handle_agents(&Key::Char('R'), &p);
    let Some(Modal::Confirm(kind, _)) = a.modal.take() else { panic!("removing asks first") };
    assert!(a.agents_confirm(&p, &kind));
    assert_eq!(SettingsApp::agent_ids(&p).len(), 2);
    assert!(p.audited().iter().any(|(a, s)| a == "settings.agents" && s.contains("Removed `aider`")));
}

#[test]
fn a_choice_is_saved_audited_and_a_user_is_refused_but_may_sign_in() {
    let (p, mut a) = rig("b-ag-choice", true);
    a.handle_agents(&Key::Char('u'), &p);
    assert_eq!(p.agents_cfg().default.as_deref(), Some(iyakki_extagentx::CLAUDE_CODE));
    a.handle_agents(&Key::Char('x'), &p);
    assert!(!p.agents_cfg().claude.enabled);
    a.handle_agents(&Key::Char('U'), &p);
    assert_eq!(p.agents_cfg().default, None);
    assert_eq!(p.audited().len(), 3);
    p.admin.store(false, Ordering::SeqCst);
    a.handle_agents(&Key::Char('u'), &p);
    assert_eq!(p.agents_cfg().default, None);
    assert!(p.audited().iter().any(|(a, _)| a == "settings.denied"));
    a.handle_agents(&Key::Char('l'), &p);
    assert_eq!(crate::agent_login::take_request(), Some((iyakki_extagentx::CLAUDE_CODE, false)), "a plain person may sign in: the dialog is asked for");
}

#[test]
fn auto_needs_a_question_and_the_model_is_checked_and_remembered() {
    let (p, mut a) = rig("b-ag-auto", true);
    a.handle_agents(&Key::Char('a'), &p);
    let Some(Modal::Confirm(kind, _)) = a.modal.take() else { panic!("Auto asks first") };
    assert!(!p.agents_cfg().claude.allow_auto);
    assert!(a.agents_confirm(&p, &kind));
    assert!(p.agents_cfg().claude.allow_auto);
    let id = iyakki_extagentx::CLAUDE_CODE.to_string();
    let bad = a.agents_submit(&p, &FormKind::AgentModel(id.clone()), &Form::new("m").text("Model id", "bad model; rm", "")).unwrap();
    assert!(bad.unwrap_err().contains("letters, digits"));
    let ok = a.agents_submit(&p, &FormKind::AgentModel(id), &Form::new("m").text("Model id", "claude-sonnet-5", "")).unwrap();
    assert!(ok.unwrap().contains("remembered"));
    assert_eq!(p.agents_cfg().claude.model, "claude-sonnet-5");
    assert!(p.agents_cfg().claude.custom_models.contains(&"claude-sonnet-5".to_string()));
}

#[test]
fn detect_asks_the_status_cache_and_install_shows_the_plan_and_runs_only_after_the_yes() {
    let (p, mut a) = rig("b-ag-install", true);
    a.handle_agents(&Key::Char('d'), &p);
    assert_eq!(*p.agents.refreshed.lock().unwrap(), 1);
    a.handle_agents(&Key::Char('i'), &p);
    assert!(said(&a).is_some_and(|m| m.contains("already installed")));
    p.agents.status.lock().unwrap().clear();
    *p.agents.install_plan.lock().unwrap() = Some("npm install -g the-agent".into());
    a.handle_agents(&Key::Char('i'), &p);
    let Some(Modal::Confirm(kind, text)) = a.modal.take() else { panic!("install asks first") };
    assert!(text.contains("npm install -g the-agent") && p.agents.installed.lock().unwrap().is_empty());
    assert!(a.agents_confirm(&p, &kind));
    assert_eq!(*p.agents.installed.lock().unwrap(), vec!["claude-code".to_string()]);
    assert!(p.audited().iter().any(|(a, s)| a == "cli.install" && s == "claude-code"));
    *p.agents.install_refusal.lock().unwrap() = Some("no network".into());
    a.agents_confirm(&p, &kind);
    assert_eq!(failed(&a).as_deref(), Some("no network"));
}

#[test]
fn the_test_runs_on_a_worker_through_the_port_and_only_after_the_yes() {
    let (p, mut a) = rig("b-ag-test", true);
    a.handle_agents(&Key::Char('t'), &p);
    let Some(Modal::Confirm(kind, text)) = a.modal.take() else { panic!("the test asks first") };
    assert!(text.contains("ONE tiny request") && p.agents.tests.lock().unwrap().is_empty());
    assert!(a.agents_confirm(&p, &kind));
    assert!(a.is_busy());
    super::finish_jobs(&mut a);
    assert_eq!(p.agents.tests.lock().unwrap().len(), 1);
    assert!(p.audited().iter().any(|(a, s)| a == "agents.test" && s == iyakki_extagentx::CLAUDE_CODE));
}

#[test]
fn the_page_draws_in_every_state_at_five_sizes() {
    let (p, mut a) = rig("b-ag-draw", true);
    p.agents.status.lock().unwrap().insert(iyakki_extagentx::COPILOT.into(), Status { installed: true, version: String::new(), auth: Auth::SignedOut, mode: Mode::Advisor, chip: "sign in".into(), fix: "Run gh auth login.".into() });
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_agents(&mut g, r, 1.0, &p);
        a.sel[a.tab] = 1;
        let (mut g, r) = blank(w, h);
        a.render_agents(&mut g, r, 1.0, &p);
        a.sel[a.tab] = 0;
    }
    assert_eq!(SettingsApp::agent_ids(&p).len(), 2);
}
