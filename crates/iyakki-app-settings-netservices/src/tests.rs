//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: eight panels that agree with `PAGES`, `KEYWORDS`, the area and the group, and a registry call that still
//! returns no panel (the old screen shows the pages until the host is given real ports).

use super::*;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 8] = [
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("kit.rs", include_str!("kit.rs")),
    ("sshtunnels.rs", include_str!("sshtunnels.rs")),
    ("vpn.rs", include_str!("vpn.rs")),
    ("domains.rs", include_str!("domains.rs")),
    ("remote.rs", include_str!("remote.rs")),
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
    assert_eq!(AREA, "netservices");
}

#[test]
fn the_registry_call_returns_no_panel_and_the_ports_call_returns_the_seven_in_order() {
    assert!(panels().is_empty(), "the frozen registry line has no ports: the old screen still shows the pages");
    let ps = preview_panels();
    assert_eq!(ps.len(), 8);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for p in &ps {
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        assert!(!p.title().is_empty() && !p.port().is_empty(), "{}", p.id());
        // F-SDK-1750: every page of this area is for administrators except the remote client mode picker, where a person chooses their own mode
        assert_eq!(p.gate().admin_only, p.id() != "clientmode", "{}", p.id());
    }
    // the old names: tab:sshtunnels, tab:vpn, tab:domains, tab:remote (and tab:webaccess)
    let find = |n: &str| ps.iter().position(|p| p.id() == n || p.aliases().contains(&n));
    assert_eq!((find("sshtunnels"), find("vpn"), find("domains"), find("remote"), find("webaccess")), (Some(0), Some(1), Some(2), Some(3), Some(3)));
    for (page, words) in KEYWORDS {
        let p = ps.iter().find(|p| p.id() == *page).unwrap();
        assert_eq!(p.keywords(), *words);
    }
}

#[test]
fn the_search_words_of_the_old_pages_are_kept() {
    let all: String = KEYWORDS.iter().map(|(_, w)| *w).collect::<Vec<_>>().join(" ");
    for w in ["bastion", "socks", "wireguard", "openvpn", "hybrid", "store.local", "wildcard", "https", "vnc", "rdp", "fingerprint", "sftp", "revoke"] {
        assert!(all.split_whitespace().any(|x| x == w), "{w}");
    }
}

#[test]
fn the_code_names_no_machine_access_no_colour_and_no_styling_number() {
    for (name, src) in SOURCES {
        let code = code_of(src);
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "std::thread", "mpsc", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "iyakki_shared", "iyakki_sec", "\"/proc", "\"/sys", "\"/dev"] {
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
    let reports = audit(preview_panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}
