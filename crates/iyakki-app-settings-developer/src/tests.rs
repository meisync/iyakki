//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: four panels that agree with `PAGES`, `KEYWORDS`, the area and the group.

use super::*;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 7] = [
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("developer.rs", include_str!("developer.rs")),
    ("git.rs", include_str!("git.rs")),
    ("usbc.rs", include_str!("usbc.rs")),
    ("handsoff.rs", include_str!("handsoff.rs")),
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
fn the_area_names_its_pages_once_and_every_keyword_belongs_to_one_of_them() {
    assert!(!PAGES.is_empty() && !GROUP.is_empty() && !AREA.is_empty());
    let mut seen = std::collections::HashSet::new();
    for p in PAGES {
        assert!(seen.insert(*p), "{p} twice");
        assert!(p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{p} is a plain deep-link name");
    }
    for (page, words) in KEYWORDS {
        assert!(PAGES.contains(page), "keywords for {page}, which this area does not own");
        assert!(!words.is_empty(), "{page} has no search words");
    }
    for p in PAGES {
        assert!(KEYWORDS.iter().any(|(k, _)| k == p), "{p} has no keywords");
    }
    assert_eq!(AREA, "developer");
}

#[test]
fn the_four_panels_agree_with_the_declaration_and_answer_to_the_deep_link_names() {
    let ps = panels();
    assert_eq!(ps.len(), 4);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for p in &ps {
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        assert!(!p.title().is_empty() && !p.port().is_empty(), "{}", p.id());
        assert!(!p.tool_specs().is_empty() || p.id() == "gitkeys" || p.id() == "handsoff", "{} has no chat tool (the Git page had none before; the Hands-off page is reached by the core tools handsoff_status and handsoff_set)", p.id());
    }
    // the old names: tab:developer, tab:git (and tab:gitkeys), tab:usbc
    let find = |n: &str| ps.iter().position(|p| p.id() == n || p.aliases().contains(&n));
    assert_eq!((find("developer"), find("git"), find("gitkeys"), find("usbc"), find("handsoff")), (Some(0), Some(1), Some(1), Some(2), Some(3)));
    assert_eq!(ps[1].deep_links(), ["git:add"]);
    // who sees what: Developer and USB-C are for administrators, Git is for everyone the host lets in; the cable is hardware
    assert!(ps[0].gate().admin_only && !ps[0].gate().hidden_in_cloud);
    assert!(!ps[1].gate().admin_only && !ps[1].gate().hidden_in_cloud);
    assert!(ps[2].gate().admin_only && ps[2].gate().hidden_in_cloud);
    for (page, words) in KEYWORDS {
        let p = ps.iter().find(|p| p.id() == *page).unwrap();
        assert_eq!(p.keywords(), *words);
    }
}

#[test]
fn the_search_words_of_the_old_pages_are_kept() {
    let all: String = KEYWORDS.iter().map(|(_, w)| *w).collect::<Vec<_>>().join(" ");
    for w in ["adb", "sideload", "pairing", "screenshot", "ed25519", "github", "gitea", "known", "fingerprint", "passphrase", "thunderbolt"] {
        assert!(all.split_whitespace().any(|x| x == w), "{w}");
    }
}

#[test]
fn the_code_names_no_machine_access_no_colour_and_no_styling_number() {
    for (name, src) in SOURCES {
        let code = code_of(src);
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "iyakki_shared", "iyakki_sec", "\"/proc", "\"/sys", "\"/dev"] {
            assert!(!code.contains(bad), "{name} contains {bad}");
        }
        let lits = iyakki_ui_sdk::lint::style_literals(src);
        assert!(lits.is_empty(), "{name} has styling numbers (use the skin's tokens):\n{}", lits.join("\n"));
    }
}

#[test]
fn no_personal_name_or_home_path_is_in_the_sources() {
    for (name, src) in SOURCES {
        assert!(!src.contains("/home/"), "{name} names a home path");
    }
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}
