//! The Agents panel on the in-memory port: the list and the rules of the selected agent are drawn from the port, every change asks where the old page asked and is
//! audited as `settings.agents`, a non-administrator is refused, a refusal of the port is shown and is not audited as done, the test of an agent runs as a polled job
//! (busy shown while it runs, its answer when it ends), and the page draws at five sizes.

use super::kit_tests::*;
use crate::agents::AgentsPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;

type H = Host<PanelApp<AgentsPanel>>;

fn page(admin: bool) -> (MemAgents, H) {
    let m = MemAgents::new(admin);
    let h = host(AgentsPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

/// Answer the open question: the confirming button is the keyboard's, unless the question is a dangerous one (then Right first).
fn yes(h: &mut H, danger: bool) {
    if danger {
        press(h, UiKey::Right);
    }
    press(h, UiKey::Enter);
}

fn said(h: &H) -> (bool, String) {
    h.app.p.status().cloned().expect("a status line")
}

fn tick(h: &mut H) {
    h.record();
    h.event(&UiEvent::Tick);
}

#[test]
fn the_panel_is_for_administrators_and_has_a_read_tool_and_a_change_tool_that_asks() {
    let p = AgentsPanel::new(Box::new(MemAgents::new(true)));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("agents", "AgentsPort", "Agents"));
    assert!(p.gate().admin_only);
    let t = p.tool_specs();
    assert_eq!((t[0].name.as_str(), t[0].ask, t[1].name.as_str(), t[1].ask), ("agents_status", false, "agents_set", true));
    assert_eq!(p.summary().unwrap(), "1 of 2 agents ready");
}

#[test]
fn the_agents_and_the_rules_of_the_selected_one_are_drawn_from_the_port() {
    let (_m, mut h) = page(true);
    let l = h.record();
    assert!(has_text(&l, "Claude Code") && has_text(&l, "GitHub Copilot") && has_text(&l, "Not installed"));
    assert!(has_text(&l, "Project context of demo"));
    // the rules of an agent are in its dialog
    tap(&mut h, "Details Claude Code");
    let l = h.record();
    assert!(has_text(&l, "Signed in as a person") && has_text(&l, "Model: the agent's own choice"), "{:?}", l.texts());
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Details GitHub Copilot");
    let l = h.record();
    assert!(has_text(&l, "Install GitHub Copilot to use it in the chat.") && has_text(&l, "Advisor"), "the second agent: what to do and its mode: {:?}", l.texts());
}

#[test]
fn look_again_asks_the_port_and_says_no_model_is_called() {
    let (m, mut h) = page(true);
    key(&mut h, 'd');
    assert_eq!(m.checks(), 1);
    assert!(said(&h).1.contains("no model is called"));
}

#[test]
fn auto_asks_first_then_is_saved_and_audited_and_off_needs_no_question() {
    let (m, mut h) = page(true);
    key(&mut h, 'a');
    assert!(h.app.p.asking().unwrap().contains("Allow the approval mode Auto for Claude Code"));
    assert!(!m.row("claude-code").unwrap().auto, "nothing before the yes");
    yes(&mut h, true);
    assert!(m.row("claude-code").unwrap().auto);
    assert_eq!(said(&h), (true, "Auto is allowed for Claude Code.".into()));
    assert_eq!(m.audited(), vec![("settings.agents".to_string(), "Auto is allowed for Claude Code.".to_string())]);
    key(&mut h, 'a');
    assert!(h.app.p.asking().is_none(), "turning it off asks nothing");
    assert!(!m.row("claude-code").unwrap().auto);
}

#[test]
fn a_turned_down_question_changes_nothing() {
    let (m, mut h) = page(true);
    key(&mut h, 'a');
    press(&mut h, UiKey::Esc);
    assert!(h.app.p.asking().is_none() && !m.row("claude-code").unwrap().auto && m.audited().is_empty());
}

#[test]
fn install_shows_the_plan_asks_and_audits_the_cli_name() {
    let (m, mut h) = page(true);
    key(&mut h, 'i');
    assert!(said(&h).1.contains("already installed"), "claude code is installed");
    press(&mut h, UiKey::Right);
    key(&mut h, 'i');
    assert!(h.app.p.asking().unwrap().contains("Install GitHub Copilot? This runs the installer for github-copilot."));
    yes(&mut h, false);
    assert_eq!(m.installs(), vec!["github-copilot".to_string()]);
    assert!(m.audited().contains(&("cli.install".to_string(), "github-copilot".to_string())));
    assert!(said(&h).1.contains("Installing"));
}

#[test]
fn the_api_key_is_chosen_by_name_from_the_vault_and_a_locked_vault_is_said() {
    let (m, mut h) = page(true);
    key(&mut h, 'k');
    assert!(has_text(&h.record(), "API key for Claude Code"));
    fill(&mut h, &[F::C(1)]);
    assert_eq!(m.key_sets(), vec![("claude-code".to_string(), Some("anthropic-key".to_string()))]);
    assert!(m.row("claude-code").unwrap().key);
    assert!(m.audited()[0].1.contains("anthropic-key"), "the name is audited, there is no secret in it");
    m.no_keys();
    key(&mut h, 'k');
    assert!(said(&h).1.contains("locked or empty") && !said(&h).0);
}

#[test]
fn the_model_is_chosen_from_the_list_or_typed_and_a_bad_id_is_refused_on_the_form() {
    let (m, mut h) = page(true);
    // F-SDK-8304: the model is chosen on the shared tree (type to search, Enter chooses)
    key(&mut h, 'm');
    assert!(has_text(&h.record(), "Claude Code's own choice"), "the first row is the agent's own choice: {:?}", h.record().texts());
    h.event(&UiEvent::Text("Big".into()));
    press(&mut h, UiKey::Enter);
    assert_eq!(m.row("claude-code").unwrap().model, "big");
    assert!(m.audited().contains(&("settings.agents".to_string(), "claude-code model big".to_string())));
    key(&mut h, 'm');
    h.event(&UiEvent::Text("Custom".into()));
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Custom model id for Claude Code"));
    fill(&mut h, &[F::T("bad id!")]);
    assert!(h.app.p.modal_open(), "the form stays open");
    assert!(has_text(&h.record(), "letters, digits and"));
    assert_eq!(m.row("claude-code").unwrap().model, "big");
    for _ in 0..8 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("claude-sonnet-5")]);
    assert_eq!(m.row("claude-code").unwrap().model, "claude-sonnet-5");
    assert!(m.row("claude-code").unwrap().models.iter().any(|x| x.id == "claude-sonnet-5"), "remembered for this agent");
}

