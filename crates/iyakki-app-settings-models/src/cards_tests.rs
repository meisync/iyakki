//! The Models page as rows and cards (owner request 2026-12-06; design: docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md and the Ubuntu-style group of
//! `iyakki_settings_panel::rows`): one sentence, a group "Models in use" (a row each, one control at the right), then one card per provider with its
//! state in words, a switch, one main button and a "More" menu, and the keyless models as cards. Three sizes, text 1x and 3x, the keyboard walk.

use super::kit_tests::*;
use crate::models::ModelsPanel;
use crate::ports::*;
use iyakki_settings_panel::cards::{control_name, menu_name, switch_name};
use iyakki_settings_panel::cardcheck::{assert_laid_out, walk_order};
use iyakki_ui_sdk::event::UiKey;

fn models(admin: bool) -> (MemModels, H<ModelsPanel>) {
    let m = MemModels::new(admin);
    let h = host(crate::models::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn own(h: &mut H<ModelsPanel>, card: &str) -> Vec<String> {
    let suffix = format!("({card})");
    let mut v: Vec<String> = names(&h.record()).into_iter().filter(|n| n.ends_with(&suffix)).collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn the_page_is_one_sentence_a_group_of_rows_and_one_card_per_provider() {
    let (_m, mut h) = models(true);
    let l = h.record();
    for w in ["Models that answer the chat", "Models in use", "local-ollama", "openai", "No key needed", "Key stored"] {
        assert!(has_text(&l, w), "{w}: {:?}", names(&l));
    }
    for gone in ["A model host, the request options", "Tool routing: everyone", "Tool routing: me"] {
        assert!(!has_text(&l, gone), "{gone} is a wall of text or a letter button and is gone");
    }
    // a card: the main button, the switch and the menu; nothing else of its own on the page
    assert_eq!(own(&mut h, "openai"), vec!["More (openai)".to_string(), "Test (openai)".to_string()]);
    assert!(action_of(&l, &switch_name("openai")).is_some());
    // the rows of the group, each one control at the right
    for r in ["Chat model", "Vision model", "Tidy model", "Shortening model", "Agent token price", "Tool routing for everyone", "Tool routing for me"] {
        assert!(action_of(&l, r).is_some(), "{r}: {:?}", names(&l));
    }
    for gone in ["Edit", "API key", "Delete", "Embedding model"] {
        assert!(action_of(&l, gone).is_none(), "{gone} is in the menu, not on the page");
    }
}

#[test]
fn every_card_says_its_state_in_words() {
    let (m, mut h) = models(true);
    let l = h.record();
    assert!(has_text(&l, "On. No key needed.") && has_text(&l, "On. Key stored."), "{:?}", l.texts());
    tap(&mut h, &switch_name("openai"));
    assert!(has_text(&h.record(), "Off."), "an off provider says it");
    assert!(m.audited().is_empty() || !m.audited().iter().any(|(_, d)| d.contains("sk-")));
}

#[test]
fn the_switch_and_the_buttons_of_a_card_act_on_that_card_not_on_a_chosen_row() {
    let (m, mut h) = models(true);
    tap(&mut h, "Test (openai)");
    assert_eq!(m.tests(), vec!["openai".to_string()]);
    tap(&mut h, &switch_name("local-ollama"));
    let l = h.record();
    assert!(has_text(&l, "Off."));
    assert_eq!(m.providers().iter().filter(|p| !p.enabled).map(|p| p.id.clone()).collect::<Vec<_>>(), vec!["local-ollama".to_string()]);
}

#[test]
fn the_menu_of_a_card_holds_the_rest_and_remove_asks_first() {
    let (m, mut h) = models(true);
    tap(&mut h, &menu_name("openai"));
    let o = own(&mut h, "openai");
    for item in ["Chat model", "Embedding model", "Edit", "API key", "Writes PDFs itself", "Request options", "Model host", "Remove"] {
        assert!(o.contains(&control_name(item, "openai")), "{item}: {o:?}");
    }
    assert!(!o.iter().any(|n| n.contains("Check my models") || n.contains("Gemini") || n.contains("Lemonade")), "only the kinds that have them");
    tap(&mut h, &control_name("Remove", "openai"));
    assert!(h.app.p.modal_open(), "asked first");
    assert!(m.provider_ids().contains(&"openai".to_string()));
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(!m.provider_ids().contains(&"openai".to_string()));
    assert!(m.audited().iter().any(|(a, d)| a == "settings.provider.remove" && d == "openai"), "{:?}", m.audited());
}

#[test]
fn the_rows_do_what_the_old_buttons_did() {
    let (m, mut h) = models(true);
    tap(&mut h, "Tool routing for everyone");
    assert_eq!(m.routing_off(), (true, false));
    tap(&mut h, "Tool routing for everyone");
    tap(&mut h, "Tool routing for me");
    assert_eq!(m.routing_off(), (false, true));
    tap(&mut h, "Agent token price");
    assert!(h.app.p.modal_open());
    tap(&mut h, "Chat model");
    // the chooser of the chosen card's models (the first card)
    assert!(h.app.p.modals().is_pick() || h.app.p.status().is_some());
}

#[test]
fn old_letters_and_the_arrow_keys_still_work_on_the_chosen_card() {
    let (m, mut h) = models(true);
    key(&mut h, 't');
    assert_eq!(m.tests(), vec!["local-ollama".to_string()]);
    m.finish(Ok("done".into()));
    beat(&mut h);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.tests(), vec!["local-ollama".to_string(), "openai".to_string()], "Down chooses the next card, Enter is its main button");
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "https://api.openai.com/v1"), "Right opens the details of the chosen card");
    press(&mut h, UiKey::Left);
    assert!(!has_text(&h.record(), "https://api.openai.com/v1"), "Left closes them");
}

