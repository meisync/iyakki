//! The area rules every Settings area crate follows (the crate depends on the SDK and on `iyakki-settings-*` only, it declares its pages and touches no
//! machine) and what is specific to this area: nine panels that agree with `PAGES`, `KEYWORDS` and `TITLES`, the area, every panel touchable, the first
//! frame inside the pane, and the secret rules.

use super::*;
use crate::kit_tests::*;
use iyakki_ui_sdk::touchcheck::assert_touchable;

/// The sources of the area that are not tests (the files the rules apply to).
const SOURCES: [(&str, &str); 13] = [
    ("lib.rs", include_str!("lib.rs")),
    ("ports.rs", include_str!("ports.rs")),
    ("draw.rs", include_str!("draw.rs")),
    ("page.rs", include_str!("page.rs")),
    ("models.rs", include_str!("models.rs")),
    ("modelhost.rs", include_str!("modelhost.rs")),
    ("modelopts.rs", include_str!("modelopts.rs")),
    ("lemonade.rs", include_str!("lemonade.rs")),
    ("gemini.rs", include_str!("gemini.rs")),
    ("rag.rs", include_str!("rag.rs")),
    ("ragorder.rs", include_str!("ragorder.rs")),
    ("skills.rs", include_str!("skills.rs")),
    ("router.rs", include_str!("router.rs")),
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
    assert_eq!(AREA, "models");
}

#[test]
fn the_nine_panels_agree_with_the_declaration_and_every_one_has_a_chat_tool() {
    let ps = panels();
    assert_eq!(ps.len(), 9);
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES, "one panel per declared page, in order");
    for p in &ps {
        assert_eq!((p.area(), p.group()), (AREA, GROUP), "{}", p.id());
        assert!(!p.title().is_empty() && !p.port().is_empty(), "{}", p.id());
        assert!(!p.tool_specs().is_empty(), "{} has no chat tool", p.id());
        let kw = KEYWORDS.iter().find(|(k, _)| *k == p.id()).unwrap().1;
        assert_eq!(p.keywords(), kw, "{}", p.id());
        let title = TITLES.iter().find(|(k, _)| *k == p.id()).unwrap().1;
        assert_eq!(p.title(), title, "the panel and TITLES say the same title for {}", p.id());
    }
    let by = |id: &str| ps.iter().find(|p| p.id() == id).unwrap();
    assert!(by("modelrouter").aliases().contains(&"router"));
    assert!(by("modelhost").deep_links().contains(&"modelhost:"));
    assert!(by("modelrouter").gate().admin_only && by("modelhost").gate().admin_only, "the router and the model host are for administrators");
    assert!(!by("models").gate().admin_only && !by("skills").gate().admin_only && !by("lemonade").gate().admin_only);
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
fn every_call_that_takes_a_key_takes_the_secret_type() {
    let ports = code_of(include_str!("ports.rs"));
    for sig in ["fn save_provider(&self, d: &ProviderDraft)", "fn set_key(&self, id: &str, key: &Secret)", "fn add_nvidia(&self, key: &Secret)", "pub key: Secret", "fn save(&self, d: &GeminiDraft)", "fn save_backend(&self, d: &BackendDraft)", "fn start_test(&self, d: &HostDraft, add: bool)"] {
        assert!(ports.contains(sig), "{sig}");
    }
    assert!(!ports.contains("key: String") && !ports.contains("key: &str") && !ports.contains("token: String"), "a key never travels as a plain string");
}

#[test]
fn a_secret_prints_as_stars_in_debug_and_so_does_every_draft_that_holds_one() {
    let s = ports::Secret::new("hunter2-very-secret");
    assert!(!format!("{s:?}").contains("hunter2"));
    let d = ports::ProviderDraft { editing: None, id: "x".into(), kind: 0, base_url: String::new(), model: String::new(), key: s.clone(), plain_http_ack: false };
    assert!(!format!("{d:?}").contains("hunter2"));
    let g = ports::GeminiDraft { key: s.clone(), paid: false, chat_model: String::new(), stt_model: String::new(), use_chat: false, use_stt: false };
    assert!(!format!("{g:?}").contains("hunter2"));
    let b = ports::BackendDraft { editing: None, kind: 0, id: "b".into(), url: String::new(), collection: String::new(), key: s.clone() };
    assert!(!format!("{b:?}").contains("hunter2"));
    let h = ports::HostDraft { mac: true, server: 0, nickname: String::new(), address: String::new(), key: s, confirm: String::new() };
    assert!(!format!("{h:?}").contains("hunter2"));
}