#[test]
fn the_switches_the_default_and_hiding_are_saved_and_audited_by_their_words() {
    let (m, mut h) = page(true);
    key(&mut h, 'p');
    assert!(m.row("claude-code").unwrap().pdf && said(&h).1.contains("writing PDF files itself"));
    key(&mut h, 'u');
    assert!(m.row("claude-code").unwrap().default && said(&h).1 == "New chats start with Claude Code.");
    key(&mut h, 'U');
    assert!(!m.row("claude-code").unwrap().default);
    key(&mut h, 'x');
    assert!(!m.row("claude-code").unwrap().shown && said(&h).1.contains("hidden in the model list"));
    key(&mut h, 'v');
    assert!(!said(&h).0 && said(&h).1.contains("Only GitHub Copilot"));
    press(&mut h, UiKey::Right);
    key(&mut h, 'v');
    assert!(said(&h).1.contains("works through IYAKKI's tools") && m.row("github-copilot").unwrap().mode == "bridged");
    assert_eq!(m.audited().len(), 5, "every change that went through is audited, the refused one is not");
}

#[test]
fn a_non_administrator_is_refused_and_nothing_is_changed_or_audited() {
    let (m, mut h) = page(false);
    for c in ['a', 'p', 'u', 'x', 'm', 'k', 't', 'n', 'd'] {
        key(&mut h, c);
        assert_eq!(said(&h), (false, "Only an administrator changes the agents.".into()), "{c}");
        assert!(!h.app.p.modal_open(), "{c}");
    }
    assert!(m.audited().is_empty() && m.checks() == 0 && m.row("claude-code").unwrap().default == false);
}

#[test]
fn a_refusal_of_the_port_is_shown_and_not_audited() {
    let (m, mut h) = page(true);
    m.refuse_next("The settings are busy; try again.");
    key(&mut h, 'u');
    assert_eq!(said(&h), (false, "The settings are busy; try again.".into()));
    assert!(m.audited().is_empty() && !m.row("claude-code").unwrap().default);
    key(&mut h, 'u');
    assert!(said(&h).0 && m.audited().len() == 1);
}

