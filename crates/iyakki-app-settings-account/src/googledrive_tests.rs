//! F-SDK-9950c (lane drive2, 2026-12-06), written before the code: the Settings page for the two Google Drive registration values (client id and client secret). They are kept only in the
//! vault (the person's own), shown masked (a page says "set", never a value, not even after saving), changed through a masked dialog that asks first when something is already there, removed
//! through a question, reachable from chat by tools that ask (the assistant opens the dialog on the person's screen and never receives a value), and audited by name only.

use super::kit_tests::*;
use crate::googledrive::{GoogleDrivePanel, NAME_ID, NAME_SECRET};
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::event::UiKey;

const ID: &str = "123456-abcdef.apps.googleusercontent.com";
const SECRET: &str = "GOCSPX-this-is-a-fake-secret-value-9";

fn page() -> (MemVault, H<GoogleDrivePanel>) {
    let m = MemVault::new(false);
    let h = host(GoogleDrivePanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_page_is_for_everyone_over_the_vault_port_and_its_tools_ask_where_they_change_something() {
    let p = GoogleDrivePanel::new(Box::new(MemVault::new(false)));
    assert_eq!((p.id(), p.title().as_str(), p.port()), ("googledrive", "Google Drive", "VaultPort"));
    assert!(p.keywords().contains("client id") && p.keywords().contains("google drive"));
    assert!(p.gate().allows(false, false), "everyone has a vault of their own");
    let t = p.tool_specs();
    let ask = |n: &str| t.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("tool {n}")).ask;
    assert!(!ask("google_drive_registration_status"));
    assert!(ask("google_drive_registration_request") && ask("google_drive_registration_remove"));
    assert!(p.runs_tools());
    assert_eq!((NAME_ID, NAME_SECRET), ("google-drive-client-id", "google-drive-client-secret"));
}

#[test]
fn nothing_set_says_so_and_what_to_do_and_offers_one_button() {
    let (_m, mut h) = page();
    tap(&mut h, "Google Drive");
    let l = h.record();
    assert!(has_text(&l, "Client id: not set") && has_text(&l, "Client secret: not set"), "{:?}", l.texts());
    assert!(names(&l).iter().any(|n| n.starts_with("Set the two values (")) && !names(&l).iter().any(|n| n.starts_with("Remove the two values")));
    assert!(has_text(&l, "Google Cloud") && has_text(&l, "vault"), "it says where the values come from and where they go");
}

#[test]
fn the_dialog_takes_both_values_masked_stores_them_in_the_personal_vault_and_the_page_shows_only_set() {
    let (m, mut h) = page();
    tap_starting(&mut h, "Set the two values (");
    fill(&mut h, &[Some(ID), Some(SECRET)]);
    let mut stored = m.stored();
    stored.sort();
    assert_eq!(stored, vec![(false, NAME_ID.to_string(), ID.to_string()), (false, NAME_SECRET.to_string(), SECRET.to_string())], "the personal vault, not the system one");
    tap(&mut h, "Google Drive");
    let l = h.record();
    assert!(has_text(&l, "Client id: set") && has_text(&l, "Client secret: set"), "{:?}", l.texts());
    let all = everything(&l);
    assert!(!all.contains(ID) && !all.contains(SECRET) && !all.contains("GOCSPX"), "no value is drawn, not even after saving");
    // the audit holds the names, never a value
    let audit = format!("{:?}", m.audited());
    assert!(audit.contains(NAME_ID) && audit.contains(NAME_SECRET) && !audit.contains(SECRET) && !audit.contains("123456-abcdef"), "{audit}");
    assert!(names(&l).iter().any(|n| n.starts_with("Change the two values (")) && { tap_starting(&mut h, "More ("); names(&h.record()).iter().any(|n| n.starts_with("Remove the two values ("))});
}

#[test]
fn changing_asks_first_and_a_no_keeps_the_old_values() {
    let (m, mut h) = page();
    tap_starting(&mut h, "Set the two values (");
    fill(&mut h, &[Some(ID), Some(SECRET)]);
    tap_starting(&mut h, "Change the two values (");
    let l = h.record();
    assert!(has_text(&l, "Replace the two values"), "{:?}", l.texts());
    assert_eq!(m.stored().len(), 2, "nothing changed yet");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open());
    assert!(m.stored().iter().any(|v| v.1 == NAME_ID && v.2 == ID), "the old id is still there");
    tap_starting(&mut h, "Change the two values (");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Enter);
    fill(&mut h, &[Some("new-id.apps.example"), Some("new-secret-value-1234")]);
    let s = m.stored();
    assert!(s.iter().any(|v| v.1 == NAME_ID && v.2 == "new-id.apps.example") && s.iter().any(|v| v.1 == NAME_SECRET && v.2 == "new-secret-value-1234"), "{s:?}");
    assert_eq!(s.len(), 2, "replaced, not doubled");
}

