//! F-SDK-9925..9927 (lane PK1, 2026-12-03): the Recent group, the `Custom model id...` row and the `Same as chat` top row, each a run-time config item.
//! The fixtures are copied from `modelpickercfg_tests` so this file stands alone. HOW TO REMOVE: with `modelpickercfg.rs` and the `mod` line in `lib.rs`.

use crate::assistant::Choice;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas};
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

fn at_of(n: &[String], s: &str) -> usize {
    n.iter().position(|x| x == s).unwrap_or_else(|| panic!("no row {s}: {n:?}"))
}

#[test]
fn recent_group_lists_the_last_models_newest_first_and_picking_one_returns_its_model() {
    let cfg = ModelPickerConfig::default().with_recent(&["claude/sonnet", "gpt/mini"]);
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    let n = names(&draw(&mut p));
    assert!(at_of(&n, "Recent \u{b7} 2 models") < at_of(&n, "Claude \u{b7} 1 model"), "the Recent group comes before the vendor groups: {n:?}");
    assert!(at_of(&n, "Sonnet 5.5") < at_of(&n, "Mini"), "newest first, as the app gave them: {n:?}");
    p.text("mini");
    assert_eq!(p.cursor_row_id().as_deref(), Some("recent/1"), "the first match is the Recent row, not the vendor group's");
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Model("gpt/mini".into())), "a Recent row picks its model");
}

#[test]
fn recent_shows_at_most_five_known_models_and_skips_an_id_the_choices_do_not_have() {
    let mut many = vec![Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }];
    for i in 0..7 {
        many.push(typed(&format!("local/m{i}"), "Local", &format!("Model {i}"), 0, "", false));
    }
    let mut ids = vec!["nope/x".to_string()];
    ids.extend((0..7).map(|i| format!("local/m{i}")));
    let refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    assert_eq!(RECENT_MAX, 5, "the cap the config promises");
    let mut p = ModelPicker::new(BASE);
    p.configure(ModelPickerConfig::default().with_recent(&refs));
    p.open(&many, 0);
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "Recent \u{b7} 5 models"), "five known models, the unknown id skipped: {n:?}");
    assert!(!n.iter().any(|x| x == "Recent \u{b7} 6 models" || x == "Recent \u{b7} 7 models"), "no more than the cap: {n:?}");
}

#[test]
fn a_recent_model_that_needs_a_sign_in_says_so_and_picks_nothing() {
    let mut p = ModelPicker::new(BASE);
    p.configure(ModelPickerConfig::default().with_recent(&["copilot/gpt"]).with_ready_only(false));
    p.open(&choices(), 0);
    p.text("sol");
    p.key(UiKey::Enter);
    assert!(p.take_pick().is_none(), "a model that needs a sign in is not chosen from Recent");
    assert_eq!(p.note(), "Sign in first to use that model.");
}

#[test]
fn the_plain_rule_for_a_typed_model_id_refuses_empty_spaces_and_long_ids_in_one_sentence() {
    assert_eq!(check_custom_model_id("gpt-5.5"), Ok(()));
    assert_eq!(check_custom_model_id(&"a".repeat(CUSTOM_MODEL_MAX)), Ok(()), "200 characters is allowed");
    let e = check_custom_model_id("").unwrap_err();
    assert!(e.contains("empty") && e.ends_with('.'), "one sentence in words: {e}");
    let e = check_custom_model_id("gpt 5").unwrap_err();
    assert!(e.contains("spaces") && e.ends_with('.'), "one sentence in words: {e}");
    let e = check_custom_model_id(&"a".repeat(CUSTOM_MODEL_MAX + 1)).unwrap_err();
    assert!(e.contains("200") && e.ends_with('.'), "one sentence in words: {e}");
}

#[test]
fn custom_model_id_row_takes_typed_text_and_refuses_a_bad_id_in_words() {
    let mut p = ModelPicker::new(BASE);
    p.configure(ModelPickerConfig::default().with_custom_model(true));
    p.open(&choices(), 0);
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "Custom model id..."), "the row is offered: {n:?}");
    p.text("custom");
    assert_eq!(p.cursor_row_id().as_deref(), Some(CUSTOM_ROW_ID));
    p.key(UiKey::Enter);
    assert!(p.is_open() && p.take_pick().is_none(), "the row starts typing; the dialog stays open");
    p.text("gpt 5");
    p.key(UiKey::Enter);
    assert!(p.is_open(), "a refused id keeps the dialog open");
    assert!(p.note().contains("spaces"), "the refusal says why in words: {}", p.note());
    for _ in 0..5 {
        p.key(UiKey::Backspace);
    }
    p.text("gpt-5.5");
    p.key(UiKey::Enter);
    assert!(!p.is_open(), "a good id closes the dialog");
    assert_eq!(p.take_pick(), Some(Pick::Custom("gpt-5.5".into())));
}

#[test]
fn the_apps_own_check_refuses_a_typed_id_and_esc_goes_back_to_the_tree() {
    let mut p = ModelPicker::new(BASE);
    p.configure(ModelPickerConfig::default().with_custom_model(true));
    p.set_custom_validator(|id| if id.starts_with("gpt") { Ok(()) } else { Err("Only GPT model ids are taken here.".to_string()) });
    p.open(&choices(), 0);
    p.text("custom");
    p.key(UiKey::Enter);
    p.text("claude-x");
    p.key(UiKey::Enter);
    assert_eq!(p.note(), "Only GPT model ids are taken here.", "the app's sentence is shown");
    assert!(p.is_open() && p.take_pick().is_none());
    p.key(UiKey::Esc);
    assert!(p.is_open(), "Esc leaves the typing and the dialog stays open");
    assert!(p.note().is_empty(), "Esc clears the refusal");
}

#[test]
fn same_as_chat_is_the_top_row_with_the_app_label_and_picking_it_returns_same_as_chat() {
    let cfg = ModelPickerConfig::default().add_row(ExtraRow::new(Kind::Models, SAME_AS_CHAT_ID, "Same as chat"));
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    let n = names(&draw(&mut p));
    assert!(at_of(&n, "Same as chat") < at_of(&n, "Settings model"), "the top row is above the default row: {n:?}");
    p.text("same");
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::SameAsChat), "a distinct value, not a model");
    assert!(!p.is_open());
}
