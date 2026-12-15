//! The Wi-Fi picker popup over the in-memory source: sorted by signal, open joins at once, secured asks for a masked password in the same popup,
//! a remembered network joins without asking, failures say the core's own reason, keys and hits work, nothing is silent.

use super::*;
use crate::ui::Key;

fn net(ssid: &str, bars: u8, secured: bool) -> Net {
    Net { ssid: ssid.into(), bars, secured, in_use: false, saved: false, joinable: true }
}

fn source() -> MemWifiSource {
    let m = MemWifiSource::new();
    m.set_nets(vec![net("Cafe", 2, false), net("Home", 4, true), net("Far", 1, true)]);
    m
}

fn opened(m: &MemWifiSource) -> WifiPick {
    let mut p = WifiPick::open(Box::new(m.clone()));
    assert_eq!(p.tick(), Out::None);
    p
}

fn sample_text(p: &mut WifiPick) -> String {
    let mut g = crate::gfx::Gfx::new(1024, 600);
    p.draw(&mut g, 1024, 600, 1.0);
    g.text_log.iter().map(|(_, _, s)| s.as_str()).collect::<Vec<_>>().join(" | ")
}

fn type_text(p: &mut WifiPick, t: &str) {
    for c in t.chars() {
        p.key(&Key::Char(c));
    }
}

#[test]
fn the_networks_are_sorted_by_signal_strongest_first() {
    let m = source();
    let p = opened(&m);
    assert_eq!(p.stage, Stage::List);
    assert_eq!(p.nets.iter().map(|n| n.ssid.as_str()).collect::<Vec<_>>(), ["Home", "Cafe", "Far"]);
}

#[test]
fn an_open_network_joins_at_once_and_the_popup_reports_it() {
    let m = source();
    let mut p = opened(&m);
    p.key(&Key::Down); // Cafe
    assert_eq!(p.key(&Key::Enter), Out::None);
    assert_eq!(p.stage, Stage::Joining("Cafe".into()));
    assert_eq!(p.tick(), Out::Joined("Cafe".into()));
    assert_eq!(m.calls(), ["scan", "join Cafe"]);
}

#[test]
fn a_secured_network_asks_for_a_masked_password_in_the_same_popup() {
    let m = source();
    let mut p = opened(&m);
    p.key(&Key::Enter); // Home
    assert_eq!(p.stage, Stage::Password("Home".into()));
    type_text(&mut p, "hunter22");
    assert_eq!(p.masked(), "\u{2022}".repeat(8));
    p.key(&Key::Backspace);
    assert_eq!(p.masked().chars().count(), 7);
    type_text(&mut p, "2");
    p.key(&Key::Enter);
    assert_eq!(p.tick(), Out::Joined("Home".into()));
    assert_eq!(m.password_of("Home").as_deref(), Some("hunter22"));
    assert!(!m.calls().iter().any(|c| c.contains("hunter22")), "the password is never in the calls log");
}

#[test]
fn back_from_the_password_returns_to_the_list_and_forgets_the_typing() {
    let m = source();
    let mut p = opened(&m);
    p.key(&Key::Enter);
    type_text(&mut p, "abc");
    assert_eq!(p.key(&Key::Esc), Out::None);
    assert_eq!(p.stage, Stage::List);
    p.key(&Key::Enter);
    assert_eq!(p.masked(), "");
}

#[test]
fn a_remembered_network_joins_without_asking() {
    let m = source();
    let mut nets = vec![net("Home", 4, true)];
    nets[0].saved = true;
    m.set_nets(nets);
    let mut p = opened(&m);
    p.key(&Key::Enter);
    assert_eq!(p.stage, Stage::Joining("Home".into()));
    assert_eq!(p.tick(), Out::Joined("Home".into()));
    assert_eq!(m.password_of("Home").as_deref(), Some(""));
}

