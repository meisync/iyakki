//! The Account pages as cards and grouped rows (owner 2026-12-06, design docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md): one sentence at the top, a card per
//! thing that has a state (the account, each vault, each entry, each provider, the Google Drive registration), one main button that follows the state, a switch
//! where it fits, the rest in the "More" menu, plain settings as rows in one rounded group; at three sizes and text 1x and 3x with nothing overlapping.

use super::kit_tests::*;
use crate::account::AccountPanel;
use crate::cards::{control_name, menu_name, switch_name};
use crate::googledrive::GoogleDrivePanel;
use crate::ports::*;
use crate::providers::SecretProvidersPanel;
use crate::vault::{VaultPanel, VaultStatePanel};
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::event::UiKey;

const SIZES3: [(u32, u32); 3] = [(1280, 720), (800, 480), (360, 740)];

fn own<P: SettingsPanel>(h: &mut H<P>, card: &str) -> Vec<String> {
    let suffix = format!("({card})");
    let mut v: Vec<String> = names(&h.record()).into_iter().filter(|n| n.ends_with(&suffix)).collect();
    v.sort();
    v.dedup();
    v
}

// ---- Account ----------------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_account_is_one_card_with_its_state_in_words_one_main_button_and_a_menu_and_no_wall_of_text() {
    let mut h = host(AccountPanel::new(Box::new(MemAccount::new(true))), TALL);
    let l = h.record();
    for w in ["owner", "Administrator", "Signed in"] {
        assert!(has_text(&l, w), "{w}: {:?}", names(&l));
    }
    assert!(!has_text(&l, "Choose Change password to set a new one"), "the paragraph moved into the details");
    assert_eq!(own(&mut h, "owner"), vec!["Change password (owner)".to_string(), "More (owner)".to_string()]);
    assert_eq!(control_name("Change password", "owner"), "Change password (owner)");
    assert_eq!(menu_name("owner"), "More (owner)");
    assert!(has_text(&l, "Your files") && has_text(&l, "up to 512 MiB") && has_text(&l, "Each program") && has_text(&l, "up to 1024 MiB"), "the limits are rows of one group: {:?}", l.texts());
}

