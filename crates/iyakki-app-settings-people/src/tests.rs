//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: five panels that agree with `PAGES`, `TITLES`, `KEYWORDS`, the area, every panel touchable, drawn at five sizes at
//! text 1x and 3x, and the secret rules of the Matrix form.

use super::kit_tests::*;
use super::ports::*;
use super::*;
use iyakki_ui_sdk::touchcheck::assert_touchable;

const SOURCES: [(&str, &str); 10] = [
    ("cards.rs", include_str!("cards.rs")),
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("page.rs", include_str!("page.rs")),
    ("cloud.rs", include_str!("cloud.rs")),
    ("cloudroles.rs", include_str!("cloudroles.rs")),
    ("notifs.rs", include_str!("notifs.rs")),
    ("matrix.rs", include_str!("matrix.rs")),
    ("announce.rs", include_str!("announce.rs")),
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
fn the_area_names_its_pages_once_with_a_title_and_search_words_each() {
    assert!(!PAGES.is_empty() && !GROUP.is_empty());
    let mut seen = std::collections::HashSet::new();
    for p in PAGES {
        assert!(seen.insert(*p), "{p} twice");
        assert!(p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{p} is a plain deep-link name");
        assert!(KEYWORDS.iter().any(|(k, w)| k == p && !w.is_empty()), "{p} has no keywords");
        assert!(TITLES.iter().any(|(k, t)| k == p && !t.is_empty() && t.chars().next().is_some_and(|c| c.is_uppercase())), "{p} has no title (KI-1055)");
    }
    for (page, _) in KEYWORDS.iter().chain(TITLES.iter()) {
        assert!(PAGES.contains(page), "{page} is not a page of this area");
    }
    assert_eq!(AREA, "people");
}

#[test]
fn the_five_panels_agree_with_the_declaration_and_their_gates_are_the_old_ones() {
    let ps = panels();
    assert_eq!(ps.len(), 5);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for p in &ps {
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        assert!(!p.port().is_empty() && p.summary().is_some(), "{}", p.id());
        assert_eq!(p.title(), TITLES.iter().find(|(k, _)| *k == p.id()).unwrap().1, "{} the title of the panel and of the declaration agree", p.id());
        let kw = KEYWORDS.iter().find(|(k, _)| *k == p.id()).unwrap().1;
        assert_eq!(p.keywords(), kw, "{}", p.id());
    }
    let by = |id: &str| ps.iter().find(|p| p.id() == id).unwrap();
    for admin in ["cloud", "cloudroles", "announce"] {
        assert!(by(admin).gate().admin_only, "{admin}");
    }
    for everyone in ["notifications", "matrix"] {
        assert!(!by(everyone).gate().admin_only, "{everyone}");
    }
    assert!(by("cloudroles").aliases().contains(&"cloudaccess") && by("cloudroles").aliases().contains(&"roles"));
    assert_eq!(by("matrix").deep_links(), &["matrix:add"]);
}

#[test]
fn the_chat_tools_keep_the_names_they_have_today_and_a_change_asks() {
    let all: Vec<(String, bool)> = panels().iter().flat_map(|p| p.tool_specs()).map(|t| (t.name, t.ask)).collect();
    for (name, ask) in [("cloud_mode_status", false), ("cloud_mode_set", true), ("notification_filters", false), ("notification_filter_set", true), ("message_unread", false), ("message_mirror_set", true), ("message_room_mirror_set", true)] {
        assert!(all.iter().any(|(n, a)| *n == name && *a == ask), "{name} (asks: {ask})");
    }
}

#[test]
fn the_code_names_no_machine_access_no_colour_and_no_thread_or_sleep() {
    for (name, src) in SOURCES {
        let code = code_of(src);
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "\"/proc", "\"/sys", "\"/dev", "thread::spawn", "thread::sleep", "std::thread", "mpsc"] {
            assert!(!code.contains(bad), "{name} contains {bad}");
        }
    }
}

#[test]
fn no_secret_is_ever_sent_as_a_plain_string_in_the_port_signatures_and_it_prints_as_stars() {
    let ports = code_of(include_str!("ports.rs"));
    assert!(ports.contains("Password { user: String, password: Secret }") && ports.contains("Token(Secret)"));
    let s = Secret::new("hunter2-very-secret");
    assert!(!format!("{s:?}").contains("hunter2"));
    let a = MatrixAuth::Password { user: "alice".into(), password: Secret::new("hunter2-very-secret") };
    assert!(!format!("{a:?}").contains("hunter2"), "the secret is hidden in the Debug text of the sign-in too");
}

#[test]
fn every_panel_can_be_used_with_a_finger_at_five_sizes_and_both_text_scales() {
    assert!(assert_touchable(&|| PanelApp { p: cloud::CloudPanel::new(Box::new(MemCloud::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: cloudroles::CloudRolesPanel::new(Box::new(MemRoles::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: notifs::NotifsPanel::new(Box::new(MemNotifs::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: matrix::MatrixPanel::new(Box::new(MemMatrix::with_account(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: announce::AnnouncePanel::new(Box::new(MemAnnounce::new(true))) }) > 0);
}

#[test]
fn every_panel_draws_at_five_sizes_at_text_one_and_three_with_big_enough_controls() {
    draw_at_all_sizes(&|| cloud::CloudPanel::new(Box::new(MemCloud::new(true))));
    draw_at_all_sizes(&|| cloudroles::CloudRolesPanel::new(Box::new(MemRoles::new(true))));
    draw_at_all_sizes(&|| cloudroles::CloudRolesPanel::new(Box::new(MemRoles::empty(true))));
    draw_at_all_sizes(&|| cloudroles::CloudRolesPanel::new(Box::new(MemRoles::member(true))));
    draw_at_all_sizes(&|| notifs::NotifsPanel::new(Box::new(MemNotifs::new(false))));
    draw_at_all_sizes(&|| matrix::MatrixPanel::new(Box::new(MemMatrix::new(false))));
    draw_at_all_sizes(&|| matrix::MatrixPanel::new(Box::new(MemMatrix::with_account(false))));
    draw_at_all_sizes(&|| announce::AnnouncePanel::new(Box::new(MemAnnounce::new(true))));
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}
