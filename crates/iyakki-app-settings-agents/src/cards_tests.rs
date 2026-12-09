//! The Agents page as cards (design: docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md): one card per agent account with its own state, primary button,
//! switch and "More" menu; several accounts of one kind; install and sign-in progress on the card itself (a fake job that goes through its phases, the
//! test steps it, so nothing sleeps); the card finds the next state by itself; the page at three sizes and text 1x and 3x; the keyboard walk.

use super::kit_tests::*;
use crate::agents::AgentsPanel;
use crate::cards::{control_name, menu_name, switch_name};
use crate::kit::A_SCROLL;
use crate::ports::*;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;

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

fn own(h: &mut H, card: &str) -> Vec<String> {
    let suffix = format!("({card})");
    let mut v: Vec<String> = names(&h.record()).into_iter().filter(|n| n.ends_with(&suffix)).collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn one_card_per_agent_with_its_own_state_and_two_buttons_and_no_wall_of_text() {
    let (_m, mut h) = page();
    let l = h.record();
    for w in ["Claude Code", "GitHub Copilot", "Signed in as a person", "Not installed", "Coding agents that answer the chat"] {
        assert!(has_text(&l, w), "{w}: {:?}", names(&l));
    }
    assert!(!has_text(&l, "Coding agents you installed and signed into"), "the paragraph is gone");
    assert!(!names(&l).iter().any(|n| n == "Look again"), "Look again is not on the page; it is in the menu");
    assert_eq!(own(&mut h, "Claude Code"), vec!["More (Claude Code)".to_string(), "Open (Claude Code)".to_string(), "Test (Claude Code)".to_string()], "a ready card: its main button, Open and the menu");
    assert_eq!(own(&mut h, "GitHub Copilot"), vec!["Install (GitHub Copilot)".to_string(), "More (GitHub Copilot)".to_string()]);
    assert_eq!(control_name("Test", "Claude Code"), "Test (Claude Code)");
    assert_eq!(menu_name("Claude Code"), "More (Claude Code)");
}

#[test]
fn the_main_button_follows_the_state_and_the_sign_in_sentence_says_what_it_does() {
    let (m, mut h) = page();
    m.signed_out("claude-code");
    let l = h.record();
    assert!(has_text(&l, "Not signed in"));
    assert!(action_of(&l, "Sign in (Claude Code)").is_some(), "{:?}", names(&l));
    assert!(has_text(&l, "IYAKKI will open the sign-in page of Anthropic; the login is kept in your vault."), "{:?}", l.texts());
    tap(&mut h, "Sign in (Claude Code)");
    assert_eq!(m.logins(), vec![("claude-code".to_string(), false)]);
}

#[test]
fn the_switch_of_a_card_makes_it_the_one_default_and_turning_it_off_means_the_built_in_model() {
    let (m, mut h) = page();
    tap(&mut h, &switch_name("Claude Code"));
    assert!(m.row("claude-code").unwrap().default);
    tap(&mut h, &switch_name("GitHub Copilot"));
    assert!(m.row("github-copilot").unwrap().default && !m.row("claude-code").unwrap().default, "exactly one default");
    tap(&mut h, &switch_name("GitHub Copilot"));
    assert!(!m.row("github-copilot").unwrap().default && said(&h).contains("built-in"));
}

#[test]
fn the_menu_of_a_card_holds_the_rest_and_each_item_acts_on_that_card_only() {
    let (m, mut h) = page();
    tap(&mut h, &menu_name("Claude Code"));
    let o = own(&mut h, "Claude Code");
    for item in ["Log in again", "Log out", "Move login to vault", "Use an API key", "Model", "Auto", "Resume by itself", "Writes PDFs", "Hide or show", "Look again", "Test"] {
        assert!(o.contains(&control_name(item, "Claude Code")), "{item}: {o:?}");
    }
    assert!(!o.iter().any(|n| n.contains("advisor")), "only Copilot has an advisor");
    tap(&mut h, &control_name("Writes PDFs", "Claude Code"));
    assert!(m.row("claude-code").unwrap().pdf && !m.row("github-copilot").unwrap().pdf);
    tap(&mut h, &menu_name("GitHub Copilot"));
    assert!(own(&mut h, "GitHub Copilot").contains(&control_name("Copilot advisor", "GitHub Copilot")));
    tap(&mut h, &control_name("Look again", "GitHub Copilot"));
    assert_eq!(m.checks(), 1);
}

#[test]
fn a_non_administrator_cannot_use_the_menu_to_change_an_agent() {
    let m = MemAgents::new(false);
    let mut h = host(AgentsPanel::new(Box::new(m.clone())), TALL);
    tap(&mut h, &menu_name("Claude Code"));
    tap(&mut h, &control_name("Writes PDFs", "Claude Code"));
    assert_eq!(said(&h), "Only an administrator changes the agents.");
    assert!(!m.row("claude-code").unwrap().pdf && m.audited().is_empty());
}

#[test]
fn several_accounts_of_one_kind_each_have_their_own_card_and_options() {
    let (m, mut h) = page();
    m.add_account("claude-code", "work").unwrap();
    m.add_account("claude-code", "personal").unwrap();
    let l = h.record();
    for n in ["Claude Code \u{b7} default", "Claude Code \u{b7} work", "Claude Code \u{b7} personal"] {
        assert!(has_text(&l, n), "{n}: {:?}", names(&l));
    }
    tap(&mut h, &menu_name("Claude Code \u{b7} work"));
    tap(&mut h, &control_name("Auto", "Claude Code \u{b7} work"));
    assert!(h.app.p.asking().unwrap().contains("Auto"), "asked first");
    press(&mut h, UiKey::Right);
    yes(&mut h);
    assert!(m.row("claude-code@work").unwrap().auto && !m.row("claude-code@personal").unwrap().auto && !m.row("claude-code").unwrap().auto);
    tap(&mut h, &switch_name("Claude Code \u{b7} personal"));
    assert!(m.row("claude-code@personal").unwrap().default, "the default account is the one chosen");
}

#[test]
fn add_account_asks_for_the_kind_and_a_label_checks_it_then_starts_the_sign_in() {
    let (m, mut h) = page();
    tap(&mut h, "+ Add account");
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Add an account"));
    fill(&mut h, &[F::S, F::T("Work!")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "lowercase letters, digits"), "a bad label is refused on the form");
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("work")]);
    assert!(!h.app.p.modal_open(), "{}", said(&h));
    assert!(m.row("claude-code@work").is_some());
    assert_eq!(m.logins(), vec![("claude-code@work".to_string(), false)], "the login of the new card starts");
    assert!(m.audited().iter().any(|a| a.0 == "settings.agents" && a.1.contains("work")));
    // a label already used by that kind is refused; one longer than 28 is refused
    tap(&mut h, "+ Add account");
    fill(&mut h, &[F::S, F::T("work")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "already has an account"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(valid_account_label(&"a".repeat(28)).is_ok() && valid_account_label(&"a".repeat(29)).is_err() && valid_account_label("").is_err() && valid_account_label("a b").is_err() && valid_account_label("ok_1-x").is_ok());
}

#[test]
fn a_custom_command_is_added_through_the_same_door_and_an_account_is_removed_after_a_question() {
    let (m, mut h) = page();
    tap(&mut h, "+ Add account");
    fill(&mut h, &[F::C(2), F::S]);
    assert!(has_text(&h.record(), "Add a custom agent"), "the third choice goes on to the custom form");
    press(&mut h, UiKey::Esc);
    m.add_account("claude-code", "work").unwrap();
    tap(&mut h, &menu_name("Claude Code \u{b7} work"));
    tap(&mut h, &control_name("Remove account", "Claude Code \u{b7} work"));
    assert!(h.app.p.asking().unwrap().contains("work"));
    assert!(m.row("claude-code@work").is_some(), "nothing before the yes");
    press(&mut h, UiKey::Right);
    yes(&mut h);
    assert!(m.row("claude-code@work").is_none());
    assert!(m.audited().iter().any(|a| a.1.contains("work")));
    // the default account stays
    tap(&mut h, &menu_name("Claude Code"));
    assert!(!own(&mut h, "Claude Code").iter().any(|n| n.starts_with("Remove account")), "the default account has no Remove");
}

#[test]
fn the_details_say_where_the_login_lives_by_name_and_never_show_a_secret() {
    let (_m, mut h) = page();
    press(&mut h, UiKey::Right);
    let l = h.record();
    assert!(has_text(&l, "Login: Claude Code login: in a plain file"), "{:?}", l.texts());
    assert!(has_text(&l, "Version 1.2.3") && has_text(&l, "Works in the workspace folder only"));
    press(&mut h, UiKey::Left);
    assert!(!has_text(&h.record(), "Version 1.2.3"));
}

// ---- install and sign-in progress on the card ---------------------------------------------------------------------------------------------------

#[test]
fn install_shows_its_phases_on_the_card_and_the_card_goes_to_sign_in_by_itself() {
    let (m, mut h) = page();
    tap(&mut h, "Install (GitHub Copilot)");
    assert!(h.app.p.asking().unwrap().contains("Install GitHub Copilot"), "asked first");
    yes(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Installing\u{2026}") && action_of(&l, "Cancel (GitHub Copilot)").is_some(), "at once: {:?}", l.texts());
    assert!(action_of(&l, "Install (GitHub Copilot)").is_none());
    let mut seen = Vec::new();
    for _ in 0..6 {
        m.advance();
        tick(&mut h);
        for p in ["Download", "Verify", "Unpack"] {
            if has_text(&h.record(), &format!("Installing\u{2026} {p}")) && !seen.contains(&p) {
                seen.push(p);
            }
        }
    }
    assert_eq!(seen, vec!["Download", "Verify", "Unpack"]);
    let l = h.record();
    assert!(action_of(&l, "Sign in (GitHub Copilot)").is_some(), "the next state without Look again: {:?}", names(&l));
    assert!(has_text(&l, "Installed") && has_text(&l, "IYAKKI will open the sign-in page of GitHub; the login is kept in your vault."));
    assert!(m.checks() >= 1, "the page looked again by itself");
    tap(&mut h, &menu_name("GitHub Copilot"));
    let o = own(&mut h, "GitHub Copilot");
    for item in ["Use an API key", "Move login to vault", "Test", "Look again"] {
        assert!(o.contains(&control_name(item, "GitHub Copilot")), "{item}: {o:?}");
    }
    assert!(m.audited().contains(&("cli.install".to_string(), "github-copilot".to_string())));
}

#[test]
fn a_running_install_can_be_cancelled_from_the_card() {
    let (m, mut h) = page();
    tap(&mut h, "Install (GitHub Copilot)");
    yes(&mut h);
    m.advance();
    tick(&mut h);
    tap(&mut h, "Cancel (GitHub Copilot)");
    tick(&mut h);
    let l = h.record();
    assert!(action_of(&l, "Install (GitHub Copilot)").is_some() && !has_text(&l, "Installing\u{2026}"), "{:?}", l.texts());
    assert!(m.audited().contains(&("agents.install.cancel".to_string(), "github-copilot".to_string())));
}

#[test]
fn a_failed_install_says_what_failed_offers_try_again_and_keeps_the_installer_output_in_the_details() {
    let (m, mut h) = page();
    m.fail_next_install("no space left on the disk");
    tap(&mut h, "Install (GitHub Copilot)");
    yes(&mut h);
    for _ in 0..5 {
        m.advance();
        tick(&mut h);
    }
    let l = h.record();
    assert!(has_text(&l, "Install failed: no space left on the disk"), "{:?}", l.texts());
    assert!(action_of(&l, "Try again (GitHub Copilot)").is_some());
    assert!(has_text(&l, "installer: Verify") && has_text(&l, "installer: failed: no space left"), "the output tail is in the details: {:?}", l.texts());
    tap(&mut h, "Try again (GitHub Copilot)");
    yes(&mut h);
    assert!(has_text(&h.record(), "Installing\u{2026}"));
}

#[test]
fn sign_in_shows_the_wait_and_the_code_and_the_card_turns_to_signed_in_by_itself() {
    let (m, mut h) = page();
    m.signed_out("claude-code");
    tap(&mut h, "Sign in (Claude Code)");
    tick(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Waiting for you to finish in the browser") && has_text(&l, "Code to enter: ABCD-1234"), "{:?}", l.texts());
    assert!(action_of(&l, "Cancel (Claude Code)").is_some());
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
    tap(&mut h, "Sign in (Claude Code)");
    tick(&mut h);
    tap(&mut h, "Cancel (Claude Code)");
    tick(&mut h);
    assert!(action_of(&h.record(), "Sign in (Claude Code)").is_some());
    assert!(m.audited().contains(&("agents.login.cancel".to_string(), "claude-code".to_string())));
}

// ---- sizes, overlap, text scale and the keyboard walk ---------------------------------------------------------------------------------------------

fn assert_laid_out(h: &mut H, size: (u32, u32), what: &str) {
    let l = h.record();
    let hits: Vec<(iyakki_ui_sdk::geom::Rect, u32, String)> = l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action != 0 && x.action != A_SCROLL).then(|| (*r, x.action, x.name.clone())) } else { None }).collect();
    for (r, _, n) in &hits {
        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{what} {size:?}: {n} runs off the side: {r:?}");
        assert!(r.w >= 20.0 && r.h >= 20.0, "{what} {size:?}: {n} is too small");
    }
    for (i, a) in hits.iter().enumerate() {
        for b in hits.iter().skip(i + 1) {
            if a.1 == b.1 {
                continue;
            }
            let ox = (a.0.right().min(b.0.right()) - a.0.x.max(b.0.x)).max(0.0);
            let oy = (a.0.bottom().min(b.0.bottom()) - a.0.y.max(b.0.y)).max(0.0);
            assert!(ox * oy < 4.0, "{what} {size:?}: `{}` and `{}` overlap", a.2, b.2);
        }
    }
}

