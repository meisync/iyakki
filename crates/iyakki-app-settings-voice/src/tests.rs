//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: four panels that agree with `PAGES`, `KEYWORDS` and `TITLES`, every panel touchable, the first frame inside
//! the pane, the experimental pages labelled so, and the secret rules.

use super::*;
use crate::kit_tests::*;
use iyakki_ui_sdk::touchcheck::assert_touchable;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 8] = [
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("page.rs", include_str!("page.rs")),
    ("voice.rs", include_str!("voice.rs")),
    ("voicewake.rs", include_str!("voicewake.rs")),
    ("geminivoice.rs", include_str!("geminivoice.rs")),
    ("alexa.rs", include_str!("alexa.rs")),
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
fn the_area_names_its_pages_once_and_every_page_has_search_words_and_a_title() {
    assert!(!PAGES.is_empty() && !GROUP.is_empty() && !AREA.is_empty());
    let mut seen = std::collections::HashSet::new();
    for p in PAGES {
        assert!(seen.insert(*p), "{p} twice");
        assert!(p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{p} is a plain deep-link name");
        assert!(KEYWORDS.iter().any(|(k, w)| k == p && !w.is_empty()), "{p} has no keywords");
        assert!(TITLES.iter().any(|(k, t)| k == p && t.len() > 2 && t.chars().next().is_some_and(char::is_uppercase)), "{p} has no title (KI-1055)");
    }
    for (page, _) in KEYWORDS {
        assert!(PAGES.contains(page), "keywords for {page}, which this area does not own");
    }
    for (page, _) in TITLES {
        assert!(PAGES.contains(page), "a title for {page}, which this area does not own");
    }
    assert_eq!(TITLES.len(), PAGES.len());
    assert_eq!(AREA, "voice");
}

#[test]
fn the_four_panels_agree_with_the_declaration_and_every_one_has_a_chat_tool() {
    let ps = panels();
    assert_eq!(ps.len(), 4);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for p in &ps {
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        assert!(!p.title().is_empty() && !p.port().is_empty(), "{}", p.id());
        assert!(!p.tool_specs().is_empty(), "{} has no chat tool", p.id());
        assert_eq!(p.keywords(), KEYWORDS.iter().find(|(k, _)| *k == p.id()).unwrap().1, "{}", p.id());
        assert_eq!(p.title(), TITLES.iter().find(|(k, _)| *k == p.id()).unwrap().1, "the panel and TITLES say the same title for {}", p.id());
    }
    let by = |id: &str| ps.iter().find(|p| p.id() == id).unwrap();
    assert!(by("voice").deep_links().contains(&"voice"));
    assert!(by("geminivoice").aliases().contains(&"live") && by("alexa").aliases().contains(&"amazon"));
    assert!(ps.iter().all(|p| !p.gate().admin_only), "anyone whose account has voice sees the pages; the changes are the administrator's");
}

#[test]
fn the_experimental_pages_are_labelled_in_their_titles_and_in_every_frame() {
    for (id, title) in TITLES {
        if *id == "voicewake" || *id == "geminivoice" {
            assert!(title.contains("experimental"), "{id}");
        }
    }
    let mut h = host(voicewake::panel(Box::new(ports::MemWake::new(true))), TALL);
    assert!(has_text(&h.record(), "EXPERIMENTAL"));
    let mut h = host(geminivoice::panel(Box::new(ports::MemGeminiVoice::new(true))), TALL);
    assert!(has_text(&h.record(), "EXPERIMENTAL"));
    let mut h = host(alexa::panel(Box::new(ports::MemAlexa::new(true))), TALL);
    assert!(has_text(&h.record(), "off by default"));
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
fn a_key_takes_the_secret_type_and_no_call_gives_the_persons_yes_for_them() {
    let ports = code_of(include_str!("ports.rs"));
    for sig in ["pub key: Secret", "fn save_engine(&self, d: &EngineDraft)"] {
        assert!(ports.contains(sig), "{sig}");
    }
    assert!(!ports.contains("key: String") && !ports.contains("token: String"), "a key never travels as a plain string");
    // the yes of the person is a call of its own, and the settings change has no field that carries it
    assert!(ports.contains("fn give_consent(&self) -> Result<String, String>") && ports.contains("fn give_consent(&self) -> Result<(), String>"));
    let change = ports.split("pub enum GvChange").nth(1).unwrap().split('}').next().unwrap();
    assert!(!change.to_lowercase().contains("consent"), "a settings change cannot carry the consent: {change}");
}

#[test]
fn a_secret_prints_as_stars_in_debug_and_so_does_the_engine_draft() {
    let s = ports::Secret::new("hunter2-very-secret");
    assert!(!format!("{s:?}").contains("hunter2"));
    let d = ports::EngineDraft { stt: true, kind: 0, target: String::new(), model: String::new(), extra: String::new(), key: s };
    assert!(!format!("{d:?}").contains("hunter2"));
}

macro_rules! each_panel {
    ($f:ident, $admin:expr) => {{
        use ports::*;
        $f(&|| voice::panel(Box::new(MemVoice::new($admin))));
        $f(&|| voicewake::panel(Box::new(MemWake::new($admin))));
        $f(&|| geminivoice::panel(Box::new(MemGeminiVoice::new($admin))));
        $f(&|| alexa::panel(Box::new(MemAlexa::new($admin))));
    }};
}

fn touch<P: SettingsPanel + 'static>(make: &dyn Fn() -> P) {
    assert!(assert_touchable(&|| PanelApp { p: make() }) > 0);
}

#[test]
fn every_panel_can_be_used_with_a_finger_at_five_sizes_and_both_text_scales() {
    each_panel!(touch, true);
    each_panel!(touch, false);
}

#[test]
fn every_panel_draws_at_five_sizes_at_text_one_and_three_with_big_enough_controls() {
    each_panel!(draw_at_all_sizes, true);
    each_panel!(draw_at_all_sizes, false);
}

#[test]
fn the_first_frame_of_every_panel_has_no_text_at_the_pane_edge() {
    each_panel!(first_frame_inside, true);
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): three pages of the area run their reading through `run_tool`, and the Gemini voice page its stop ----

#[test]
fn the_wake_alexa_and_gemini_voice_pages_say_their_state_and_the_gemini_stop_closes_the_microphone_with_the_pages_audit_line() {
    use crate::ports::*;
    use iyakki_settings_panel::SettingsPanel;
    let mut w = voicewake::panel(Box::new(MemWake::new(true)));
    assert!(w.runs_tools());
    let said = w.run_tool("voice_wake_status", "{}").unwrap();
    assert!(said.contains("experimental") && said.contains("off") && said.contains("0 wakes checked"), "{said}");
    assert!(w.run_tool("voice_assistant_set", "{}").unwrap_err().contains("core"), "a change asks the person: the core's own tool");
    let mut a = alexa::panel(Box::new(MemAlexa::new(true)));
    assert!(a.runs_tools());
    let said = a.run_tool("alexa_status", "{}").unwrap();
    assert!(said.contains("Off. Nothing is sent to Amazon.") && said.contains("yes: not given"), "{said}");
    assert!(a.run_tool("alexa_set", r#"{"on":true}"#).unwrap_err().contains("core"));
    let m = MemGeminiVoice::new(true);
    let mut g = geminivoice::panel(Box::new(m.clone()));
    assert!(g.runs_tools());
    let said = g.run_tool("gemini_voice_status", "{}").unwrap();
    assert!(said.contains("off") && said.contains("Super+V") && said.contains("300") && said.contains("No session today."), "{said}");
    assert!(g.run_tool("gemini_voice_set", "{}").unwrap_err().contains("core"));
    assert_eq!(m.stops(), 0);
    g.run_tool("gemini_voice_stop", "{}").unwrap();
    assert_eq!(m.stops(), 1, "the microphone is closed");
    assert!(m.audited().contains(&("settings.gemini_voice".to_string(), "stop asked, none was open".to_string())), "the page's own audit line: {:?}", m.audited());
    m.edit(|s| s.session_open = true);
    let said = g.run_tool("gemini_voice_stop", "{}").unwrap();
    assert!(said.contains("being closed") && said.contains("microphone is shut"), "{said}");
    assert!(g.run_tool("nope", "{}").is_err());
}

#[test]
fn the_voice_page_says_the_voice_settings_the_engines_and_the_wording_correction_and_leaves_what_asks_to_the_cores_named_tools() {
    use crate::ports::*;
    use iyakki_settings_panel::SettingsPanel;
    let m = MemVoice::new(true);
    let mut v = voice::panel(Box::new(m.clone()));
    assert!(v.runs_tools());
    let said = v.run_tool("voice_assistant_status", "{}").unwrap();
    assert!(said.contains("Reading aloud with Piper.") && said.contains("Piper (this computer)") && said.contains("100%") && said.contains("1500"), "{said}");
    let said = v.run_tool("voice_engine_status", "{}").unwrap();
    assert!(said.contains("piper") && said.contains("espeak") && said.contains("English"), "{said}");
    assert!(v.run_tool("dictation_wording_status", "{}").unwrap().contains("is not corrected"));
    for t in ["voice_engine_set", "voice_test_sentence", "dictation_wording_set"] {
        assert!(v.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
    assert!(m.audited().is_empty(), "nothing was changed");
}
