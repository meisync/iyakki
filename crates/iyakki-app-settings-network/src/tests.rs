//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: four panels that agree with `PAGES`, `KEYWORDS`, `TITLES`, the area and the group, a registry call that
//! still returns no panel (the host is given the panels with the shell's real ports), and the D-NETWORK-01 rule in the pages' own code.

use super::*;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 10] = [
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("shareports.rs", include_str!("shareports.rs")),
    ("guard.rs", include_str!("guard.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("kit.rs", include_str!("kit.rs")),
    ("network.rs", include_str!("network.rs")),
    ("link.rs", include_str!("link.rs")),
    ("share.rs", include_str!("share.rs")),
    ("bluetooth.rs", include_str!("bluetooth.rs")),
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
        assert!(TITLES.iter().any(|(k, _)| k == p), "{p} has no title");
    }
    assert_eq!(AREA, "network");
}

#[test]
fn the_registry_call_returns_no_panel_and_the_ports_call_returns_the_four_in_order() {
    assert!(panels().is_empty(), "the frozen registry line has no ports: the shell builds the panels with panels_with");
    let ps = preview_panels();
    assert_eq!(ps.len(), 4);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for (p, (id, title)) in ps.iter().zip(TITLES) {
        assert_eq!(p.id(), *id);
        assert_eq!(p.title(), *title);
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        assert!(!p.port().is_empty(), "{}", p.id());
        assert!(p.gate().hidden_in_cloud, "{}: a hardware page", p.id());
        assert!(p.summary().is_some(), "{}: the Overview line", p.id());
    }
    let find = |n: &str| ps.iter().position(|p| p.id() == n || p.aliases().contains(&n));
    assert_eq!((find("network"), find("link"), find("internetshare"), find("sharing"), find("bluetooth")), (Some(0), Some(1), Some(2), Some(2), Some(3)));
    for (page, words) in KEYWORDS {
        let p = ps.iter().find(|p| p.id() == *page).unwrap();
        assert_eq!(p.keywords(), *words);
    }
}

#[test]
fn the_search_words_of_the_old_pages_are_kept() {
    let all: String = KEYWORDS.iter().map(|(_, w)| *w).collect::<Vec<_>>().join(" ");
    for w in ["wifi", "ethernet", "wireless", "hotspot", "tether", "bluetooth", "pairing", "headphones", "thunderbolt"] {
        assert!(all.split_whitespace().any(|x| x == w), "{w}");
    }
}

#[test]
fn the_code_names_no_machine_access_no_colour_and_no_styling_number() {
    for (name, src) in SOURCES {
        let code = code_of(src);
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "std::thread", "mpsc", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "iyakki_shared", "iyakki_sec", "iyakki_devctl", "\"/proc", "\"/sys", "\"/dev"] {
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

/// D-NETWORK-01 in the code: every page that changes a connection goes through the question and the guard, and the words say which connection is cut.
#[test]
fn every_page_that_can_cut_the_connection_in_use_asks_and_keeps_a_revert() {
    for (name, src) in [("network.rs", include_str!("network.rs")), ("share.rs", include_str!("share.rs")), ("bluetooth.rs", include_str!("bluetooth.rs"))] {
        let code = code_of(src);
        assert!(code.contains("Guard<"), "{name} has no Revert window");
        assert!(code.contains("fr.ask(") || code.contains("self.fr.ask("), "{name} never asks");
        assert!(code.contains("Revert"), "{name} has no Revert button");
        assert!(code.contains("cut the") || code.contains("cut_words"), "{name} does not say what it cuts");
    }
    // the link page changes no connection: it has neither
    let link = code_of(include_str!("link.rs"));
    assert!(!link.contains("Guard<") && !link.contains("fr.ask("));
    assert_eq!(guard::REVERT_WINDOW_MS, 30_000);
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(preview_panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}
