//! F-SDK-9950g (lane dev-lenovo, 2026-12-06), written before the code: the Settings page for the Google service account keys. The keys are kept only in the person's own vault under
//! `cloud/google-drive/service-account/<label>` (one JSON key per label); the page lists the labels with their on or off flag (the vault entry's flag is the account's switch), adds a key through
//! a masked dialog with a label, switches each on or off and deletes each after a question, and is reachable from chat by tools that ask. A key is never drawn, said or audited; the audit holds
//! the vault name only.

use super::kit_tests::*;
use crate::cards::{control_name, switch_name};
use crate::gdrivekeys::{GoogleKeysPanel, PREFIX};
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::event::UiKey;

const KEY: &str = r#"{"type":"service_account","project_id":"p","private_key_id":"abc123","private_key":"-----BEGIN PRIVATE KEY-----\nMIIFAKEFAKEFAKEMARKER\n-----END PRIVATE KEY-----\n","client_email":"files@p.iam.gserviceaccount.com"}"#;

fn page() -> (MemVault, H<GoogleKeysPanel>) {
    let m = MemVault::new(false);
    let h = host(GoogleKeysPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn add(h: &mut H<GoogleKeysPanel>, label: &str, key: &str) {
    tap(h, "Add a key");
    fill(h, &[Some(label), Some(key)]);
}

fn yes(h: &mut H<GoogleKeysPanel>) {
    press(h, UiKey::Tab);
    press(h, UiKey::Enter);
}

#[test]
fn the_page_is_for_everyone_over_the_vault_port_and_its_tools_ask_where_they_change_something() {
    let p = GoogleKeysPanel::new(Box::new(MemVault::new(false)));
    assert_eq!((p.id(), p.port()), ("googledrivekeys", "VaultPort"));
    assert!(p.title().contains("service account") && p.keywords().contains("service account") && p.keywords().contains("key"));
    assert!(p.gate().allows(false, false), "everyone has a vault of their own");
    let t = p.tool_specs();
    let ask = |n: &str| t.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("tool {n}")).ask;
    assert!(!ask("google_service_accounts_status"));
    assert!(ask("google_service_account_add") && ask("google_service_account_switch") && ask("google_service_account_remove"));
    assert!(p.runs_tools());
    assert_eq!(PREFIX, "cloud/google-drive/service-account/");
}

#[test]
fn no_key_says_so_and_what_to_do_and_offers_one_button() {
    let (_m, mut h) = page();
    let l = h.record();
    assert!(has_text(&l, "No service account key"), "{:?}", l.texts());
    assert!(action_of(&l, "Add a key").is_some());
}

#[test]
fn a_key_is_added_through_a_masked_dialog_kept_under_its_label_and_never_drawn_or_audited() {
    let (m, mut h) = page();
    add(&mut h, "team-drive", KEY);
    assert_eq!(m.stored(), vec![(false, format!("{PREFIX}team-drive"), KEY.to_string())], "the personal vault, under the vault tree of the service accounts");
    let l = h.record();
    assert!(has_text(&l, "team-drive") && has_text(&l, "on"), "{:?}", l.texts());
    let all = everything(&l);
    assert!(!all.contains("MIIFAKE") && !all.contains("BEGIN PRIVATE") && !all.contains("abc123"), "no part of the key is drawn");
    let audit = format!("{:?}", m.audited());
    assert!(audit.contains("vault.user.set") && audit.contains("team-drive") && !audit.contains("MIIFAKE") && !audit.contains("abc123"), "{audit}");
}

#[test]
fn bad_input_is_refused_in_words_and_nothing_is_kept_and_the_text_is_not_echoed() {
    let (m, mut h) = page();
    add(&mut h, "Has Space", KEY);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "label"), "{:?}", h.record().texts());
    fill_again(&mut h, &[Some("ok-label"), Some("this is not a key at all")]);
    let l = h.record();
    assert!(h.app.p.modal_open() && has_text(&l, "service account key"), "{:?}", l.texts());
    assert!(!everything(&l).contains("this is not a key at all"), "the wrong text is not echoed");
    assert!(m.stored().is_empty());
    // a key that is not a service account key (an OAuth client file) is refused too
    fill_again(&mut h, &[Some("ok-label"), Some(r#"{"installed":{"client_id":"x","client_secret":"y"}}"#)]);
    assert!(h.app.p.modal_open() && m.stored().is_empty());
    // a label that is already there is not overwritten in silence
    fill_again(&mut h, &[Some("one"), Some(KEY)]);
    assert_eq!(m.stored().len(), 1);
    tap(&mut h, "Add a key");
    fill(&mut h, &[Some("one"), Some(KEY)]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "already"), "{:?}", h.record().texts());
    assert_eq!(m.stored().len(), 1);
}

#[test]
fn a_locked_vault_says_so_keeps_the_dialog_open_and_keeps_nothing() {
    let (m, mut h) = page();
    m.refuse(Some("Your personal vault is locked."));
    add(&mut h, "one", KEY);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "locked"), "{:?}", h.record().texts());
    assert!(m.stored().is_empty());
}

