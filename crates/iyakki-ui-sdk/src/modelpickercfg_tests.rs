//! F-SDK-MP3 (lane mp3): the app-configured model picker. Tests of the configuration the app hands in: only some kinds, hidden groups and overrides,
//! several choice, a refresh while the dialog is open, and the defaults. HOW TO REMOVE: with `modelpickercfg.rs`.

use crate::assistant::Choice;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modelpicker::*;
use crate::modelpickercfg::*;
use crate::size::Metrics;

const BASE: u32 = 9000;

fn typed(id: &str, provider: &str, name: &str, context: u64, cost: &str, sign_in: bool) -> Choice {
    Choice { id: id.into(), label: format!("{provider} \u{b7} {name}"), provider: provider.into(), name: name.into(), context, cost: cost.into(), sign_in }
}

fn choices() -> Vec<Choice> {
    vec![
        Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() },
        typed("claude/sonnet", "Claude", "Sonnet 5.5", 200_000, "$3 per million", false),
        typed("gpt/mini", "GPT", "Mini", 128_000, "", false),
        typed("copilot/gpt", "GitHub Copilot", "GPT 6 Sol", 0, "", true),
    ]
}

fn draw(p: &mut ModelPicker) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 900.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 900.0);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 900.0));
    c.finish()
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().iter().map(|n| n.name.clone()).collect()
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

#[test]
fn only_skills_are_offered_when_the_config_asks_for_skills() {
    let cfg = ModelPickerConfig::default().with_kinds(&[Kind::Skills]).settings(false).add_row(ExtraRow::new(Kind::Skills, "skill/summarise", "Summarise the page"));
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 1);
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "Summarise the page"), "the skill is offered: {n:?}");
    assert!(!n.iter().any(|x| x == "Settings model" || x == "Claude \u{b7} 1 model" || x == "GPT \u{b7} 1 model" || x == "Sonnet 5.5"), "no model rows: {n:?}");
    assert!(!n.iter().any(|x| x == "Models" || x == "Skills"), "one section needs no heading: {n:?}");
}

#[test]
fn hiding_a_vendor_and_overriding_a_row_words_changes_what_the_tree_shows() {
    let cfg = ModelPickerConfig::default().hide_group("Claude").override_row(RowOverride::new("gpt/mini").label("Mini (ours)").cost("free for you"));
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 2); // the GPT model is in use: its group opens and the line under the cursor says it in full
    let l = draw(&mut p);
    let n = names(&l);
    assert!(!n.iter().any(|x| x == "Claude \u{b7} 1 model"), "the hidden vendor has no group row: {n:?}");
    assert!(!n.iter().any(|x| x == "Sonnet 5.5"), "its models are gone too: {n:?}");
    assert!(n.iter().any(|x| x == "Mini (ours)"), "the replaced name is drawn: {n:?}");
    let texts = l.texts();
    assert!(texts.iter().any(|t| t.contains("free for you")), "the replaced cost words are drawn: {texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Mini \u{b7}") || *t == "GPT \u{b7} Mini"), "the old words are gone: {texts:?}");
}

#[test]
fn several_choice_returns_every_ticked_row_in_the_order_of_the_tree() {
    let cfg = ModelPickerConfig::default().several(true);
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 2); // the GPT group is open and its Mini row is under the cursor
    p.key(UiKey::Enter); // a tick, not a pick: the dialog stays open
    assert!(p.is_open() && p.take_pick().is_none(), "Enter ticks in several choice");
    p.text("sonnet");
    p.key(UiKey::Enter);
    let l = draw(&mut p);
    p.action(action_named(&l, "Done"));
    assert!(!p.is_open(), "Done closes the dialog");
    assert_eq!(p.take_picks(), vec![Pick::Model("claude/sonnet".into()), Pick::Model("gpt/mini".into())]);
    assert!(p.take_pick().is_none(), "a several choice gives no single pick");
}

