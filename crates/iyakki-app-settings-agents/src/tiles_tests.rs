//! The Agents page as square tiles (F-SDK-8631, owner 2026-12-11: "a list of just square tiles; the details go into a popup. Less text and more intuitive
//! buttons"): one tile per agent account and an Add account tile, each with ONE status chip and ONE primary button; the dialog a tile opens holds the details in
//! short groups. The state machine of the install and the sign-in (KI-8760): exactly one state per agent, a button only in the state it belongs to, the tile moves
//! on by itself. Every control is reachable by its name (what `dev input click` uses), by the keyboard and by a chat tool.

use super::kit_tests::*;
use crate::agents::AgentsPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};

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

const CHIPS: [&str; 7] = ["Checking", "Not installed", "Installing", "Sign in needed", "Signing in", "Ready", "Problem"];
const VERBS: [&str; 7] = ["Install", "Sign in", "Open", "Test", "Cancel", "Try again", "Details"];

/// The buttons of one tile: names that are `<verb> <card>` for a verb of the page (the card's own region, `Details <card>`, is not a button of the tile).
fn buttons_of(l: &DisplayList, card: &str) -> Vec<String> {
    let mut v: Vec<String> = names(l).into_iter().filter(|n| VERBS.iter().any(|x| *x != "Details" && *n == format!("{x} {card}"))).collect();
    v.sort();
    v.dedup();
    v
}

fn chips_in(l: &DisplayList) -> Vec<String> {
    l.texts().iter().filter(|t| CHIPS.contains(t)).map(|t| t.to_string()).collect()
}

fn unknown_signin() -> Option<SignIn> {
    Some(SignIn { signed_out: false, text: "sign-in cannot be checked from here".into() })
}

#[test]
fn each_agent_is_one_square_tile_with_one_chip_and_one_button_and_no_wall_of_text() {
    let (_m, mut h) = page();
    let l = h.record();
    for n in ["Details Claude Code", "Details GitHub Copilot", "Add account", "Open Claude Code", "Install GitHub Copilot"] {
        assert!(action_of(&l, n).is_some(), "{n}: {:?}", names(&l));
    }
    assert_eq!(chips_in(&l), vec!["Ready".to_string(), "Not installed".to_string()], "one chip per tile: {:?}", l.texts());
    assert_eq!(buttons_of(&l, "Claude Code"), vec!["Open Claude Code".to_string()], "one button on a ready tile");
    assert_eq!(buttons_of(&l, "GitHub Copilot"), vec!["Install GitHub Copilot".to_string()], "one button on a tile that is not installed");
    for t in l.texts() {
        assert!(t.chars().count() <= 64, "no sentence on the page: {t:?}");
    }
    for gone in ["Sign in first", "Mode policy bridge", "Resumes by itself", "Raw kubectl", "Login:", "Version 1.2.3", "Copilot cloud route", "Set mirror repository", "never handles a password"] {
        assert!(!has_text(&l, gone), "{gone} is in the dialog, not on the page");
    }
}

#[test]
fn a_tile_is_in_exactly_one_state_and_the_button_belongs_to_that_state() {
    let (m, mut h) = page();
    // signed out: Sign in, and nothing else
    m.signed_out("claude-code");
    let l = h.record();
    assert_eq!(chips_in(&l)[0], "Sign in needed");
    assert_eq!(buttons_of(&l, "Claude Code"), vec!["Sign in Claude Code".to_string()], "{:?}", names(&l));
    // looking: no button at all
    m.set_signin("claude-code", Some(SignIn { signed_out: false, text: "checking\u{2026}".into() }));
    let l = h.record();
    assert_eq!(chips_in(&l)[0], "Checking");
    assert!(buttons_of(&l, "Claude Code").is_empty(), "{:?}", names(&l));
    m.set_checked("claude-code", false);
    assert_eq!(chips_in(&h.record())[0], "Checking", "not looked at yet");
    // ready again
    m.set_checked("claude-code", true);
    m.set_signin("claude-code", Some(SignIn { signed_out: false, text: "signed in as maria".into() }));
    let l = h.record();
    assert_eq!(chips_in(&l)[0], "Ready");
    assert_eq!(buttons_of(&l, "Claude Code"), vec!["Open Claude Code".to_string()]);
}