#[test]
fn a_wrong_password_shows_the_cores_reason_and_asks_again() {
    let m = source();
    m.fail_next_join("The password was not accepted.");
    let mut p = opened(&m);
    p.key(&Key::Enter);
    type_text(&mut p, "badbadbad");
    p.key(&Key::Enter);
    assert_eq!(p.tick(), Out::None);
    assert_eq!(p.stage, Stage::Password("Home".into()));
    assert_eq!(p.msg.as_deref(), Some("The password was not accepted."));
}

#[test]
fn an_open_network_that_fails_says_why_and_stays_on_the_list() {
    let m = source();
    m.fail_next_join("Out of range.");
    let mut p = opened(&m);
    p.key(&Key::Down);
    p.key(&Key::Enter);
    assert_eq!(p.tick(), Out::None);
    assert_eq!(p.stage, Stage::List);
    assert_eq!(p.msg.as_deref(), Some("Out of range."));
}

#[test]
fn an_empty_list_says_so_and_rescan_looks_again() {
    let m = MemWifiSource::new();
    let mut p = opened(&m);
    assert!(p.nets.is_empty());
    assert_eq!(p.empty_text(), Some("No networks found"));
    m.set_nets(vec![net("Late", 3, false)]);
    p.key(&Key::Char('r'));
    p.tick();
    assert_eq!(p.nets.len(), 1);
    assert_eq!(p.empty_text(), None);
    assert_eq!(m.calls(), ["scan", "scan"]);
}

#[test]
fn a_scan_that_fails_shows_the_reason_never_silence() {
    let m = source();
    m.fail_next_scan("The Wi-Fi radio is switched off.");
    let p = opened(&m);
    assert_eq!(p.stage, Stage::List);
    assert_eq!(p.msg.as_deref(), Some("The Wi-Fi radio is switched off."));
}

#[test]
fn no_wifi_hardware_is_one_plain_line() {
    let m = source();
    m.set_absent("This computer has no Wi-Fi adapter.");
    let p = opened(&m);
    assert_eq!(p.msg.as_deref(), Some("This computer has no Wi-Fi adapter."));
    assert!(m.calls().is_empty());
}

#[test]
fn the_joined_network_is_marked_and_not_joined_again() {
    let m = source();
    let mut nets = vec![net("Home", 4, true)];
    nets[0].in_use = true;
    m.set_nets(nets);
    let mut p = opened(&m);
    assert_eq!(p.key(&Key::Enter), Out::None);
    assert_eq!(p.stage, Stage::List);
    assert_eq!(p.msg.as_deref(), Some("Already joined to Home."));
    assert_eq!(m.calls(), ["scan"]);
}

#[test]
fn a_network_this_popup_cannot_join_points_to_the_assistant() {
    let m = source();
    let mut n = net("Corp", 4, true);
    n.joinable = false;
    m.set_nets(vec![n]);
    let mut p = opened(&m);
    p.key(&Key::Enter);
    assert_eq!(p.stage, Stage::List);
    assert!(p.msg.as_deref().unwrap_or("").contains("assistant"));
    assert_eq!(m.calls(), ["scan"]);
}

#[test]
fn up_and_down_stay_inside_the_list_and_esc_closes() {
    let m = source();
    let mut p = opened(&m);
    p.key(&Key::Up);
    assert_eq!(p.sel, 0);
    for _ in 0..9 {
        p.key(&Key::Down);
    }
    assert_eq!(p.sel, 2);
    assert_eq!(p.key(&Key::Esc), Out::Close);
}

#[test]
fn a_tap_on_a_row_joins_it_and_the_rescan_and_close_buttons_work() {
    let m = source();
    let mut p = opened(&m);
    assert_eq!(p.tab(TAB_ROW + 1), Out::None); // Cafe: open, joins
    assert_eq!(p.stage, Stage::Joining("Cafe".into()));
    assert_eq!(p.tick(), Out::Joined("Cafe".into()));
    let mut p = opened(&m);
    p.tab(TAB_RESCAN);
    p.tick();
    assert_eq!(m.calls().iter().filter(|c| *c == "scan").count(), 3);
    assert_eq!(p.tab(TAB_CLOSE), Out::Close);
}