#[test]
fn refreshing_the_config_while_open_keeps_the_search_text_and_the_cursor() {
    let mut p = ModelPicker::new(BASE);
    p.open(&choices(), 0);
    p.text("gpt");
    let cursor = p.cursor_row_id();
    assert_eq!(cursor.as_deref(), Some("2"), "the first match is the GPT model");
    let cfg = ModelPickerConfig::default().add_row(ExtraRow::new(Kind::Skills, "skill/x", "Extra skill")).with_kinds(&[Kind::Models, Kind::Skills]);
    p.configure(cfg);
    assert_eq!(p.search_text(), "gpt", "the search text stays");
    assert_eq!(p.cursor_row_id(), cursor, "the cursor stays on the same row");
    let n = names(&draw(&mut p));
    assert!(!n.iter().any(|x| x == "Extra skill"), "the new row is there but the search hides it: {n:?}");
}

#[test]
fn the_defaults_draw_the_same_frame_as_a_picker_with_no_config() {
    let mut plain = ModelPicker::new(BASE);
    plain.open(&choices(), 1);
    let mut configured = ModelPicker::new(BASE);
    configured.configure(ModelPickerConfig::default());
    configured.open(&choices(), 1);
    assert_eq!(draw(&mut plain), draw(&mut configured));
    assert_eq!(ModelPickerConfig::default().title, "Choose the model for the next message");
}

// ---- F-SDK-MP3 step 2: the Auto row and the smart agents ----------------------------------------------------------------------------------------

fn auto_cfg(router_on: bool) -> ModelPickerConfig {
    ModelPickerConfig::default().with_kinds(&[Kind::Auto, Kind::Models]).with_router(router_on, &["default"])
}

#[test]
fn the_auto_row_has_the_router_id_and_words_and_picking_it_returns_auto() {
    let mut p = ModelPicker::new(BASE);
    p.configure(auto_cfg(true));
    p.open(&choices(), 0);
    p.text("auto");
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == AUTO_WORDS), "the Auto row is drawn: {n:?}");
    assert_eq!(p.cursor_row_id().as_deref(), Some("auto/default"), "the row id is auto/<strategy>");
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Auto("auto/default".into())));
}

#[test]
fn with_the_router_off_the_auto_row_says_why_and_picks_nothing() {
    let mut p = ModelPicker::new(BASE);
    p.configure(auto_cfg(false));
    p.open(&choices(), 0);
    p.text("auto");
    let l = draw(&mut p);
    assert!(l.texts().iter().any(|t| *t == AUTO_OFF_REASON), "the reason is written: {:?}", l.texts());
    p.key(UiKey::Enter);
    assert!(p.take_pick().is_none() && p.is_open(), "a row that cannot be chosen is not picked");
    assert_eq!(p.note(), AUTO_OFF_REASON);
}

#[test]
fn smart_agents_fold_their_models_and_a_model_under_one_is_picked_as_agent_slash_model() {
    let agent = SmartAgent::claude_code().with_models(vec![Choice::new("claude-opus", "Claude Opus")]);
    let cfg = ModelPickerConfig::default().with_kinds(&[Kind::Agents, Kind::Models]).add_agent(agent);
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "Claude Code"), "the agent row is drawn: {n:?}");
    assert!(!n.iter().any(|x| x == "Claude Opus"), "its models are folded: {n:?}");
    p.text("opus");
    assert_eq!(p.cursor_row_id().as_deref(), Some("agent/claude-code/claude-opus"));
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Agent("claude-code/claude-opus".into())));
}

#[test]
fn an_agent_row_picks_the_agent_and_a_disabled_agent_says_why() {
    let cfg = ModelPickerConfig::default()
        .with_kinds(&[Kind::Agents])
        .add_agent(SmartAgent::claude_code())
        .add_agent(SmartAgent::copilot().disabled("Sign in to GitHub Copilot in Settings first"));
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    p.text("claude");
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Agent("claude-code".into())));
    p.open(&choices(), 0);
    p.text("copilot");
    p.key(UiKey::Enter);
    assert!(p.take_pick().is_none() && p.is_open(), "a disabled agent is not picked");
    assert_eq!(p.note(), "Sign in to GitHub Copilot in Settings first");
}

