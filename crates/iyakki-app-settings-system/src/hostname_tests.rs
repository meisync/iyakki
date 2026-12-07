//! Settings -> Host name on the SDK (F-SDK-9961): what the page shows, that a change asks first in words and is audited, that a refusal is said, and that
//! the page is for administrators only. Written before the panel (test first).

use super::kit_tests::*;
use super::ports::*;
use crate::hostname::HostNamePanel;
use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::event::UiKey;

fn say<P: SettingsPanel>(h: &mut H<P>, part: &str) -> bool {
    has_text(&h.record(), part)
}

fn hn(m: &MemHostName) -> H<HostNamePanel> {
    host(HostNamePanel::new(Box::new(m.clone())), TALL)
}

/// Press the main button of the open question: the card is not a dangerous one, so the focus starts on its main button and Enter is the yes.
fn yes<P: SettingsPanel>(h: &mut H<P>) {
    press(h, UiKey::Enter);
}

#[test]
fn the_page_shows_the_name_now_the_name_kept_and_the_rule_and_is_for_administrators() {
    let m = MemHostName::new(true);
    let mut h = hn(&m);
    assert!(say(&mut h, "Host name now") && say(&mut h, "kitchen-mac") && say(&mut h, "Kept for next boots") && say(&mut h, "Lower-case"));
    assert_eq!(HostNamePanel::new(Box::new(m)).gate(), Gate::ADMIN);
}

#[test]
fn a_change_asks_in_words_first_and_nothing_changes_until_the_person_says_yes() {
    let m = MemHostName::new(true);
    let mut h = hn(&m);
    key(&mut h, 'e');
    fill(&mut h, &[Some("garden-pc")]);
    assert!(say(&mut h, "Rename this computer from kitchen-mac to garden-pc?"), "the card names the old and the new name");
    assert!(m.applied().is_empty() && m.audited().is_empty(), "nothing before the yes");
    yes(&mut h);
    assert_eq!(m.applied(), vec![("garden-pc".to_string(), true)]);
    assert!(m.audited().contains(&("hostname.apply".to_string(), "garden-pc".to_string())));
    assert!(say(&mut h, "The host name is now garden-pc, and it is kept for the next boots."));
}

#[test]
fn saying_no_to_the_card_changes_nothing() {
    let m = MemHostName::new(true);
    let mut h = hn(&m);
    key(&mut h, 'e');
    fill(&mut h, &[Some("garden-pc")]);
    press(&mut h, UiKey::Esc);
    assert!(m.applied().is_empty() && m.audited().is_empty());
}

#[test]
fn save_for_the_next_boots_asks_too_and_does_not_apply_now() {
    let m = MemHostName::new(true);
    let mut h = hn(&m);
    key(&mut h, 'v');
    fill(&mut h, &[Some("garden-pc")]);
    assert!(say(&mut h, "from the next start"));
    yes(&mut h);
    assert_eq!(m.applied(), vec![("garden-pc".to_string(), false)]);
    assert!(m.audited().contains(&("hostname.save".to_string(), "garden-pc".to_string())));
    assert!(say(&mut h, "Saved: garden-pc is used from the next boot."));
}

#[test]
fn a_name_that_is_not_allowed_keeps_the_form_with_the_reason() {
    let m = MemHostName::new(true);
    let mut h = hn(&m);
    key(&mut h, 'e');
    fill(&mut h, &[Some("Garden PC")]);
    assert!(h.app.p.modal_open() && say(&mut h, "Use lower-case letters only"));
    assert!(m.applied().is_empty());
}

#[test]
fn a_name_fixed_by_the_boot_option_and_a_window_on_another_computer_are_not_changed() {
    let m = MemHostName::new(true);
    m.lock_by("lab-1");
    let mut h = hn(&m);
    assert!(say(&mut h, "by the boot option iyakki.hostname=lab-1"));
    key(&mut h, 'e');
    assert!(!h.app.p.modal_open() && say(&mut h, "The name is fixed by the boot option iyakki.hostname=lab-1."));
    let w = MemHostName::windowed(true);
    let mut h = hn(&w);
    key(&mut h, 'e');
    assert!(!h.app.p.modal_open() && say(&mut h, "changes nothing there"));
}

#[test]
fn a_person_who_is_no_administrator_is_refused_and_it_is_audited() {
    let m = MemHostName::new(false);
    let mut h = hn(&m);
    key(&mut h, 'e');
    assert!(!h.app.p.modal_open() && say(&mut h, "Only administrators can change this."));
    assert!(m.audited().contains(&("settings.denied".to_string(), "Host name".to_string())));
}

#[test]
fn a_name_saved_but_not_applied_is_said_as_it_is() {
    let m = MemHostName::new(true);
    m.refuse_apply("the system refused");
    let mut h = hn(&m);
    key(&mut h, 'e');
    fill(&mut h, &[Some("garden-pc")]);
    yes(&mut h);
    assert!(say(&mut h, "Saved for the next boots, but not applied now: the system refused"));
}

#[test]
fn the_two_tools_say_the_name_and_change_it_the_way_the_page_does() {
    let m = MemHostName::new(true);
    let mut h = hn(&m);
    let said = h.app.p.run_tool("host_name_status", "{}").unwrap();
    assert!(said.contains("kitchen-mac"), "{said}");
    h.app.p.run_tool("host_name_set", r#"{"name":"garden-pc"}"#).unwrap();
    assert_eq!(m.applied(), vec![("garden-pc".to_string(), true)]);
    assert!(h.app.p.run_tool("host_name_set", r#"{"name":"Bad Name"}"#).is_err());
    let specs = h.app.p.tool_specs();
    assert!(specs.iter().any(|t| t.name == "host_name_status" && !t.ask) && specs.iter().any(|t| t.name == "host_name_set" && t.ask));
    let other = MemHostName::new(false);
    assert!(HostNamePanel::new(Box::new(other)).run_tool("host_name_set", r#"{"name":"garden-pc"}"#).is_err());
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    draw_at_all_sizes(&|| HostNamePanel::new(Box::new(MemHostName::new(true))));
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| PanelApp { p: HostNamePanel::new(Box::new(MemHostName::new(true))) }) > 0);
}