#[test]
fn the_main_button_and_the_old_letter_keys_still_change_the_password_and_the_menu_goes_to_appearance() {
    let m = MemAccount::new(false);
    let mut h = host(AccountPanel::new(Box::new(m)), TALL);
    tap(&mut h, "Change password (owner)");
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    key(&mut h, 'p');
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    tap(&mut h, "More (owner)");
    tap(&mut h, "Text size, theme and wallpaper (owner)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("appearance".into())));
}

#[test]
fn the_details_hold_the_apps_and_the_two_sentences_about_the_vault_key() {
    let m = MemAccount::new(false);
    m.set_apps(3);
    let mut h = host(AccountPanel::new(Box::new(m)), TALL);
    tap(&mut h, "owner");
    let l = h.record();
    assert!(has_text(&l, "app-number-2") && has_text(&l, "personal vault cannot be recovered"), "{:?}", l.texts());
}

// ---- Vault ------------------------------------------------------------------------------------------------------------------------------------

fn vt(admin: bool) -> (MemVault, H<VaultPanel>) {
    let m = MemVault::new(admin);
    let h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_vault_is_a_card_and_each_secret_is_a_card_with_a_switch_and_a_menu_and_no_reference_wall() {
    let (m, mut h) = vt(true);
    m.edit(|s, _, _, _| *s = vec!["a".into(), "b".into()]);
    let l = h.record();
    assert!(has_text(&l, "System vault") && has_text(&l, "Unlocked"), "{:?}", l.texts());
    assert!(action_of(&l, &switch_name("a")).is_some() && action_of(&l, &menu_name("a")).is_some() && action_of(&l, &menu_name("b")).is_some());
    assert!(action_of(&l, "New secret (System vault)").is_some(), "{:?}", names(&l));
    assert!(!has_text(&l, "reference: vault:a"), "the reference moved into the details");
    tap(&mut h, "a");
    assert!(has_text(&h.record(), "Reference: vault:a"));
}

#[test]
fn the_switch_of_a_secret_turns_it_off_and_on_and_the_menu_holds_move_and_delete() {
    let (m, mut h) = vt(true);
    m.edit(|s, _, _, _| *s = vec!["a".into()]);
    tap(&mut h, &switch_name("a"));
    assert!(!m.is_on(true, "a"));
    assert!(has_text(&h.record(), "Off"));
    tap(&mut h, &switch_name("a"));
    assert!(m.is_on(true, "a"));
    tap(&mut h, &menu_name("a"));
    let l = h.record();
    assert!(action_of(&l, "Move (a)").is_some() && action_of(&l, "Delete (a)").is_some(), "{:?}", names(&l));
    tap(&mut h, "Delete (a)");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Enter);
    assert!(m.stored().iter().all(|(_, n, _)| n != "a") && !has_text(&h.record(), "Reference"));
}

#[test]
fn a_locked_personal_vault_says_so_in_words_and_the_main_button_unlocks() {
    let (m, mut h) = vt(false);
    m.edit(|_, _, _, un| *un = false);
    let l = h.record();
    assert!(has_text(&l, "The vault is locked. Unlock it to see your secrets."), "{:?}", l.texts());
    assert!(action_of(&l, "Unlock my vault (My vault)").is_some());
    assert!(!has_text(&l, "press u"));
    tap(&mut h, "Unlock my vault (My vault)");
    assert!(h.app.p.modal_open());
}

#[test]
fn the_vault_menu_holds_the_switch_of_vault_find_lock_and_key_file_and_an_administrator_only_sees_the_system_ones() {
    let (_m, mut h) = vt(true);
    tap(&mut h, "More (System vault)");
    let l = h.record();
    for n in ["My vault (System vault)", "Find (System vault)", "Lock now (System vault)", "Key file (System vault)"] {
        assert!(action_of(&l, n).is_some(), "{n}: {:?}", names(&l));
    }
    let (_m, mut h) = vt(false);
    tap(&mut h, "More (My vault)");
    let l = h.record();
    assert!(action_of(&l, "Reset vault (My vault)").is_some() && action_of(&l, "System vault (My vault)").is_none());
}

#[test]
fn the_vault_cards_fit_at_three_sizes_and_text_3x_with_a_folder_and_a_long_name() {
    for size in SIZES3 {
        for scale in [1.0f32, 3.0] {
            let m = MemVault::new(true);
            m.edit(|s, _, _, _| *s = vec!["team/github-token".into(), "team/another-quite-long-secret-name-here".into(), "solo".into()]);
            let mut h = scaled(VaultPanel::new(Box::new(m)), size, scale);
            assert_laid_out(&mut h, size, "vault");
            tap(&mut h, &menu_name("solo"));
            assert_laid_out(&mut h, size, "vault menu");
        }
    }
}

#[test]
fn the_vault_state_page_is_a_card_per_vault_with_the_state_in_words() {
    let (m, mut h) = {
        let m = MemVault::new(true);
        let h = host(VaultStatePanel::new(Box::new(m.clone())), TALL);
        (m, h)
    };
    m.edit(|_, _, st, un| {
        st.1 = false;
        *un = true;
    });
    let l = h.record();
    assert!(has_text(&l, "System vault") && has_text(&l, "My vault"), "{:?}", l.texts());
    assert!(has_text(&l, "is locked") && has_text(&l, "Unlocked"), "{:?}", l.texts());
}

// ---- Secret providers and Google Drive --------------------------------------------------------------------------------------------------------

fn spec(alias: &str) -> ProviderSpec {
    ProviderSpec { alias: alias.into(), kind: ProviderKind::Hashicorp, addr: "https://vault.example.com:8200".into(), mount: "secret".into(), namespace: Some("team".into()), token_ref: format!("vault:{alias}-token") }
}

#[test]
fn each_provider_is_a_card_with_a_test_button_and_a_menu_with_delete_and_the_page_has_one_sentence() {
    let m = MemProviders::new(true);
    m.add(spec("corp"));
    m.add(spec("lab"));
    let mut h = host(SecretProvidersPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "corp") && has_text(&l, "HashiCorp") && has_text(&l, "https://vault.example.com:8200"), "{:?}", l.texts());
    assert_eq!(own(&mut h, "corp"), vec!["More (corp)".to_string(), "Test (corp)".to_string()]);
    assert!(action_of(&l, "+ Add provider").is_some() || action_of(&l, "Add provider").is_some());
    tap(&mut h, "Test (lab)");
    assert_eq!(m.tests(), vec!["lab".to_string()], "the button tests ITS card, not a chosen row");
    tap(&mut h, "More (corp)");
    tap(&mut h, "Delete (corp)");
    assert!(h.app.p.modal_open());
}