#[test]
fn sections_show_headings_in_order_when_more_than_one_is_offered() {
    let cfg = auto_cfg(true).with_kinds(&[Kind::Auto, Kind::Agents, Kind::Models]).add_agent(SmartAgent::claude_code());
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    let n = names(&draw(&mut p));
    let at = |w: &str| n.iter().position(|x| x == w);
    let (a, s, m) = (at("Auto"), at("Smart agents"), at("Models"));
    assert!(a.is_some() && s.is_some() && m.is_some(), "the three headings: {n:?}");
    assert!(a < s && s < m, "in the order Auto, Smart agents, Models: {n:?}");
}

// ---- F-SDK-MP3 step 3: one search over every section ---------------------------------------------------------------------------------------------

#[test]
fn one_search_finds_an_agent_by_its_name_and_a_model_by_its_vendor() {
    let cfg = ModelPickerConfig::default().with_kinds(&[Kind::Agents, Kind::Models]).add_agent(SmartAgent::claude_code());
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    p.text("claude code");
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "Claude Code"), "the agent is found by its name: {n:?}");
    assert!(!n.iter().any(|x| x == "Claude \u{b7} 1 model"), "the models that do not match stay out: {n:?}");
    p.key(UiKey::Esc); // clears the search first
    p.text("gpt");
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "GPT \u{b7} 1 model"), "the model is found by its vendor: {n:?}");
    assert!(!n.iter().any(|x| x == "Claude Code"), "the agent does not match gpt: {n:?}");
}

#[test]
fn a_section_with_no_match_disappears_even_when_its_heading_has_the_word() {
    let cfg = auto_cfg(true).with_kinds(&[Kind::Auto, Kind::Agents, Kind::Models]).add_agent(SmartAgent::claude_code());
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    p.text("models");
    let n = names(&draw(&mut p));
    assert!(!n.iter().any(|x| x == "Models"), "no model row has the word models, so the heading goes: {n:?}");
    assert!(!n.iter().any(|x| x == "Smart agents") && !n.iter().any(|x| x == "Auto"), "the other headings go too: {n:?}");
}

// Mutation-check kills (2026-12-03, dist/autotest/mutate.py): each test below makes survived mutants of modelpickercfg.rs fail.

/// Every section heading is exact (a changed word is a changed heading the person reads), and the section id is the heading in lower case with dashes.
#[test]
fn every_section_heading_and_section_id_is_exact() {
    let all = [(Kind::Auto, "Auto"), (Kind::Agents, "Smart agents"), (Kind::Models, "Models"), (Kind::Roles, "Roles"), (Kind::Skills, "Skills"), (Kind::Tools, "Tools")];
    for (k, h) in all {
        assert_eq!(k.heading(), h);
    }
    assert_eq!(section_id(Kind::Agents), "sec/smart-agents");
}

/// An extra row can be grouped, and a disabled one keeps its reason: the row is shown but cannot be chosen.
#[test]
fn an_extra_row_is_grouped_and_a_disabled_one_keeps_its_reason() {
    let r = ExtraRow::new(Kind::Models, "m1", "Mine").group("Cloud").disabled("Needs a key");
    assert_eq!((r.group.as_str(), r.enabled, r.reason.as_str()), ("Cloud", false, "Needs a key"));
}

/// The defaults are the ones the dialog ships with (the router is off), and the search hint builder sets the hint.
#[test]
fn the_defaults_are_off_and_the_search_hint_builder_sets_the_hint() {
    assert!(!ModelPickerConfig::default().router_on);
    assert_eq!(ModelPickerConfig::default().with_search_hint("Find a model").search_hint, "Find a model");
}

/// A hidden group is not offered; the keyless group is not offered only when keyless is off.
#[test]
fn a_hidden_group_is_not_offered_and_the_keyless_group_only_when_keyless_is_off() {
    let mut c = ModelPickerConfig::default();
    c.hidden_groups = vec!["Gemini".into()];
    assert!(!group_offered(&c, "Gemini"));
    assert!(group_offered(&c, "Claude"));
    c.hidden_groups.clear();
    assert!(group_offered(&c, "Try without a key"));
    c.keyless = false;
    assert!(!group_offered(&c, "Try without a key"));
}