#[test]
fn a_program_that_cannot_say_whether_it_is_signed_in_is_needs_sign_in_when_no_login_is_kept_and_ready_when_one_is() {
    // KI-8760: Claude Code said "Installed. Not signed in" while Copilot said "Sign-in cannot be checked from here" with a green dot: neither is a state.
    let (m, mut h) = page();
    m.signed_out("claude-code");
    m.set_signin("github-copilot", unknown_signin());
    m.set_storage(&[("github-copilot", "GitHub Copilot login: none")]);
    // Copilot is not installed in the fake: make it so by running the install to its end
    tap(&mut h, "Install GitHub Copilot");
    yes(&mut h);
    for _ in 0..6 {
        m.advance();
        tick(&mut h);
    }
    m.set_signin("github-copilot", unknown_signin());
    m.set_ready("github-copilot", true);
    let l = h.record();
    assert!(!has_text(&l, "cannot be checked"), "the page never shows a status that is no state: {:?}", l.texts());
    assert_eq!(chips_in(&l), vec!["Sign in needed".to_string(), "Sign in needed".to_string()], "{:?}", l.texts());
    assert_eq!(buttons_of(&l, "GitHub Copilot"), vec!["Sign in GitHub Copilot".to_string()]);
    // a login is kept: the same unknown answer is Ready
    m.set_storage(&[("github-copilot", "GitHub Copilot login: in the vault")]);
    let l = h.record();
    assert_eq!(chips_in(&l)[1], "Ready", "{:?}", l.texts());
    assert_eq!(buttons_of(&l, "GitHub Copilot"), vec!["Open GitHub Copilot".to_string()]);
}

#[test]
fn install_moves_the_tile_to_sign_in_needed_and_sign_in_moves_it_to_ready_without_look_again() {
    let (m, mut h) = page();
    tap(&mut h, "Install GitHub Copilot");
    assert!(h.app.p.asking().unwrap().contains("Install GitHub Copilot"), "asked first");
    yes(&mut h);
    let l = h.record();
    assert_eq!(chips_in(&l)[1], "Installing");
    assert_eq!(buttons_of(&l, "GitHub Copilot"), vec!["Cancel GitHub Copilot".to_string()], "only Cancel while it installs: {:?}", names(&l));
    for _ in 0..6 {
        m.advance();
        tick(&mut h);
    }
    let l = h.record();
    assert_eq!(chips_in(&l)[1], "Sign in needed", "{:?}", l.texts());
    assert_eq!(buttons_of(&l, "GitHub Copilot"), vec!["Sign in GitHub Copilot".to_string()]);
    assert!(m.checks() >= 1, "the page looked again by itself");
    tap(&mut h, "Sign in GitHub Copilot");
    tick(&mut h);
    let l = h.record();
    assert_eq!(chips_in(&l)[1], "Signing in");
    assert_eq!(buttons_of(&l, "GitHub Copilot"), vec!["Cancel GitHub Copilot".to_string()]);
    for _ in 0..4 {
        m.advance();
        tick(&mut h);
    }
    let l = h.record();
    assert_eq!(chips_in(&l)[1], "Ready", "{:?}", l.texts());
    assert_eq!(buttons_of(&l, "GitHub Copilot"), vec!["Open GitHub Copilot".to_string()]);
}

#[test]
fn a_failed_install_is_a_problem_tile_with_try_again_and_the_reason_in_the_dialog() {
    let (m, mut h) = page();
    m.fail_next_install("no space left on the disk");
    tap(&mut h, "Install GitHub Copilot");
    yes(&mut h);
    for _ in 0..5 {
        m.advance();
        tick(&mut h);
    }
    let l = h.record();
    assert_eq!(chips_in(&l)[1], "Problem");
    assert_eq!(buttons_of(&l, "GitHub Copilot"), vec!["Try again GitHub Copilot".to_string()]);
    assert!(!has_text(&l, "no space left"), "the reason is in the dialog, not on the tile");
    tap(&mut h, "Details GitHub Copilot");
    assert!(has_text(&h.record(), "Install failed: no space left on the disk"));
    // KI-9168: the dialog says where the whole log is (the Installs list beside the clock has its Log button)
    let all = h.record().texts().join(" ");
    assert!(all.contains("Installs list beside the clock"), "{all}");
}

