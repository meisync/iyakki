//! 2026-12-16 (owner, Lenovo): the CHAT chip offers `Claude Code · Sonnet`, but Settings, Models, `Chat model` listed only the models of one provider.
//! The chooser of the role now also offers the agents the person has (the rows the core lists for the chat chip), and picking one sets the chat model.
//! Written test first: the first red run was the old chooser (only the two provider models, no agent row).

use super::kit_tests::*;
use crate::models::ModelsPanel;
use crate::ports::*;
use iyakki_ui_sdk::event::UiKey;

const CLAUDE: &str = "ext/claude-code/sonnet";

fn models_with_agents(admin: bool) -> (MemModels, H<ModelsPanel>) {
    let m = MemModels::new(admin);
    m.set_agents(vec![Candidate { id: CLAUDE.into(), label: "Claude Code \u{b7} Sonnet".into() }, Candidate { id: "ext/copilot/default".into(), label: "GitHub Copilot \u{b7} Default model (sign in first)".into() }]);
    let h = host(crate::models::panel(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_chat_model_chooser_lists_the_agents_the_person_has_beside_the_models_of_the_provider() {
    let (_m, mut h) = models_with_agents(true);
    tap(&mut h, "Chat model");
    assert!(h.app.p.modal_open() && h.app.p.modals().is_pick());
    let rows = h.app.p.modals().pick_rows();
    assert!(rows.contains(&"local-ollama/llama3".to_string()), "the provider's models stay: {rows:?}");
    assert!(rows.contains(&CLAUDE.to_string()), "the agent is offered: {rows:?}");
    assert!(has_text(&h.record(), "Claude Code \u{b7} Sonnet"), "and read the way the chat chip reads it: {:?}", names(&h.record()));
}

#[test]
fn picking_the_agent_sets_the_chat_model_and_says_so() {
    let (m, mut h) = models_with_agents(true);
    tap(&mut h, "Chat model");
    let at = h.app.p.modals().pick_rows().iter().position(|r| r == CLAUDE).expect("agent row");
    for _ in 0..at {
        press(&mut h, UiKey::Down);
    }
    press(&mut h, UiKey::Enter);
    assert_eq!(m.chat().as_deref(), Some(CLAUDE));
    assert!(m.audited().contains(&("settings.chat_model".to_string(), CLAUDE.to_string())));
    assert!(has_text(&h.record(), "Chat model: Claude Code \u{b7} Sonnet"), "{:?}", names(&h.record()));
}

#[test]
fn with_no_provider_at_all_the_chooser_still_opens_on_the_agents() {
    let (m, mut h) = models_with_agents(true);
    m.clear_providers();
    let mut h2 = host(crate::models::panel(Box::new(m.clone())), TALL);
    tap(&mut h2, "Chat model");
    assert!(h2.app.p.modals().is_pick(), "agents are a model to choose even without a provider");
    assert!(h2.app.p.modals().pick_rows().contains(&CLAUDE.to_string()));
    let _ = &mut h;
}
