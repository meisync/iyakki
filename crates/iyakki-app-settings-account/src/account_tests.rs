//! The Account panel on the in-memory port: the limits are read through the port, the password form has three masked fields, a wrong current password or two
//! different new ones are refused on the form, a change is audited without any password, and the page draws at five sizes also with a very long list of apps.

use super::kit_tests::*;
use crate::account::AccountPanel;
use crate::ports::*;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

const OLD: &str = "correct horse";
const NEW: &str = "battery staple 42";

fn acc(admin: bool) -> (MemAccount, H<AccountPanel>) {
    let m = MemAccount::new(admin);
    let h = host(AccountPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_panel_is_for_everyone_and_has_a_read_tool_only() {
    let p = AccountPanel::new(Box::new(MemAccount::new(false)));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("account", "AccountPort", "Account"));
    assert!(!p.gate().admin_only);
    let t = p.tool_specs();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].name, "account_status");
    assert!(!t[0].ask);
    assert!(p.summary().unwrap().contains("owner"));
}

#[test]
fn the_limits_of_an_administrator_and_of_a_user_are_drawn_from_the_port() {
    let (_m, mut h) = acc(true);
    let l = h.record();
    assert!(has_text(&l, "owner") && has_text(&l, "Administrator") && has_text(&l, "up to 512 MiB") && has_text(&l, "up to 1024 MiB of memory"));
    tap(&mut h, "owner");
    assert!(has_text(&h.record(), "files, notes"));
    let (_m, mut h) = acc(false);
    assert!(has_text(&h.record(), "User") && !has_text(&h.record(), "Administrator"));
}

#[test]
fn the_password_form_has_three_masked_fields_and_the_change_is_audited_without_a_password() {
    let (m, mut h) = acc(true);
    key(&mut h, 'p');
    let l = h.record();
    assert!(has_text(&l, "Change password") && has_text(&l, "Current password") && has_text(&l, "Repeat new password"));
    fill(&mut h, &[Some(OLD), Some(NEW), Some(NEW)]);
    assert_eq!(m.password_now(), NEW);
    assert_eq!(m.audited(), vec![("account.password".to_string(), String::new())]);
    assert!(h.app.p.status().unwrap().1.contains("Password changed"));
    let l = h.record();
    for secret in [OLD, NEW] {
        assert!(!everything(&l).contains(secret), "{secret} is nowhere on screen");
        assert!(!h.app.p.status().unwrap().1.contains(secret));
        for (a, d) in m.audited() {
            assert!(!a.contains(secret) && !d.contains(secret));
        }
    }
}

#[test]
fn the_typed_passwords_are_dots_while_the_form_is_open() {
    let (_m, mut h) = acc(false);
    key(&mut h, 'p');
    type_text(&mut h, OLD);
    assert!(!everything(&h.record()).contains(OLD));
}

#[test]
fn a_wrong_current_password_and_two_different_new_ones_are_refused_and_nothing_changes() {
    let (m, mut h) = acc(false);
    key(&mut h, 'p');
    fill(&mut h, &[Some("wrong guess"), Some(NEW), Some(NEW)]);
    assert!(h.app.p.modal_open());
    assert!(has_text(&h.record(), "The current password is wrong."));
    fill_again(&mut h, &[Some(OLD), Some(NEW), Some("something else")]);
    assert!(has_text(&h.record(), "The new passwords don't match."));
    assert_eq!(m.password_now(), OLD);
    assert_eq!(m.changes(), 0);
    assert!(m.audited().is_empty(), "a refused change is not audited as done");
    assert!(!everything(&h.record()).contains(NEW));
}

#[test]
fn a_new_password_that_is_too_short_is_refused_with_the_port_reason() {
    let (m, mut h) = acc(false);
    key(&mut h, 'p');
    fill(&mut h, &[Some(OLD), Some("short"), Some("short")]);
    assert!(has_text(&h.record(), "at least 8 characters"));
    assert_eq!(m.changes(), 0);
}

#[test]
fn escape_closes_the_form_without_a_change_and_then_leaves() {
    let (m, mut h) = acc(false);
    key(&mut h, 'p');
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.modal_open() && m.changes() == 0);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_look_cards_moved_to_appearance_and_a_button_goes_there() {
    let (_m, mut h) = acc(false);
    tap(&mut h, "More (owner)");
    tap(&mut h, "Text size, theme and wallpaper (owner)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("appearance".into())));
    assert_eq!(h.app.p.take_open(), None);
}

#[test]
fn a_long_list_of_apps_draws_at_five_sizes_and_stays_big_enough() {
    for size in SIZES {
        let m = MemAccount::new(false);
        m.set_apps(60);
        let mut h = host(AccountPanel::new(Box::new(m)), size);
        tap(&mut h, "owner");
        let l = h.record();
        assert!(has_text(&l, "app-number-59"), "{size:?}");
        assert!(big_enough(&l), "{size:?}");
        key(&mut h, 'p');
        assert!(big_enough(&h.record()), "{size:?}: the form");
    }
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its one tool ----

#[test]
fn the_account_tool_says_who_is_signed_in_the_role_the_limits_and_the_apps_and_never_a_password() {
    let m = MemAccount::new(true);
    let mut p = AccountPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("account_status", "{}").unwrap();
    assert!(said.contains("owner") && said.contains("Administrator") && said.contains("512 MiB") && said.contains("1024 MiB") && said.contains("files, notes"), "{said}");
    assert!(!said.contains("correct horse"), "never a password");
    assert!(p.run_tool("account_password_set", "{}").is_err(), "a password is typed on the person's screen, never through a tool");
    assert!(m.audited().is_empty(), "reading is not audited");
    assert_eq!(m.password_now(), "correct horse");
}

/// F-SDK-870 (kit): a long form in a short pane moves under a finger's drag (the Settings host gives the finger to the page). Before the kit routed
/// `Gesture` to an open form, the drag was dropped and the form stayed where it was.
#[test]
fn a_long_form_moves_under_a_finger_drag() {
    use iyakki_ui_sdk::event::{Gesture, UiEvent};
    let mut h = host(AccountPanel::new(Box::new(MemAccount::new(true))), (360, 220));
    key(&mut h, 'p');
    assert!(has_text(&h.record(), "Current password"), "p opens the change password form");
    let before = h.record();
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 180.0, y: 110.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -90.0 }));
    assert_ne!(before.to_text(), h.record().to_text(), "the finger moved the form's body");
}
