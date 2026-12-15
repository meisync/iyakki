//! The Agents tiles and their dialog, more cases (design: `docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md`, now drawn as square tiles, F-SDK-8631): the
//! switches and buttons of the dialog act on the agent of the dialog, several accounts of one kind, add and remove an account, install and sign-in progress (a
//! fake job that goes through its phases, the test steps it, so nothing sleeps), the keyboard walk, the chat tools and Open.

use super::kit_tests::*;
use crate::agents::AgentsPanel;
use crate::ports::*;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;

type H = Host<PanelApp<AgentsPanel>>;

fn page() -> (MemAgents, H) {
    let m = MemAgents::new(true);
    let h = host(AgentsPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn tick(h: &mut H) {
    h.record();
    h.event(&UiEvent::Tick);
}

fn yes(h: &mut H) {
    press(h, UiKey::Enter);
}

fn said(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

/// Open the dialog of a tile.
fn details(h: &mut H, card: &str) {
    tap(h, &format!("Details {card}"));
}

#[test]
fn the_switch_of_the_dialog_makes_the_agent_the_one_default_and_turning_it_off_means_the_built_in_model() {
    let (m, mut h) = page();
    details(&mut h, "Claude Code");
    tap(&mut h, "Use for new chats");
    assert!(m.row("claude-code").unwrap().default);
    press(&mut h, UiKey::Esc);
    details(&mut h, "GitHub Copilot");
    tap(&mut h, "Use for new chats");
    assert!(m.row("github-copilot").unwrap().default && !m.row("claude-code").unwrap().default, "exactly one default");
    tap(&mut h, "Use for new chats");
    assert!(!m.row("github-copilot").unwrap().default && said(&h).contains("built-in"));
}

#[test]
fn each_switch_and_button_of_the_dialog_acts_on_the_agent_of_the_dialog_only() {
    let (m, mut h) = page();
    details(&mut h, "Claude Code");
    let l = h.record();
    for item in ["Use an API key", "Choose model", "Auto approvals", "Resume after restart", "Writes PDFs", "Shown in the model list", "Look again", "Test", "Sign out", "Move login to vault"] {
        assert!(action_of(&l, item).is_some(), "{item}: {:?}", names(&l));
    }
    assert!(action_of(&l, "Copilot advisor").is_none(), "only Copilot has an advisor");
    tap(&mut h, "Writes PDFs");
    assert!(m.row("claude-code").unwrap().pdf && !m.row("github-copilot").unwrap().pdf);
    press(&mut h, UiKey::Esc);
    details(&mut h, "GitHub Copilot");
    assert!(action_of(&h.record(), "Copilot advisor").is_some());
    tap(&mut h, "Look again");
    assert_eq!(m.checks(), 1);
}

#[test]
fn a_non_administrator_cannot_use_the_dialog_to_change_an_agent() {
    let m = MemAgents::new(false);
    let mut h = host(AgentsPanel::new(Box::new(m.clone())), TALL);
    details(&mut h, "Claude Code");
    tap(&mut h, "Writes PDFs");
    assert_eq!(said(&h), "Only an administrator changes the agents.");
    assert!(!m.row("claude-code").unwrap().pdf && m.audited().is_empty());
}

#[test]
fn several_accounts_of_one_kind_each_have_their_own_tile_and_options() {
    let (m, mut h) = page();
    m.add_account("claude-code", "work").unwrap();
    m.add_account("claude-code", "personal").unwrap();
    let l = h.record();
    for n in ["Details Claude Code \u{b7} default", "Details Claude Code \u{b7} work", "Details Claude Code \u{b7} personal"] {
        assert!(action_of(&l, n).is_some(), "{n}: {:?}", names(&l));
    }
    details(&mut h, "Claude Code \u{b7} work");
    tap(&mut h, "Auto approvals");
    assert!(h.app.p.asking().unwrap().contains("Auto"), "asked first");
    press(&mut h, UiKey::Right);
    yes(&mut h);
    assert!(m.row("claude-code@work").unwrap().auto && !m.row("claude-code@personal").unwrap().auto && !m.row("claude-code").unwrap().auto);
    press(&mut h, UiKey::Esc);
    details(&mut h, "Claude Code \u{b7} personal");
    tap(&mut h, "Use for new chats");
    assert!(m.row("claude-code@personal").unwrap().default, "the default account is the one chosen");
}

#[test]
fn add_account_asks_for_the_kind_and_a_label_checks_it_then_starts_the_sign_in() {
    let (m, mut h) = page();
    tap(&mut h, "Add account");
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Add an account"));
    fill(&mut h, &[F::S, F::T("Work!")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "lowercase letters, digits"), "a bad label is refused on the form");
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("work")]);
    assert!(!h.app.p.modal_open(), "{}", said(&h));
    assert!(m.row("claude-code@work").is_some());
    assert_eq!(m.logins(), vec![("claude-code@work".to_string(), false)], "the login of the new tile starts");
    assert!(m.audited().iter().any(|a| a.0 == "settings.agents" && a.1.contains("work")));
    // a label already used by that kind is refused; one longer than 28 is refused
    tap(&mut h, "Add account");
    fill(&mut h, &[F::S, F::T("work")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "already has an account"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(valid_account_label(&"a".repeat(28)).is_ok() && valid_account_label(&"a".repeat(29)).is_err() && valid_account_label("").is_err() && valid_account_label("a b").is_err() && valid_account_label("ok_1-x").is_ok());
}

#[test]
fn a_custom_command_is_added_through_the_same_door_and_an_account_is_removed_after_a_question() {
    let (m, mut h) = page();
    tap(&mut h, "Add account");
    fill(&mut h, &[F::C(2), F::S]);
    assert!(has_text(&h.record(), "Add a custom agent"), "the third choice goes on to the custom form");
    press(&mut h, UiKey::Esc);
    m.add_account("claude-code", "work").unwrap();
    details(&mut h, "Claude Code \u{b7} work");
    tap(&mut h, "Remove account");
    assert!(h.app.p.asking().unwrap().contains("work"));
    assert!(m.row("claude-code@work").is_some(), "nothing before the yes");
    press(&mut h, UiKey::Right);
    yes(&mut h);
    assert!(m.row("claude-code@work").is_none());
    assert!(m.audited().iter().any(|a| a.1.contains("work")));
    // the default account stays
    details(&mut h, "Claude Code");
    assert!(action_of(&h.record(), "Remove account").is_none(), "the default account has no Remove");
}

#[test]
fn the_dialog_says_where_the_login_lives_in_words_and_never_shows_a_secret() {
    let (_m, mut h) = page();
    details(&mut h, "Claude Code");
    let l = h.record();
    assert!(action_of(&l, "Move login to vault").is_some(), "a login in a plain file offers the move: {:?}", names(&l));
    assert!(has_text(&l, "Version 1.2.3") && has_text(&l, "Works in the workspace folder only"));
    press(&mut h, UiKey::Esc);
    assert!(!has_text(&h.record(), "Version 1.2.3"));
}

// ---- install and sign-in progress -----------------------------------------------------------------------------------------------------------------

#[test]
fn install_shows_its_phases_in_the_dialog_and_the_tile_goes_to_sign_in_by_itself() {
    let (m, mut h) = page();
    tap(&mut h, "Install GitHub Copilot");
    yes(&mut h);
    details(&mut h, "GitHub Copilot");
    let mut seen = Vec::new();
    for _ in 0..6 {
        m.advance();
        tick(&mut h);
        for p in ["Download", "Verify", "Unpack"] {
            if has_text(&h.record(), &format!("{p}...")) && !seen.contains(&p) {
                seen.push(p);
            }
        }
    }
    assert_eq!(seen, vec!["Download", "Verify", "Unpack"]);
    let l = h.record();
    assert!(action_of(&l, "Sign in").is_some() && action_of(&l, "Install").is_none(), "the next state without Look again: {:?}", names(&l));
    for item in ["Use an API key", "Test", "Look again"] {
        assert!(action_of(&l, item).is_some(), "{item}: {:?}", names(&l));
    }
    assert!(m.audited().contains(&("cli.install".to_string(), "github-copilot".to_string())));
}

#[test]
fn a_running_install_can_be_cancelled_from_the_tile() {
    let (m, mut h) = page();
    tap(&mut h, "Install GitHub Copilot");
    yes(&mut h);
    m.advance();
    tick(&mut h);
    tap(&mut h, "Cancel GitHub Copilot");
    tick(&mut h);
    let l = h.record();
    assert!(action_of(&l, "Install GitHub Copilot").is_some() && action_of(&l, "Cancel GitHub Copilot").is_none(), "{:?}", names(&l));
    assert!(m.audited().contains(&("agents.install.cancel".to_string(), "github-copilot".to_string())));
}

#[test]
fn a_failed_install_keeps_the_installer_output_in_the_dialog_and_try_again_starts_it_again() {
    let (m, mut h) = page();
    m.fail_next_install("no space left on the disk");
    tap(&mut h, "Install GitHub Copilot");
    yes(&mut h);
    for _ in 0..5 {
        m.advance();
        tick(&mut h);
    }
    details(&mut h, "GitHub Copilot");
    let l = h.record();
    assert!(has_text(&l, "Install failed: no space left on the disk"), "{:?}", l.texts());
    assert!(has_text(&l, "installer: failed: no space left"), "the output tail is in the dialog: {:?}", l.texts());
    tap(&mut h, "Try again");
    yes(&mut h);
    press(&mut h, UiKey::Esc);
    assert!(action_of(&h.record(), "Cancel GitHub Copilot").is_some());
}

#[test]
fn sign_in_shows_the_wait_and_the_code_and_the_tile_turns_ready_by_itself() {
    let (m, mut h) = page();
    m.signed_out("claude-code");
    tap(&mut h, "Sign in Claude Code");
    tick(&mut h);
    details(&mut h, "Claude Code");
    let l = h.record();
    assert!(has_text(&l, "Waiting for you to finish in the browser") && has_text(&l, "Code to enter: ABCD-1234"), "{:?}", l.texts());
    assert!(action_of(&l, "Cancel").is_some());
    m.advance();
    tick(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Signed in as maria") && !has_text(&l, "Waiting for you"), "{:?}", l.texts());
    assert!(m.checks() >= 1);
    assert!(m.audited().contains(&("agents.login".to_string(), "claude-code".to_string())));
    assert!(!m.audited().iter().any(|a| a.1.contains("ABCD")), "the audit holds names only, never the code");
}

#[test]
fn a_sign_in_can_be_cancelled() {
    let (m, mut h) = page();
    m.signed_out("claude-code");
    tap(&mut h, "Sign in Claude Code");
    tick(&mut h);
    tap(&mut h, "Cancel Claude Code");
    tick(&mut h);
    assert!(action_of(&h.record(), "Sign in Claude Code").is_some());
    assert!(m.audited().contains(&("agents.login.cancel".to_string(), "claude-code".to_string())));
}

// ---- the keyboard walk --------------------------------------------------------------------------------------------------------------------------

struct WalkApp(AgentsPanel);

impl UiApp for WalkApp {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        "Settings".into()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        iyakki_settings_panel::SettingsPanel::event(&mut self.0, ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        iyakki_settings_panel::SettingsPanel::view(&mut self.0, canvas, cx)
    }
    fn wants_walk(&self) -> bool {
        true
    }
    fn wants_walk_keys(&self) -> bool {
        true
    }
}

#[test]
fn tab_and_f6_walk_every_tile_and_its_button_in_the_order_they_are_drawn() {
    use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
    use iyakki_ui_sdk::look::Look;
    let mut h = Host::new(WalkApp(AgentsPanel::new(Box::new(MemAgents::new(true)))), Look::default(), Arrangement::single(1280, 3000), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    h.record();
    let order = h.walk_names();
    let pos = |n: &str| order.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} not in the walk {order:?}"));
    assert!(pos("Details Claude Code") < pos("Open Claude Code") && pos("Open Claude Code") < pos("Details GitHub Copilot") && pos("Details GitHub Copilot") < pos("Install GitHub Copilot"), "tile by tile, the card before its button: {order:?}");
    assert!(order.contains(&"Add account".to_string()));
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut h);
    h.event(&UiEvent::Key(UiKey::Esc));
    h.key(UiKey::Tab, Mods::NONE);
    assert!(h.walk_name().is_some(), "plain Tab starts the walk too");
}

// ---- F-SDK-9956: the chat can read the progress and stop a job ----------------------------------------------------------------------------------

#[test]
fn the_chat_reads_the_install_and_sign_in_progress_free_and_stopping_one_asks_and_is_audited() {
    use iyakki_settings_panel::SettingsPanel;
    let (m, mut h) = page();
    let t = h.app.p.tool_specs();
    assert!(t.iter().any(|x| x.name == "agents_job_status" && !x.ask), "reading the progress is free");
    assert!(t.iter().any(|x| x.name == "agents_job_stop" && x.ask), "stopping asks");
    assert!(h.app.p.run_tool("agents_job_status", "{}").unwrap().contains("No install or sign-in is running"));
    tap(&mut h, "Install GitHub Copilot");
    yes(&mut h);
    m.advance();
    tick(&mut h);
    let said = h.app.p.run_tool("agents_job_status", "{}").unwrap();
    assert!(said.contains("GitHub Copilot") && said.to_lowercase().contains("install"), "{said}");
    assert!(h.app.p.run_tool("agents_job_stop", r#"{"agent":"nobody","what":"install"}"#).is_err(), "only a known agent");
    assert!(h.app.p.run_tool("agents_job_stop", r#"{"agent":"copilot","what":"coffee"}"#).is_err(), "install or sign-in");
    let r = h.app.p.run_tool("agents_job_stop", r#"{"agent":"github-copilot","what":"install"}"#).unwrap();
    assert!(r.contains("cancelled"), "{r}");
    assert!(m.audited().contains(&("agents.install.cancel".to_string(), "github-copilot".to_string())));
    assert!(h.app.p.run_tool("agents_job_stop", r#"{"agent":"github-copilot","what":"install"}"#).is_err(), "nothing left to stop");
    // a sign-in: the progress words say it waits, and never the one-time code (it is on the person's screen)
    m.signed_out("claude-code");
    tap(&mut h, "Sign in Claude Code");
    tick(&mut h);
    let said = h.app.p.run_tool("agents_job_status", "{}").unwrap();
    assert!(said.contains("Claude Code") && said.contains("Waiting for you") && !said.contains("ABCD-1234"), "{said}");
    assert!(h.app.p.run_tool("agents_job_stop", r#"{"agent":"claude-code","what":"sign-in"}"#).unwrap().contains("cancelled"));
    assert!(m.audited().contains(&("agents.login.cancel".to_string(), "claude-code".to_string())));
}

// F-SDK-9957 (tests first): the Open button of a ready account card starts a chat with that account.

#[test]
fn a_ready_card_has_an_open_button_that_asks_the_shell_for_a_chat_with_that_account_and_a_card_that_is_not_ready_has_none() {
    use iyakki_settings_panel::{Open, SettingsPanel};
    let (m, mut h) = page();
    assert!(action_of(&h.record(), "Open Claude Code").is_some(), "{:?}", names(&h.record()));
    assert!(action_of(&h.record(), "Open GitHub Copilot").is_none(), "an agent that is not installed has nothing to open");
    tap(&mut h, "Open Claude Code");
    assert_eq!(h.app.p.take_open(), Some(Open::App("chat".into(), "account:claude-code".into())), "the default account keeps today's id");
    assert!(h.app.p.take_open().is_none(), "handed over once");
    m.signed_out("claude-code");
    assert!(action_of(&h.record(), "Open Claude Code").is_none(), "a signed-out account is asked to sign in, not to chat");
}

#[test]
fn the_open_button_of_another_account_names_that_account() {
    use iyakki_settings_panel::{Open, SettingsPanel};
    let (m, mut h) = page();
    m.add_account("claude-code", "work").unwrap();
    assert!(action_of(&h.record(), "Open Claude Code \u{b7} work").is_none(), "a new account is not signed in yet");
    tap(&mut h, "Sign in Claude Code \u{b7} work");
    for _ in 0..8 {
        m.advance();
        tick(&mut h);
    }
    tap(&mut h, "Open Claude Code \u{b7} work");
    assert_eq!(h.app.p.take_open(), Some(Open::App("chat".into(), "account:claude-code@work".into())));
}