#[test]
fn the_cards_do_not_overlap_or_leave_the_screen_at_three_sizes_and_the_text_scales() {
    let make = || {
        let m = MemAgents::new(true);
        m.add_account("claude-code", "a-rather-long-label-for-fone").unwrap();
        m.set_auto_resume("claude-code", true).unwrap();
        AgentsPanel::new(Box::new(m))
    };
    let mut btn = Vec::new();
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let mut h = scaled(make(), size, scale);
            assert_laid_out(&mut h, size, "cards");
            press(&mut h, UiKey::Right);
            tap(&mut h, &menu_name("Claude Code \u{b7} default"));
            assert_laid_out(&mut h, size, "open menu");
            let l = h.record();
            let r = l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { (x.name == "Test (Claude Code \u{b7} default)").then_some(*r) } else { None }).expect("the main button");
            if size == (1280, 720) {
                btn.push(r.h);
            }
        }
    }
    assert!(btn[1] > btn[0], "the controls grow with the text: {btn:?}");
}

#[test]
fn a_running_install_and_a_failed_one_fit_at_three_sizes_and_text_3x() {
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let m = MemAgents::new(true);
            let mut h = scaled(AgentsPanel::new(Box::new(m.clone())), size, scale);
            m.fail_next_install("no space left on the disk");
            tap(&mut h, "Install (GitHub Copilot)");
            yes(&mut h);
            m.advance();
            tick(&mut h);
            assert!(has_text(&h.record(), "Installing\u{2026}"));
            assert_laid_out(&mut h, size, "installing");
            for _ in 0..4 {
                m.advance();
                tick(&mut h);
            }
            assert!(has_text(&h.record(), "Install failed"));
            assert_laid_out(&mut h, size, "failed");
        }
    }
}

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
fn tab_and_f6_walk_every_button_of_every_card_in_the_order_they_are_drawn() {
    use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
    use iyakki_ui_sdk::look::Look;
    let mut h = Host::new(WalkApp(AgentsPanel::new(Box::new(MemAgents::new(true)))), Look::default(), Arrangement::single(1280, 3000), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    h.record();
    let order = h.walk_names();
    let pos = |n: &str| order.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} not in the walk {order:?}"));
    assert!(pos("More (Claude Code)") < pos("Test (Claude Code)") && pos("Test (Claude Code)") < pos("More (GitHub Copilot)") && pos("More (GitHub Copilot)") < pos("Install (GitHub Copilot)"), "card by card, the menu at the top of its card: {order:?}");
    assert!(order.contains(&"+ Add account".to_string()));
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut h);
    h.event(&UiEvent::Key(UiKey::Esc));
    h.key(UiKey::Tab, Mods::NONE);
    assert!(h.walk_name().is_some(), "plain Tab starts the walk too");
}

