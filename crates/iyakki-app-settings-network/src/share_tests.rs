//! The Share internet panel on the in-memory port: what can be shared and through what, the warnings before a start, stopping (which names the shared
//! connection it cuts and how many devices lose the internet, asks, and offers Revert for 30 seconds), the hotspot settings, who may start and stop, and the
//! page at five sizes and under a finger.

use super::kit_tests::*;
use crate::share::SharePanel;
use crate::shareports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<SharePanel>>;

fn share() -> (MemShare, H) {
    let m = MemShare::new();
    let h = host(SharePanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

fn confirm(h: &mut H) {
    press(h, UiKey::Right);
    press(h, UiKey::Enter);
}

#[test]
fn the_panel_is_an_administrator_hardware_page_with_its_words_and_the_four_tools() {
    let p = SharePanel::new(Box::new(MemShare::new()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("internetshare", "SharePort", "Share internet"));
    assert!(p.aliases().contains(&"sharing"));
    let g = p.gate();
    assert!(g.admin_only && g.hidden_in_cloud);
    assert!(p.keywords().contains("hotspot") && p.keywords().contains("tether"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["internet_share_status", "hotspot_status", "internet_share_set", "hotspot_set"]);
    assert_eq!(t.iter().filter(|x| x.ask).count(), 2);
    assert!(t.iter().find(|x| x.name == "internet_share_set").unwrap().description.contains("Revert"));
    assert_eq!(p.summary().unwrap(), "off");
}

#[test]
fn the_page_lists_what_has_the_internet_and_what_can_carry_it_with_the_reasons() {
    let (_, mut h) = share();
    let l = h.record();
    assert!(has_text(&l, "Sharing is off."));
    assert!(has_text(&l, "Turn off by itself after"), "the sharing help uses the new words");
    assert!(has_text(&l, "Ethernet enp3s0 - cable connected") && has_text(&l, "Wi-Fi wlan0 - not joined") && has_text(&l, "Cannot be used: it has no internet"));
    assert!(has_text(&l, "USB usb0 - cable connected") && has_text(&l, "no cable is plugged in"));
    assert!(has_text(&l, "IYAKKI-share") && has_text(&l, "wpa2"));
}

#[test]
fn starting_shows_the_warnings_and_asks_and_a_no_starts_nothing() {
    let (m, mut h) = share();
    key(&mut h, 's');
    assert!(h.app.p.asking());
    let q = h.app.p.question().unwrap();
    assert!(q.contains("Everything they download counts as yours") && q.contains("Client isolation is on") && q.contains("Share enp3s0 through usb0?"), "{q}");
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty());
    key(&mut h, 's');
    confirm(&mut h);
    assert_eq!(m.calls(), ["start enp3s0 -> usb0"]);
    assert!(status(&h).contains("Starting to share enp3s0 through usb0."), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.share" && d.starts_with("start enp3s0 -> usb0, isolation on, 4 h")));
    assert!(has_text(&h.record(), "Sharing is on: enp3s0 through usb0."));
}

#[test]
fn the_hours_and_the_two_switches_change_what_is_started() {
    let (m, mut h) = share();
    key(&mut h, '+');
    key(&mut h, '+');
    key(&mut h, '-');
    assert_eq!(h.app.p.hours(), 5);
    key(&mut h, 'o');
    key(&mut h, 'l');
    key(&mut h, 's');
    let q = h.app.p.question().unwrap();
    assert!(q.contains("Client isolation is OFF") && q.contains("5 h"), "{q}");
    confirm(&mut h);
    assert_eq!(m.status_now().state, ShareState::On);
    assert_eq!(m.audit_log().last().unwrap().1, "start enp3s0 -> usb0, isolation off, 5 h");
}

#[test]
fn a_link_that_cannot_be_used_is_refused_with_its_reason() {
    let (m, mut h) = share();
    key(&mut h, 'u');
    press(&mut h, UiKey::Down);
    key(&mut h, 's');
    assert!(!h.app.p.asking() && status(&h).contains("wlan0 cannot be used: it has no internet"), "{}", status(&h));
    key(&mut h, 'u');
    press(&mut h, UiKey::Up);
    key(&mut h, 'd');
    press(&mut h, UiKey::Down);
    key(&mut h, 's');
    assert!(status(&h).contains("enp4s0 cannot be used: no cable is plugged in."), "{}", status(&h));
    assert!(m.calls().is_empty());
}

#[test]
fn the_policy_decides_who_may_start() {
    let (m, mut h) = share();
    m.set_can_start(false);
    key(&mut h, 's');
    assert!(!h.app.p.asking() && status(&h).contains("policy does not let you start sharing"), "{}", status(&h));
    assert!(has_text(&h.record(), "The policy does not let you start sharing."));
    m.set_can_start(true);
    key(&mut h, 'p');
    assert!(status(&h).contains("may be started by: everyone"), "{}", status(&h));
}

#[test]
fn stopping_names_the_shared_connection_and_the_devices_that_lose_the_internet_and_asks() {
    let (m, mut h) = share();
    m.is_on(&["Phone 192.168.50.12", "Laptop 192.168.50.13"]);
    h.tick(10);
    let l = h.record();
    assert!(has_text(&l, "Sharing is on: enp3s0 through usb0.") && has_text(&l, "2 devices connected") && has_text(&l, "Phone 192.168.50.12"));
    key(&mut h, 's');
    assert!(h.app.p.asking());
    let q = h.app.p.question().unwrap();
    assert!(q.contains("This will cut the shared connection: enp3s0 through usb0.") && q.contains("2 connected devices lose the internet: Phone 192.168.50.12, Laptop 192.168.50.13."), "{q}");
    assert!(q.contains("30 seconds to press Revert"), "{q}");
    press(&mut h, UiKey::Esc);
    assert_eq!(m.status_now().state, ShareState::On, "a no stops nothing");
    assert!(!m.calls().contains(&"stop".to_string()));
}

#[test]
fn after_a_stop_revert_starts_the_same_sharing_again_for_thirty_seconds_only() {
    let (m, mut h) = share();
    m.is_on(&["Phone 192.168.50.12"]);
    h.tick(1000);
    key(&mut h, 's');
    confirm(&mut h);
    assert_eq!(m.status_now().state, ShareState::Off);
    let (secs, what) = h.app.p.revert_left().unwrap();
    assert_eq!((secs, what.as_str()), (30, "stopped sharing enp3s0 through usb0"));
    assert!(has_text(&h.record(), "You stopped sharing enp3s0 through usb0. You can start it again for 30 more seconds."));
    h.tick(21_000);
    assert_eq!(h.app.p.revert_left().unwrap().0, 10);
    tap(&mut h, "Revert");
    assert_eq!(m.status_now().state, ShareState::On);
    assert_eq!(m.calls().last().unwrap(), "start enp3s0 -> usb0");
    assert!(status(&h).contains("Sharing enp3s0 through usb0 is starting again."), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, _)| a == "settings.share.revert"));
    // and past the window there is nothing to press
    let (m, mut h) = share();
    m.is_on(&[]);
    h.tick(1000);
    key(&mut h, 's');
    confirm(&mut h);
    h.tick(31_001);
    assert!(h.app.p.revert_left().is_none() && status(&h).contains("30 seconds to revert are over"), "{}", status(&h));
    key(&mut h, 'r');
    assert!(status(&h).contains("nothing to revert") && m.status_now().state == ShareState::Off);
}

#[test]
fn only_an_administrator_or_the_one_who_started_it_may_stop() {
    let (m, mut h) = share();
    m.is_on(&["Phone"]);
    m.set_may_stop(false);
    h.tick(10);
    key(&mut h, 's');
    assert!(!h.app.p.asking() && status(&h).contains("Only an administrator or the person who started sharing can stop it."), "{}", status(&h));
    assert_eq!(m.status_now().state, ShareState::On);
}

#[test]
fn the_hotspot_name_password_country_band_and_security_are_kept_for_the_next_start() {
    let (m, mut h) = share();
    key(&mut h, 'n');
    fill(&mut h, &[F::S, F::T("tiny")]);
    assert!(h.app.p.form_open() && status(&h).contains("8 to 63 characters"), "{}", status(&h));
    fill(&mut h, &[F::T("a long password")]);
    assert!(!h.app.p.form_open());
    assert!(m.calls().iter().any(|c| c == "hotspot IYAKKI-share password changed"), "{:?}", m.calls());
    assert!(status(&h).contains("apply the next time sharing starts"), "{}", status(&h));
    key(&mut h, 'c');
    fill(&mut h, &[F::T("12")]);
    assert!(h.app.p.form_open() && status(&h).contains("two capital letters"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'c');
    fill(&mut h, &[F::T("DE")]);
    assert_eq!(m.hotspot_now().unwrap().country, "DE");
    key(&mut h, 'w');
    assert_eq!(m.hotspot_now().unwrap().band, "2.4");
    key(&mut h, 'e');
    assert_eq!(m.hotspot_now().unwrap().security, "transition");
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.share.security" && d == "transition"));
    assert!(!format!("{:?}{:?}", m.audit_log(), m.calls()).contains("a long password"), "a password is never written down");
}

#[test]
fn a_computer_that_cannot_host_a_hotspot_says_so() {
    let (m, mut h) = share();
    m.set_hotspot_present(false);
    assert!(has_text(&h.record(), "A Wi-Fi hotspot is not available: no card here can be an access point."));
    key(&mut h, 'n');
    assert!(!h.app.p.form_open() && status(&h).contains("cannot be read on this computer"), "{}", status(&h));
    key(&mut h, 'w');
    assert!(status(&h).contains("no hotspot"), "{}", status(&h));
}

#[test]
fn someone_who_is_not_an_administrator_is_refused_and_nothing_changes() {
    let (m, mut h) = share();
    m.set_admin(false);
    for c in ['s', 'n', 'c', 'w', 'e', 'p', '+'] {
        key(&mut h, c);
        assert!(status(&h).contains("Only an administrator can change sharing."), "{c}: {}", status(&h));
        assert!(!h.app.p.form_open() && !h.app.p.asking(), "{c}");
    }
    assert!(m.calls().is_empty() && h.app.p.hours() == 4);
}

#[test]
fn a_start_the_service_refuses_says_why_and_esc_leaves() {
    let (m, mut h) = share();
    m.refuse_next("The sharing service is not running.");
    key(&mut h, 's');
    confirm(&mut h);
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("Could not start sharing: The sharing service is not running."), "{}", status(&h));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || {
        let m = MemShare::new();
        m.is_on(&["Phone"]);
        SharePanel::new(Box::new(m))
    };
    at_every_size(&make, &["Share the internet", "Name and password", "Share the internet of"], Some('n'));
    touchable(&make);
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its readings; starting, stopping and the hotspot changes stay with the core's tools ----

#[test]
fn the_share_tools_say_whether_the_internet_is_shared_what_it_can_use_and_the_hotspot_never_its_password_and_leave_the_changes_to_the_core() {
    let m = MemShare::new();
    let mut p = SharePanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("internet_share_status", "{}").unwrap();
    assert!(said.contains("Sharing is off.") && said.contains("enp3s0") && said.contains("usb0") && said.contains("it has no internet"), "{said}");
    let said = p.run_tool("hotspot_status", "{}").unwrap();
    assert!(said.contains("IYAKKI-share") && said.contains("wpa2") && said.contains("auto"), "{said}");
    assert!(!said.to_lowercase().contains("password"), "never the password");
    m.is_on(&["Phone 192.168.50.12"]);
    let said = p.run_tool("internet_share_status", "{}").unwrap();
    assert!(said.contains("Sharing is on: enp3s0 through usb0.") && said.contains("Phone 192.168.50.12") && said.contains("1 device"), "{said}");
    // starting and stopping cut or open a connection and go through the page's warnings and its Revert; the hotspot changes apply at the next start: the core's own tools do those
    for t in ["internet_share_set", "hotspot_set"] {
        assert!(p.run_tool(t, r#"{"on":true}"#).unwrap_err().contains("core"), "{t}");
    }
    assert!(m.calls().iter().all(|c| !c.starts_with("start") && !c.starts_with("stop")), "{:?}", m.calls());
}

/// F-SDK-870 (kit): a long form in a short pane moves under a finger's drag (the Settings host gives the finger to the page). Before the kit routed
/// `Gesture` to an open form, the drag was dropped and the form stayed where it was.
#[test]
fn a_long_form_moves_under_a_finger_drag() {
    use iyakki_ui_sdk::event::{Gesture, UiEvent};
    let mut h = host(SharePanel::new(Box::new(MemShare::new())), (360, 220));
    key(&mut h, 'n');
    assert!(h.app.p.form_open(), "n opens the hotspot form");
    let before = h.record();
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 180.0, y: 110.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -90.0 }));
    assert_ne!(before.to_text(), h.record().to_text(), "the finger moved the form's body");
}

// ---- the rows style (docs/development/UX-SETTINGS-AUDIT-2026-12-03.md): lane set-b, test first 2026-12-06 ----

use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::Op;

fn hit(l: &iyakki_ui_sdk::list::DisplayList, name: &str) -> Option<(Role, String, u32)> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then(|| (x.role, x.value.clone(), x.action)) } else { None })
}

