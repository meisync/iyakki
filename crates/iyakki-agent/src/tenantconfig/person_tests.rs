//! Tests of the pure helpers of a person's own config layer (`person.rs`): the file name per person and the layer lookup.

use super::*;
use std::collections::BTreeMap;

fn item(kind: &str, name: &str, enabled: bool) -> Item {
    Item { kind: kind.into(), name: name.into(), namespace: None, enabled, managed: false, values: BTreeMap::new() }
}

#[test]
fn plain_user_gets_name_json() {
    assert_eq!(file_name("ana"), "ana.json");
}

#[test]
fn letters_digits_dash_and_underscore_stay() {
    assert_eq!(file_name("A-Z_0"), "A-Z_0.json");
}

#[test]
fn space_is_percent_encoded() {
    assert_eq!(file_name("a b"), "a%20b.json");
}

#[test]
fn slash_is_percent_encoded_so_no_folder_is_made() {
    assert_eq!(file_name("a/b"), "a%2fb.json");
}

#[test]
fn dot_is_encoded_even_though_the_doc_says_it_stays() {
    assert_eq!(file_name("ana.k"), "ana%2ek.json");
}

#[test]
fn non_ascii_bytes_are_encoded_per_byte() {
    assert_eq!(file_name("é"), "%c3%a9.json");
}

#[test]
fn empty_user_gets_a_placeholder_name() {
    assert_eq!(file_name(""), "%00.json");
}

#[test]
fn long_user_name_is_cut_to_120_characters_before_the_extension() {
    let long = "a".repeat(200);
    assert_eq!(file_name(&long), format!("{}.json", "a".repeat(120)));
}

#[test]
fn exactly_120_characters_is_not_cut() {
    let name = "b".repeat(120);
    assert_eq!(file_name(&name), format!("{name}.json"));
}

#[test]
fn a_percent_in_the_name_is_itself_encoded() {
    assert_eq!(file_name("a%2fb"), "a%252fb.json");
    assert_ne!(file_name("a/b"), file_name("a%2fb"));
}

#[test]
fn path_is_under_cloud_config_person() {
    let base = Path::new("base");
    assert_eq!(path(base, "ana"), base.join("cloud").join("config").join("person").join("ana.json"));
}

#[test]
fn path_of_a_user_with_a_slash_stays_in_the_person_folder() {
    let base = Path::new("base");
    assert_eq!(path(base, "x/y"), base.join("cloud").join("config").join("person").join("x%2fy.json"));
}

#[test]
fn layer_of_finds_the_item_by_kind_and_name() {
    let items = vec![item("camera", "default", true)];
    let l = layer_of(&items, "camera", "default").expect("found");
    assert!(matches!(l.kind, LayerKind::Person));
    assert_eq!(l.item.name, "default");
    assert!(l.item.enabled);
}

#[test]
fn layer_of_returns_none_for_another_kind() {
    let items = vec![item("camera", "default", true)];
    assert!(layer_of(&items, "mic", "default").is_none());
}

#[test]
fn layer_of_returns_none_for_another_name() {
    let items = vec![item("camera", "default", true)];
    assert!(layer_of(&items, "camera", "front").is_none());
}

#[test]
fn layer_of_on_no_items_is_none() {
    let items: Vec<Item> = vec![];
    assert!(layer_of(&items, "camera", "default").is_none());
}

#[test]
fn layer_of_picks_the_first_of_two_items_with_the_same_key() {
    let items = vec![item("camera", "default", false), item("camera", "default", true)];
    let l = layer_of(&items, "camera", "default").expect("found");
    assert!(!l.item.enabled);
}

#[test]
fn layer_of_picks_the_right_item_among_several() {
    let items = vec![item("camera", "a", false), item("camera", "b", true), item("mic", "b", false)];
    let l = layer_of(&items, "camera", "b").expect("found");
    assert!(l.item.enabled);
    assert_eq!(l.item.kind, "camera");
}