#[test]
fn the_test_asks_first_runs_as_a_polled_job_and_shows_busy_then_the_answer() {
    let (m, mut h) = page(true);
    m.hold_tests(true);
    key(&mut h, 't');
    assert!(h.app.p.asking().unwrap().contains("sends ONE tiny request"));
    assert!(m.audited().is_empty(), "nothing is sent or audited before the yes");
    yes(&mut h, false);
    assert!(m.audited().contains(&("agents.test".to_string(), "claude-code".to_string())));
    tick(&mut h);
    assert!(h.app.p.testing().is_some() && has_text(&h.record(), "Working: testing Claude Code"));
    key(&mut h, 't');
    yes(&mut h, false);
    assert!(!said(&h).0 && said(&h).1.contains("already running"), "a second test is refused while one runs");
    m.release(Ok("Claude Code 1.2.3: answered \u{201c}OK\u{201d}.".into()));
    tick(&mut h);
    assert!(h.app.p.testing().is_none() && said(&h) == (true, "Claude Code 1.2.3: answered \u{201c}OK\u{201d}.".into()));
    m.hold_tests(true);
    key(&mut h, 't');
    yes(&mut h, false);
    m.release(Err("not signed in".into()));
    tick(&mut h);
    assert_eq!(said(&h), (false, "not signed in".into()));
}

#[test]
fn a_custom_agent_is_added_edited_and_removed_after_a_question() {
    let (m, mut h) = page(true);
    key(&mut h, 'n');
    fill(&mut h, &[F::C(2), F::S]);
    fill(&mut h, &[F::T("bad id!"), F::S, F::T("aider --yes"), F::S, F::S]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "letters, digits and dashes"), "the id is refused on the form");
    assert!(m.row("custom:bad id!").is_none());
    press(&mut h, UiKey::Tab);
    for _ in 0..7 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("aider"), F::S, F::S, F::S, F::S]);
    assert!(!h.app.p.modal_open(), "saved: {:?}", said(&h));
    assert!(m.row("custom:aider").is_some() && m.audited().iter().any(|a| a.1.contains("Saved the custom agent `aider`")));
    // select it (the third row), edit and remove it
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    key(&mut h, 'e');
    assert!(has_text(&h.record(), "Edit the custom agent"));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'x');
    assert!(said(&h).1.contains("removed with R"), "a custom agent is not hidden");
    key(&mut h, 'R');
    assert!(h.app.p.asking().unwrap().contains("Remove the custom agent"));
    yes(&mut h, true);
    assert!(m.row("custom:aider").is_none() && said(&h).1 == "Removed `aider`.");
}

#[test]
fn login_is_the_persons_own_and_a_custom_or_missing_program_says_why() {
    let (m, mut h) = page(false);
    key(&mut h, 'l');
    assert_eq!(m.logins(), vec![("claude-code".to_string(), false)], "a person who is not an administrator may sign in");
    key(&mut h, 'o');
    assert_eq!(m.logins().last().unwrap(), &("claude-code".to_string(), true));
    press(&mut h, UiKey::Right);
    key(&mut h, 'l');
    assert!(said(&h).1.contains("not installed yet") && !said(&h).0);
}

#[test]
fn the_project_context_switches_say_what_they_changed_and_need_a_workspace() {
    let (m, mut h) = page(true);
    key(&mut h, 'c');
    assert!(said(&h).1.contains("Agents may add to the project context of demo: never"));
    key(&mut h, 'g');
    assert!(m.context_now().unwrap().share_external && said(&h).1.starts_with("Sharing the context of demo"));
    assert_eq!(m.audited().iter().filter(|a| a.0 == "context.setting").count(), 2);
    m.no_workspace();
    assert!(has_text(&h.record(), "Open a workspace in the AI IDE"));
    key(&mut h, 'c');
    assert!(!said(&h).0 && said(&h).1.contains("Open a workspace"));
}

