//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: five panels that agree with `PAGES`, `KEYWORDS`, the area, and every panel touchable.

use super::*;
use crate::kit_tests::*;
use iyakki_ui_sdk::touchcheck::assert_touchable;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 10] = [
    ("cards.rs", include_str!("cards.rs")),
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("page.rs", include_str!("page.rs")),
    ("backup.rs", include_str!("backup.rs")),
    ("storage.rs", include_str!("storage.rs")),
    ("install.rs", include_str!("install.rs")),
    ("updates.rs", include_str!("updates.rs")),
    ("wizard.rs", include_str!("wizard.rs")),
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
    assert_eq!(AREA, "data");
}

#[test]
fn the_six_panels_agree_with_the_declaration_and_every_one_has_a_chat_tool() {
    let ps = panels();
    assert_eq!(ps.len(), 6);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for p in &ps {
        assert_eq!(p.area(), AREA, "{}", p.id());
        assert!(!p.title().is_empty() && !p.port().is_empty() && !p.group().is_empty(), "{}", p.id());
        assert!(!p.tool_specs().is_empty(), "{} has no chat tool", p.id());
        assert!(p.tool_specs().iter().any(|t| !t.ask), "{} has no read tool", p.id());
        let kw = KEYWORDS.iter().find(|(k, _)| *k == p.id()).unwrap().1;
        assert_eq!(p.keywords(), kw, "{}", p.id());
    }
    assert!(ps.iter().find(|p| p.id() == "install").unwrap().gate().admin_only, "Install is for administrators");
    assert!(ps.iter().find(|p| p.id() == "storage").unwrap().gate().hidden_in_cloud, "Storage is a hardware page");
    assert!(ps.iter().find(|p| p.id() == "backup").unwrap().aliases().contains(&"restore"));
    assert!(ps.iter().find(|p| p.id() == "updates").unwrap().aliases().contains(&"update"));
}

#[test]
fn the_code_names_no_machine_access_no_colour_and_no_thread_or_sleep() {
    for (name, src) in SOURCES {
        let code = code_of(src);
        // the fakes name disks and folders as plain text: only the real code must not reach for the machine
        let skip_paths = name == "ports.rs";
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "\"/proc", "\"/sys", "\"/dev", "thread::spawn", "thread::sleep", "std::thread"] {
            if skip_paths && bad.starts_with("\"/") {
                continue;
            }
            assert!(!code.contains(bad), "{name} contains {bad}");
        }
    }
}

#[test]
fn every_panel_can_be_used_with_a_finger_at_five_sizes_and_both_text_scales() {
    assert!(assert_touchable(&|| PanelApp { p: backup::BackupPanel::new(Box::new(ports::MemBackup::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: storage::StoragePanel::new(Box::new(ports::MemStorage::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: install::InstallPanel::new(Box::new(ports::MemInstall::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: updates::UpdatesPanel::new(Box::new(ports::MemUpdates::new(true))) }) > 0);
    let w = ports::MemWizard::new();
    assert!(assert_touchable(&|| PanelApp { p: wizard::WizardPanel::new(Box::new(w.clone())) }) > 0);
}

#[test]
fn every_panel_draws_at_five_sizes_at_text_one_and_three_with_big_enough_controls() {
    draw_at_all_sizes(&|| backup::BackupPanel::new(Box::new(ports::MemBackup::new(true))));
    draw_at_all_sizes(&|| storage::StoragePanel::new(Box::new(ports::MemStorage::new(true))));
    draw_at_all_sizes(&|| install::InstallPanel::new(Box::new(ports::MemInstall::new(true))));
    draw_at_all_sizes(&|| updates::UpdatesPanel::new(Box::new(ports::MemUpdates::new(true))));
    draw_at_all_sizes(&|| wizard::WizardPanel::new(Box::new(ports::MemWizard::new())));
}

#[test]
fn a_secret_prints_as_stars_and_a_job_with_a_passphrase_never_shows_it() {
    let s = ports::Secret::new("hunter2-very-secret");
    assert!(!format!("{s:?}").contains("hunter2"));
    let job = ports::BackupJob::System { dest: "/x".into(), passphrase: s };
    assert!(!format!("{job:?}").contains("hunter2"));
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}
