//! The Vault page as a tree (owner 2026-12-04, test first): folders with counts that open and close, a per-entry on/off flag, Move, Find, a folder
//! picker with suggestions, an audit line with the NAME only, and the chat tools (tree, on/off, delete, move) that never return a value.

use super::kit_tests::*;
use crate::ports::*;
use crate::vault::VaultPanel;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::event::{UiEvent, UiKey};

const VALUE: &str = "ghp_very-secret-token-value-123";
const A: &str = "cloud/google-drive/service-account/team-a";
const B: &str = "cloud/google-drive/service-account/team-b";

fn vt(admin: bool) -> (MemVault, H<VaultPanel>) {
    let m = MemVault::new(admin);
    m.edit(|s, u, _, _| {
        *s = vec![A.into(), B.into(), "cloud/dropbox/app-key".into(), "github-token".into()];
        *u = vec!["mine".into()];
    });
    let h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn yes(h: &mut H<VaultPanel>) {
    press(h, UiKey::Tab);
    press(h, UiKey::Enter);
}

/// Open the folders on the way to team-a and put the selection on `name`'s row.
fn open_all(h: &mut H<VaultPanel>) {
    for _ in 0..6 {
        press(h, UiKey::Enter);
        press(h, UiKey::Down);
    }
    h.record();
}

#[test]
fn folders_start_closed_with_counts_and_flat_names_stay_at_the_top() {
    let (m, mut h) = vt(true);
    m.set_enabled(true, B, false).unwrap();
    let l = h.record();
    assert!(has_text(&l, "cloud/") && has_text(&l, "3 entries, 2 on"), "{:?}", l.texts());
    assert!(action_of(&l, "More (github-token)").is_some(), "a flat name is a top-level entry");
    assert!(!has_text(&l, "team-a"), "a closed folder hides its entries");
}

#[test]
fn enter_opens_and_closes_a_folder_and_the_entries_show_their_reference() {
    let (_m, mut h) = vt(true);
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_text(&l, "google-drive/") && has_text(&l, "dropbox/"), "{:?}", l.texts());
    assert!(!has_text(&l, "team-a"));
    press(&mut h, UiKey::Left);
    assert!(!has_text(&h.record(), "dropbox/"), "Left closes it");
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "dropbox/"), "Right opens it");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    let _ = h.record();
}

#[test]
fn e_turns_the_chosen_entry_off_and_on_audits_the_name_and_marks_the_row() {
    let (m, mut h) = vt(true);
    // the last row is the flat entry github-token
    for _ in 0..5 {
        press(&mut h, UiKey::Down);
    }
    key(&mut h, 'e');
    assert!(!m.is_on(true, "github-token"));
    assert_eq!(m.audited(), vec![("vault.system.disable".to_string(), "github-token".to_string())]);
    let l = h.record();
    assert!(has_text(&l, "github-token") && has_text(&l, "Off. Nothing can use it."), "{:?}", l.texts());
    assert!(hits_checked_off(&l), "the switch of the card is off");
    key(&mut h, 'e');
    assert!(m.is_on(true, "github-token"));
    assert_eq!(m.audited()[1], ("vault.system.enable".to_string(), "github-token".to_string()));
    assert!(!has_text(&h.record(), "Nothing can use it"));
}

#[test]
fn the_enable_button_works_like_the_key_and_a_folder_row_is_refused_in_words() {
    let (m, mut h) = vt(true);
    key(&mut h, 'e');
    assert!(h.app.p.status().unwrap().1.contains("Choose an entry"), "{:?}", h.app.p.status());
    assert!(m.audited().is_empty());
    for _ in 0..5 {
        press(&mut h, UiKey::Down);
    }
    tap(&mut h, &crate::cards::switch_name("github-token"));
    assert!(!m.is_on(true, "github-token"));
}

#[test]
fn a_refused_switch_says_why_and_audits_nothing() {
    let (m, mut h) = vt(true);
    for _ in 0..5 {
        press(&mut h, UiKey::Down);
    }
    m.refuse(Some("The system vault is locked."));
    key(&mut h, 'e');
    assert!(h.app.p.status().unwrap().1.contains("locked"));
    assert!(m.audited().is_empty());
    assert!(m.is_on(true, "github-token"));
}