#[test]
fn the_dialog_holds_the_details_in_short_groups_and_sign_in_or_install_show_only_in_their_own_state() {
    let (m, mut h) = page();
    tap(&mut h, "Details Claude Code");
    let l = h.record();
    for t in ["Claude Code", "Sign-in", "Models", "Permissions and safety", "Behaviour", "Version 1.2.3", "Works in the workspace folder only.", "IYAKKI never handles a password."] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert!(has_text(&l, "IYAKKI's tools and approvals over a private local socket; audited."));
    for n in ["Sign out", "Choose model", "Test", "Open", "Look again", "Close", "Resume after restart", "Auto approvals", "Use for new chats"] {
        assert!(action_of(&l, n).is_some(), "{n}: {:?}", names(&l));
    }
    assert!(action_of(&l, "Sign in").is_none() && action_of(&l, "Install").is_none(), "neither belongs to a ready agent");
    assert!(!has_text(&l, "Set mirror repository"), "the cloud route is Copilot's");
    assert!(!l.texts().iter().any(|t| t.contains("Fable") && t.contains("Haiku")), "no list of forty model names");
    // the switches ask first where they used to ask
    tap(&mut h, "Resume after restart");
    assert!(h.app.p.asking().unwrap().contains("Resume"), "asked first");
    yes(&mut h);
    assert_eq!(m.auto_resume_now(), vec!["claude-code".to_string()]);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(action_of(&h.record(), "Sign out").is_none(), "Esc closes the dialog");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "and the next Esc leaves the page");
    // signed out: Sign in, no Sign out
    m.signed_out("claude-code");
    tap(&mut h, "Details Claude Code");
    let l = h.record();
    assert!(action_of(&l, "Sign in").is_some() && action_of(&l, "Sign out").is_none(), "{:?}", names(&l));
    tap(&mut h, "Close");
    // not installed: Install, no Sign in
    tap(&mut h, "Details GitHub Copilot");
    let l = h.record();
    assert!(action_of(&l, "Install").is_some() && action_of(&l, "Sign in").is_none() && action_of(&l, "Sign out").is_none(), "{:?}", names(&l));
    assert!(has_text(&l, "Cloud route") && action_of(&l, "Set mirror repository").is_some(), "the mirror block is a section of the Copilot dialog");
    assert!(action_of(&l, "Copilot advisor").is_some());
    tap(&mut h, "Set mirror repository");
    assert!(h.app.p.modal_open());
}

#[test]
fn the_dialog_buttons_act_on_the_agent_of_the_dialog() {
    let (m, mut h) = page();
    m.signed_out("claude-code");
    tap(&mut h, "Details Claude Code");
    tap(&mut h, "Sign in");
    assert_eq!(m.logins(), vec![("claude-code".to_string(), false)]);
    tap(&mut h, "Look again");
    assert!(m.checks() >= 1);
    tap(&mut h, "Writes PDFs");
    assert!(m.row("claude-code").unwrap().pdf && !m.row("github-copilot").unwrap().pdf);
}

#[test]
fn every_control_has_a_name_and_the_keyboard_walk_reaches_the_buttons() {
    let (_m, mut h) = page();
    let l = h.record();
    for o in &l.ops {
        if let Op::Hit(_, x) = o {
            if x.action != 0 {
                assert!(!x.name.is_empty(), "a control with no name: {x:?}");
            }
        }
    }
    // Right chooses the second tile, Enter does its one button (Install asks first), Space opens the details, Esc closes them
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(h.app.p.asking().unwrap().contains("Install GitHub Copilot"));
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Char(' '));
    assert!(action_of(&h.record(), "Close").is_some(), "Space opens the details");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(action_of(&h.record(), "Close").is_none());
    // the last tile adds an account
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Add an account"));
}

#[test]
fn the_chat_tool_says_the_same_one_state_the_tile_does() {
    let (m, mut h) = page();
    let s = h.app.p.run_tool("agents_status", "{}").unwrap();
    assert!(s.contains("Claude Code: ready") && s.contains("GitHub Copilot: not installed"), "{s}");
    m.signed_out("claude-code");
    let s = h.app.p.run_tool("agents_status", "{}").unwrap();
    assert!(s.contains("Claude Code: installed, not signed in"), "{s}");
    assert_eq!(h.app.p.summary().unwrap(), "0 of 2 agents ready");
}