macro_rules! each_panel {
    ($f:ident) => {{
        use ports::*;
        $f(&|| models::panel(Box::new(MemModels::new(true))));
        $f(&|| modelhost::panel(Box::new(MemModelHost::new(true))));
        $f(&|| modelopts::panel(Box::new(MemModelOpts::new(true))));
        $f(&|| lemonade::panel(Box::new(MemLemonade::new(true))));
        $f(&|| gemini::panel(Box::new(MemGemini::new(true))));
        $f(&|| rag::panel(Box::new(MemRag::new(true))));
        $f(&|| ragorder::panel(Box::new(MemRagOrder::new(true))));
        $f(&|| skills::panel(Box::new(MemSkills::new(true))));
        $f(&|| router::panel(Box::new(MemRouter::new(true))));
    }};
}

fn touch<P: SettingsPanel + 'static>(make: &dyn Fn() -> P) {
    assert!(assert_touchable(&|| PanelApp { p: make() }) > 0);
}

#[test]
fn every_panel_can_be_used_with_a_finger_at_five_sizes_and_both_text_scales() {
    each_panel!(touch);
}

#[test]
fn every_panel_draws_at_five_sizes_at_text_one_and_three_with_big_enough_controls() {
    each_panel!(draw_at_all_sizes);
}

#[test]
fn the_first_frame_of_every_panel_has_no_text_at_the_pane_edge() {
    each_panel!(first_frame_inside);
}

#[test]
fn a_person_who_is_not_an_administrator_gets_every_panel_drawn_too() {
    use ports::*;
    draw_at_all_sizes(&|| models::panel(Box::new(MemModels::new(false))));
    draw_at_all_sizes(&|| lemonade::panel(Box::new(MemLemonade::new(false))));
    draw_at_all_sizes(&|| gemini::panel(Box::new(MemGemini::new(false))));
    draw_at_all_sizes(&|| rag::panel(Box::new(MemRag::new(false))));
    draw_at_all_sizes(&|| skills::panel(Box::new(MemSkills::new(false))));
    draw_at_all_sizes(&|| modelopts::panel(Box::new(MemModelOpts::new(false))));
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): four pages of the area run their reading through `run_tool`; what changes or asks stays with the core's tools ----

#[test]
fn the_gemini_lemonade_router_and_rerank_pages_say_their_state_and_leave_what_asks_to_the_cores_named_tools() {
    use crate::ports::*;
    use iyakki_settings_panel::SettingsPanel;
    let mut g = gemini::panel(Box::new(MemGemini::new(true)));
    assert!(g.runs_tools());
    let said = g.run_tool("gemini_status", "{}").unwrap();
    assert!(said.contains("key not stored") && said.contains("free") && said.contains("gemini-flash") && said.contains("consent: missing"), "{said}");
    assert!(!said.to_lowercase().contains("api key:"), "never the key");
    for t in ["gemini_set", "gemini_consent_revoke"] {
        assert!(g.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
    let mut l = lemonade::panel(Box::new(MemLemonade::new(true)));
    assert!(l.runs_tools());
    assert!(l.run_tool("lemonade_compute_status", "{}").unwrap().contains("GPU"));
    assert!(l.run_tool("lemonade_compute_set", r#"{"compute":"cpu"}"#).unwrap_err().contains("core"));
    let m = MemRouter::new(true);
    let mut r = router::panel(Box::new(m.clone()));
    assert!(r.runs_tools());
    let said = r.run_tool("router_status", "{}").unwrap();
    assert!(said.contains("off") && said.contains("default") && said.contains("network") && said.contains("No run yet"), "{said}");
    let said = r.run_tool("router_models", "{}").unwrap();
    assert!(said.contains("local-ollama/llama3") && said.contains("executor") && said.contains("openai/gpt-big") && said.contains("too far"), "{said}");
    for t in ["router_set", "router_strategy_add", "router_cancel"] {
        assert!(r.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
    assert!(m.applied().is_empty() && m.audited().is_empty(), "nothing was changed");
    let mut o = ragorder::panel(Box::new(MemRagOrder::new(true)));
    assert!(o.runs_tools());
    let said = o.run_tool("rag_rerank_status", "{}").unwrap();
    assert!(said.contains("Graph RAG is off") && said.contains("Off"), "{said}");
    assert!(o.run_tool("rag_rerank_set", "{}").unwrap_err().contains("core"));
}

#[test]
fn the_models_page_lists_the_providers_and_the_chosen_models_and_never_a_key_and_leaves_the_pdf_switch_and_the_fetch_to_the_core() {
    use crate::ports::*;
    use iyakki_settings_panel::SettingsPanel;
    let m = MemModels::new(true);
    let mut p = models::panel(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("models_list", "{}").unwrap();
    assert!(said.contains("local-ollama") && said.contains("Ollama") && said.contains("openai") && said.contains("OpenAI") && said.contains("key stored"), "{said}");
    assert!(said.contains("Chat model") && said.contains("price"), "{said}");
    assert!(!said.contains("sk-") && !said.to_lowercase().contains("secret"), "never a key");
    for t in ["pdf_output_set", "provider_models_fetch"] {
        assert!(p.run_tool(t, r#"{"provider":"openai","on":true}"#).unwrap_err().contains("core"), "{t}");
    }
    assert!(m.audited().is_empty(), "nothing was changed");
}