#[test]
fn keyless_models_stay_visible_as_cards_with_their_state_and_change_nothing() {
    let m = MemModels::new(true);
    m.set_keyless(vec![KeylessRow { name: "Kilo AI Gateway".into(), state: "on, 150 of 200 requests left this hour".into() }, KeylessRow { name: "OVHcloud AI Endpoints".into(), state: "off".into() }]);
    let mut h = host(crate::models::panel(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Try without a key") && has_text(&l, "Kilo AI Gateway") && has_text(&l, "on, 150 of 200 requests left this hour") && has_text(&l, "OVHcloud AI Endpoints"));
    assert!(own(&mut h, "Kilo AI Gateway").is_empty(), "no button, no menu: read only");
    tap(&mut h, "Kilo AI Gateway");
    assert!(has_text(&h.record(), "Try a free model") && has_text(&h.record(), "keyless_disable"), "the details say where it is turned on and withdrawn");
    assert!(m.audited().is_empty());
}

#[test]
fn a_person_who_is_not_an_administrator_gets_no_add_button_and_no_address() {
    let (_m, mut h) = models(false);
    let l = h.record();
    for n in ["+ Add provider", "Add NVIDIA NIM", "Detect servers"] {
        assert!(action_of(&l, n).is_none(), "{n}");
    }
    assert!(!has_text(&l, "http://localhost:11434"));
}

#[test]
fn the_page_does_not_overlap_or_leave_the_screen_at_three_sizes_and_text_1x_and_3x() {
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let m = MemModels::new(true);
            m.set_keyless(vec![KeylessRow { name: "OVHcloud AI Endpoints".into(), state: "on, 150 of 200 requests left this hour".into() }]);
            let mut p = host(crate::models::panel(Box::new(m)), size);
            p.text_scale = scale;
            let l = p.record();
            assert_laid_out(&l, size, "models", 100);
            press(&mut p, UiKey::Right);
            tap(&mut p, &menu_name("local-ollama"));
            assert_laid_out(&p.record(), size, "models menu", 100);
        }
    }
}

#[test]
fn tab_and_f6_walk_the_names_in_the_order_they_are_drawn() {
    let order = walk_order(crate::models::panel(Box::new(MemModels::new(true))));
    let pos = |n: &str| order.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} not in the walk {order:?}"));
    assert!(pos("Chat model") < pos("More (local-ollama)") && pos("More (local-ollama)") < pos("Test (local-ollama)") && pos("Test (local-ollama)") < pos("More (openai)"), "{order:?}");
}