fn rect_of(l: &DisplayList, name: &str) -> Rect {
    l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { (x.name == name).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no {name}: {:?}", names(l)))
}

#[test]
fn the_tiles_are_compact_cards_in_a_wrapping_grid_that_stay_on_the_screen_at_three_widths_and_text_3x() {
    let mut cols_seen = Vec::new();
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let m = MemAgents::new(true);
            m.add_account("claude-code", "work").unwrap();
            let mut h = scaled(AgentsPanel::new(Box::new(m)), size, scale);
            let l = h.record();
            let cards = ["Details Claude Code \u{b7} default", "Details GitHub Copilot", "Details Claude Code \u{b7} work", "Add account"];
            let rects: Vec<Rect> = cards.iter().map(|c| rect_of(&l, c)).collect();
            for (c, r) in cards.iter().zip(&rects) {
                assert!(r.h <= r.w + 0.5 || scale > 1.0, "{size:?} x{scale}: {c} is a compact card, not a square: {r:?}");
                assert!(r.x >= -0.5 && r.right() <= size.0 as f32 + 0.5, "{size:?} x{scale}: {c} runs off the side: {r:?}");
            }
            let mut xs: Vec<i32> = rects.iter().map(|r| r.x.round() as i32).collect();
            xs.sort();
            xs.dedup();
            assert!(xs.len() <= 8, "{size:?} x{scale}: at most eight columns: {xs:?}");
            if scale == 1.0 && size.0 >= 800 {
                assert!(xs.len() >= 2, "{size:?}: at least two columns: {xs:?}");
            }
            cols_seen.push((size.0, xs.len()));
            for (i, a) in rects.iter().enumerate() {
                for b in rects.iter().skip(i + 1) {
                    let ox = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
                    let oy = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
                    assert!(ox * oy < 4.0, "{size:?} x{scale}: tiles overlap");
                }
            }
            // the dialog fits too
            tap(&mut h, "Details Claude Code \u{b7} default");
            let l = h.record();
            for o in &l.ops {
                if let Op::Hit(r, x) = o {
                    if x.action != 0 && x.action < 5000 {
                        assert!(r.w >= 20.0 && r.h >= 20.0, "{size:?} x{scale}: {} too small", x.name);
                    }
                }
            }
            assert!(action_of(&l, "Close").is_some(), "{size:?} x{scale}");
        }
    }
    let wide = cols_seen.iter().find(|c| c.0 == 1280).unwrap().1;
    let narrow = cols_seen.iter().find(|c| c.0 == 360).unwrap().1;
    assert!(wide >= narrow, "{cols_seen:?}");
}

/// Pictures of the page and of the dialog at three widths, drawn by the same code the device uses, for a person to look at: run on purpose with
/// `cargo test -p iyakki-app-settings-agents --lib pictures -- --ignored --nocapture`; it prints the folder it wrote to.
#[test]
#[ignore]
fn pictures_of_the_tiles_and_the_dialog_for_a_person_to_look_at() {
    let dir = std::env::temp_dir().join("iyakki-agents-tiles-pictures");
    std::fs::create_dir_all(&dir).unwrap();
    let bg = iyakki_ui_sdk::look::Look::default().theme.bg_top;
    for (w, h) in [(1280u32, 800u32), (800, 600), (360, 740)] {
        let m = MemAgents::new(true);
        m.add_account("claude-code", "work").unwrap();
        m.set_signin("claude-code@work", Some(SignIn { signed_out: false, text: "signed in as maria".into() }));
        m.set_ready("claude-code@work", true);
        m.signed_out("claude-code");
        let mut hh = scaled(AgentsPanel::new(Box::new(m)), (w, h), 1.0);
        let l = hh.record();
        iyakki_ui_sdk::raster::save_list_png(&l, bg, &dir.join(format!("tiles-{w}x{h}.png"))).unwrap();
        tap(&mut hh, "Details Claude Code \u{b7} default");
        hh.record();
        let l = hh.record();
        iyakki_ui_sdk::raster::save_list_png(&l, bg, &dir.join(format!("dialog-{w}x{h}.png"))).unwrap();
    }
    println!("pictures in {}", dir.display());
}