#[test]
fn sharing_is_one_switch_on_a_heading_and_the_settings_are_rows_with_one_control_each() {
    let (_m, mut h) = share();
    let l = h.record();
    let sw = hit(&l, "Share the internet").expect("the switch on the heading");
    assert_eq!((sw.0, sw.1.as_str()), (Role::Switch, "off"));
    for gone in ["Start sharing", "Stop sharing", "Hours +", "Hours -", "Devices see each other", "Reach my network", "Hotspot name and password", "Hotspot country", "Hotspot band", "Hotspot security", "Who may start"] {
        assert!(!names(&l).iter().any(|n| n == gone), "{gone} is not a loose button any more: {:?}", names(&l));
    }
    for row in ["Turn off by itself after", "Devices can reach each other", "Devices can reach my network", "Who may start sharing", "Name and password", "Country", "Band", "Security"] {
        assert!(names(&l).iter().any(|n| n == row || n.starts_with(&format!("{row}:"))), "{row}: {:?}", names(&l));
    }
    assert!(hit(&l, "Increase Turn off by itself after").is_some() && hit(&l, "Decrease Turn off by itself after").is_some());
    assert!(!has_text(&l, "Devices cannot reach each other. Devices cannot reach my local network."), "the long sentence is rows now");
    assert!(has_text(&l, "Sharing is off."));
}

#[test]
fn the_heading_switch_starts_with_the_question_and_a_link_row_chooses_what_to_share() {
    let (m, mut h) = share();
    tap(&mut h, "Share the internet");
    assert!(h.app.p.asking(), "the same question as the key");
    confirm(&mut h);
    assert_eq!(m.calls(), ["start enp3s0 -> usb0"]);
    let (_m2, mut h2) = share();
    let before = h2.app.p.hours();
    tap(&mut h2, "Increase Turn off by itself after");
    assert_eq!(h2.app.p.hours(), before + 1);
    tap(&mut h2, "Devices can reach each other");
    assert!(has_text(&h2.record(), "Devices can reach each other"));
}

#[test]
fn the_share_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(SharePanel::new(Box::new(MemShare::new())), size, scale);
            let l = h.record();
            assert!(big_enough(&l), "{size:?} {scale}x");
            for o in &l.ops {
                if let Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
}
