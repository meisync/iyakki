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
    let claude = roots.iter().find(|n| n.label == "Claude").expect("a group for each provider");
    assert_eq!((claude.children.len(), claude.detail.as_str()), (2, "2"));
    assert_eq!(open.as_deref(), Some("g/Claude"));
}

#[test]
fn a_choice_the_core_typed_is_placed_by_its_fields_and_a_sign_in_one_goes_to_its_own_group() {
    let typed = Choice { id: "x".into(), provider: "Copilot".into(), name: "Auto".into(), context: 128_000, cost: "included".into(), ..Default::default() };
    assert_eq!(typed_label(&typed), "Copilot \u{b7} Auto \u{b7} 128k context \u{b7} included");
    let locked = Choice { id: "y".into(), provider: "Copilot".into(), name: "GPT".into(), sign_in: true, ..Default::default() };
    let (roots, _) = model_nodes(&[plain("", "Settings model"), typed, locked], 0);
    assert!(roots.iter().any(|n| n.label == "Copilot" && n.children.len() == 1));
    let sign = roots.iter().find(|n| n.id == "g/signin").expect("the sign in group");
    assert_eq!(sign.children.len(), 1);
}

#[test]
fn a_label_with_no_separator_goes_under_the_vendor_its_first_word_names_else_other() {
    let (roots, _) = model_nodes(&[plain("", "Settings model"), plain("a", "Claude something"), plain("b", "mystery")], 0);
    assert!(roots.iter().any(|n| n.label == "Claude") && roots.iter().any(|n| n.label == "Other"));
}
