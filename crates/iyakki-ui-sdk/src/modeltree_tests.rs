//! F-SDK-8900: the shared tree of the model chooser, for any app (written with the move out of the Chat app; the Chat's own tests still run it through its
//! screen). HOW TO REMOVE: with `modeltree.rs`.

use crate::assistant::Choice;
use crate::modeltree::*;

fn plain(id: &str, label: &str) -> Choice {
    Choice { id: id.into(), label: label.into(), ..Default::default() }
}

#[test]
fn models_sit_under_their_provider_the_default_row_is_first_and_the_one_in_use_opens_its_group() {
    let list = vec![plain("", "Settings model"), plain("a", "Claude \u{b7} Sonnet \u{b7} 200k context"), plain("b", "Claude \u{b7} Haiku"), plain("c", "GPT \u{b7} Mini")];
    let (roots, open) = model_nodes(&list, 2);
    assert_eq!(roots[0].id, DEFAULT_ROW);
    assert_eq!(roots.last().map(|n| n.id.as_str()), Some(SETTINGS_ROW));
    let claude = roots.iter().find(|n| n.id == "g/Claude").expect("a group for each provider");
    // F-SDK-MP1: the group row says how many models it holds
    assert_eq!((claude.children.len(), claude.label.as_str()), (2, "Claude \u{b7} 2 models"));
    assert_eq!(open.as_deref(), Some("g/Claude"));
}

#[test]
fn a_choice_the_core_typed_is_placed_by_its_fields_and_a_sign_in_one_goes_to_its_own_group() {
    let typed = Choice { id: "x".into(), provider: "Copilot".into(), name: "Auto".into(), context: 128_000, cost: "included".into(), ..Default::default() };
    assert_eq!(typed_label(&typed), "Copilot \u{b7} Auto \u{b7} 128k context \u{b7} included");
    let locked = Choice { id: "y".into(), provider: "Copilot".into(), name: "GPT".into(), sign_in: true, ..Default::default() };
    let (roots, _) = model_nodes(&[plain("", "Settings model"), typed, locked], 0);
    assert!(roots.iter().any(|n| n.id == "g/Copilot" && n.children.len() == 1));
    let sign = roots.iter().find(|n| n.id == "g/signin/Copilot").expect("the sign in group of the agent");
    assert_eq!(sign.children.len(), 1);
}

#[test]
fn a_label_with_no_separator_goes_under_the_vendor_its_first_word_names_else_other() {
    let (roots, _) = model_nodes(&[plain("", "Settings model"), plain("a", "Claude something"), plain("b", "mystery")], 0);
    assert!(roots.iter().any(|n| n.id == "g/Claude") && roots.iter().any(|n| n.id == "g/Other"));
}

#[test]
fn a_group_row_says_how_many_models_it_holds_in_one_word_or_many() {
    assert_eq!(group_heading("GPT", 1), "GPT \u{b7} 1 model");
    assert_eq!(group_heading("Claude", 7), "Claude \u{b7} 7 models");
}

/// Lane mp2 (2026-12-03, Lenovo finding): the core's first choice is the `Settings model` row; the tree must not list it a second time under a group
/// (it was placed under `Other`, because its label has no ` · `). Red first: the duplicate was in the tree.
#[test]
fn the_default_choice_is_listed_once_as_the_default_row_and_not_again_under_a_group() {
    let (roots, _) = model_nodes(&[plain("", "Settings model"), plain("a", "Claude \u{b7} Sonnet")], 0);
    let shown: Vec<String> = roots.iter().flat_map(|n| std::iter::once(n.label.clone()).chain(n.children.iter().map(|c| c.label.clone()))).collect();
    assert_eq!(shown.iter().filter(|l| l.as_str() == "Settings model").count(), 1, "{shown:?}");
}

// Mutation-check kills (2026-12-03, dist/autotest/mutate.py): each test below makes one survived mutant of modeltree.rs fail.

/// The chooser's vendor chips and the word each puts in the filter: every spelling is pinned (a changed letter in any of them is a changed chip).
#[test]
fn the_vendor_chips_and_their_filter_words_are_exactly_these() {
    assert_eq!(VENDORS, [("All", ""), ("Claude", "claude"), ("GPT", "gpt"), ("Gemini", "gemini"), ("Local", "local")]);
}

/// A typed context is shown in whole thousands: 999 000 tokens is `999k context`, not `1000k`.
#[test]
fn a_typed_context_is_shown_in_whole_thousands() {
    let typed = Choice { id: "x".into(), provider: "Local".into(), name: "Small".into(), context: 999_000, ..Default::default() };
    assert_eq!(typed_label(&typed), "Local \u{b7} Small \u{b7} 999k context");
}

/// A typed choice that needs a sign in says so in its label, so the chooser's sign-in group and the line under the tree read the same words.
#[test]
fn a_typed_sign_in_choice_says_sign_in_first_in_its_label() {
    let typed = Choice { id: "y".into(), provider: "Claude".into(), name: "Opus".into(), sign_in: true, ..Default::default() };
    assert_eq!(typed_label(&typed), "Claude \u{b7} Opus \u{b7} Sign in first");
}

/// The row of the default choice shows `in use` when the default is the one in use, and nothing when another model is.
#[test]
fn the_default_row_says_in_use_only_when_it_is_the_one_in_use() {
    let list = [plain("", "Settings model"), plain("a", "Claude \u{b7} Sonnet")];
    let (in_use, _) = model_nodes(&list, 0);
    assert_eq!(in_use[0].detail, "in use");
    let (other, _) = model_nodes(&list, 1);
    assert_eq!(other[0].detail, "");
}

/// The sign-in group is headed `Sign in first` with its count, and a label is split on the separator: the name is the part after the provider (`Sonnet`).
#[test]
fn the_sign_in_group_is_headed_and_a_label_is_split_into_provider_and_name() {
    let (roots, _) = model_nodes(&[plain("", "Settings model"), plain("s", "Claude \u{b7} Opus \u{b7} Sign in first"), plain("a", "Claude \u{b7} Sonnet")], 0);
    let signin = roots.iter().find(|n| n.id == "g/signin/Claude").expect("the sign in group of the agent");
    assert_eq!(signin.label, "Claude \u{b7} 1 model \u{b7} Not signed in");
    let claude = roots.iter().find(|n| n.id == "g/Claude").expect("the Claude group");
    assert_eq!(claude.children[0].label, "Sonnet");
}
