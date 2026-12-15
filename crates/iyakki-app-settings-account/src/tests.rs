//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: five panels that agree with `PAGES`, `KEYWORDS`, the area, every panel touchable, and the secret rules.

use super::*;
use crate::kit_tests::*;
use iyakki_ui_sdk::touchcheck::assert_touchable;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 11] = [
    ("cards.rs", include_str!("cards.rs")),
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("page.rs", include_str!("page.rs")),
    ("account.rs", include_str!("account.rs")),
    ("vault.rs", include_str!("vault.rs")),
    ("providers.rs", include_str!("providers.rs")),
    ("enchome.rs", include_str!("enchome.rs")),
    ("googledrive.rs", include_str!("googledrive.rs")),
    ("gdrivekeys.rs", include_str!("gdrivekeys.rs")),
];

fn code_of(src: &str) -> &str {
    src.split("#[cfg(test)]").next().unwrap_or(src)
}

#[test]
fn the_area_depends_on_the_sdk_and_on_settings_libraries_only() {
    let m = include_str!("../Cargo.toml");
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]" || l.trim() == "[dev-dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-settings-"), "a dependency besides the SDK and the settings libraries: {l}");
        }
    }
}

#[test]
fn the_area_names_its_pages_once_and_every_page_has_search_words() {
    assert!(!PAGES.is_empty() && !GROUP.is_empty() && !AREA.is_empty());
    let mut seen = std::collections::HashSet::new();
    for p in PAGES {
        assert!(seen.insert(*p), "{p} twice");
        assert!(p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{p} is a plain deep-link name");
        assert!(KEYWORDS.iter().any(|(k, w)| k == p && !w.is_empty()), "{p} has no keywords");
    }
    for (page, _) in KEYWORDS {
        assert!(PAGES.contains(page), "keywords for {page}, which this area does not own");
    }
    assert_eq!(AREA, "account");
}

#[test]
fn the_seven_panels_agree_with_the_declaration_and_every_one_has_a_read_tool() {
    let ps = panels();
    assert_eq!(ps.len(), 7);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for p in &ps {
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        assert!(!p.title().is_empty() && !p.port().is_empty(), "{}", p.id());
        assert!(!p.tool_specs().is_empty(), "{} has no chat tool", p.id());
        let kw = KEYWORDS.iter().find(|(k, _)| *k == p.id()).unwrap().1;
        assert_eq!(p.keywords(), kw, "{}", p.id());
    }
    assert!(ps.iter().find(|p| p.id() == "enchome").unwrap().aliases().contains(&"encryptedhome"));
}

#[test]
fn the_code_names_no_machine_access_no_colour_and_no_thread_or_sleep() {
    for (name, src) in SOURCES {
        let code = code_of(src);
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "\"/proc", "\"/sys", "\"/dev", "thread::spawn", "thread::sleep", "std::thread"] {
            assert!(!code.contains(bad), "{name} contains {bad}");
        }
    }
}

#[test]
fn no_secret_is_ever_sent_as_a_plain_string_in_the_port_signatures_that_take_one() {
    // every call that takes a password, a value, a token or a recovery key takes the Secret type
    let ports = code_of(include_str!("ports.rs"));
    for sig in ["fn change_password(&self, current: &Secret, new: &Secret)", "fn set_secret(&self, system: bool, name: &str, value: &Secret)", "fn unlock_user(&self, password: &Secret)", "fn store_token(&self, name: &str, token: &Secret)", "fn submit(&self, answers: &[Secret])"] {
        assert!(ports.contains(sig), "{sig}");
    }
}

#[test]
fn every_panel_can_be_used_with_a_finger_at_five_sizes_and_both_text_scales() {
    use ports::*;
    assert!(assert_touchable(&|| PanelApp { p: account::AccountPanel::new(Box::new(MemAccount::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: vault::VaultPanel::new(Box::new(MemVault::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: vault::VaultStatePanel::new(Box::new(MemVault::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: providers::SecretProvidersPanel::new(Box::new(MemProviders::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: enchome::EncHomePanel::new(Box::new(MemEncHome::new())) }) > 0);
}

#[test]
fn every_panel_draws_at_five_sizes_at_text_one_and_three_with_big_enough_controls() {
    use ports::*;
    draw_at_all_sizes(&|| account::AccountPanel::new(Box::new(MemAccount::new(true))));
    draw_at_all_sizes(&|| vault::VaultPanel::new(Box::new(MemVault::new(true))));
    draw_at_all_sizes(&|| vault::VaultStatePanel::new(Box::new(MemVault::new(true))));
    draw_at_all_sizes(&|| providers::SecretProvidersPanel::new(Box::new(MemProviders::new(true))));
    draw_at_all_sizes(&|| enchome::EncHomePanel::new(Box::new(MemEncHome::new())));
}

#[test]
fn a_secret_prints_as_stars_in_debug() {
    let s = ports::Secret::new("hunter2-very-secret");
    assert!(!format!("{s:?}").contains("hunter2"));
    let step = ports::EncStep::ShowRecovery { key: s, note: None, error: None };
    assert!(!format!("{step:?}").contains("hunter2"), "a recovery key in a step is hidden in Debug too");
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}