#[test]
fn bad_input_is_refused_in_words_and_nothing_is_kept() {
    let (m, mut h) = page();
    tap_starting(&mut h, "Set the two values (");
    fill(&mut h, &[Some("has a space"), Some(SECRET)]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "no spaces"), "{:?}", h.record().texts());
    assert!(m.stored().is_empty());
    // an empty id never reaches the vault either
    fill_again(&mut h, &[Some(""), Some(SECRET)]);
    assert!(h.app.p.modal_open() && m.stored().is_empty(), "an empty id is not accepted and the dialog stays open");
}

#[test]
fn a_locked_vault_says_so_keeps_the_dialog_open_and_keeps_nothing() {
    let (m, mut h) = page();
    m.refuse(Some("Your personal vault is locked."));
    tap_starting(&mut h, "Set the two values (");
    fill(&mut h, &[Some(ID), Some(SECRET)]);
    assert!(h.app.p.modal_open(), "the dialog stays open");
    assert!(has_text(&h.record(), "locked"), "{:?}", h.record().texts());
    assert!(m.stored().is_empty(), "nothing is kept");
}

#[test]
fn removing_asks_and_deletes_both_names_and_is_audited() {
    let (m, mut h) = page();
    tap_starting(&mut h, "Set the two values (");
    fill(&mut h, &[Some(ID), Some(SECRET)]);
    tap_starting(&mut h, "More (");
    tap_starting(&mut h, "Remove the two values (");
    assert!(has_text(&h.record(), "Remove the two values"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.stored().len(), 2, "a no deletes nothing");
    tap_starting(&mut h, "More (");
    tap_starting(&mut h, "Remove the two values (");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Enter);
    tap(&mut h, "Google Drive");
    let l = h.record();
    assert!(has_text(&l, "Client id: not set") && has_text(&l, "Client secret: not set"));
    let a = format!("{:?}", m.audited());
    assert!(a.contains("vault.user.delete") && !a.contains(SECRET), "{a}");
}

#[test]
fn the_chat_tools_report_the_state_without_values_and_open_the_dialog_on_the_persons_screen() {
    let (m, mut h) = page();
    let p = &mut h.app.p;
    assert!(p.run_tool("google_drive_registration_status", "{}").unwrap().contains("not set"));
    let said = p.run_tool("google_drive_registration_request", "{}").unwrap();
    assert!(p.modal_open() && said.contains("never") && said.contains("type"), "{said}");
    tap(&mut h, "Cancel");
    assert!(m.stored().is_empty(), "the assistant stored nothing");
    // with values: the status says set, never the value
    tap_starting(&mut h, "Set the two values (");
    fill(&mut h, &[Some(ID), Some(SECRET)]);
    let p = &mut h.app.p;
    let st = p.run_tool("google_drive_registration_status", "{}").unwrap();
    assert!(st.contains("Client id: set") && !st.contains(ID) && !st.contains(SECRET), "{st}");
    // the remove tool opens the question; only the person's yes removes
    let said = p.run_tool("google_drive_registration_remove", "{}").unwrap();
    assert!(p.modal_open() && said.contains("question"), "{said}");
    assert_eq!(m.stored().len(), 2);
    assert!(p.run_tool("nothing", "{}").is_err());
}

#[test]
fn the_page_draws_at_every_size_and_text_scale_with_every_target_big_enough() {
    draw_at_all_sizes(&|| GoogleDrivePanel::new(Box::new(MemVault::new(false))));
}
