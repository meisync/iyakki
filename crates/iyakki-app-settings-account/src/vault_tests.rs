//! The Vault and Vault state panels on the in-memory port: the system vault for administrators and the person's own for everyone, names but never values, the
//! masked new-secret form and its audit, the delete and reset questions, the lock and the key file, the unlock with the login password, and what each refusal says.

use super::kit_tests::*;
use crate::ports::*;
use crate::vault::{status_words, valid_secret_name, VaultPanel, VaultStatePanel};
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

const VALUE: &str = "ghp_very-secret-token-value-123";

fn vt(admin: bool) -> (MemVault, H<VaultPanel>) {
    let m = MemVault::new(admin);
    let h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

/// Press the main button of the open question (Tab to it, Enter).
fn yes(h: &mut H<VaultPanel>) {
    press(h, UiKey::Tab);
    press(h, UiKey::Enter);
}

#[test]
fn the_panels_are_for_everyone_with_the_vault_tools_and_the_status_words_of_the_old_page() {
    let p = VaultPanel::new(Box::new(MemVault::new(false)));
    assert_eq!((p.id(), p.port()), ("vault", "VaultPort"));
    let t = p.tool_specs();
    assert_eq!(t[0].name, "vault_request");
    assert!(t[0].ask, "a secret request asks first");
    let s = VaultStatePanel::new(Box::new(MemVault::new(false)));
    assert_eq!((s.id(), s.title().as_str()), ("vaultstate", "Vault state"));
    assert!(!s.tool_specs()[0].ask);
    assert_eq!(status_words(true, true, true), ("unlocked".to_string(), true));
    assert!(status_words(true, true, false).0.starts_with("Locked"));
    assert!(status_words(false, true, false).0.contains("unlock it here") && !status_words(false, true, false).0.contains("press u"), "no key letter in the locked line");
    assert!(valid_secret_name("github-token.2") && !valid_secret_name("Upper") && !valid_secret_name(""));
}

#[test]
fn an_administrator_starts_on_the_system_vault_and_switches_to_the_personal_one() {
    let (m, mut h) = vt(true);
    m.edit(|s, u, _, _| {
        *s = vec!["a".into(), "b".into()];
        *u = vec!["mine".into()];
    });
    let l = h.record();
    assert!(has_text(&l, "System vault") && has_text(&l, "Unlocked"));
    assert!(has_text(&l, "a") && action_of(&l, "More (a)").is_some() && action_of(&l, "More (b)").is_some());
    tap(&mut h, "System vault");
    tap(&mut h, "a");
    let l = h.record();
    assert!(has_text(&l, "Key holders: owner") && has_text(&l, "Reference: vault:a"));
    press(&mut h, UiKey::Tab);
    let l = h.record();
    assert!(action_of(&l, "More (mine)").is_some() && action_of(&l, "More (a)").is_none());
    // a person who is not an administrator never sees the system vault: Tab does nothing
    let (m, mut h) = vt(false);
    m.edit(|s, u, _, _| {
        *s = vec!["a".into()];
        *u = vec!["mine".into()];
    });
    press(&mut h, UiKey::Tab);
    let l = h.record();
    assert!(action_of(&l, "More (mine)").is_some() && action_of(&l, "More (a)").is_none() && !has_text(&l, "Key holders"));
}

#[test]
fn a_locked_system_vault_says_so_and_shows_why_the_names_cannot_be_read() {
    let (m, mut h) = vt(true);
    m.edit(|_, _, st, _| *st = (true, false));
    let l = h.record();
    assert!(has_text(&l, "The vault is locked. Sign in as an administrator with access to unlock it.") && has_text(&l, "The system vault is locked."));
}

#[test]
fn the_lock_key_locks_the_system_vault_and_is_audited_only_there() {
    let (m, mut h) = vt(true);
    key(&mut h, 'l');
    assert_eq!(m.locks(), 1);
    assert_eq!(m.system_state(), (true, false));
    assert_eq!(m.audited(), vec![("vault.system.lock".to_string(), String::new())]);
    let (m, mut h) = vt(false);
    key(&mut h, 'l');
    assert_eq!(m.locks(), 0);
    let (m, mut h) = vt(true);
    press(&mut h, UiKey::Tab);
    key(&mut h, 'l');
    assert_eq!(m.locks(), 0, "on the personal vault the key does nothing");
}

#[test]
fn a_new_secret_is_typed_masked_stored_once_audited_by_name_and_never_shown() {
    let (m, mut h) = vt(true);
    key(&mut h, 'n');
    assert!(has_text(&h.record(), "New system secret"));
    h.event(&iyakki_ui_sdk::event::UiEvent::Text("github-token".into()));
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    h.event(&iyakki_ui_sdk::event::UiEvent::Text(VALUE.into()));
    assert!(!everything(&h.record()).contains(VALUE), "the field shows dots");
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    assert_eq!(m.stored(), vec![(true, "github-token".to_string(), VALUE.to_string())]);
    assert_eq!(m.audited(), vec![("vault.system.set".to_string(), "github-token".to_string())]);
    let _l = h.record();
    tap(&mut h, "github-token");
    let l = h.record();
    assert!(has_text(&l, "Reference: vault:github-token"));
    assert!(!everything(&l).contains(VALUE), "the value is not in the frame");
    assert!(!h.app.p.status().unwrap().1.contains(VALUE));
    for (a, d) in m.audited() {
        assert!(!a.contains(VALUE) && !d.contains(VALUE));
    }
}

#[test]
fn a_bad_name_or_a_refusal_keeps_the_form_and_the_value_is_still_not_on_screen() {
    let (m, mut h) = vt(false);
    key(&mut h, 'n');
    assert!(has_text(&h.record(), "New personal secret"));
    fill(&mut h, &[Some("Bad Name"), Some(VALUE)]);
    assert!(has_text(&h.record(), "Name: lowercase letters"));
    assert!(m.stored().is_empty());
    assert!(!everything(&h.record()).contains(VALUE));
    m.refuse(Some("Your personal vault is locked (it could not be opened at sign-in)."));
    fill_again(&mut h, &[Some("ok-name"), Some(VALUE)]);
    assert!(has_text(&h.record(), "Your personal vault is locked"));
    assert!(m.audited().is_empty(), "a refused store is not audited as done");
    assert!(!everything(&h.record()).contains(VALUE));
}

/// F-SDK-7498 (test first): Delete on a vault the core did not let the page read says why, instead of doing nothing as if there were nothing to delete.
#[test]
fn deleting_from_a_vault_that_could_not_be_read_says_why_and_asks_nothing() {
    let (m, mut h) = vt(true);
    m.edit(|s, _, state, _| {
        *s = vec!["tok".into()];
        state.1 = false;
    });
    key(&mut h, 'd');
    assert!(!has_text(&h.record(), "This cannot be undone."), "no question about a secret that was not listed");
    assert!(h.app.p.status().unwrap().1.contains("The system vault is locked"), "the reason is said: {:?}", h.app.p.status());
}

#[test]
fn deleting_asks_first_names_the_secret_and_a_no_keeps_it() {
    let (m, mut h) = vt(true);
    m.edit(|s, _, _, _| *s = vec!["tok".into()]);
    press(&mut h, UiKey::Up); // KI-4038: the person chooses the row first
    key(&mut h, 'd');
    assert!(has_text(&h.record(), "Delete secret \u{201C}tok\u{201D}? This cannot be undone."));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.names(true).unwrap(), vec!["tok".to_string()]);
    key(&mut h, 'd');
    yes(&mut h);
    assert!(m.names(true).unwrap().is_empty());
    assert!(h.app.p.status().unwrap().1.contains("Deleted secret `tok`."));
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_lock_make_a_key_file_or_touch_the_system_vault() {
    let (m, mut h) = vt(false);
    for c in ['l', 'f'] {
        key(&mut h, c);
        assert!(!h.app.p.modal_open(), "{c}");
    }
    assert!(m.locks() == 0 && m.keyfiles().is_empty() && m.audited().is_empty());
}

#[test]
fn the_key_file_is_made_at_the_chosen_path_and_audited() {
    let (m, mut h) = vt(true);
    key(&mut h, 'f');
    assert!(has_text(&h.record(), "Unattended unlock key file"));
    fill(&mut h, &[Some("/data/my.key")]);
    assert_eq!(m.keyfiles(), vec!["/data/my.key".to_string()]);
    assert_eq!(m.audited(), vec![("vault.keyfile.enable".to_string(), "/data/my.key".to_string())]);
}

#[test]
fn a_locked_personal_vault_is_said_what_waits_is_named_and_the_login_password_opens_it() {
    let (m, mut h) = vt(false);
    m.edit(|_, _, _, un| *un = false);
    m.set_waiting(Some("Waiting for this vault: Wi-Fi password."));
    let _l = h.record();
    tap(&mut h, "My vault");
    let l = h.record();
    assert!(has_text(&l, "The vault is locked. Unlock it to see your secrets.") && has_text(&l, "Waiting for this vault: Wi-Fi password."));
    key(&mut h, 'u');
    fill(&mut h, &[Some("wrong password")]);
    assert!(has_text(&h.record(), "that password does not open your vault"));
    assert!(!m.user_unlocked() && m.audited().is_empty());
    fill_again(&mut h, &[Some("correct horse")]);
    assert!(m.user_unlocked());
    assert_eq!(m.audited(), vec![("vault.user.unlock".to_string(), String::new())]);
    assert!(!everything(&h.record()).contains("correct horse"));
    assert!(has_text(&h.record(), "Unlocked with your sign-in password"));
}

#[test]
fn an_open_personal_vault_has_no_unlock_key() {
    let (_m, mut h) = vt(false);
    key(&mut h, 'u');
    assert!(!h.app.p.modal_open());
}

#[test]
fn resetting_the_personal_vault_asks_first_and_only_there() {
    let (m, mut h) = vt(false);
    m.edit(|_, u, _, _| *u = vec!["mine".into()]);
    key(&mut h, 'R');
    assert!(has_text(&h.record(), "Delete your personal vault and all secrets in it?"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.resets(), 0);
    key(&mut h, 'R');
    yes(&mut h);
    assert_eq!(m.resets(), 1);
    assert!(h.app.p.status().unwrap().1.contains("Personal vault removed"));
    let (m, mut h) = vt(true);
    key(&mut h, 'R');
    assert!(!h.app.p.modal_open() && m.resets() == 0, "not on the system vault");
}

#[test]
fn the_vault_state_page_says_both_states_and_sends_the_person_to_the_vault_page() {
    let m = MemVault::new(true);
    m.edit(|_, _, _, un| *un = false);
    m.set_waiting(Some("Waiting for this vault: Wi-Fi password."));
    let mut h = host(VaultStatePanel::new(Box::new(m)), TALL);
    let l = h.record();
    assert!(has_text(&l, "System vault") && has_text(&l, "Unlocked") && has_text(&l, "The vault is locked. Unlock it to see your secrets.") && has_text(&l, "Waiting for this vault"));
    assert!(h.app.p.summary().unwrap().contains("Locked"), "a locked vault is worth the Overview's attention");
    tap(&mut h, "Open the Vault page");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("vault".into())));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    let ok = VaultStatePanel::new(Box::new(MemVault::new(false)));
    assert!(ok.summary().is_none(), "nothing to say when it is open");
}