#[test]
fn the_popup_draws_the_title_rows_lock_and_in_use_mark() {
    let m = source();
    let mut nets = vec![net("Home", 4, true), net("Cafe", 2, false)];
    nets[1].in_use = true;
    m.set_nets(nets);
    let mut p = opened(&m);
    let text = sample_text(&mut p);
    assert!(text.contains("Wi-Fi") && text.contains("Home") && text.contains("Cafe") && text.contains("in use") && text.contains("Rescan"), "{text}");
    p.key(&Key::Enter);
    let text = sample_text(&mut p);
    assert!(text.contains("Join") && text.contains("Back"), "{text}");
}

#[test]
fn the_login_screen_offers_the_button_only_when_wifi_exists_and_nothing_is_joined() {
    use crate::devpop::{Item, Jump, Level, Snapshot};
    let snap = |items: Vec<(&str, Level)>| Snapshot { items: items.into_iter().map(|(t, l)| Item { title: t.into(), detail: String::new(), level: l, jump: Jump::None, acts: vec![] }).collect(), driver_help: vec![], at: 0 };
    assert!(join_offer(Some(&snap(vec![("Wi-Fi", Level::Warn)]))));
    assert!(!join_offer(Some(&snap(vec![("Wi-Fi", Level::Ok)]))));
    assert!(!join_offer(Some(&snap(vec![("Ethernet", Level::Ok), ("Wi-Fi", Level::Warn)]))));
    assert!(!join_offer(Some(&snap(vec![("Wi-Fi", Level::Missing)]))));
    assert!(!join_offer(None));
}

#[test]
fn every_network_up_to_the_cap_is_drawn_and_tappable_at_every_size() {
    for (w, h, s) in [(800u32, 480u32, 0.85f32), (1024, 600, 1.0), (1280, 720, 1.0), (1920, 1080, 1.5), (3840, 2160, 2.0)] {
        for count in [1usize, 2, 3, 5, 8, 12] {
            let m = MemWifiSource::new();
            m.set_nets((0..count).map(|i| net(&format!("Net{i:02}"), (i % 5) as u8, i % 2 == 0)).collect());
            let mut p = opened(&m);
            let mut g = crate::gfx::Gfx::new(w, h);
            p.draw(&mut g, w, h, s);
            let drawn = g.hits.iter().filter(|x| matches!(x.ev, crate::ui::Event::Tab(n) if (TAB_ROW..TAB_ROW + 8).contains(&n))).count();
            let want = count.min(8).min((((h as f32 - 8.0 - 150.0 * s) / (46.0 * s)).floor().max(1.0)) as usize);
            assert_eq!(drawn, want, "{w}x{h} {count} networks");
            for hit in &g.hits {
                assert!(hit.rect.x >= 0.0 && hit.rect.y >= 0.0 && hit.rect.x + hit.rect.w <= w as f32 + 0.5 && hit.rect.y + hit.rect.h <= h as f32 + 0.5, "{w}x{h}: {} is on the screen", hit.label);
            }
        }
    }
}

#[test]
fn walking_down_past_the_visible_rows_scrolls_the_chosen_one_into_view() {
    let m = MemWifiSource::new();
    m.set_nets((0..12).map(|i| net(&format!("Net{i:02}"), 4 - (i % 5) as u8, false)).collect());
    let mut p = opened(&m);
    for _ in 0..11 {
        p.key(&Key::Down);
    }
    let mut g = crate::gfx::Gfx::new(1280, 720);
    p.draw(&mut g, 1280, 720, 1.0);
    let last = p.nets[11].ssid.clone();
    assert!(g.hits.iter().any(|x| x.label == last), "the last network is shown once chosen");
}

