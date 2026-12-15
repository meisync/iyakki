//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its page and touches no machine)
//! and what is specific to this area: one panel that agrees with `PAGES`, `TITLES`, `KEYWORDS`, the area and the group, a registry call that still returns no
//! panel, the table of sections agreeing with the port, the panel touchable and drawn at five sizes at text 1x and 3x, and nothing of a first frame at the pane edge.

use super::*;
use crate::desc::{RK, SECTIONS};
use crate::kit_tests::*;
use crate::ports::*;
use iyakki_ui_sdk::list::Op;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 7] = [("lib.rs", include_str!("lib.rs")), ("ports.rs", include_str!("ports.rs")), ("desc.rs", include_str!("desc.rs")), ("draw.rs", include_str!("draw.rs")), ("kit.rs", include_str!("kit.rs")), ("browser.rs", include_str!("browser.rs")), ("kit_tests.rs", include_str!("kit_tests.rs"))];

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
fn the_area_names_its_page_with_a_title_and_search_words() {
    assert_eq!((AREA, GROUP, PAGES), ("browser", "Apps & AI", &["browser"][..]));
    assert_eq!(TITLES, &[("browser", "Browser")]);
    assert!(KEYWORDS.iter().all(|(p, w)| PAGES.contains(p) && !w.is_empty()) && KEYWORDS.len() == PAGES.len());
}

#[test]
fn the_registry_call_returns_no_panel_and_the_one_panel_agrees_with_the_declaration() {
    assert!(panels().is_empty(), "the registry's frozen call shows no fake data");
    let ps = preview_panels();
    assert_eq!(ps.len(), 1);
    let p = &ps[0];
    assert_eq!((p.id(), p.area(), p.group(), p.title().as_str(), p.port()), ("browser", AREA, GROUP, "Browser", "BrowserPort"));
    assert_eq!(p.keywords(), KEYWORDS[0].1);
    assert!(!p.gate().admin_only, "everyone sees the page; the changes of the computer are an administrator's");
    assert!(p.summary().unwrap().contains("Scripts on"));
    for t in p.tool_specs() {
        let reads = t.name.ends_with("_status") || t.name.ends_with("_get") || t.name.ends_with("_list") || t.name.ends_with("_choices") || t.name.ends_with("_sites") || t.name.ends_with("_view");
        assert_eq!(t.ask, !reads, "{}", t.name);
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
fn the_sixteen_sections_are_one_table_with_unique_ids_and_every_row_and_button_is_known_to_the_port() {
    let ids: Vec<&str> = SECTIONS.iter().map(|s| s.id).collect();
    let mut seen = std::collections::HashSet::new();
    assert!(ids.iter().all(|i| seen.insert(*i)), "{ids:?}");
    assert!(SECTIONS.len() >= 16, "the sixteen sub-pages of the old page are all here: {}", SECTIONS.len());
    let port = MemBrowser::new(true);
    let snap = port.read();
    let mut keys = std::collections::HashSet::new();
    for s in SECTIONS {
        for r in s.rows {
            assert!(keys.insert(r.key), "{} twice", r.key);
            match r.kind {
                RK::Switch => assert!(snap.on(r.key).is_some(), "the port holds no switch {}", r.key),
                RK::Choice => assert!(snap.at(r.key).is_some(), "the port holds no choice {}", r.key),
                RK::Lines => assert!(snap.get(r.key).is_some(), "the port holds no lines {}", r.key),
                RK::Info => {}
            }
            if !r.act.is_empty() {
                assert!(port.run(&format!("{}:nothing", r.act)).err().is_none_or(|e| !e.starts_with("There is no")), "{}", r.act);
            }
        }
        for b in s.buttons {
            if b.id == "headers" {
                continue;
            }
            for f in b.form.iter().flat_map(|f| f.fields) {
                assert!(f.init.is_empty() || snap.text_of(f.init).is_some(), "{}: the form starts from a text the port does not hold: {}", b.id, f.init);
            }
            let answers: Vec<String> = vec!["https://example.org/%s".to_string(); 3];
            let r = if b.form.is_some() { port.submit(b.id, &answers) } else { port.run(b.id) };
            assert!(r.as_ref().err().is_none_or(|e| !e.starts_with("There is no")), "{} is not handled by the port: {r:?}", b.id);
        }
    }
    let hot: Vec<char> = SECTIONS.iter().flat_map(|s| s.rows.iter().map(|r| r.hot).chain(s.buttons.iter().map(|b| b.hot))).filter(|c| *c != '\0').collect();
    let mut seen = std::collections::HashSet::new();
    assert!(hot.iter().all(|c| seen.insert(*c)), "a key is used twice: {hot:?}");
}

/// A box of a panel is a panel too (so the generic kit helpers take it).
fn boxed() -> Boxed {
    Boxed(preview_panels().remove(0))
}

struct Boxed(Box<dyn iyakki_settings_panel::SettingsPanel>);

impl iyakki_settings_panel::SettingsPanel for Boxed {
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
fn the_panel_can_be_used_with_a_finger_at_five_sizes_and_both_text_scales() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| PanelApp { p: boxed() }) > 0);
}

#[test]
fn the_panel_draws_at_five_sizes_at_text_one_and_three_with_big_enough_controls() {
    for size in SIZES {
        for scale in [1.0f32, 3.0] {
            let mut h = scaled(boxed(), size, scale);
            let l = h.record();
            assert!(l.ops.len() > 5, "nothing drawn at {size:?} text {scale}");
            assert!(big_enough(&l), "a pressed control is too small at {size:?} text {scale}");
        }
    }
}

#[test]
fn the_first_frame_has_no_text_at_the_pane_edge() {
    for size in SIZES {
        let mut h = host(boxed(), size);
        let l = h.record();
        let edge: Vec<(f32, f32)> = l.ops.iter().filter_map(|o| if let Op::Text { x, y, .. } = o { (*x < 4.0 || *y < 0.0).then_some((*x, *y)) } else { None }).collect();
        assert!(edge.is_empty(), "{size:?}: text at the edge: {edge:?}");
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

/// F-SDK-870 (kit): a long header form in a short pane moves under a finger's drag (the Settings host gives the finger to the page). Before the kit
/// routed `Gesture` to an open form, the drag was dropped and the form stayed where it was.
#[test]
fn a_long_header_form_moves_under_a_finger_drag() {
    use crate::browser::BrowserPanel;
    use iyakki_ui_sdk::event::{Gesture, UiEvent};
    let m = MemBrowser::new(true);
    let mut h = host(BrowserPanel::new(Box::new(m.clone())), (360, 220));
    key(&mut h, 'H');
    key(&mut h, 'a');
    let before = h.record();
    assert!(has_text(&before, "Add a custom header"), "the header form is open");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 180.0, y: 110.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -90.0 }));
    let after = h.record();
    assert_ne!(before.to_text(), after.to_text(), "the finger moved the form's body");
}
