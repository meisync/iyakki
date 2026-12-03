//! The USB-C panel on the in-memory port: the check list and the link are drawn from the port's report, the page looks again every three seconds on its
//! own and never twice at once, the steps that change something are for administrators and audited like the old page, the replug test and the diagnostic
//! text are for anyone, and the page draws at five sizes.

use std::path::Path;

use super::kit_tests::*;
use crate::ports::*;
use crate::usbc::UsbcPanel;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<UsbcPanel>>;

fn report() -> UsbReport {
    UsbReport {
        last: "Cable found, waiting for the other computer".into(),
        checks: vec![
            UsbCheck { title: "Cable".into(), text: "A Thunderbolt link is up".into(), state: CheckState::Pass, action: None },
            UsbCheck { title: "Authorize".into(), text: "A device waits for your approval".into(), state: CheckState::Fail, action: Some(UsbAction::Authorize) },
            UsbCheck { title: "Pair".into(), text: "Type the code of the other computer".into(), state: CheckState::Wait, action: Some(UsbAction::Pair) },
        ],
        link: Some("thunderbolt0 . 169.254.1.2 . 10 Gbit/s . other computer: not found yet".into()),
        speed_note: "Last speed 1.20 Gbit/s".into(),
    }
}

fn usb() -> (MemUsbc, H) {
    let m = MemUsbc::new();
    m.set_report(Some(report()));
    let h = host(UsbcPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn line(a: &str, d: &str) -> (String, String) {
    (a.to_string(), d.to_string())
}

#[test]
fn the_panel_is_an_administrator_hardware_page_with_the_two_read_tools_of_the_old_page() {
    let m = MemUsbc::new();
    let p = UsbcPanel::new(Box::new(m.clone()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("usbc", "UsbcPort", "Connect over USB-C"));
    assert!(p.gate().admin_only && p.gate().hidden_in_cloud);
    assert!(p.keywords().contains("thunderbolt") && p.keywords().contains("usb4"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["usb_link_check", "usb_link_watch"]);
    assert!(t.iter().all(|x| !x.ask), "both only look");
    assert!(p.summary().is_none());
    m.set_report(Some(report()));
    assert!(p.summary().unwrap().contains("waiting for the other computer"));
}

#[test]
fn the_page_looks_at_the_cable_by_itself_every_three_seconds_and_never_while_a_job_runs() {
    let (m, mut h) = usb();
    h.record();
    h.tick(10);
    assert_eq!(m.jobs(), vec![UsbJob::Check], "the first heartbeat looks");
    h.tick(2000);
    assert_eq!(m.jobs().len(), 1, "not again before three seconds");
    h.tick(3100);
    assert_eq!(m.jobs().len(), 2);
    m.set_running(Some("Sending 64 MiB..."));
    h.tick(7000);
    h.tick(11_000);
    assert_eq!(m.jobs().len(), 2, "never two at once");
    assert!(has_text(&h.record(), "Sending 64 MiB..."), "what the worker is doing is on the page");
    m.set_running(None);
    h.tick(12_000);
    assert_eq!(m.jobs().len(), 3);
}

#[test]
fn the_report_is_drawn_as_steps_the_link_and_the_switches_and_a_step_with_something_to_do_is_a_button() {
    let (m, mut h) = usb();
    let l = h.record();
    assert!(has_text(&l, "Connect two computers with one cable") && has_text(&l, "A plain USB-C cable between two PCs cannot work"));
    assert!(has_text(&l, "[ok] Cable: A Thunderbolt link is up") && has_text(&l, "[!] Authorize: A device waits for your approval") && has_text(&l, "[..] Pair: Type the code of the other computer"));
    assert!(has_text(&l, "thunderbolt0 . 169.254.1.2 . 10 Gbit/s") && has_text(&l, "Last speed 1.20 Gbit/s"));
    assert!(has_text(&l, "Last result: Cable found, waiting for the other computer (tap to check again)"));
    assert!(has_text(&l, "Fixed private addresses (tap or f): off") && has_text(&l, "(tap or m): off"));
    assert!(action_of(&l, "[ok] Cable: A Thunderbolt link is up").is_none(), "a step with nothing to do is only text");
    assert!(action_starting(&l, "[!] Authorize").is_some() && action_starting(&l, "[..] Pair").is_some());
    tap_starting(&mut h, "Last result:");
    assert_eq!(m.jobs().last(), Some(&UsbJob::Check));
    // no report yet: the page says it is looking
    let empty = MemUsbc::new();
    let mut h2 = host(UsbcPanel::new(Box::new(empty)), TALL);
    let l = h2.record();
    assert!(has_text(&l, "Looking at the cable...") && !has_text(&l, "The link"));
}

#[test]
fn authorizing_is_audited_and_starts_the_job_from_the_button_the_step_and_the_key() {
    let (m, mut h) = usb();
    tap(&mut h, "Authorize");
    assert_eq!(m.jobs(), vec![UsbJob::Authorize]);
    assert_eq!(m.audit_lines(), vec![line("directlink.authorize", "approve the Thunderbolt device on the cable")]);
    tap_starting(&mut h, "[!] Authorize");
    key(&mut h, 'z');
    assert_eq!(m.jobs().iter().filter(|j| **j == UsbJob::Authorize).count(), 3);
    assert_eq!(m.audit_lines().len(), 3);
}

#[test]
fn pairing_asks_for_the_code_in_a_form_audits_it_and_an_empty_code_or_esc_starts_nothing() {
    let (m, mut h) = usb();
    key(&mut h, 'p');
    assert!(h.app.p.code_open() && has_text(&h.record(), "Pairing code from the other computer"));
    press(&mut h, UiKey::Enter);
    assert!(h.app.p.code_open() && m.jobs().is_empty(), "the code is required");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.code_open() && m.jobs().is_empty() && m.audit_lines().is_empty());
    tap_starting(&mut h, "[..] Pair");
    type_text(&mut h, "4821");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.p.code_open());
    assert_eq!(m.jobs(), vec![UsbJob::Pair("4821".into())]);
    assert_eq!(m.audit_lines(), vec![line("directlink.pair", "pairing with the computer on the cable")]);
}

#[test]
fn the_speed_check_runs_for_an_administrator_and_its_answer_is_on_the_page() {
    let (m, mut h) = usb();
    m.set_report(Some(UsbReport { checks: vec![UsbCheck { title: "Speed".into(), text: "Not measured".into(), state: CheckState::Wait, action: Some(UsbAction::Speed) }], ..report() }));
    tap(&mut h, "Speed");
    assert_eq!(m.jobs(), vec![UsbJob::Speed]);
    assert!(has_text(&h.record(), "1.20 Gbit/s"));
}

#[test]
fn anyone_may_run_the_replug_test_look_again_and_copy_the_diagnostic_text() {
    let (m, mut h) = usb();
    m.set_admin(false);
    key(&mut h, 'w');
    key(&mut h, 'r');
    assert_eq!(m.jobs(), vec![UsbJob::Watch, UsbJob::Check]);
    key(&mut h, 'c');
    assert_eq!(m.copied().len(), 1);
    assert!(m.copied()[0].starts_with("usb-c diagnostic:") && h.app.p.status().unwrap().1.contains("no keys, no pairing codes"));
    assert!(m.audit_lines().is_empty(), "looking changes nothing");
    let none = MemUsbc::new();
    let mut h2 = host(UsbcPanel::new(Box::new(none)), TALL);
    key(&mut h2, 'c');
    assert!(!h2.app.p.status().unwrap().0 && h2.app.p.status().unwrap().1.contains("Nothing to copy yet"));
}

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing_and_is_told_why() {
    let (m, mut h) = usb();
    m.set_admin(false);
    for c in ['z', 'p', 's', 'f', 'm'] {
        key(&mut h, c);
        assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("administrator"), "{c}");
    }
    tap(&mut h, "Authorize");
    tap(&mut h, "Fixed addresses");
    assert!(m.jobs().is_empty(), "no job: {:?}", m.jobs());
    assert!(m.audit_lines().is_empty() && m.config_now() == UsbConfig::default() && !h.app.p.code_open());
}

#[test]
fn the_two_switches_save_are_audited_with_their_state_and_say_what_the_rule_means() {
    let (m, mut h) = usb();
    key(&mut h, 'f');
    assert!(m.config_now().fixed_pair && !m.config_now().allow_more);
    assert_eq!(m.audit_lines(), vec![line("directlink.config", "fixed pair true, allow more false")]);
    assert!(h.app.p.status().unwrap().1.contains("10.77.0.1 / 10.77.0.2") && h.app.p.status().unwrap().1.contains("on"));
    assert!(has_text(&h.record(), "Fixed private addresses (tap or f): on"));
    tap(&mut h, "Allow more");
    assert!(m.config_now().allow_more);
    assert_eq!(m.audit_lines().last(), Some(&line("directlink.config", "fixed pair true, allow more true")));
    assert!(h.app.p.status().unwrap().1.contains("Everything is now let in on direct links"));
    assert!(has_text(&h.record(), "(tap or m): ON"));
    key(&mut h, 'm');
    assert!(h.app.p.status().unwrap().1.contains("developer mode, the peer beacon and ping only"));
    // the port cannot save: the reason is shown and nothing is audited or changed
    let n = m.audit_lines().len();
    m.fail_save_with(Some("the link settings file is read-only"));
    key(&mut h, 'f');
    assert_eq!(h.app.p.status(), Some(&(false, "the link settings file is read-only".to_string())));
    assert_eq!(m.audit_lines().len(), n);
    assert!(m.config_now().fixed_pair, "unchanged");
}

#[test]
fn back_asks_the_host_for_developer_mode_and_esc_leaves_the_page() {
    let (_m, mut h) = usb();
    tap(&mut h, "Back");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("developer".into())));
    key(&mut h, 'u');
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("developer".into())));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    key(&mut h, 'p');
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc closes the code form first");
}

#[test]
fn the_page_draws_at_five_sizes_and_scrolls_to_the_link() {
    for size in SIZES {
        let (_m, mut h) = usb();
        h.resize(size.0 as f32, size.1 as f32);
        let l = h.record();
        assert!(has_text(&l, "Check again") && has_text(&l, "Connect two computers with one cable"), "{size:?}");
        assert!(big_enough(&l), "{size:?}");
        for _ in 0..40 {
            h.event(&iyakki_ui_sdk::event::UiEvent::Wheel(-3));
        }
        let end = h.record();
        assert!(has_text(&end, "The link") && big_enough(&end), "{size:?}");
        key(&mut h, 'p');
        let f = h.record();
        assert!(has_text(&f, "Pair") && big_enough(&f), "{size:?}: the code form");
    }
}

#[test]
fn the_first_frame_matches_its_golden_file() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let (_m, mut h) = usb();
    h.resize(800.0, 480.0);
    let got = h.record().to_text();
    let file = dir.join("usbc_800x480.txt");
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, &got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, &got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the USB-C frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}