#[test]
fn escape_leaves_when_nothing_is_open_and_closes_a_form_first() {
    let (_m, mut h) = page(true);
    key(&mut h, 'n');
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.modal_open());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn a_long_list_of_agents_draws_at_five_sizes_and_stays_big_enough() {
    for size in SIZES {
        let m = MemAgents::new(true);
        let mut h = host(AgentsPanel::new(Box::new(m.clone())), size);
        for i in 0..30 {
            m.save_custom(None, &CustomDraft { id: format!("agent-{i}"), name: format!("Agent number {i}"), command: "x".into(), ..Default::default() }).unwrap();
        }
        let l = h.record();
        assert!(big_enough(&l), "{size:?}");
        key(&mut h, 'n');
        assert!(big_enough(&h.record()), "{size:?}: the form");
    }
}

// ---- F-IDE-80: "Resume interrupted work automatically after a restart", per agent, asked first (written before the button)

#[test]
fn resume_after_a_restart_names_the_agent_asks_first_is_saved_and_audited_and_off_needs_no_question() {
    let (m, mut h) = page(true);
    assert!(m.auto_resume_now().is_empty(), "off by default, nobody named");
    key(&mut h, 's');
    let q = h.app.p.asking().expect("a question first");
    assert!(q.contains("Claude Code") && q.contains("approvals of a new start"), "{q}");
    assert!(m.auto_resume_now().is_empty(), "nothing before the yes");
    yes(&mut h, false);
    assert_eq!(m.auto_resume_now(), vec!["claude-code".to_string()]);
    assert_eq!(said(&h).1, "Claude Code may resume interrupted work by itself after a restart.");
    assert!(m.audited().iter().any(|(a, d)| a == "settings.agents" && d.contains("Claude Code") && d.contains("resume")), "{:?}", m.audited());
    key(&mut h, 's');
    assert!(h.app.p.asking().is_none(), "turning it off asks nothing");
    assert!(m.auto_resume_now().is_empty());
}

#[test]
fn a_turned_down_resume_question_changes_nothing_and_the_page_shows_the_setting() {
    let (m, mut h) = page(true);
    key(&mut h, 's');
    press(&mut h, UiKey::Esc);
    assert!(m.auto_resume_now().is_empty() && m.audited().is_empty());
    key(&mut h, 's');
    yes(&mut h, false);
    tap(&mut h, "Details Claude Code");
    let on = |l: &iyakki_ui_sdk::list::DisplayList| l.ops.iter().any(|o| matches!(o, iyakki_ui_sdk::list::Op::Hit(_, x) if x.name == "Resume after restart" && x.state & iyakki_ui_sdk::canvas::Hit::CHECKED != 0));
    assert!(on(&h.record()), "the switch of the dialog shows the setting: {:?}", names(&h.record()));
}

// ---- F-SDK-8304: the model chooser of this page is the shared tree ---------------------------------------------------------------------------------

#[test]
fn the_model_chooser_closes_with_escape_or_cancel_without_a_change_and_stays_inside_the_pane_at_three_sizes_and_text_3x() {
    let (m, mut h) = page(true);
    key(&mut h, 'm');
    press(&mut h, UiKey::Esc);
    assert_eq!(m.row("claude-code").unwrap().model, "", "nothing was chosen");
    assert!(!has_text(&h.record(), "Claude Code's own choice"), "the chooser is shut");
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let m = MemAgents::new(true);
        let mut h = host(AgentsPanel::new(Box::new(m)), (w, hh));
        key(&mut h, 'm');
        for o in &h.record().ops {
            if let iyakki_ui_sdk::list::Op::Hit(r, _) = o {
                assert!(r.x >= -1.0 && r.right() <= w as f32 + 1.0, "{w}x{hh}: a control sticks out: {r:?}");
            }
        }
    }
}

// KI-3938: the login kept in the vault. The panel offers where it is kept (free) and a move that asks first; a no changes nothing.