#[test]
fn both_pages_draw_at_five_sizes_with_a_form_open() {
    for size in SIZES {
        let (_m, mut h) = vt(true);
        h.resize(size.0 as f32, size.1 as f32);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'n');
        let l = h.record();
        assert!(has_text(&l, "New system secret") && big_enough(&l), "{size:?}");
        let mut s = host(VaultStatePanel::new(Box::new(MemVault::new(true))), size);
        assert!(big_enough(&s.record()), "{size:?}");
    }
}

#[test]
fn the_passwords_that_wait_for_a_locked_vault_are_a_list_one_line_each_and_only_while_it_is_locked() {
    let (m, mut h) = vt(false);
    m.edit(|_, _, _, un| *un = false);
    m.set_waiting(Some("Waiting for this vault: Wi-Fi password, MQTT password."));
    m.set_waiting_items(&["Wi-Fi password", "MQTT password"]);
    tap(&mut h, "My vault");
    let l = h.record();
    assert!(has_text(&l, "Waiting for this vault (2)") && has_text(&l, "Wi-Fi password") && has_text(&l, "MQTT password"), "{:?}", l.texts());
    assert!(!everything(&l).contains("correct horse"), "never a value");
    key(&mut h, 'u');
    fill_again(&mut h, &[Some("correct horse")]);
    assert!(m.user_unlocked());
    assert!(!has_text(&h.record(), "Waiting for this vault (2)"), "the list goes when the vault is open");
}