// ---- the eye on the password box (F-SDK-7533) ---------------------------------------------------------------------------------------------------

fn at_password(p: &mut WifiPick) {
    p.key(&Key::Enter); // Home, secured
    assert_eq!(p.stage, Stage::Password("Home".into()));
    type_text(p, "hunter22");
}

fn eye_hit(g: &crate::gfx::Gfx) -> Option<(R, &'static str)> {
    g.hits.iter().find(|h| h.label == crate::eye::SHOW_NAME || h.label == crate::eye::HIDE_NAME).map(|h| (h.rect, if h.label == crate::eye::SHOW_NAME { crate::eye::SHOW_NAME } else { crate::eye::HIDE_NAME }))
}

#[test]
fn the_password_box_has_an_eye_hidden_by_default_that_a_tap_or_ctrl_e_opens_and_closes() {
    crate::ui::clipboard::use_fake_clock(1_000);
    let m = source();
    let mut p = opened(&m);
    at_password(&mut p);
    let mut g = crate::gfx::Gfx::new(1024, 600);
    p.draw(&mut g, 1024, 600, 1.0);
    let (r, name) = eye_hit(&g).expect("the password box has an eye");
    assert_eq!(name, crate::eye::SHOW_NAME);
    assert!(r.w >= crate::eye::HIT_PX, "44 px at least: {r:?}");
    assert!(!g.text_log.iter().any(|t| t.2.contains("hunter22")), "hidden: the text is not drawn");
    p.tab(TAB_EYE);
    let mut g = crate::gfx::Gfx::new(1024, 600);
    p.draw(&mut g, 1024, 600, 1.0);
    assert_eq!(eye_hit(&g).unwrap().1, crate::eye::HIDE_NAME);
    assert!(g.text_log.iter().any(|t| t.2 == "hunter22"), "shown: the text is drawn");
    p.key(&Key::Ctrl('e'));
    assert!(!p.eye_shown(), "Ctrl+E closes it again");
    p.key(&Key::Ctrl('e'));
    assert!(p.eye_shown());
    assert_eq!(p.masked(), "\u{2022}".repeat(8), "the dots line stays dots whatever the eye says");
}

#[test]
fn the_eye_closes_on_back_after_30_seconds_and_on_hide_all_and_a_picture_for_somebody_else_has_dots() {
    crate::ui::clipboard::use_fake_clock(5_000);
    let m = source();
    let mut p = opened(&m);
    at_password(&mut p);
    p.tab(TAB_EYE);
    assert!(p.eye_shown());
    let mut g = crate::gfx::Gfx::new(1024, 600);
    g.text_cap = Some(Vec::new());
    p.draw(&mut g, 1024, 600, 1.0);
    assert_eq!(g.revealed_count(), 1, "a shown secret is noted for the capture, which draws dots there");
    assert!(!g.text_cap.as_ref().unwrap().iter().any(|t| t.2.contains("hunter22")), "never in the text list kept for dev state");
    crate::ui::clipboard::advance_clock(crate::eye::HIDE_AFTER_MS + 1);
    assert!(!p.eye_shown(), "30 seconds on the toolkit clock");
    p.tab(TAB_EYE);
    crate::eye::hide_all();
    assert!(!p.eye_shown(), "the screen locked");
    p.tab(TAB_EYE);
    p.key(&Key::Esc);
    assert!(!p.eye_shown(), "leaving the password closes it");
    p.key(&Key::Enter);
    assert!(!p.eye_shown(), "a new password box starts hidden");
}

#[test]
fn the_popup_asks_for_redraws_only_while_something_moves() {
    let m = source();
    let mut p = WifiPick::open(Box::new(m.clone()));
    assert!(p.animating(), "the look for networks shows a spinner");
    p.tick();
    assert_eq!(p.stage, Stage::List);
    assert!(!p.animating(), "a resting list must not be redrawn on every heartbeat (about 27 frames a second)");
    p.key(&Key::Down);
    p.key(&Key::Enter); // Cafe, open: joins
    assert!(p.animating(), "the join shows a spinner");
}

