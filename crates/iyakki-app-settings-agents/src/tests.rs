//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: five panels that agree with `PAGES`, `TITLES`, `KEYWORDS`, the area and the group, a registry call that still
//! returns no panel, every panel touchable and drawn at five sizes at text 1x and 3x, and nothing of a first frame at the pane edge.

use super::*;
use crate::kit_tests::*;
use crate::ports::*;
use iyakki_ui_sdk::list::Op;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 12] = [
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("kit.rs", include_str!("kit.rs")),
    ("agents.rs", include_str!("agents.rs")),
    ("assistant.rs", include_str!("assistant.rs")),
    ("hostaccess.rs", include_str!("hostaccess.rs")),
    ("appaccess.rs", include_str!("appaccess.rs")),
    ("appevents.rs", include_str!("appevents.rs")),
    ("camprivacy.rs", include_str!("camprivacy.rs")),
    ("camwebrtc.rs", include_str!("camwebrtc.rs")),
    ("kit_tests.rs", include_str!("kit_tests.rs")),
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
    assert!(!PAGES.is_empty() && !GROUP.is_empty() && !AREA.is_empty());
    assert_eq!(AREA, "agents");
    let mut seen = std::collections::HashSet::new();
    for p in PAGES {
        assert!(seen.insert(*p), "{p} twice");
        assert!(p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{p} is a plain deep-link name");
        assert!(KEYWORDS.iter().any(|(k, w)| k == p && !w.is_empty()), "{p} has no keywords");
        let t = TITLES.iter().find(|(k, _)| k == p).unwrap_or_else(|| panic!("{p} has no title (KI-1055)")).1;
        assert!(t.chars().next().is_some_and(|c| c.is_uppercase()), "{p}: {t:?} reads as a title");
    }
    assert_eq!(TITLES.len(), PAGES.len());
    for (page, _) in KEYWORDS {
        assert!(PAGES.contains(page), "keywords for {page}, which this area does not own");
    }
}

#[test]
fn the_registry_call_returns_no_panel_and_the_five_panels_agree_with_the_declaration() {
    assert!(panels().is_empty(), "the registry's frozen call shows no fake data");
    let ps = preview_panels();
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for p in &ps {
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        let title = TITLES.iter().find(|(k, _)| *k == p.id()).unwrap().1;
        assert_eq!(p.title(), title, "{}: the panel and the table say the same title", p.id());
        assert!(!p.port().is_empty() && !p.tool_specs().is_empty(), "{} has no chat tool", p.id());
        assert_eq!(p.keywords(), KEYWORDS.iter().find(|(k, _)| *k == p.id()).unwrap().1, "{}", p.id());
        assert!(p.summary().is_some(), "{}", p.id());
    }
    let gate = |id: &str| ps.iter().find(|p| p.id() == id).unwrap().gate().admin_only;
    assert!(gate("agents") && gate("appaccess"), "the agents and the apps access pages are for administrators");
    assert!(!gate("assistant") && !gate("hostaccess") && !gate("appevents"));
    let aliases = |id: &str| ps.iter().find(|p| p.id() == id).unwrap().aliases();
    assert_eq!(aliases("assistant"), ["history", "forget", "stall"]);
    assert_eq!(aliases("appaccess"), ["permissions"]);
    assert_eq!(aliases("appevents"), ["events"]);
}

#[test]
fn every_change_tool_asks_and_every_read_tool_does_not() {
    for p in preview_panels() {
        for t in p.tool_specs() {
            let reads = t.name.ends_with("_status") || t.name.ends_with("_list");
            assert_eq!(t.ask, !reads, "{}: {}", p.id(), t.name);
        }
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

fn makers() -> Vec<(&'static str, Box<dyn Fn() -> Box<dyn SettingsPanel>>)> {
    vec![
        ("agents", Box::new(|| Box::new(crate::agents::AgentsPanel::new(Box::new(MemAgents::new(true)))))),
        ("assistant", Box::new(|| Box::new(crate::assistant::AssistantPanel::new(Box::new(MemAssistant::new(true)))))),
        ("hostaccess", Box::new(|| Box::new(crate::hostaccess::HostAccessPanel::new(Box::new(MemHost::new(true)))))),
        ("appaccess", Box::new(|| Box::new(crate::appaccess::AppAccessPanel::new(Box::new(MemAppAccess::new(true)))))),
        ("appevents", Box::new(|| Box::new(crate::appevents::AppEventsPanel::new(Box::new(MemAppEvents::new()))))),
        ("cameraprivacy", Box::new(|| Box::new(crate::camprivacy::CamPrivacyPanel::new(Box::new(MemCamPrivacy::new()))))),
        ("cameras", Box::new(|| Box::new(crate::camwebrtc::CamWebrtcPanel::new(Box::new(MemCamWebrtc::new()))))),
    ]
}

/// A box of a panel is a panel too (so the generic kit helpers take it).
struct Boxed(Box<dyn SettingsPanel>);

impl SettingsPanel for Boxed {
    fn id(&self) -> &'static str {
        self.0.id()
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn area(&self) -> &'static str {
        self.0.area()
    }
    fn group(&self) -> &'static str {
        self.0.group()
    }
    fn keywords(&self) -> &'static str {
        self.0.keywords()
    }
    fn port(&self) -> &'static str {
        self.0.port()
    }
    fn event(&mut self, ev: &iyakki_ui_sdk::event::UiEvent, cx: &mut iyakki_ui_sdk::cx::UiCx) -> iyakki_ui_sdk::app::Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn iyakki_ui_sdk::canvas::Canvas, cx: &iyakki_ui_sdk::cx::UiCx) {
        self.0.view(canvas, cx)
    }
}

#[test]
fn every_panel_can_be_used_with_a_finger_at_five_sizes_and_both_text_scales() {
    for (name, make) in makers() {
        assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| PanelApp { p: Boxed(make()) }) > 0, "{name}");
    }
}

#[test]
fn every_panel_draws_at_five_sizes_at_text_one_and_three_with_big_enough_controls() {
    for (name, make) in makers() {
        for size in SIZES {
            for scale in [1.0f32, 3.0] {
                let mut h = scaled(Boxed(make()), size, scale);
                let l = h.record();
                assert!(l.ops.len() > 5, "{name}: nothing drawn at {size:?} text {scale}");
                assert!(big_enough(&l), "{name}: a pressed control is too small at {size:?} text {scale}");
            }
        }
    }
}

#[test]
fn the_first_frame_of_every_panel_has_no_text_at_the_pane_edge() {
    for (name, make) in makers() {
        for size in SIZES {
            let mut h = host(Boxed(make()), size);
            let l = h.record();
            let edge: Vec<(f32, f32)> = l.ops.iter().filter_map(|o| if let Op::Text { x, y, .. } = o { (*x < 4.0 || *y < 0.0).then_some((*x, *y)) } else { None }).collect();
            assert!(edge.is_empty(), "{name} at {size:?}: text at the edge: {edge:?}");
        }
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