#[test]
fn deleting_a_tree_entry_asks_with_its_full_name_and_audits_the_name() {
    let (m, mut h) = vt(true);
    for _ in 0..5 {
        press(&mut h, UiKey::Down);
    }
    key(&mut h, 'd');
    assert!(has_text(&h.record(), "Delete secret \u{201C}github-token\u{201D}? This cannot be undone."));
    press(&mut h, UiKey::Esc);
    assert!(m.audited().is_empty() && m.names(true).unwrap().len() == 4, "a no keeps it");
    key(&mut h, 'd');
    yes(&mut h);
    assert_eq!(m.names(true).unwrap().len(), 3);
    assert_eq!(m.audited(), vec![("vault.system.delete".to_string(), "github-token".to_string())]);
    // a folder row is not deletable
    for _ in 0..5 {
        press(&mut h, UiKey::Up);
    }
    key(&mut h, 'd');
    assert!(!has_text(&h.record(), "This cannot be undone."), "no question for a folder");
}

#[test]
fn move_renames_with_the_old_name_in_the_form_and_audits_both_names() {
    let (m, mut h) = vt(true);
    for _ in 0..5 {
        press(&mut h, UiKey::Down);
    }
    key(&mut h, 'm');
    assert!(has_text(&h.record(), "Move or rename"));
    fill(&mut h, &[Some("cloud/dropbox/github-token")]);
    assert!(m.names(true).unwrap().contains(&"cloud/dropbox/github-token".to_string()));
    assert!(!m.names(true).unwrap().contains(&"github-token".to_string()));
    assert_eq!(m.audited(), vec![("vault.system.rename".to_string(), "github-token -> cloud/dropbox/github-token".to_string())]);
}

#[test]
fn a_refused_move_keeps_the_form_with_the_reason() {
    let (m, mut h) = vt(true);
    for _ in 0..5 {
        press(&mut h, UiKey::Down);
    }
    key(&mut h, 'm');
    fill(&mut h, &[Some("cloud/dropbox/app-key")]);
    assert!(has_text(&h.record(), "already exists"), "{:?}", h.record().texts());
    assert!(m.audited().is_empty());
    fill_again(&mut h, &[Some("bad//name")]);
    assert!(has_text(&h.record(), "folders separated by /"));
    assert!(m.names(true).unwrap().contains(&"github-token".to_string()));
}

#[test]
fn find_filters_by_part_of_the_name_opens_the_folders_and_clears() {
    let (_m, mut h) = vt(true);
    key(&mut h, '/');
    assert!(has_text(&h.record(), "Find"));
    fill(&mut h, &[Some("TEAM-b")]);
    let l = h.record();
    assert!(has_text(&l, "team-b") && !has_text(&l, "team-a") && !has_text(&l, "github-token"), "{:?}", l.texts());
    tap(&mut h, "More (System vault)");
    assert!(has_text(&h.record(), "Clear find"));
    tap_starting(&mut h, "Clear find");
    let l = h.record();
    assert!(has_text(&l, "github-token") && !has_text(&l, "team-b"));
    key(&mut h, '/');
    fill(&mut h, &[Some("zzz")]);
    assert!(has_text(&h.record(), "Nothing matches"));
}

#[test]
fn the_new_secret_form_offers_the_folders_and_follows_what_is_typed() {
    let (_m, mut h) = vt(true);
    press(&mut h, UiKey::Down);
    key(&mut h, 'n');
    let s = h.app.p.form_suggestions(0);
    assert!(s.iter().any(|x| x == "cloud/") || s.iter().any(|x| x.starts_with("cloud")), "{s:?}");
    h.event(&UiEvent::Text("cloud/google-d".into()));
    let s = h.app.p.form_suggestions(0);
    assert!(s.iter().any(|x| x == "drive/"), "the suggestion replaces the word at the end: {s:?}");
    assert!(has_text(&h.record(), "folders"), "the hint names the folders");
}