fn saved_net(ssid: &str, bars: u8) -> Net {
    Net { saved: true, ..net(ssid, bars, true) }
}

fn with_saved() -> MemWifiSource {
    let m = MemWifiSource::new();
    m.set_nets(vec![saved_net("mutratakaaar", 4), net("Cafe", 2, false)]);
    m
}

#[test]
fn a_saved_network_shows_a_forget_button_and_a_new_one_does_not() {
    let m = with_saved();
    let mut p = opened(&m);
    p.set_manage(true);
    let mut g = crate::gfx::Gfx::new(1024, 600);
    p.draw(&mut g, 1024, 600, 1.0);
    let forgets: Vec<usize> = g.hits.iter().filter(|h| h.label == "Forget").filter_map(|h| if let crate::ui::Event::Tab(n) = h.ev { Some(n) } else { None }).collect();
    assert_eq!(forgets, [TAB_FORGET], "one Forget, on the first row (the saved network); Cafe is plain");
    let mut q = opened(&m);
    q.set_manage(false);
    let mut g = crate::gfx::Gfx::new(1024, 600);
    q.draw(&mut g, 1024, 600, 1.0);
    assert!(!g.hits.iter().any(|h| h.label == "Forget" || h.label == "Wi-Fi settings"), "only an administrator who is signed in sees them");
}

#[test]
fn tapping_forget_removes_the_saved_entry_and_the_row_goes_back_to_a_plain_network() {
    let m = with_saved();
    let mut p = opened(&m);
    p.set_manage(true);
    assert_eq!(p.tab(TAB_FORGET), Out::Forgot("mutratakaaar".into()));
    assert_eq!(m.calls(), ["scan", "forget mutratakaaar"]);
    assert!(!p.nets[0].saved, "the row is a plain network now");
    assert!(p.is_stage_list());
    // without the right, nothing is forgotten
    let m = with_saved();
    let mut q = opened(&m);
    assert_eq!(q.tab(TAB_FORGET), Out::None);
    assert!(!m.calls().iter().any(|c| c.starts_with("forget")));
    // a refusal says why and keeps the entry
    let m = with_saved();
    m.fail_next_forget("Only an administrator can change the network.");
    let mut r = opened(&m);
    r.set_manage(true);
    assert_eq!(r.tab(TAB_FORGET), Out::None);
    assert!(r.nets[0].saved && r.msg.as_deref() == Some("Only an administrator can change the network."));
}

#[test]
fn the_wifi_settings_button_asks_the_shell_to_open_the_network_page() {
    let m = with_saved();
    let mut p = opened(&m);
    p.set_manage(true);
    let mut g = crate::gfx::Gfx::new(1024, 600);
    p.draw(&mut g, 1024, 600, 1.0);
    assert!(g.hits.iter().any(|h| h.label == "Wi-Fi settings" && h.ev == crate::ui::Event::Tab(TAB_SETTINGS)));
    assert_eq!(p.tab(TAB_SETTINGS), Out::Settings);
    let mut q = opened(&m);
    assert_eq!(q.tab(TAB_SETTINGS), Out::None, "not offered on the sign-in screen");
}

#[test]
fn every_hit_the_popup_draws_is_one_the_shell_routes_to_it() {
    for id in [TAB_ROW, TAB_RESCAN, TAB_JOIN, TAB_BACK, TAB_CLOSE, TAB_PANEL, TAB_OPEN, TAB_EYE, TAB_SETTINGS, TAB_FORGET, TAB_FORGET + 7] {
        assert!(is_tab(id), "{id:#x}");
    }
    assert!(!is_tab(TAB_FORGET + 8));
}