#[test]
fn an_empty_provider_list_says_what_to_do_with_one_button() {
    let mut h = host(SecretProvidersPanel::new(Box::new(MemProviders::new(true))), TALL);
    let l = h.record();
    assert!(has_text(&l, "No provider yet"), "{:?}", l.texts());
    assert!(action_of(&l, "Add provider").is_some());
}

#[test]
fn google_drive_is_one_card_with_its_state_in_words_and_the_menu_removes_the_values() {
    let m = MemVault::new(false);
    let mut h = host(GoogleDrivePanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Not set"), "{:?}", l.texts());
    assert!(names(&l).iter().any(|n| n.starts_with("Set the two values (")), "{:?}", names(&l));
    assert!(!has_text(&l, "docs/development"), "the setup sentence is in the details");
    m.edit(|_, u, _, _| *u = vec![crate::googledrive::NAME_ID.into(), crate::googledrive::NAME_SECRET.into()]);
    let l = h.record();
    assert!(has_text(&l, "Set"), "{:?}", l.texts());
    assert!(names(&l).iter().any(|n| n.starts_with("Change the two values (")));
    tap_starting(&mut h, "More (");
    assert!(names(&h.record()).iter().any(|n| n.starts_with("Remove the two values (")));
}

#[test]
fn every_account_card_page_fits_at_three_sizes_and_text_3x() {
    for size in SIZES3 {
        for scale in [1.0f32, 3.0] {
            let m = MemProviders::new(true);
            m.add(spec("a-rather-long-provider-alias"));
            let mut h = scaled(SecretProvidersPanel::new(Box::new(m)), size, scale);
            assert_laid_out(&mut h, size, "providers");
            let mut h = scaled(AccountPanel::new(Box::new(MemAccount::new(true))), size, scale);
            assert_laid_out(&mut h, size, "account");
            tap(&mut h, "More (owner)");
            assert_laid_out(&mut h, size, "account menu");
            let mut h = scaled(GoogleDrivePanel::new(Box::new(MemVault::new(false))), size, scale);
            assert_laid_out(&mut h, size, "google drive");
        }
    }
}

#[test]
fn the_encrypted_home_is_one_card_whose_main_button_follows_the_state_and_the_rest_is_in_the_menu() {
    use crate::enchome::EncHomePanel;
    let m = MemEncHome::new();
    let mut h = host(EncHomePanel::new(Box::new(m.clone())), TALL);
    assert_eq!(own(&mut h, "Encrypted home"), vec!["Make my home encrypted (Encrypted home)".to_string(), "More (Encrypted home)".to_string()]);
    assert!(has_text(&h.record(), "Not encrypted"));
    m.set_status(|s| s.state = EncState::Locked);
    assert_eq!(own(&mut h, "Encrypted home"), vec!["More (Encrypted home)".to_string(), "Open (Encrypted home)".to_string()]);
    for size in SIZES3 {
        for scale in [1.0f32, 3.0] {
            let mut h = scaled(EncHomePanel::new(Box::new(MemEncHome::new())), size, scale);
            assert_laid_out(&mut h, size, "enchome");
            tap(&mut h, "More (Encrypted home)");
            assert_laid_out(&mut h, size, "enchome menu");
        }
    }
}
