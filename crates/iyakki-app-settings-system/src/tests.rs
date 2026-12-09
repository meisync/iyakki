//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: nine panels that agree with `PAGES`, `TITLES`, `KEYWORDS`, the area, every panel touchable, drawn at five
//! sizes at text 1x and 3x, and no thread or sleep in the code.

use super::kit_tests::*;
use super::ports::*;
use super::*;
use iyakki_ui_sdk::touchcheck::assert_touchable;

const SOURCES: [(&str, &str); 16] = [
    ("lib.rs", include_str!("lib.rs")),
    ("checkups.rs", include_str!("checkups.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("page.rs", include_str!("page.rs")),
    ("time.rs", include_str!("time.rs")),
    ("battery.rs", include_str!("battery.rs")),
    ("power.rs", include_str!("power.rs")),
    ("computer.rs", include_str!("computer.rs")),
    ("startup.rs", include_str!("startup.rs")),
    ("crashlog.rs", include_str!("crashlog.rs")),
    ("memory.rs", include_str!("memory.rs")),
    ("radio.rs", include_str!("radio.rs")),
    ("overview.rs", include_str!("overview.rs")),
    ("hostname.rs", include_str!("hostname.rs")),
    ("hostport.rs", include_str!("hostport.rs")),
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
    assert_eq!(AREA, "system");
    assert!(!PAGES.contains(&"aihw"), "the AI hardware lines are part of other pages, there is no page of that name");
}

#[test]
fn the_twelve_panels_agree_with_the_declaration_and_every_one_has_a_read_tool_and_its_title() {
    let ps = panels();
    assert_eq!(ps.len(), 12);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    let want: Vec<&str> = PAGES.to_vec();
    assert_eq!(ids, want, "one panel per declared page, in order, the Overview first");
    for p in &ps {
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        assert!(!p.port().is_empty(), "{}", p.id());
        assert_eq!(p.title(), TITLES.iter().find(|(k, _)| *k == p.id()).unwrap().1, "{} the title of the panel and of the declaration agree", p.id());
        let tools = p.tool_specs();
        assert!(tools.iter().any(|t| !t.ask), "{} has no read tool", p.id());
        for t in &tools {
            assert!(t.schema.starts_with('{') && !t.description.is_empty(), "{}", t.name);
        }
        let kw = KEYWORDS.iter().find(|(k, _)| *k == p.id()).unwrap().1;
        assert_eq!(p.keywords(), kw, "{}", p.id());
        assert!(p.summary().is_some() || p.id() == "battery" || p.id() == "computer", "{}", p.id());
    }
    let by = |id: &str| ps.iter().find(|p| p.id() == id).unwrap();
    assert!(by("computer").aliases().contains(&"thiscomputer") && by("sessionlog").aliases().contains(&"crashlog"));
    for admin_only in ["startup", "sessionlog", "memory", "hostname"] {
        assert!(by(admin_only).gate().admin_only, "{admin_only}");
    }
    for everyone in ["overview", "time", "battery", "power", "computer", "radio", "checkups"] {
        assert!(!by(everyone).gate().admin_only, "{everyone}");
    }
}

#[test]
fn the_chat_tools_keep_the_names_they_have_today_and_a_change_asks() {
    let ps = panels();
    let all: Vec<(String, bool)> = ps.iter().flat_map(|p| p.tool_specs()).map(|t| (t.name, t.ask)).collect();
    for (name, ask) in [
        ("time_status", false),
        ("time_set", true),
        ("timezone_detect", true),
        ("clock_face_set", true),
        ("battery_settings_status", false),
        ("battery_settings_set", true),
        ("power_settings_status", false),
        ("power_settings_set", true),
        ("fan_control_status", false),
        ("fan_control_set", true),
        ("this_computer_status", false),
        ("this_computer_set_sharing", true),
        ("this_computer_copy_from", true),
        ("this_computer_reset", true),
        ("startup_disk_status", false),
        ("startup_disk_register", true),
        ("startup_disk_set", true),
        ("last_session_status", false),
        ("last_session_log_copy", true),
        ("startup_status", false),
        ("memory_settings_status", false),
        ("memory_settings_set", true),
        ("compressed_memory_status", false),
        ("compressed_memory_set", true),
        ("boot_speed_status", false),
        ("boot_speed_set", true),
        ("radio_settings_status", false),
        ("radio_settings_set", true),
        ("checkups_status", false),
        ("host_name_status", false),
        ("host_name_set", true),
    ] {
        assert!(all.iter().any(|(n, a)| *n == name && *a == ask), "{name} (asks: {ask})");
    }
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
fn every_panel_can_be_used_with_a_finger_at_five_sizes_and_both_text_scales() {
    assert!(assert_touchable(&|| PanelApp { p: time::TimePanel::new(Box::new(MemTime::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: battery::BatteryPanel::new(Box::new(MemBattery::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: power::PowerPanel::new(Box::new(MemPower::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: computer::ComputerPanel::new(Box::new(MemComputer::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: startup::StartupPanel::new(Box::new(MemStartup::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: crashlog::CrashPanel::new(Box::new(MemCrash::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: memory::MemoryPanel::new(Box::new(MemMemory::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: radio::RadioPanel::new(Box::new(MemRadio::new(true))) }) > 0);
    assert!(assert_touchable(&|| PanelApp { p: checkups::CheckupsPanel::new(Box::new(MemCheckups::new())) }) > 0);
}

#[test]
fn every_panel_draws_at_five_sizes_at_text_one_and_three_with_big_enough_controls() {
    draw_at_all_sizes(&|| time::TimePanel::new(Box::new(MemTime::new(true))));
    draw_at_all_sizes(&|| battery::BatteryPanel::new(Box::new(MemBattery::new(true))));
    draw_at_all_sizes(&|| power::PowerPanel::new(Box::new(MemPower::new(true))));
    draw_at_all_sizes(&|| power::PowerPanel::new(Box::new(MemPower::t2(false))));
    draw_at_all_sizes(&|| computer::ComputerPanel::new(Box::new(MemComputer::new(true))));
    draw_at_all_sizes(&|| computer::ComputerPanel::new(Box::new(MemComputer::without_profile(false))));
    draw_at_all_sizes(&|| startup::StartupPanel::new(Box::new(MemStartup::new(true))));
    draw_at_all_sizes(&|| crashlog::CrashPanel::new(Box::new(MemCrash::new(true))));
    draw_at_all_sizes(&|| memory::MemoryPanel::new(Box::new(MemMemory::new(true))));
    draw_at_all_sizes(&|| radio::RadioPanel::new(Box::new(MemRadio::new(false))));
    draw_at_all_sizes(&|| checkups::CheckupsPanel::new(Box::new(MemCheckups::new())));
    draw_at_all_sizes(&|| checkups::CheckupsPanel::new(Box::new(MemCheckups::empty())));
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}