#[test]
fn the_login_storage_tool_is_free_and_the_move_tool_asks() {
    let (m, mut h) = page(true);
    let t = h.app.p.tool_specs();
    assert!(t.iter().any(|x| x.name == "agents_login_status" && !x.ask));
    assert!(t.iter().any(|x| x.name == "agents_login_move" && x.ask));
    let said = h.app.p.run_tool("agents_login_status", "{}").unwrap();
    assert!(said.contains("plain file"), "{said}");
    assert!(h.app.p.run_tool("agents_login_move", r#"{"agent":"nobody"}"#).is_err(), "only the two agents that keep a login");
    assert!(m.moved().is_empty());
    assert!(h.app.p.run_tool("agents_login_move", r#"{"agent":"claude-code"}"#).unwrap().contains("in your vault"));
    assert_eq!(m.moved(), vec!["claude-code".to_string()]);
    assert!(m.audited().contains(&("agents.login.move".to_string(), "claude-code".to_string())), "the audit names the agent only");
}

#[test]
fn the_move_button_asks_first_moves_on_a_yes_and_changes_nothing_on_a_no() {
    let (m, mut h) = page(true);
    key(&mut h, 'V');
    assert!(h.app.p.asking().unwrap().contains("Move the Claude Code login"));
    press(&mut h, UiKey::Esc);
    assert!(m.moved().is_empty(), "a no moves nothing");
    key(&mut h, 'V');
    yes(&mut h, false);
    assert_eq!(m.moved(), vec!["claude-code".to_string()]);
    assert!(said(&h).1.contains("in your vault"));
    assert!(m.audited().contains(&("agents.login.move".to_string(), "claude-code".to_string())));
}

/// F-SDK-870 (kit): a long form in a short pane moves under a finger's drag (the Settings host gives the finger to the page). Before the kit routed
/// `Gesture` to an open form, the drag was dropped and the form stayed where it was.
#[test]
fn a_long_form_moves_under_a_finger_drag() {
    use iyakki_ui_sdk::event::Gesture;
    let mut h = host(AgentsPanel::new(Box::new(MemAgents::new(true))), (360, 220));
    key(&mut h, 'n');
    fill(&mut h, &[F::C(2), F::S]);
    let before = h.record();
    assert!(has_text(&before, "Add a custom agent"), "the custom agent form is open");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 180.0, y: 110.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -90.0 }));
    assert_ne!(before.to_text(), h.record().to_text(), "the finger moved the form's body");
}

/// F-SDK-5950: the mirror repository of the Copilot cloud agent is read by a free tool and set by a tool that asks (and is audited).
#[test]
fn the_mirror_repository_is_read_for_free_and_set_by_a_tool_that_asks() {
    let mem = MemAgents::new(true);
    let mut p = AgentsPanel::new(Box::new(mem.clone()));
    let specs = p.tool_specs();
    let read = specs.iter().find(|t| t.name == "agents_mirror_status").expect("the read tool");
    let set = specs.iter().find(|t| t.name == "agents_mirror_set").expect("the set tool");
    assert!(!read.ask && set.ask);
    assert!(p.run_tool("agents_mirror_status", "{}").unwrap().contains("route is off"));
    assert!(p.run_tool("agents_mirror_set", r#"{"repo":"not-a-repo"}"#).is_err());
    p.run_tool("agents_mirror_set", r#"{"repo":" meisync/mirror "}"#).unwrap();
    assert!(p.run_tool("agents_mirror_status", "{}").unwrap().contains("meisync/mirror"));
    assert!(mem.audited().iter().any(|(a, _)| a == "agents.mirror"));
    p.run_tool("agents_mirror_set", r#"{"repo":""}"#).unwrap();
    assert!(p.run_tool("agents_mirror_status", "{}").unwrap().contains("route is off"));
}

/// F-SDK-8903 (red first: the page did not pass the chord to the chooser): Ctrl+1 to Ctrl+5 are the vendor chips of the model chooser of Settings, Agents.
#[test]
fn a_ctrl_digit_is_a_vendor_chip_in_the_agents_model_chooser() {
    use iyakki_ui_sdk::event::Mods;
    let (_m, mut h) = page(true);
    key(&mut h, 'm');
    h.record();
    assert!(has_text(&h.record(), "Big"), "the models of the agent are listed before a chip is used");
    h.event(&UiEvent::KeyMod(UiKey::Char('3'), Mods::CTRL));
    let l = h.record();
    assert!(!has_text(&l, "Big"), "Ctrl+3 is GPT, so the models of Claude Code are hidden: {:?}", l.texts());
    h.event(&UiEvent::KeyMod(UiKey::Char('1'), Mods::CTRL));
    assert!(has_text(&h.record(), "Big"), "Ctrl+1 is All again");
}

// F-SDK-9958 (tests first): chat tools for agent accounts. Three new tools ask first; an optional `account` (default `default`) narrows the status and the login tools and names the account of
// `agents_set`; every change is audited by names, and a secret is never in a sentence.

#[test]
fn the_account_tools_are_declared_and_the_changing_ones_ask() {
    let (_m, h) = page(true);
    let t = h.app.p.tool_specs();
    for name in ["agents_account_add", "agents_account_remove", "agents_default_set"] {
        assert!(t.iter().any(|x| x.name == name && x.ask), "{name} asks first");
    }
    for name in ["agents_status", "agents_set", "agents_login_status", "agents_login_move"] {
        let spec = t.iter().find(|x| x.name == name).unwrap();
        assert!(spec.schema.contains("\"account\""), "{name} takes an optional account: {}", spec.schema);
        assert!(!spec.schema.contains("\"required\":[\"account\""), "{name}: the account is optional");
    }
}

#[test]
fn an_account_is_added_listed_made_the_default_and_removed_by_chat_and_each_step_is_audited_by_names() {
    let (m, mut h) = page(true);
    assert!(h.app.p.run_tool("agents_account_add", r#"{"kind":"claude-code","label":"Bad Name"}"#).is_err(), "the label rule");
    assert!(h.app.p.run_tool("agents_account_add", r#"{"kind":"claude-code","label":"default"}"#).is_err(), "default is the first account");
    assert!(h.app.p.run_tool("agents_account_add", r#"{"kind":"nobody","label":"work"}"#).is_err(), "only a known kind");
    assert!(m.audited().is_empty(), "a refusal is not audited as done");
    h.app.p.run_tool("agents_account_add", r#"{"kind":"claude-code","label":"work"}"#).unwrap();
    assert!(h.app.p.run_tool("agents_account_add", r#"{"kind":"claude-code","label":"work"}"#).is_err(), "twice");
    let all = h.app.p.run_tool("agents_status", "{}").unwrap();
    assert!(all.contains("Claude Code") && all.matches("Claude Code").count() >= 2, "both accounts are listed: {all}");
    let only = h.app.p.run_tool("agents_status", r#"{"account":"work"}"#).unwrap();
    assert!(only.contains("work") && !only.contains("GitHub Copilot"), "{only}");
    assert!(h.app.p.run_tool("agents_status", r#"{"account":"nobody"}"#).unwrap().contains("No account"), "an account that is not there says so");
    h.app.p.run_tool("agents_default_set", r#"{"id":"claude-code@work"}"#).unwrap();
    assert!(m.row("claude-code@work").unwrap().default);
    assert!(h.app.p.run_tool("agents_default_set", r#"{"id":"claude-code@nobody"}"#).is_err());
    assert!(h.app.p.run_tool("agents_account_remove", r#"{"id":"claude-code"}"#).is_err(), "the default account stays");
    h.app.p.run_tool("agents_account_remove", r#"{"id":"claude-code@work"}"#).unwrap();
    assert!(m.row("claude-code@work").is_none());
    let a = m.audited();
    for (action, detail) in [("agents.account.add", "claude-code work"), ("agents.default", "claude-code@work"), ("agents.account.remove", "claude-code@work")] {
        assert!(a.contains(&(action.to_string(), detail.to_string())), "{action}: {a:?}");
    }
}

#[test]
fn the_login_tools_take_an_account_and_say_where_another_accounts_login_is_kept_without_a_secret() {
    let (m, mut h) = page(true);
    h.app.p.run_tool("agents_account_add", r#"{"kind":"claude-code","label":"work"}"#).unwrap();
    let said = h.app.p.run_tool("agents_login_status", r#"{"account":"work"}"#).unwrap();
    assert!(said.contains("work") && said.contains("cloud/agents/claude-code/work") && !said.contains("plain file"), "{said}");
    assert!(h.app.p.run_tool("agents_login_status", r#"{"account":"nobody"}"#).unwrap().contains("No account"));
    // a plain-file login belongs to the default account only
    let e = h.app.p.run_tool("agents_login_move", r#"{"agent":"claude-code","account":"work"}"#).unwrap_err();
    assert!(e.contains("default account"), "{e}");
    assert!(m.moved().is_empty());
    h.app.p.run_tool("agents_login_move", r#"{"agent":"claude-code","account":"default"}"#).unwrap();
    assert_eq!(m.moved(), vec!["claude-code".to_string()]);
}

#[test]
fn agents_set_changes_one_setting_of_the_named_account_only_and_is_audited() {
    let (m, mut h) = page(true);
    h.app.p.run_tool("agents_account_add", r#"{"kind":"claude-code","label":"work"}"#).unwrap();
    h.app.p.run_tool("agents_set", r#"{"agent":"claude-code","account":"work","setting":"auto","value":"on"}"#).unwrap();
    assert!(m.row("claude-code@work").unwrap().auto);
    assert!(!m.row("claude-code").unwrap().auto, "the default account is untouched");
    h.app.p.run_tool("agents_set", r#"{"agent":"claude-code","setting":"model","value":"big"}"#).unwrap();
    assert_eq!(m.row("claude-code").unwrap().model, "big");
    assert!(h.app.p.run_tool("agents_set", r#"{"agent":"claude-code","account":"nobody","setting":"auto","value":"on"}"#).is_err());
    assert!(h.app.p.run_tool("agents_set", r#"{"agent":"claude-code","setting":"coffee","value":"on"}"#).is_err());
    let a = m.audited();
    assert!(a.contains(&("agents.set".to_string(), "claude-code@work auto on".to_string())), "{a:?}");
}

// F-SDK-9957 (tests first): the chat tool that does what the Open button does.

#[test]
fn the_open_tool_hands_the_shell_a_chat_with_a_ready_account_and_refuses_the_rest_in_words() {
    use iyakki_settings_panel::Open;
    let (m, mut h) = page(true);
    let spec = h.app.p.tool_specs().into_iter().find(|x| x.name == "agents_account_open").expect("the tool is declared");
    assert!(spec.ask, "every tool that is not a status or a list asks first (the page rule)");
    let said = h.app.p.run_tool("agents_account_open", r#"{"id":"claude-code"}"#).unwrap();
    assert!(said.contains("Claude Code"), "{said}");
    assert_eq!(h.app.p.take_open(), Some(Open::App("chat".into(), "account:claude-code".into())));
    assert!(h.app.p.run_tool("agents_account_open", r#"{"id":"claude-code@nobody"}"#).is_err(), "an account that is not there");
    assert!(h.app.p.run_tool("agents_account_open", r#"{"id":"github-copilot"}"#).is_err(), "an agent that is not installed");
    m.signed_out("claude-code");
    let e = h.app.p.run_tool("agents_account_open", r#"{"id":"claude-code"}"#).unwrap_err();
    assert!(e.contains("Sign in"), "{e}");
    assert!(h.app.p.take_open().is_none(), "a refusal opens nothing");
}

// F-SDK-9944 (tests first): the mirror repository of the Copilot cloud route has a row on the page (it was only the two chat tools).

#[test]
fn the_page_has_a_row_for_the_mirror_repository_and_a_button_that_sets_it_after_a_form_and_audits_it() {
    let (m, mut h) = page(true);
    assert!(!has_text(&h.record(), "Copilot cloud route"), "the block is a section of the Copilot dialog");
    tap(&mut h, "Details GitHub Copilot");
    let l = h.record();
    assert!(has_text(&l, "Cloud route") && has_text(&l, "No mirror repository"), "{:?}", l.texts());
    tap(&mut h, "Set mirror repository");
    assert!(has_text(&h.record(), "Mirror repository"), "the form opens");
    fill(&mut h, &[F::T("not-a-repo")]);
    assert!(h.app.p.modal_open(), "a bad name keeps the form open and says why");
    assert_eq!(h.app.p.status().map(|s| s.0), Some(false));
    for _ in 0..10 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("meisync/mirror")]);
    assert!(!h.app.p.modal_open());
    assert!(has_text(&h.record(), "meisync/mirror"), "the row names the repository now");
    assert!(m.audited().iter().any(|(a, d)| a == "agents.mirror" && d == "set"), "{:?}", m.audited());
    assert!(!m.audited().iter().any(|(_, d)| d.contains("meisync")), "the audit line names no repository");
    tap(&mut h, "Clear mirror repository");
    assert!(has_text(&h.record(), "No mirror repository"));
    assert!(m.audited().iter().any(|(a, d)| a == "agents.mirror" && d == "cleared"));
}