#[test]
fn only_the_service_account_names_are_listed_and_each_can_be_turned_off_and_on_after_a_question() {
    let (m, mut h) = page();
    // other vault entries are not listed
    m.edit(|_sys, user, _, _| user.push("openai-key".into()));
    add(&mut h, "one", KEY);
    add(&mut h, "two", KEY);
    let l = h.record();
    assert!(has_text(&l, "one") && has_text(&l, "two") && !has_text(&l, "openai-key"), "{:?}", l.texts());
    tap(&mut h, &switch_name("one"));
    assert!(has_text(&h.record(), "Turn off"), "a question first");
    assert!(m.is_on(false, &format!("{PREFIX}one")));
    press(&mut h, UiKey::Esc);
    assert!(m.is_on(false, &format!("{PREFIX}one")), "a no changes nothing");
    tap(&mut h, &switch_name("one"));
    yes(&mut h);
    assert!(!m.is_on(false, &format!("{PREFIX}one")) && m.is_on(false, &format!("{PREFIX}two")));
    assert!(has_text(&h.record(), "off"), "{:?}", h.record().texts());
    tap(&mut h, &switch_name("one"));
    press(&mut h, UiKey::Enter);
    assert!(m.is_on(false, &format!("{PREFIX}one")));
    assert!(format!("{:?}", m.audited()).contains("vault.user.enable") || format!("{:?}", m.audited()).contains("vault.user.set_enabled"), "{:?}", m.audited());
}

#[test]
fn a_key_is_deleted_only_after_a_question_that_says_it_cannot_be_undone() {
    let (m, mut h) = page();
    add(&mut h, "one", KEY);
    add(&mut h, "two", KEY);
    tap(&mut h, &control_name("Delete", "one"));
    assert!(has_text(&h.record(), "cannot be undone"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert_eq!(m.stored().len(), 2, "a no deletes nothing");
    tap(&mut h, &control_name("Delete", "one"));
    yes(&mut h);
    assert_eq!(m.names(false).unwrap(), vec![format!("{PREFIX}two")]);
    let a = format!("{:?}", m.audited());
    assert!(a.contains("vault.user.delete") && !a.contains("MIIFAKE"), "{a}");
}

#[test]
fn the_chat_tools_say_labels_only_and_open_the_dialog_or_the_question_on_the_persons_screen() {
    let (m, mut h) = page();
    let p = &mut h.app.p;
    assert!(p.run_tool("google_service_accounts_status", "{}").unwrap().contains("No service account key"));
    let said = p.run_tool("google_service_account_add", "{}").unwrap();
    assert!(p.modal_open() && said.contains("never") && said.contains("type"), "{said}");
    tap(&mut h, "Cancel");
    assert!(m.stored().is_empty(), "the assistant stored nothing");
    add(&mut h, "one", KEY);
    let p = &mut h.app.p;
    let st = p.run_tool("google_service_accounts_status", "{}").unwrap();
    assert!(st.contains("one") && st.contains("on") && !st.contains("MIIFAKE") && !st.contains("abc123"), "{st}");
    assert!(p.run_tool("google_service_account_switch", r#"{"label":"nope","on":false}"#).is_err(), "an unknown label");
    let said = p.run_tool("google_service_account_switch", r#"{"label":"one","on":false}"#).unwrap();
    assert!(p.modal_open() && said.contains("question"), "{said}");
    assert!(m.is_on(false, &format!("{PREFIX}one")), "only the person's yes switches");
    press(&mut h, UiKey::Esc);
    let p = &mut h.app.p;
    let said = p.run_tool("google_service_account_remove", r#"{"label":"one"}"#).unwrap();
    assert!(p.modal_open() && said.contains("question"), "{said}");
    assert_eq!(m.stored().len(), 1);
    assert!(p.run_tool("nothing", "{}").is_err());
}

#[test]
fn the_page_draws_at_every_size_and_text_scale_with_every_target_big_enough() {
    draw_at_all_sizes(&|| GoogleKeysPanel::new(Box::new(MemVault::new(false))));
}

/// F-SDK-9950g: the key file as Google gives it is pretty printed (a line per field). The masked line field drops the ends of the lines when the text is pasted,
/// which JSON allows between fields: the key is accepted and what is kept is the same JSON on one line (the escaped `\n` inside the private key are text, they stay).
#[test]
fn a_key_file_pasted_with_a_line_per_field_is_accepted_and_kept_as_the_same_json() {
    let (m, mut h) = page();
    let pretty = KEY.replace("\",\"", "\",\n  \"").replace("{\"type", "{\n  \"type").replace("com\"}", "com\"\n}");
    assert!(pretty.contains('\n') && pretty.matches('\n').count() >= 4, "the paste has real line breaks: {pretty}");
    add(&mut h, "pretty", &pretty);
    let stored = m.stored();
    assert_eq!(stored.len(), 1, "the key was accepted: {:?}", h.record().texts());
    assert!(!stored[0].2.contains('\n'), "the ends of the lines were dropped");
    assert!(stored[0].2.contains("BEGIN PRIVATE KEY-----\\nMIIFAKE"), "the escaped line breaks inside the private key stay");
    let flat = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    assert_eq!(flat(&stored[0].2), flat(KEY), "the same fields");
}