#[test]
fn esc_closes_the_menu_of_a_card_before_it_leaves_the_page() {
    let (_m, mut h) = page();
    tap(&mut h, &menu_name("Claude Code"));
    assert!(own(&mut h, "Claude Code").contains(&control_name("Log out", "Claude Code")), "the menu is open");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!own(&mut h, "Claude Code").contains(&control_name("Log out", "Claude Code")), "the first Esc closes it");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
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
    tap(&mut h, "Install (GitHub Copilot)");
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
    tap(&mut h, "Sign in (Claude Code)");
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
    assert!(action_of(&h.record(), "Open (Claude Code)").is_some(), "{:?}", names(&h.record()));
    assert!(action_of(&h.record(), "Open (GitHub Copilot)").is_none(), "an agent that is not installed has nothing to open");
    tap(&mut h, "Open (Claude Code)");
    assert_eq!(h.app.p.take_open(), Some(Open::App("chat".into(), "account:claude-code".into())), "the default account keeps today's id");
    assert!(h.app.p.take_open().is_none(), "handed over once");
    m.signed_out("claude-code");
    assert!(action_of(&h.record(), "Open (Claude Code)").is_none(), "a signed-out account is asked to sign in, not to chat");
}

#[test]
fn the_open_button_of_another_account_names_that_account() {
    use iyakki_settings_panel::{Open, SettingsPanel};
    let (m, mut h) = page();
    m.add_account("claude-code", "work").unwrap();
    assert!(action_of(&h.record(), "Open (Claude Code \u{b7} work)").is_none(), "a new account is not signed in yet");
    tap(&mut h, "Sign in (Claude Code \u{b7} work)");
    for _ in 0..8 {
        m.advance();
        tick(&mut h);
    }
    tap(&mut h, "Open (Claude Code \u{b7} work)");
    assert_eq!(h.app.p.take_open(), Some(Open::App("chat".into(), "account:claude-code@work".into())));
}