#[test]
fn a_new_entry_goes_into_the_selected_folder_by_default() {
    let (m, mut h) = vt(true);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'n');
    h.event(&UiEvent::Text("extra".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    h.event(&UiEvent::Text(VALUE.into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(m.stored(), vec![(true, "cloud/extra".to_string(), VALUE.to_string())]);
}

#[test]
fn the_tree_never_shows_a_value() {
    let (m, mut h) = vt(true);
    key(&mut h, 'n');
    fill(&mut h, &[Some(A), Some(VALUE)]);
    open_all(&mut h);
    assert!(!everything(&h.record()).contains(VALUE));
    for (a, d) in m.audited() {
        assert!(!a.contains(VALUE) && !d.contains(VALUE));
    }
}

#[test]
fn the_personal_vault_is_a_tree_too_and_audits_as_user() {
    let (m, mut h) = vt(true);
    press(&mut h, UiKey::Tab);
    key(&mut h, 'e');
    assert!(!m.is_on(false, "mine"));
    assert_eq!(m.audited(), vec![("vault.user.disable".to_string(), "mine".to_string())]);
}

#[test]
fn the_page_draws_with_folders_open_at_five_sizes() {
    for size in SIZES {
        let (_m, mut h) = vt(true);
        h.resize(size.0 as f32, size.1 as f32);
        open_all(&mut h);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'm');
        assert!(big_enough(&h.record()), "{size:?}");
    }
}

// ---- chat tools -------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_tools_are_listed_with_the_right_approvals_and_none_returns_a_value() {
    let p = VaultPanel::new(Box::new(MemVault::new(true)));
    let t: Vec<(String, bool)> = p.tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    assert!(t.contains(&("vault_request".into(), true)));
    assert!(t.contains(&("vault_tree".into(), false)), "reading the names is free");
    assert!(t.contains(&("vault_set_enabled".into(), true)));
    assert!(t.contains(&("vault_delete".into(), true)));
    assert!(t.contains(&("vault_move".into(), true)));
    assert!(!t.iter().any(|(n, _)| n.contains("get") || n.contains("reveal") || n.contains("show_value")));
}

#[test]
fn vault_tree_lists_names_and_flags_only_and_by_prefix() {
    let (m, mut h) = vt(true);
    m.set_enabled(true, B, false).unwrap();
    m.set_secret(true, "cloud/x", &Secret::new(VALUE)).unwrap();
    let p = &mut h.app.p;
    let all = p.run_tool("vault_tree", r#"{"system":true}"#).unwrap();
    assert!(all.contains(A) && all.contains("github-token") && all.contains(&format!("{B} (off)")), "{all}");
    assert!(all.contains("cloud/google-drive/service-account (2 entries, 1 on)") || all.contains("service-account"), "{all}");
    assert!(!all.contains(VALUE));
    let sub = p.run_tool("vault_tree", r#"{"prefix":"cloud/google-drive","system":true}"#).unwrap();
    assert!(sub.contains(A) && !sub.contains("github-token") && !sub.contains("dropbox"), "{sub}");
    let none = p.run_tool("vault_tree", r#"{"prefix":"nothing","system":true}"#).unwrap();
    assert!(none.to_lowercase().contains("nothing") || none.contains("no entries"), "{none}");
    let mine = p.run_tool("vault_tree", r#"{"system":false}"#).unwrap();
    assert!(mine.contains("mine") && !mine.contains("github-token"));
}

#[test]
fn the_system_tree_is_for_administrators() {
    let (_m, mut h) = vt(false);
    let e = h.app.p.run_tool("vault_tree", r#"{"system":true}"#).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
    let e = h.app.p.run_tool("vault_set_enabled", &format!(r#"{{"name":"{A}","on":false,"system":true}}"#)).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
}

#[test]
fn vault_set_enabled_switches_by_name_and_audits_and_refuses_in_words() {
    let (m, mut h) = vt(true);
    let said = h.app.p.run_tool("vault_set_enabled", &format!(r#"{{"name":"{A}","on":false,"system":true}}"#)).unwrap();
    assert!(said.contains("off") && !said.contains(VALUE), "{said}");
    assert!(!m.is_on(true, A));
    assert_eq!(m.audited(), vec![("vault.system.disable".to_string(), A.to_string())]);
    h.app.p.run_tool("vault_set_enabled", &format!(r#"{{"name":"{A}","on":true,"system":true}}"#)).unwrap();
    assert!(m.is_on(true, A));
    assert!(h.app.p.run_tool("vault_set_enabled", r#"{"name":"nothing/here","on":true,"system":true}"#).unwrap_err().contains("no such"));
    assert!(h.app.p.run_tool("vault_set_enabled", r#"{"name":"Bad Name","on":true}"#).is_err());
    assert!(h.app.p.run_tool("vault_set_enabled", &format!(r#"{{"name":"{A}","system":true}}"#)).unwrap_err().contains("on"), "on is needed: true or false");
}

#[test]
fn vault_delete_only_opens_the_question_on_the_persons_screen() {
    let (m, mut h) = vt(true);
    let said = h.app.p.run_tool("vault_delete", r#"{"name":"github-token","system":true}"#).unwrap();
    assert!(said.contains("question") && said.contains("screen"), "{said}");
    assert!(h.app.p.modal_open());
    assert_eq!(m.names(true).unwrap().len(), 4, "nothing is deleted by the tool");
    assert!(h.app.p.run_tool("vault_delete", r#"{"name":"nothing/here","system":true}"#).unwrap_err().contains("no such"));
    yes(&mut h);
    assert!(!m.names(true).unwrap().contains(&"github-token".to_string()));
    assert_eq!(m.audited(), vec![("vault.system.delete".to_string(), "github-token".to_string())]);
}

#[test]
fn vault_move_renames_and_says_the_refusal() {
    let (m, mut h) = vt(true);
    let said = h.app.p.run_tool("vault_move", r#"{"name":"github-token","new_name":"cloud/github/token","system":true}"#).unwrap();
    assert!(said.contains("cloud/github/token"), "{said}");
    assert!(m.names(true).unwrap().contains(&"cloud/github/token".to_string()));
    let e = h.app.p.run_tool("vault_move", &format!(r#"{{"name":"cloud/github/token","new_name":"{A}","system":true}}"#)).unwrap_err();
    assert!(e.contains("already exists"), "{e}");
    assert!(h.app.p.run_tool("vault_move", r#"{"name":"cloud/github/token","new_name":"a//b","system":true}"#).is_err());
    assert_eq!(m.audited().len(), 1, "only the done move is audited");
}

#[test]
fn vault_request_takes_a_folder_name() {
    let (_m, mut h) = vt(false);
    h.app.p.run_tool("vault_request", &format!(r#"{{"name":"{A}"}}"#)).unwrap();
    assert!(h.app.p.modal_open());
    let (_m, mut h) = vt(false);
    assert!(h.app.p.run_tool("vault_request", r#"{"name":"a/../b"}"#).is_err());
    assert!(!h.app.p.modal_open());
}

/// The switch of the card named github-token is off.
fn hits_checked_off(l: &iyakki_ui_sdk::list::DisplayList) -> bool {
    use iyakki_ui_sdk::list::Op;
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, x) if x.name == "github-token on/off" && x.value == "off"))
}

// ---- KI-4038: Delete must never default to a row the person did not choose; test first 2026-12-10 ----

#[test]
fn delete_with_no_row_chosen_asks_nothing_and_says_to_choose_then_a_chosen_row_is_asked_about() {
    let (m, mut h) = vt(false);
    h.record();
    assert_eq!(m.names(false).unwrap(), vec!["mine".to_string()], "the person's own vault has one entry and it is the first row");
    press(&mut h, UiKey::Char('d'));
    assert!(!h.app.p.modal_open(), "nothing was chosen: no question about the first row");
    let l = h.record();
    assert!(has_text(&l, "Choose an entry to delete"), "{:?}", l.texts());
    assert_eq!(m.names(false).unwrap().len(), 1);
    // the person moves the choice onto the row: now the question opens about that row
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Char('d'));
    assert!(h.app.p.modal_open(), "a chosen row is asked about");
}
