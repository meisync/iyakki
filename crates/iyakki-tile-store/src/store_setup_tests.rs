//! STORE -> Setup, the sign-in line of the coding-agent cards: the account address is masked on screen.

use super::*;

#[test]
fn an_address_keeps_its_domain_and_shows_only_the_first_letter_of_the_name() {
    assert_eq!(mask_account("alice@example.com"), "a***@example.com");
}

#[test]
fn a_name_without_an_at_sign_shows_its_first_letter_and_stars() {
    assert_eq!(mask_account("alice"), "a***");
}

#[test]
fn a_one_or_two_letter_name_shows_only_stars() {
    assert_eq!(mask_account("a"), "***");
    assert_eq!(mask_account("ab"), "***");
}

#[test]
fn an_empty_account_is_shown_as_an_account() {
    assert_eq!(mask_account(""), "an account");
}

/// The card reads the item table of the shell (`store_qi::set_table`); this test gives a plain one (the first call wins).
fn plain_table() {
    let rows = Item::ALL
        .iter()
        .map(|i| qi::ItemInfo {
            item: *i,
            id: format!("{i:?}").to_lowercase(),
            title: format!("{i:?}"),
            about: String::new(),
            licence: String::new(),
            group: qi::Group::AiCoding,
            needs: vec![],
            download_mb: 0,
            time_text: String::new(),
            min_ram_mb: 0,
            is_service: false,
            is_hardware: false,
            runs_as_job: false,
            npm_tool: false,
            pip_tool: false,
            cli_id: None,
            needs_now: vec![],
            fw: None,
            res_lines: vec![],
        })
        .collect();
    qi::set_table(rows);
}

#[test]
fn the_signed_in_note_of_claude_code_shows_the_masked_address() {
    plain_table();
    let mut s = Setup::new();
    s.signin = vec![(Item::ClaudeCode, crate::shell::LoginState::SignedIn("alice@example.com".into()))];
    let card = s.card(Item::ClaudeCode);
    let note = card.notes.iter().map(|n| n.0.clone()).find(|t| t.starts_with("Signed in as ")).expect("a signed-in note");
    assert!(note.contains("a***@example.com"), "{note}");
    assert!(!note.contains("alice"), "{note}");
}