// ---- the other pages of the area in rows and cards (lane set-c, second round) ---------------------------------------------------------------------------


fn laid_out<P: iyakki_settings_panel::SettingsPanel>(make: &dyn Fn() -> P, what: &str) {
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let mut h = host(make(), size);
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            iyakki_settings_panel::cardcheck::assert_laid_out(&h.record(), size, what, 100);
        }
    }
}

#[test]
fn every_page_of_the_area_does_not_overlap_or_leave_the_screen_at_three_sizes_and_text_1x_and_3x() {
    laid_out(&|| crate::modelhost::panel(Box::new(MemModelHost::new(true))), "modelhost");
    laid_out(&|| crate::modelopts::panel(Box::new(MemModelOpts::new(true))), "modelopts");
    laid_out(&|| crate::lemonade::panel(Box::new(MemLemonade::new(true))), "lemonade");
    laid_out(&|| crate::gemini::panel(Box::new(MemGemini::new(true))), "gemini");
    laid_out(&|| crate::rag::panel(Box::new(MemRag::new(true))), "rag");
    laid_out(&|| crate::ragorder::panel(Box::new(MemRagOrder::new(true))), "ragorder");
    laid_out(&|| crate::skills::panel(Box::new(MemSkills::new(true))), "skills");
    laid_out(&|| crate::router::panel(Box::new(MemRouter::new(true))), "router");
}

#[test]
fn the_other_pages_have_a_card_for_each_thing_with_a_state_and_rows_for_the_settings() {
    let mut h = host(crate::modelhost::panel(Box::new(MemModelHost::new(true))), TALL);
    let l = h.record();
    assert!(has_text(&l, "Add a host") && action_of(&l, "Computer").is_some() && action_of(&l, "Test host (mac-studio)").is_some() && action_of(&l, "More (mac-studio)").is_some());
    let mut h = host(crate::skills::panel(Box::new(MemSkills::new(true))), TALL);
    assert!(has_text(&h.record(), "Add a skill"));
    let mut h = host(crate::router::panel(Box::new(MemRouter::new(true))), TALL);
    let l = h.record();
    assert!(l.ops.iter().any(|o| matches!(o, iyakki_ui_sdk::list::Op::Hit(_, hh) if hh.name == "Router" && hh.role == iyakki_ui_sdk::canvas::Role::Switch)));
    assert!(action_of(&l, "local-ollama/llama3 on/off").is_some() && action_of(&l, "More (local-ollama/llama3)").is_some());
    let mut h = host(crate::gemini::panel(Box::new(MemGemini::new(true))), TALL);
    let l = h.record();
    assert!(has_text(&l, "experimental") && has_text(&l, "EXPERIMENTAL and optional"), "Gemini stays labelled experimental");
}

#[test]
fn tab_and_f6_walk_the_model_host_and_the_rag_page_in_the_order_they_are_drawn() {
    let order = walk_order(crate::modelhost::panel(Box::new(MemModelHost::new(true))));
    let pos = |n: &str| order.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} not in the walk {order:?}"));
    assert!(pos("Computer") < pos("Server program") && pos("Server program") < pos("Test") && pos("Test") < pos("Test host (mac-studio)"), "{order:?}");
    let order = walk_order(crate::rag::panel(Box::new(MemRag::new(true))));
    let pos = |n: &str| order.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} not in the walk {order:?}"));
    assert!(pos("Search external backends") < pos("Re-embed") && pos("Re-embed") < pos("Index documents"), "{order:?}");
}

#[test]
fn the_lesson_pictures_switch_is_off_by_default_an_administrators_row_and_audited() {
    let (m, mut h) = models(true);
    assert!(!m.lesson_pictures_on(), "off by default (KI-41300)");
    tap(&mut h, "Pictures in LEARN lessons");
    assert!(m.lesson_pictures_on());
    assert!(m.audited().iter().any(|(a, _)| a == "settings.learn.lesson_pictures"), "{:?}", m.audited());
    tap(&mut h, "Pictures in LEARN lessons");
    assert!(!m.lesson_pictures_on());
}
